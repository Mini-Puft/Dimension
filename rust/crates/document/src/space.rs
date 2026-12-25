//! Even spacing of the views on a sheet.

use dimension_geom::num::round_nd;
use dimension_place::{Standing, note_on, revision_box, standings};
use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_sheet::drawing::{Drawing, View};
use dimension_sheet::placed::Role;
use dimension_sheet::value::truthy;
use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::notes::GENERAL;
use crate::values::{is_set, map, word};
use crate::{Document, Map, Result};

/// Dimensions are placed anew when their view has moved, which changes the room again: so many times it is looked at.
const ROUNDS: usize = 5;
/// A move shorter than this is not seen.
const SEEN: f64 = 0.25;
/// So many views are made smaller one after the other to make room.
const CUTS: usize = 3;
/// When this much room is missing on a sheet in mm, smaller details do not help: it takes a larger sheet.
const HOPELESS: f64 = 30.0;
/// Corners tried for the general notes on a sheet without free room.
const CORNERS: usize = 4;
/// What a detail is drawn at.
const DETAIL_SCALES: [f64; 10] = [100.0, 50.0, 20.0, 10.0, 8.0, 5.0, 4.0, 3.0, 2.0, 1.0];

impl Document {
    /// How every view of a sheet stands: the room round it and how far it is from its even place.
    pub fn standings(&mut self, sheet: Option<&str>) -> Result<IndexMap<String, Standing>> {
        let layout = self.layout(sheet)?;
        let sheet = self.drawing.sheet(sheet)?;
        Ok(standings(&layout, sheet, revision_box(&self.drawing, sheet)?))
    }

    /// Moves the views so that the distances to the border, the title block and each other are even, dimensions and
    /// labels counted. Views in projection stay lined up. Where a sheet is too full for clear space round every view, its
    /// details and pictures are made a little smaller. Returns how far each view was moved, and what was made smaller.
    pub fn space_views(&mut self, sheet: Option<&str>) -> Result<Vec<Map>> {
        let id = self.drawing.sheet(sheet)?.id.clone();
        let was = self.drawing.sheet(Some(&id))?.views.clone();
        self.as_one_step(|doc| {
            doc.space_once(&id)?;
            doc.make_room(&id)
        })?;
        let now = &self.drawing.sheet(Some(&id))?.views;
        let moved = was.iter().zip(now).map(|(from, view)| {
            let mut out = map! {"view": view.id, "dx": round_nd(view.center[0] - from.center[0], 1), "dy": round_nd(view.center[1] - from.center[1], 1)};
            if view.scale != from.scale {
                out.insert("scale".into(), json!(view.scale));
            }
            if view.detail != from.detail {
                out.insert("detail_radius".into(), json!(radius_of(view)));
            }
            out
        });
        Ok(moved.collect())
    }

