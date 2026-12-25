//! The sheet as a whole: room round the views, even spacing, lines that hide each other, centre lines and threads.

use dimension_document::Result;
use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_geom::vec::{add, dot, mul};
use dimension_place::{AnnTag, Layout, Pair, ViewRT, note_on, revision_box, shows_thread, stands_on, standings};
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::{Placed, Role};

use super::{SheetCheck, is_on_leader, move_it};
use crate::Finding;
use crate::values::{is_set, kind, word};

/// A view may be this far from its even place: dimensions are of different lengths, and the eye does not see it.
const UNEVEN: f64 = 3.0;
/// Two lines that run on top of each other for longer than this read as one.
const TOGETHER: f64 = 1.5;
/// A leader and a dimension line nearer than this cannot be told apart at a glance.
const APART: f64 = 2.5;
/// The least gap between the outline and an extension line that can be seen.
const GAP: f64 = 0.6;

/// How long the stretch is that two pieces share, one on top of the other.
fn shared([a, b]: [Pt; 2], [c, d]: [Pt; 2]) -> f64 {
    let (u, length) = (g::unit(g::sub(b, a)), g::dist(a, b));
    let off = |p: Pt| g::cross(u, g::sub(p, a)).abs();
    let along = |p: Pt| g::dot(g::sub(p, a), u);
    if off(c) > 0.12 || off(d) > 0.12 {
        return 0.0;
    }
    along(c).max(along(d)).min(length) - along(c).min(along(d)).max(0.0)
}

/// The letter of a datum.
fn word_of(datum: &Placed) -> String {
    datum.text()
}

/// Does the triangle stand on the end of this dimension line, where it takes the place of an arrow?
fn own_arrow(layout: &dimension_place::Layout, item: &str, triangle: &[Pt]) -> bool {
    layout.find(item).is_some_and(|p| p.arrows.iter().any(|(tip, _)| g::poly_dist(*tip, triangle) < 0.6))
}

/// Between two tables, in heights of the lettering.
const TABLE_ROOM: f64 = 2.5;
/// Tables whose tops differ by less than this, in mm, are meant to be level.
const STEP: f64 = 40.0;

/// A name further than this from its view, in mm, names nothing.
const FAR_NAME: f64 = 32.0;

/// A loose letter this near to something else, in mm, belongs to that.
const LETTER_REACH: f64 = 5.0;

/// The loose texture symbol that a loose note ending in a colon leads up to: the nearest one.
pub fn led_up_to<'a>(layout: &'a Layout, note: &str) -> Option<(&'a Placed, Box2)> {
    let own = layout.placed.iter().find(|p| p.id == note && p.kind == "note" && p.view.is_none() && p.text().trim().ends_with(':'))?.bounds()?;
    let far = |b: &Box2| (b[0] - own[2]).hypot((b[1] + b[3] - own[1] - own[3]) / 2.0);
    let symbols = layout.placed.iter().filter(|p| p.kind == "finish" && p.view.is_none()).filter_map(|p| Some((p, p.bounds()?)));
    symbols.min_by(|a, b| far(&a.1).total_cmp(&far(&b.1)))
}