    /// What is missing to clear space round the views of a sheet, all together in mm, and how many items cannot be drawn.
    pub fn crowding(&mut self, id: &str) -> Result<(f64, usize)> {
        let missing: f64 = self.standings(Some(id))?.values().map(|s| s.missing()).sum();
        let layout = self.layout(Some(id))?;
        // The frames of two views reach into each other: a corner of a picture beside a section, even when nothing touches.
        let views: Vec<_> = layout.views.values().filter(|v| !v.rec.cut.as_ref().and_then(|c| c.get("revolved")).is_some_and(truthy)).map(|v| v.bbox()).collect();
        let into = |a: Box2, b: Box2| (a[2].min(b[2]) - a[0].max(b[0])).min(a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
        let framed: f64 = views.iter().enumerate().flat_map(|(n, a)| views[n + 1..].iter().map(move |b| into(*a, *b))).sum();
        Ok((missing + framed, layout.problems.len()))
    }

    /// On a sheet that is too full: the smallest cut in the size of a detail or a picture that gives every view its clear
    /// space. When no cut does, nothing is made smaller, for then the sheet itself is too small.
    fn make_room(&mut self, id: &str) -> Result<()> {
        let kept = self.drawing.clone();
        let (mut missing, lost) = self.crowding(id)?;
        if missing > HOPELESS {
            return Ok(());
        }
        for cut in 1..=CUTS {
            if missing < 0.05 {
                return Ok(());
            }
            let before = self.drawing.clone();
            let mut best: Option<(f64, Drawing)> = None;
            let cuts = self.smaller_views(&before, id)?;
            self.put_back(before);
            let tried = self.each_on_a_copy(cuts, |doc, smaller| {
                if let Some(view) = doc.drawing.sheet_mut(Some(id))?.views.iter_mut().find(|v| v.id == smaller.id) {
                    *view = smaller;
                }
                doc.changed();
                doc.space_once(id)?;
                doc.crowding(id)
            });
            for ((left, gone), drawing) in tried {
                if gone > lost || left > missing - 0.1 || best.as_ref().is_some_and(|(least, _)| left > least - 0.1) {
                    continue;
                }
                best = Some((left, drawing));
                if left < 0.05 {
                    break;
                }
            }
            let Some((left, drawing)) = best else { break };
            // (no use going on when the cuts that are left cannot bring the rest, even at twice the gain of this one)
            let hopeless = left > 2.0 * (missing - left) * (CUTS - cut) as f64;
            missing = left;
            self.put_back(drawing);
            if hopeless {
                break;
            }
        }
        if missing >= 0.05 {
            self.put_back(kept);
        }
        Ok(())
    }

    /// Tries several things at once, each on a copy: what came of each and the drawing like that. What fails is left out.
    fn each_on_a_copy<T: Send, R: Send>(&self, things: Vec<T>, work: impl Fn(&mut Document, T) -> Result<R> + Sync) -> Vec<(R, Drawing)> {
        std::thread::scope(|threads| {
            let run = |thing| {
                let (mut copy, work) = (self.scratch(), &work);
                threads.spawn(move || work(&mut copy, thing).map(|got| (got, copy.drawing)))
            };
            let running: Vec<_> = things.into_iter().map(run).collect();
            running.into_iter().filter_map(|t| t.join().ok()?.ok()).collect()
        })
    }

    /// Moves the views to their even places, with everything else standing still.
    fn settle_views(&mut self, id: &str) -> Result<()> {
        for _ in 0..ROUNDS {
            let stands = self.standings(Some(id))?;
            // Loose notes that stand on a view go with it.
            let riders = self.riders(id)?;
            let far = stands.values().flat_map(|s| s.shift).fold(0.0f64, |far, by| far.max(by.abs()));
            if far < SEEN {
                break;
            }
            // Moves of a tenth of a millimetre, the same for all that move together.
            let tenth = |by: f64| round_nd(by, 1);
            for view in &mut self.drawing.sheet_mut(Some(id))?.views {
                if let Some(stand) = stands.get(&view.id) {
                    view.center = [round_nd(view.center[0] + tenth(stand.shift[0]), 4), round_nd(view.center[1] + tenth(stand.shift[1]), 4)];
                }
            }
            for (note, view) in riders {
                if let Some(stand) = stands.get(&view) {
                    self.shift_note(id, &note, stand.shift.map(tenth));
                }
            }
            self.changed();
        }
        Ok(())
    }

    /// Moves a loose note by so much.
    pub(crate) fn shift_note(&mut self, sheet: &str, note: &str, by: Pt) {
        let Some(item) = self.item_mut(sheet, note) else { return };
        for (key, by) in ["x", "y"].into_iter().zip(by) {
            if let Some(at) = item.get(key).and_then(Value::as_f64) {
                item.insert(key.into(), json!(round_nd(at + by, 4)));
            }
        }
    }

    /// The loose notes of a sheet that stand on a view, each with that view.
    pub(crate) fn riders(&mut self, id: &str) -> Result<Vec<(String, String)>> {
        let layout = self.layout(Some(id))?;
        let mut riders: Vec<(String, String)> = layout.placed.iter().filter_map(|p| Some((p.id.clone(), note_on(&layout, p)?.to_owned()))).collect();
        // And so do the lines of text over or under them, which read as one with them.
        let reach = 3.0 * self.drawing.style.text_h;
        let loose = |p: &&dimension_sheet::placed::Placed| p.kind == "note" && p.id != GENERAL && p.view.is_none() && !p.id.starts_with("ht_") && !p.id.starts_with("ot_");
        for placed in layout.placed.iter().filter(loose) {
            let Some(own) = placed.bounds().filter(|_| !riders.iter().any(|(id, _)| *id == placed.id)) else { continue };
            let with = riders.iter().find(|(id, _)| {
                let other = layout.find(id).and_then(|p| p.bounds());
                other.is_some_and(|b| b[0] < own[2] && own[0] < b[2] && (b[1] - own[3]).max(own[1] - b[3]) < reach)
            });
            if let Some(view) = with.map(|(_, view)| view.clone()) {
                riders.push((placed.id.clone(), view));
            }
        }
        Ok(riders)
    }

    /// The corners for the general notes that cover the least of what is drawn.
    fn promising(&mut self, id: &str, note: &str) -> Result<Vec<[f64; 3]>> {
        let layout = self.layout(Some(id))?;
        let drawn: Vec<Box2> = layout.views.values().map(|v| v.bbox()).chain(layout.placed.iter().filter_map(|p| p.bounds())).collect();
        let mut found: Vec<(f64, [f64; 3])> = vec![];
        for [x, y, width] in self.notes_corners(id, note)? {
            let height = self.notes_height(note, width);
            let own = g::box_grow([x, y - height, x + width.min(120.0), y], 4.0);
            let over = |b: &Box2| (own[2].min(b[2]) - own[0].max(b[0])).max(0.0) * (own[3].min(b[3]) - own[1].max(b[1])).max(0.0);
            found.push((drawn.iter().map(over).sum(), [x, y, width]));
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(found.into_iter().take(CORNERS).map(|(_, place)| place).collect())
    }

    /// The sheet with its general notes in each of the corners that have room for them and the views spaced again: only
    /// notes the program placed itself, and only where that takes no room from a view.
    pub fn notes_elsewhere(&mut self, id: &str) -> Result<Vec<Drawing>> {
        let Some(notes) = self.drawing.sheet(Some(id))?.item(GENERAL).filter(|i| is_set(i, "auto")).cloned() else { return Ok(vec![]) };
        let mut copy = self.scratch();
        copy.drawing.sheet_mut(Some(id))?.items.retain(|i| word(i, "id") != GENERAL);
        copy.changed();
        copy.settle_views(id)?;
        let places = copy.promising(id, word(&notes, "text"))?;
        let tried = copy.each_on_a_copy(places, |doc, [x, y, width]| {
            let mut notes = notes.clone();
            for (key, value) in [("x", x), ("y", y), ("max_width", width)] {
                notes.insert(key.into(), json!(value));
            }
            doc.drawing.sheet_mut(Some(id))?.items.push(notes);
            doc.changed();
            doc.settle_views(id)?;
            doc.crowding(id)
        });
        Ok(tried.into_iter().filter(|((missing, _), _)| *missing < 0.05).map(|(_, drawing)| drawing).collect())
    }

    /// Even spacing with every view as large as it is.
    pub fn space_once(&mut self, id: &str) -> Result<()> {
        let id = id.to_owned();
        // The general notes give way: the views are spaced first, then the notes find their place again.
        let notes = self.drawing.sheet(Some(&id))?.item(GENERAL).filter(|i| is_set(i, "auto")).cloned();
        if notes.is_some() {
            self.drawing.sheet_mut(Some(&id))?.items.retain(|i| word(i, "id") != GENERAL);
            self.changed();
        }
        self.settle_views(&id)?;
        if let Some(notes) = notes {
            let put = |doc: &mut Self, [x, y, width]: [f64; 3]| -> Result<()> {
                let mut notes = notes.clone();
                for (key, value) in [("x", x), ("y", y), ("max_width", width)] {
                    notes.insert(key.into(), json!(value));
                }
                doc.drawing.sheet_mut(Some(&id))?.items.push(notes);
                doc.changed();
                doc.settle_views(&id)
            };
            let text = word(&notes, "text").to_owned();
            if let Some(place) = self.notes_place(&id, &text)? {
                put(self, place)?;
            } else {
                // No room is left: the views move closer together, away from the corner where that costs the least.
                let before = self.drawing.clone();
                let mut best: Option<(f64, Drawing)> = None;
                let places = self.promising(&id, &text)?;
                let tried = self.each_on_a_copy(places, |doc, place| {
                    put(doc, place)?;
                    doc.crowding(&id)
                });
                for ((missing, _), drawing) in tried {
                    if best.as_ref().is_none_or(|(least, _)| missing < least - 0.1) {
                        best = Some((missing, drawing));
                    }
                    if missing < 0.05 {
                        break;
                    }
                }
                self.put_back(best.map_or(before, |(_, drawing)| drawing));
                if self.drawing.sheet(Some(&id))?.item(GENERAL).is_none() {
                    self.drawing.sheet_mut(Some(&id))?.items.push(notes);
                    self.changed();
                }
            }
        }
        self.settle_notes()?;
        self.refresh_tables()?;
        Ok(())
    }
}

fn radius_of(view: &View) -> f64 {
    view.detail.as_ref().and_then(|d| d.get("radius")).and_then(Value::as_f64).unwrap_or(0.0)
}

impl Document {
    /// The details and pictures of a sheet, each a step smaller in the ways it can be; the mildest cuts first. A detail stays
    /// larger than the view it is taken from, and keeps everything that is dimensioned in it.
    fn smaller_views(&mut self, drawing: &Drawing, sheet: &str) -> Result<Vec<View>> {
        self.put_back(drawing.clone());
        let layout = self.layout(Some(sheet))?;
        // Where a view is dimensioned: the inner ends of extension lines and the tips of leaders.
        let used = |view: &View| -> Vec<Pt> {
            let near = |line: &Vec<Pt>| line.iter().copied().min_by(|a, b| g::dist(*a, view.center).total_cmp(&g::dist(*b, view.center)));
            let mut points = vec![];
            for placed in layout.placed.iter().filter(|p| p.view.as_ref() == Some(&view.id)) {
                points.extend(placed.lines.iter().filter(|(_, role)| *role == Role::Ext).filter_map(|(line, _)| near(line)));
                if placed.lines.iter().any(|(_, role)| *role == Role::Leader) {
                    points.extend(placed.arrows.iter().map(|(tip, _)| *tip));
                }
            }
            points
        };
        let views = &drawing.sheet(Some(sheet))?.views;
        let mut cuts: Vec<(f64, View)> = vec![];
        for view in views {
            if view.kind == "isometric" {
                cuts.push((0.2, View { scale: round_nd(view.scale * 0.8, 3), ..view.clone() }));
            }
            let radius = radius_of(view);
            if view.kind != "detail" || radius <= 0.0 {
                continue;
            }
            for (cost, part) in [(0.05, 0.95), (0.1, 0.9)] {
                if radius * part * view.scale < used(view).iter().map(|q| g::dist(*q, view.center)).fold(0.0, f64::max) + 1.0 {
                    continue; // a dimensioned edge would fall outside the circle
                }
                let mut smaller = view.clone();
                if let Some(Value::Object(detail)) = &mut smaller.detail {
                    detail.insert("radius".into(), json!(round_nd(radius * part, 4)));
                }
                cuts.push((cost, smaller));
            }
            // The circle set about the middle of what is dimensioned in it.
            let points = used(view);
            if view.rotation == 0.0 && points.len() > 1 {
                let b = g::box_of(&points);
                let middle = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
                let reach = (points.iter().map(|q| g::dist(*q, middle)).fold(0.0, f64::max) + 1.5) / view.scale;
                let mut smaller = view.clone();
                if reach < radius * 0.98
                    && reach > radius * 0.75
                    && let Some(Value::Object(detail)) = &mut smaller.detail
                    && let Some(old) = detail.get("center").and_then(|c| serde_json::from_value::<Pt>(c.clone()).ok())
                {
                    let center = [0, 1].map(|k| round_nd(old[k] + (middle[k] - view.center[k]) / view.scale, 5));
                    detail.insert("center".into(), json!(center));
                    detail.insert("radius".into(), json!(round_nd(reach, 4)));
                    cuts.push((0.15, smaller));
                }
            }
            let from = view.parent.as_deref().and_then(|id| drawing.find_view(id).ok()).map_or(1.0, |(_, v)| v.scale);
            if let Some(scale) = DETAIL_SCALES.into_iter().find(|s| *s < view.scale - 1e-9 && *s > from * 1.5) {
                cuts.push((1.0 - scale / view.scale, View { scale, ..view.clone() }));
            }
        }
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(cuts.into_iter().map(|(_, view)| view).collect())
    }
}