impl SheetCheck<'_> {
    /// Room round the views, and whether it is even.
    pub(super) fn standing(&mut self) -> Result<()> {
        let sheet = &self.sheet.id;
        let stands = standings(self.layout, self.sheet, revision_box(self.drawing, self.sheet)?);
        let space = format!("space_views(sheet='{sheet}')");
        for (id, stand) in &stands {
            if stand.missing() > 0.05 {
                let how = if stand.clear <= 0.0 { format!("runs into {}", stand.beside) } else { format!("comes within {:.1} mm of {}", stand.clear, stand.beside) };
                let message = format!("View {id} with its dimensions and label {how}; at least {} mm has to stay clear.", stand.wanted);
                let fix = format!("{space}; when that is not enough: set_view(view=<the pictorial view>, scale=<smaller>), fewer dimensions on that side, or all views at a smaller scale (the size of the sheet is the person's choice)");
                self.found.push(Finding::error("CROWDED", message).view(Some(id)).fix(fix));
            }
        }
        let far = |by: Pt| by[0].abs().max(by[1].abs());
        let off = stands.iter().filter(|(_, s)| far(s.shift) > UNEVEN).max_by(|a, b| far(a.1.shift).total_cmp(&far(b.1.shift)));
        if let Some((id, stand)) = off {
            let ([left, right], [below, above]) = (stand.sideways, stand.upright);
            let message = format!("The views are not evenly spaced. View {id} has {left:.0} mm to its left and {right:.0} mm to its right, {below:.0} mm below and {above:.0} mm above; its even place is {:.0} mm away.", g::length(stand.shift));
            self.found.push(Finding::error("LAYOUT_UNEVEN", message).view(Some(id)).fix(space));
        }
        Ok(())
    }

    /// Tables stand clear of each other, and those side by side start at the same height.
    pub(super) fn tables(&mut self) {
        let room = TABLE_ROOM * self.drawing.style.text_h;
        let top = |id: &str| self.sheet.item(id).and_then(|i| i.get("y")?.as_f64());
        let all: Vec<_> = self.layout.placed.iter().filter(|p| p.kind == "table" && p.id != "parts_list").filter_map(|p| Some((p.id.clone(), p.bounds()?, top(&p.id)?))).collect();
        for (n, (one, a, at)) in all.iter().enumerate() {
            for (two, b, other) in &all[n + 1..] {
                let (across, down) = ((b[0] - a[2]).max(a[0] - b[2]), (b[1] - a[3]).max(a[1] - b[3]));
                let gap = across.max(down);
                let step = (at - other).abs();
                let message = if gap < room - 0.05 {
                    format!("The tables {one} and {two} stand {:.1} mm apart; at least {room:.1} mm are needed.", gap.max(0.0))
                } else if down < 0.0 && step > 0.5 && step < STEP {
                    format!("The tables {one} and {two} stand side by side, but one starts {step:.1} mm lower.")
                } else {
                    continue;
                };
                self.found.push(Finding::error("TABLES_UNEVEN", message).item(one).other(two).fix(format!("move_item('{two}', x=<further away>, y={at:.1})")));
            }
        }
    }

    /// Extension lines that leave no gap at the part, and thin lines on top of centre lines and cutting lines.
    pub(super) fn hidden_by_others(&mut self) {
        let dashed = [Role::Center, Role::CenterSolid, Role::Cut];
        // ISO 129-1 lets extension lines start on the outline.
        let gap = self.drawing.style.ext_gap >= GAP;
        let placed: Vec<&Placed> = self.layout.placed.iter().collect();
        for own in &placed {
            let Some(rt) = self.view_of(own) else { continue };
            // It starts where it is nearest to the feature.
            for (line, _) in own.lines.iter().filter(|(line, role)| *role == Role::Ext && line.len() == 2 && gap && own.kind != "finish") {
                let ends = if own.kind == "angular" && rt.on_material(line[1]) && !rt.on_material(line[0]) { [line[1], line[0]] } else { [line[0], line[1]] };
                let u = g::unit(g::sub(ends[1], ends[0]));
                let runs_along = |t: f64| {
                    let q = g::add(ends[0], g::mul(u, t));
                    let near = self.layout.part.near_box(g::box_grow([q[0], q[1], q[0], q[1]], GAP));
                    near.into_iter().any(|s| !s.tag.hidden && *s.tag.view == rt.id && g::cross(u, g::unit(g::sub(s.b, s.a))).abs() < 0.55 && g::point_seg_dist(q, s.a, s.b) < GAP)
                };
                if g::dist(ends[0], ends[1]) > 2.0 && [0.0, 0.5, 1.0, 1.5].into_iter().all(runs_along) {
                    let message = format!("An extension line of {} runs along the outline without a gap that can be seen.", own.id);
                    self.found.push(Finding::error("EXT_NO_GAP", message).on(own).fix(move_it(own)).at(ends[0]));
                    break;
                }
            }
            let thin = own.segments(None).filter(|(_, _, role)| matches!(role, Role::Ext | Role::Center | Role::CenterSolid));
            let mut met: Option<(&Placed, Pt)> = None;
            for (a, b, role) in thin {
                for other in placed.iter().filter(|o| o.id != own.id && (role == Role::Ext || o.id < own.id)) {
                    let long = other.segments(Some(&dashed)).any(|(c, d, _)| shared([a, b], [c, d]) > TOGETHER);
                    if met.is_none() && long {
                        met = Some((other, g::lerp(a, b, 0.5)));
                    }
                }
            }
            if let Some((other, at)) = met {
                let message = format!("{} and {} draw lines on top of each other, which fills up the dashes of the centre line.", own.id, other.id);
                let fix = format!("delete_item('{}') when it says nothing the other does not, or {}", own.id, move_it(own));
                self.found.push(Finding::error("LINES_COINCIDE", message).on(own).fix(fix).at(at).other(&other.id));
            }
        }
    }

    /// Lettering, dimension lines and leaders of different items nearer to each other than a person would set them.
    pub(super) fn too_close(&mut self) {
        // What a harder rule says of the same two already is not said again.
        let said = |found: &[Finding], a: &str, b: &str| {
            let same = |f: &Finding, a: &str, b: &str| f.item.as_deref() == Some(a) && f.other_item.as_deref() == Some(b);
            found.iter().any(|f| ["TEXT_OVERLAP", "LEADER_CROSSES_TEXT", "LEADER_CROSSES_DIM", "DIMLINES_CROSS", "TOO_CLOSE"].contains(&f.code) && (same(f, a, b) || same(f, b, a)))
        };
        for own in &self.layout.placed {
            for near in self.layout.too_near(own) {
                if said(&self.found, &own.id, &near.other) {
                    continue;
                }
                let (id, other) = (&own.id, &near.other);
                let what = match near.pair {
                    Pair::Texts if own.id != *other => format!("The text of {id} stands {:.1} mm from the text of {other}", near.gap),
                    Pair::TextLine => format!("The text of {id} stands {:.1} mm from a line of {other}", near.gap),
                    Pair::Texts => format!("Two values of {id} stand {:.1} mm from each other", near.gap),
                    Pair::LineText => format!("A line of {id} runs {:.1} mm from the text of {other}", near.gap),
                    Pair::Triangle => format!("The triangle of {id} stands {:.1} mm from a line of {other}", near.gap),
                    Pair::TextPart => format!("The text of {id} stands {:.1} mm from the outline of view {other}", near.gap),
                    Pair::Lines => format!("A line of {id} runs {:.1} mm beside a line of {other}", near.gap),
                    Pair::LineArrow => format!("A line of {id} passes {:.1} mm from an arrow of {other}", near.gap),
                    Pair::EndExt => format!("The leader of {id} ends or bends {:.1} mm from an extension line of {other}", near.gap),
                    Pair::Arrows => format!("The arrows of {id} and {other} end {:.1} mm from each other", near.gap),
                };
                // Names of views and marks give way last.
                let mover = self.layout.find(other).filter(|p| self.sheet.item(id).is_none() && self.sheet.item(&p.id).is_some());
                let (first, second) = mover.map_or((own, other), |p| (p, id));
                let finding = Finding::error("TOO_CLOSE", format!("{what}; at least {:.1} mm are needed.", near.least));
                let finding = finding.on(first).fix(move_it(first)).at(near.at);
                self.found.push(if near.pair == Pair::TextPart { finding } else { finding.other(second) });
            }
        }
    }

    /// Symbols that stand on what belongs to another item: a datum triangle on the circle of a detail, on a leader or on the
    /// arrow of a leader.
    pub(super) fn symbols_on_lines(&mut self) {
        for own in self.layout.placed.iter().filter(|p| p.kind == "finish") {
            let strokes: Vec<(Pt, Pt)> = own.segments(Some(&[Role::Symbol])).map(|(a, b, _)| (a, b)).collect();
            if let Some(at) = self.layout.on_centre_line(&strokes, &own.id) {
                let message = format!("The texture symbol {} stands on a centre line, so neither can be read clearly.", own.id);
                self.found.push(Finding::error("SYMBOL_ON_LINE", message).on(own).fix(move_it(own)).at(at));
            }
        }
        for own in self.layout.placed.iter().filter(|p| p.kind != "finish" && !p.arrows.is_empty()) {
            let round = self.sheet.item(&own.id).is_some_and(|i| is_set(i, "all_over") || is_set(i, "all_around"));
            let elbow = own.lines.first().filter(|(line, role)| round && *role == Role::Leader && line.len() >= 3).map(|(line, _)| line[1]);
            if let Some(at) = elbow.filter(|at| self.layout.lines_through(*at, 2.4, &own.id)) {
                let message = format!("The circle at the bend of the leader of {} stands on another line, so neither can be read clearly.", own.id);
                self.found.push(Finding::error("SYMBOL_ON_LINE", message).on(own).fix(move_it(own)).at(at));
            }
        }
        for own in self.layout.placed.iter().filter(|p| p.kind == "datum") {
            let Some(triangle) = own.fills.first() else { continue };
            if !self.layout.stands_on_something(own) {
                let message = format!("The triangle of datum {} stands on nothing, so it does not say which feature is the datum.", word_of(own));
                self.found.push(Finding::error("SYMBOL_ON_NOTHING", message).on(own).fix(move_it(own)).at(triangle[0]));
            }
            let stem: Vec<(Pt, Pt)> = own.segments(Some(&[Role::Leader])).map(|(a, b, _)| (a, b)).collect();
            let circle = |s: &&g::Seg<AnnTag>| *s.tag.item != *own.id && s.tag.role == Role::Phantom;
            let line = |s: &&g::Seg<AnnTag>| *s.tag.item != *own.id && matches!(s.tag.role, Role::Leader | Role::Center | Role::CenterSolid) && !stands_on(triangle, s.a, s.b);
            let on = self.layout.ann.poly_hits(triangle).into_iter().find(|s| circle(s) || line(s)).map(|s| s.tag.item.to_string());
            // Its stem on top of an outline, or the triangle on the dimension line of what it hangs from.
            let along = stem.iter().any(|(a, b)| self.layout.runs_along_part(*a, *b));
            let host = || self.layout.ann.poly_hits(&g::shrunk(triangle, 0.7)).into_iter().any(|s| *s.tag.item != *own.id && s.tag.role == Role::Dim && !own_arrow(self.layout, &s.tag.item, triangle));
            if along || host() {
                let what = if along { "an outline of the part" } else { "the dimension line it hangs from" };
                let message = format!("The symbol of datum {} lies on {what}.", word_of(own));
                self.found.push(Finding::error("SYMBOL_ON_LINE", message).on(own).fix(move_it(own)).at(triangle[0]));
            }
            let on = on.or_else(|| stem.into_iter().flat_map(|(a, b)| self.layout.ann.crossings(a, b, 0.0)).map(|c| c.seg).find(|s| circle(s)).map(|s| s.tag.item.to_string()));
            let arrow = || {
                let others = self.layout.placed.iter().filter(|p| p.id != own.id && is_on_leader(&p.kind));
                others.into_iter().find(|p| p.arrows.iter().any(|(tip, _)| g::poly_dist(*tip, triangle) < APART - 0.1)).map(|p| p.id.clone())
            };
            if let Some(other) = on.or_else(arrow) {
                let at = triangle[0];
                let message = format!("The triangle of datum {} stands on {other}, so neither can be read clearly.", word_of(own));
                self.found.push(Finding::error("SYMBOL_ON_LINE", message).on(own).fix(move_it(own)).at(at).other(&other));
            }
        }
    }

    /// Mating parts in hidden line, which reads as an edge inside the part itself; and jogs in leaders that need none.
    pub(super) fn wrong_lines(&mut self) {
        for (id, rt) in &self.layout.views {
            let hidden = |spec: &serde_json::Value| spec.get("line").and_then(|l| l.as_str()) == Some("hidden");
            if rt.rec.overlays.as_ref().and_then(|o| o.as_array()).is_some_and(|all| all.iter().any(hidden)) {
                let message = format!("View {id} draws a mating part in hidden line, which reads as an edge inside the part itself. Mating parts are drawn in phantom line.");
                self.found.push(Finding::error("MATING_PART_HIDDEN", message).view(Some(id)).fix(format!("remove_overlay(view='{id}'), then add_overlay with line='phantom'")));
            }
        }
        for item in self.sheet.items.iter().filter(|i| kind(i) == "radius" && is_set(i, "foreshortened")) {
            let Some(placed) = self.by_id.get(item_id(item)).copied() else { continue };
            let (Some(rt), Some(center)) = (self.view_of(placed), placed.info.get("center")) else { continue };
            let at = |n: usize| center.get(n).and_then(serde_json::Value::as_f64).unwrap_or(f64::NAN);
            if g::box_contains(rt.bbox(), [at(0), at(1)], 0.0) {
                let id = &placed.id;
                let message = format!("The leader of {id} has a jog, which says that the centre of the radius lies too far away to be shown; but the centre lies in the view.");
                self.found.push(Finding::error("JOG_NOT_NEEDED", message).on(placed).fix(format!("edit_item('{id}', changes={{'foreshortened': false}})")));
            }
        }
    }

    /// Does a note of the drawing speak of this view?
    fn named_in_notes(&self, name: &str) -> bool {
        let every = self.drawing.sheets.iter().flat_map(|s| &s.items).filter(|i| kind(i) == "note");
        every.into_iter().any(|i| word(i, "text").to_uppercase().split_whitespace().collect::<Vec<_>>().join(" ").split(|c: char| !c.is_alphanumeric() && c != ' ').any(|part| format!(" {part} ").contains(&format!(" {name} "))))
    }

    /// Views a reader cannot place: a removed view needs a name. And details nobody needs.
    pub(super) fn named_views(&mut self) {
        let flat = |rt: &ViewRT| ["standard", "section", "auxiliary"].contains(&rt.rec.kind.as_str());
        let origin = |rt: &ViewRT| rt.to_sheet(rt.geom.whole().project([0.0; 3]));
        let parallel = |a: [f64; 3], b: [f64; 3]| dot(a, b).abs() > 1.0 - 1e-6;
        for (id, rt) in &self.layout.views {
            let label = &rt.rec.label;
            let others: Vec<&ViewRT> = self.layout.views.values().filter(|o| o.id != *id && flat(o)).collect();
            let in_line = |o: &&ViewRT| {
                let by = g::sub(origin(o), origin(rt));
                parallel(o.camera.right, rt.camera.right) && by[0].abs() < 0.3 || parallel(o.camera.up, rt.camera.up) && by[1].abs() < 0.3
            };
            // Where it stands says the same as a name such as FRONT VIEW: either all of them have one or none.
            let plain = ["FRONT VIEW", "TOP VIEW", "BOTTOM VIEW", "LEFT VIEW", "RIGHT VIEW", "REAR VIEW", "BACK VIEW", "SIDE VIEW", "PLAN VIEW"].contains(&label.trim().to_uppercase().as_str());
            let unnamed = |o: &&ViewRT| o.rec.kind == "standard" && o.rec.label.is_empty() && o.scale == rt.scale;
            if rt.rec.kind == "standard" && rt.rec.repeats.is_none() && plain && !self.named_in_notes(&label.trim().to_uppercase()) && others.iter().any(|o| unnamed(o) && in_line(o)) {
                let message = format!("View {id} is named {label}, but the views in line with it have no names. Where a view stands says which side it shows.");
                self.found.push(Finding::error("VIEW_NAME_ALONE", message).view(Some(id)).fix(format!("set_view(view='{id}', label='')")));
            }
            if rt.rec.kind == "standard" && label.is_empty()
                && !others.is_empty() && !others.iter().any(in_line) {
                    let name = match rt.rec.direction.as_str() {
                        "back" => "REAR",
                        other => &other.to_uppercase(),
                    };
                    let message = format!("View {id} ({}) stands in line with no other view and has no name, so a reader cannot tell which side it shows.", rt.rec.direction);
                    self.found.push(Finding::error("VIEW_NOT_NAMED", message).view(Some(id)).fix(format!("set_view(view='{id}', label='{name} VIEW')")));
                }
            if let Some(name) = self.by_id.get(format!("{id}.label").as_str()).and_then(|p| p.bounds()) {
                let own = rt.extent();
                let gap = (own[1] - name[3]).max(name[1] - own[3]).max(name[0] - own[2]).max(own[0] - name[2]);
                if let Some(other) = self.layout.nearer_view(id, name) {
                    let message = format!("The name of view {id} stands nearer to view {other} than to its own.");
                    self.found.push(Finding::error("NAME_FAR", message).view(Some(id)).fix(format!("make room under the view: space_views(sheet='{}'), or set_view with a smaller scale", self.sheet.id)));
                }
                if gap > FAR_NAME {
                    let message = format!("The name of view {id} stands {gap:.0} mm from it, so it is not clear what it names.");
                    self.found.push(Finding::error("NAME_FAR", message).view(Some(id)).fix(format!("make room under the view: space_views(sheet='{}'), or set_view with a smaller scale", self.sheet.id)));
                }
            }
            if rt.rec.kind == "detail" && !self.sheet.items.iter().any(|i| word(i, "view") == id && !["centermark", "centerline"].contains(&kind(i))) && !self.named_in_notes(&format!("DETAIL {label}")) {
                let message = format!("Detail view {id} shows nothing that is dimensioned or noted in it. Dimension the small features there, or leave the detail out.");
                self.found.push(Finding::warning("DETAIL_SAYS_NOTHING", message).view(Some(id)).fix(format!("add_linear_dimension(view='{id}', ...) for what it enlarges, or delete_view('{id}')")));
            }
        }
    }

    /// A note that ends in a colon is read together with the texture symbol it leads up to.
    pub(super) fn symbol_notes(&mut self) {
        let gap = 2.5 * self.drawing.style.text_h;
        for note in self.layout.placed.iter().filter(|p| p.kind == "note" && p.view.is_none() && p.text().trim().ends_with(':')) {
            let Some(own) = note.bounds() else { continue };
            let Some((symbol, b)) = led_up_to(self.layout, &note.id) else { continue };
            let level = b[1] < own[3] && own[1] < b[3];
            let apart = (b[0] - own[2]).max(own[0] - b[2]).max(b[1] - own[3]).max(own[1] - b[3]);
            if !level || b[0] < own[2] || apart > gap {
                let message = format!("{} leads up to the symbol {}, which does not stand right after it.", note.id, symbol.id);
                self.found.push(Finding::error("NAME_FAR", message).on(note).other(&symbol.id).fix(format!("move_item('{}', ...) beside the note", symbol.id)));
            }
        }
    }

    /// A loose letter names the corner it stands beside. With no view near it, it names nothing.
    pub(super) fn letters(&mut self) {
        for note in self.layout.placed.iter().filter(|p| p.kind == "note" && p.view.is_none()) {
            let Some(own) = note.bounds() else { continue };
            let text = note.text();
            let letter = text.trim();
            // (a letter in a box is a datum that a text explains)
            let boxed = self.sheet.item(&note.id).is_some_and(|i| is_set(i, "box"));
            if boxed || letter.is_empty() || letter.chars().count() > 2 || !letter.chars().all(char::is_alphabetic) || note_on(self.layout, note).is_some() {
                continue;
            }
            // (one beside a table or a symbol belongs to that)
            let beside = |p: &Placed| p.id != note.id && p.bounds().is_some_and(|b| g::box_overlap(own, b, LETTER_REACH));
            if !self.layout.placed.iter().any(beside) {
                let message = format!("The letter {letter} ({}) stands beside no view, so it names nothing.", note.id);
                self.found.push(Finding::error("LETTER_ALONE", message).on(note).fix(format!("move_item('{}', x=<mm>, y=<mm>) beside the corner it names, or delete_item('{}')", note.id, note.id)));
            }
        }
    }

    /// Centre lines of holes the view does not draw, and tapped holes that do not look tapped.
    pub(super) fn shown_features(&mut self) -> Result<()> {
        for item in self.sheet.items.iter().filter(|i| kind(i) == "centerline" && !is_set(i, "lost") && word(i, "ref") != "axis") {
            let Some(rt) = self.view(word(item, "view")).filter(|rt| rt.features().hole(word(item, "ref")).is_some()) else { continue };
            let Some(axis) = self.layout.axis_of(rt, item)? else { continue };
            let whole = rt.geom.whole();
            if !rt.draws_sides(whole.project(axis.start), whole.project(axis.end), axis.radius, true) {
                let (id, view) = (item_id(item), &rt.id);
                let message = format!("{id} is a centre line for hole {}, which view {view} does not show: it runs through solid material.", word(item, "ref"));
                let fix = format!("delete_item('{id}'), or show hidden lines: set_view(view='{view}', show_hidden=True)");
                self.found.push(Finding::error("CENTER_LINE_ON_NOTHING", message).item(id).view(Some(view)).fix(fix));
            }
        }
        self.bare_holes()?;
        for (id, rt) in &self.layout.views {
            let marked = self.by_id.contains_key(format!("{id}.threads").as_str());
            if !marked && self.layout.tapped.iter().any(|t| shows_thread(rt, t).is_some()) {
                let message = format!("View {id} shows a thread as a plain hole or shaft.");
                self.found.push(Finding::error("THREAD_NOT_SHOWN", message).view(Some(id)).fix("save the drawing and open it again; if it stays, report it: the program draws threads by itself"));
            }
        }
        Ok(())
    }

    /// Holes a dimensioned view draws from the side, or lays open, without a centre line.
    fn bare_holes(&mut self) -> Result<()> {
        for (id, rt) in &self.layout.views {
            if !["standard", "auxiliary", "section"].contains(&rt.rec.kind.as_str()) || rt.clip.is_some() {
                continue;
            }
            let whole = rt.geom.whole();
            let mut lines: Vec<(Pt, Pt)> = vec![];
            for item in self.sheet.items.iter().filter(|i| kind(i) == "centerline" && word(i, "view") == id && !is_set(i, "lost")) {
                let Some(axis) = self.layout.axis_of(rt, item)? else { continue };
                let (a, b) = (whole.project(axis.start), whole.project(axis.end));
                // One that stands for something the view does not draw marks nothing.
                if word(item, "ref") == "axis" || rt.draws_sides(a, b, axis.radius, true) {
                    lines.push((a, b));
                }
            }
            let mut bare: Vec<&str> = vec![];
            // Under the name it has in this view, or else in the part.
            let own = rt.features().holes.iter();
            let part = self.model.into_iter().flat_map(|m| &m.features.holes).map(|h| (h, rt.swung(h.entry, h.direction)));
            for (hole, (entry, way)) in own.map(|h| (h, (h.entry, h.direction))).chain(part) {
                if dot(way, rt.camera.eye).abs() > 1e-6 {
                    continue;
                }
                let mouths = [hole.cbore.as_ref().map(|c| c.diameter), hole.csk.as_ref().map(|c| c.diameter)];
                let radius = mouths.into_iter().flatten().fold(hole.diameter, f64::max) / 2.0;
                let (a, b) = (whole.project(entry), whole.project(add(entry, mul(way, hole.length))));
                if g::dist(a, b) < 1e-6 || !rt.draws_sides(a, b, radius, true) {
                    continue;
                }
                // (a line in the same direction further along belongs to another hole)
                let reaches = |p: Pt, q: Pt| {
                    let u = g::unit(g::sub(b, a));
                    let [lo, hi] = [g::dot(g::sub(p, a), u).min(g::dot(g::sub(q, a), u)), g::dot(g::sub(p, a), u).max(g::dot(g::sub(q, a), u))];
                    hi.min(g::dist(a, b)) - lo.max(0.0) > g::dist(a, b) / 2.0
                };
                let marked = lines.iter().any(|(p, q)| reaches(*p, *q) && g::cross(g::unit(g::sub(*q, *p)), g::unit(g::sub(b, a))).abs() < 1e-3 && g::cross(g::unit(g::sub(*q, *p)), g::sub(a, *p)).abs() < 0.02);
                if !marked {
                    bare.push(&hole.id);
                    lines.push((a, b));
                }
            }
            if !bare.is_empty() {
                let message = format!("View {id} shows {} from the side without a centre line.", bare.join(", "));
                let targets = bare.iter().map(|h| format!("'{h}'")).collect::<Vec<_>>().join(", ");
                self.found.push(Finding::error("CENTER_LINE_MISSING", message).view(Some(id)).fix(format!("add_center_marks(view='{id}', features=[{targets}])")));
            }
        }
        Ok(())
    }
}
