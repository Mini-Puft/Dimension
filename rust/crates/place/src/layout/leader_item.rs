//! Callouts that hang on a leader: what each says, and what it points at.

use dimension_geom::features::Hole;
use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::{min_by, order, round_nd};
use dimension_geom::project::{Ent2, EntKind, Seen};
use dimension_geom::vec::dot;
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::textblock::{Align, BlockStyle, Fragment, Line, TextBlock, plain_lines};
use dimension_sheet::value::{Fault, float, quoted};
use dimension_sheet::{Map, Result, Value};

use super::anchor::place_word;
use super::fixed::parallel;

use super::leader::{NO_WAY, Round, Target, UNCLEAR, Ways};
use super::surface::{round_of, sweep_of};
use super::value_text::Measured;
use super::{Attempt, Layout, give_way, unresolved, whole_feature};
use crate::callout::{count_of, hole_callout_lines, house_words};
use crate::envelope::{RingPart, envelope_radius};
use crate::gdt::gdt_frame_lines;
use crate::item::{given, group, kind, number, on, said, word};
use crate::symbols::Decor;
use crate::symbols::balloon::balloon_block;
use crate::symbols::datum_target::datum_target_block;
use crate::symbols::finish::{Parts, finish_block, finish_shapes, lean};
use crate::symbols::weld::weld_block;
use crate::view::ViewRT;

/// A callout before its leader is found.
struct Callout<'a> {
    block: TextBlock,
    target: Target,
    value: Option<f64>,
    /// Draws what is not lettering once the leader is placed.
    decor: Option<Decor<'a>>,
    /// Other places on the same feature the leader may go to.
    others: Others,
}

enum Others {
    None,
    /// Points further along the edge.
    Along(Vec<Target>),
    /// The outline line on the other side of a cylinder seen from the side.
    Opposite(Target),
    /// The other holes of the pattern.
    Mates(Vec<Target>),
}

impl<'a> Callout<'a> {
    fn new(block: TextBlock, target: Target) -> Self {
        Callout { block, target, value: None, decor: None, others: Others::None }
    }

    fn of_size(value: f64, block: TextBlock, target: Target) -> Self {
        Callout { value: Some(value), ..Callout::new(block, target) }
    }
}

fn score(placed: &Placed) -> f64 {
    give_way::score(placed).unwrap_or(0.0)
}

fn on_sheet(rt: &ViewRT, center: Pt, radius: f64, (a0, a1): (f64, f64), full: bool, inside: bool) -> Round {
    Round { center: rt.to_sheet(center), r: radius * rt.scale, a0: a0 + rt.rotation, a1: a1 + rt.rotation, full, inside, open_inside: false }
}

/// Straight, visible part lines of the view, and the one nearest to a point in view mm.
fn nearest_line(rt: &ViewRT, q: Pt) -> Option<(&Ent2, f64)> {
    let lines = rt.geom.entities().by_id.values().filter(|e| e.kind == EntKind::Line && e.visible == Seen::Visible);
    let near = min_by(lines, |e| g::point_seg_dist(q, e.p0, e.p1))?;
    Some((near, g::point_seg_dist(q, near.p0, near.p1)))
}

impl Layout {
    /// Other ways for the leader of an item, as angle and length, the best first.
    pub fn leader_ways(&self, item: &Map) -> Vec<Way> {
        const MANY: usize = 21;
        let Some(rt) = self.view_of(item).ok().filter(|_| super::goes_on_leader(item) || kind(item) == "finish") else { return vec![] };
        // Seen without the place it has now.
        let mut free = item.clone();
        ["angle", "length", "variant", "along"].iter().for_each(|key| drop(free.shift_remove(*key)));
        let Ok(callout) = self.callout(rt, &free) else { return vec![] };
        let way = |along: Option<f64>| move |(score, angle, length)| (score, Way { angle, length, along });
        let mut all: Vec<(f64, Way)> = self.ways(item, rt, callout.target, &callout.block).into_iter().map(way(None)).collect();
        let line = group(item, "target").and_then(|t| said(t, "ref")).and_then(|id| rt.entity(&id)).filter(|e| e.kind == EntKind::Line);
        let line = line.map(|line| [rt.to_sheet(line.p0), rt.to_sheet(line.p1)]).or_else(|| {
            let Target::Point { p, dot: false } = callout.target else { return None };
            (kind(item) == "weld").then(|| joint(rt, p)).flatten()
        });
        if let (Others::Along(more), Some([a, b])) = (&callout.others, line) {
            for target in more {
                let Target::Point { p, .. } = target else { continue };
                let along = Some(round_nd(g::seg_param(*p, a, b), 3));
                all.extend(self.ways(item, rt, *target, &callout.block).into_iter().take(5).map(way(along)));
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.into_iter().take(MANY).map(|(_, way)| way).collect()
    }

    /// The lettering of an item on a leader, and everything its arrow may point at.
    pub(super) fn aims(&self, rt: &ViewRT, item: &Map) -> Option<(TextBlock, Vec<Target>)> {
        let callout = self.callout(rt, item).ok()?;
        let mut targets = vec![callout.target];
        match callout.others {
            Others::Mates(more) | Others::Along(more) => targets.extend(more),
            Others::Opposite(other) => targets.push(other),
            Others::None => {}
        }
        Some((callout.block, targets))
    }

    fn callout<'a>(&'a self, rt: &ViewRT, item: &'a Map) -> Attempt<Callout<'a>> {
        Ok(match kind(item) {
            "diameter" | "radius" => self.size_callout(rt, item)?,
            "envelope" => self.envelope_callout(rt, item)?,
            "hole_callout" | "thread" => self.hole_callout(rt, item)?,
            _ => self.other_callout(rt, item)?,
        })
    }

    pub(super) fn place_leader_item(&self, item: &Map) -> Attempt<Placed> {
        // A datum needs no leader where it can stand on its surface.
        if kind(item) == "datum"
            && given(item, "angle").is_none()
            && let Ok(standing) = self.place_datum(item, self.pen.height(item)?)
            && self.conflicts(&standing) == 0
        {
            return Ok(standing);
        }
        let rt = self.view_of(item)?;
        let callout = self.callout(rt, item)?;
        let Callout { block, target, value, decor, others } = callout;
        let of_pattern = matches!(others, Others::Mates(_));
        let mut aimed = target;
        let mut placed = match others {
            Others::Mates(mates) => {
                // Any hole of the pattern may carry the callout: use the one with the cleanest leader.
                let mut best = self.leader(item, rt, mates[0], &block)?;
                for &mate in &mates[1..] {
                    if score(&best) < 15.0 {
                        break;
                    }
                    let candidate = self.leader(item, rt, mate, &block)?;
                    if score(&candidate) < score(&best) {
                        aimed = mate;
                        best = candidate;
                    }
                }
                best
            }
            Others::Along(points) => {
                // In a section, of an edge that a hole interrupts, only where the material is.
                let solid = |t: &Target| matches!(t, Target::Point { p, .. } if super::surface::beside_cut(rt, *p));
                let (cut, open): (Vec<Target>, Vec<Target>) = [target].into_iter().chain(points).partition(solid);
                let mut points = if cut.is_empty() { open } else { cut };
                let target = points.remove(0);
                // The callout belongs to the whole edge, not to its middle: where the middle can only be reached across other
                // lettering or through the part, the arrow touches the edge further along.
                let mut best = self.leader(item, rt, target, &block)?;
                for &point in &points {
                    if score(&best) < 15.0 {
                        break;
                    }
                    let again = self.leader(item, rt, point, &block)?;
                    if score(&again) < score(&best) - 3.0 {
                        best = again;
                    }
                }
                let best = self.off_the_part(item, rt, &block, best, [target].into_iter().chain(points))?;
                if let (Target::Point { dot, .. }, Some(p)) = (target, give_way::tip(&best)) {
                    aimed = Target::Point { p, dot };
                }
                best
            }
            Others::Opposite(other) => {
                // The outline line on the other side of the axis serves as well: use it when this one can only be reached
                // through the part or across other lettering.
                let mut best = self.leader(item, rt, target, &block)?;
                let first = self.trouble(rt, &best);
                if first > 0 {
                    let again = self.leader(item, rt, other, &block)?;
                    if self.trouble(rt, &again) < first {
                        aimed = other;
                        best = again;
                    }
                }
                best
            }
            Others::None => self.leader(item, rt, target, &block)?,
        };
        // Nothing clear among the usual directions and lengths: all of them are looked through.
        if self.thorough && score(&placed) > UNCLEAR && given(item, "angle").is_none() {
            let again = self.leader_kept(item, rt, aimed, &block, Ways::All)?;
            if score(&again) < score(&placed) {
                placed = again;
            }
        }
        placed.kind = kind(item).into();
        placed.value = value;
        if on(item, "foreshortened") && kind(item) == "radius" {
            jog(&mut placed);
        }
        let (around, over) = (on(item, "all_around"), on(item, "all_over"));
        if (around || over) && kind(item) != "finish" && !of_pattern {
            // A small circle at the bend of the leader: the callout applies all around the outline.
            let elbow = placed.lines[0].0[1];
            placed.lines.push((g::arc_points(elbow, 1.4, 0.0, 360.0, 20.0), Role::Symbol));
            if over {
                placed.lines.push((g::arc_points(elbow, 2.3, 0.0, 360.0, 15.0), Role::Symbol)); // two circles: all over the part
            }
        }
        if let Some(decor) = decor {
            decor(&mut placed);
        }
        Ok(placed)
    }

    /// This leader to an edge, or where it runs far across the part one that reaches the edge from open space, when there is
    /// one that is not much worse. (The search itself counts the lines a leader crosses: a way through solid material crosses
    /// as few as one past a thin gasket.)
    fn off_the_part(&self, item: &Map, rt: &ViewRT, block: &TextBlock, best: Placed, targets: impl Iterator<Item = Target>) -> Result<Placed> {
        const FAR_ACROSS: f64 = 10.0;
        const WORSE: f64 = 15.0;
        let line = &best.lines[0].0;
        if given(item, "angle").is_some() || !best.fills.is_empty() || rt.length_over(line[0], line[1]) <= FAR_ACROSS {
            return Ok(best);
        }
        let mut outside: Option<Placed> = None;
        for target in targets {
            let again = self.leader_kept(item, rt, target, block, Ways::Outside)?;
            if score(&again) < NO_WAY && score(&again) <= outside.as_ref().map_or(score(&best) + WORSE, |o| score(o) - 1e-9) {
                outside = Some(again);
            }
        }
        Ok(outside.unwrap_or(best))
    }

    /// How badly a leader to one side of a cylinder is placed.
    fn trouble(&self, rt: &ViewRT, made: &Placed) -> usize {
        let line = &made.lines[0].0;
        let u = if g::dist(line[0], line[1]) > 1e-9 { g::unit(g::sub(line[1], line[0])) } else { [0.0, 0.0] };
        let inside = rt.on_material(g::add(line[0], g::mul(u, 0.8))) && !rt.on_material(g::add(line[0], g::mul(u, -0.8)));
        let long = g::polyline_length(&line[..2]) > 40.0;
        10 * usize::from(inside) + self.conflicts(made) + usize::from(long)
    }

    /// The value of a round feature, lettered to stand on a leader.
    fn size_block(&self, item: &Map, value: f64, symbol: &str) -> Attempt<TextBlock> {
        Ok(self.dim_block(item, Measured::Length(value), symbol)?.set(&self.pen, Align::Left))
    }

    fn size_callout(&self, rt: &ViewRT, item: &Map) -> Attempt<Callout<'_>> {
        let id = group(item, "target").and_then(|t| said(t, "ref"));
        let ent = id.as_deref().and_then(|id| rt.entity(id));
        let diameter = kind(item) == "diameter";
        let sign = if on(item, "spherical") { "S⌀" } else { "⌀" };
        let pair = group(item, "pair").filter(|_| diameter);
        if let (Some(pair), Some(ent)) = (pair, ent.as_ref().filter(|e| e.kind == EntKind::Line)) {
            // A cylinder seen from the side, called out by a leader to one of its two outline lines. Where the other outline
            // line is cut away (a keyseat, a flat) the size comes from the model.
            let known = number(pair, "size")?;
            let twin = rt.entity(&word(pair, "ref", "")).or_else(|| known.map(|_| ent.clone()));
            if let Some(twin) = twin.filter(|t| t.kind == EntKind::Line) {
                let along = g::unit(g::sub(ent.p1, ent.p0));
                let value = known.unwrap_or_else(|| g::cross(g::sub(twin.mid(), ent.mid()), along).abs());
                let own_words = said(item, "text").filter(|text| !text.contains('⌀'));
                let block = match own_words {
                    Some(text) => {
                        // Own wording still shows that it is a diameter.
                        let mut worded = item.clone();
                        worded.insert("text".into(), format!("⌀{text}").into());
                        self.size_block(&worded, value, sign)?
                    }
                    None => self.size_block(item, value, sign)?,
                };
                let middle = |line: &Ent2| rt.to_sheet(g::lerp(line.p0, line.p1, rt.drawn_part(line.p0, line.p1, 0.5)));
                let (mut here, there) = (middle(ent), middle(&twin));
                let angle = number(item, "angle")?;
                if let Some(angle) = angle.filter(|_| g::dist(here, there) > 1e-6) {
                    // Turned to the other side of a solid part, the leader goes to the outline line it comes from and
                    // not through the part.
                    let out = g::unit(g::sub(here, there));
                    if g::dot(g::polar([0.0, 0.0], 1.0, angle), out) < -1e-6 && rt.on_material(g::sub(here, g::mul(out, 0.8))) {
                        here = there;
                    }
                }
                let mut callout = Callout::of_size(value, block, Target::edge(here));
                if angle.is_none() {
                    callout.others = Others::Opposite(Target::edge(there));
                }
                return Ok(callout);
            }
        }
        if let (false, Some(ent), Some(value)) = (diameter, ent.as_ref().filter(|e| e.kind == EntKind::Curve), number(item, "true_value")?) {
            // An arc the view shows foreshortened: TRUE R with the radius from the model, on a leader to the curve.
            let block = self.size_block(item, value, "TRUE R")?;
            // Where it is drawn, as near to its middle as can be.
            let half = ent.pts.len() / 2;
            let drawn = (0..ent.pts.len()).filter(|n| self.part.point_near(rt.to_sheet(ent.pts[*n]), 0.1)).min_by_key(|n| n.abs_diff(half));
            let mid = drawn.or(Some(half)).and_then(|n| ent.pts.get(n)).copied().unwrap_or_else(|| ent.mid());
            let (p, dot) = self.landed(rt, rt.to_sheet(mid), true);
            return Ok(Callout::of_size(value, block, Target::Point { p, dot }));
        }
        let Some((ent, (center, radius))) = ent.as_ref().and_then(|e| Some((e, round_of(e)?))) else {
            return unresolved(format!("{} is not a circle or arc in view {}", id.unwrap_or("None".into()), rt.id));
        };
        let value = radius * if diameter { 2.0 } else { 1.0 };
        let symbol = if diameter {
            sign
        } else {
            match word(item, "symbol", "R").to_uppercase().as_str() {
                "CR" => "CR",
                "SR" => "SR",
                "TRUE R" => "TRUE R",
                _ => "R",
            }
        };
        let round = on_sheet(rt, center, radius, (ent.a0, ent.a1), ent.kind == EntKind::Circle, !diameter);
        let mut callout = Callout::of_size(value, self.size_block(item, value, symbol)?, Target::Round(round));
        // One callout for several equal arcs points at whichever is reached best, those near the outline first.
        let several = count_of(item)?.unwrap_or(1) > 1 || word(item, "prefix", "").trim_end().to_uppercase().ends_with('X');
        if several && ent.kind == EntKind::Arc && !diameter && given(item, "angle").is_none() {
            let b = rt.bbox();
            let depth = |p: Pt| (p[0] - b[0]).min(b[2] - p[0]).min(p[1] - b[1]).min(b[3] - p[1]);
            let same = rt.geom.entities().by_id.values().filter(|e| e.kind == EntKind::Arc && e.id != ent.id && e.visible == ent.visible);
            let mut mates: Vec<(f64, Target)> = same
                .filter_map(|e| Some((e, round_of(e)?)))
                .filter(|(_, (_, r))| (r - radius).abs() < 1e-4)
                .map(|(e, (c, r))| (depth(rt.to_sheet(c)), Target::Round(on_sheet(rt, c, r, (e.a0, e.a1), false, true))))
                .collect();
            mates.sort_by(|a, b| order(&a.0, &b.0));
            mates.truncate(6);
            if !mates.is_empty() {
                callout.others = Others::Mates(std::iter::once(callout.target).chain(mates.into_iter().map(|m| m.1)).collect());
            }
        }
        Ok(callout)
    }

    /// The circle that just encloses (tip) or just fits inside (root) a ring of features: fins, teeth, splines.
    fn envelope_callout(&self, rt: &ViewRT, item: &Map) -> Attempt<Callout<'_>> {
        let coordinate = |n: usize| item.get("center").and_then(|c| c.get(n)).map_or(Err(Fault::Missing("center".into())), float);
        let center = [coordinate(0)?, coordinate(1)?];
        let part = if word(item, "which", "tip") == "tip" { RingPart::Tip } else { RingPart::Root };
        let radius = envelope_radius(rt, center, part, number(item, "within")?.map(|d| d / 2.0));
        if radius <= 1e-6 {
            return unresolved(format!("no part outline was found around the centre given in view {}", rt.id));
        }
        let value = 2.0 * radius;
        let round = on_sheet(rt, center, radius, (0.0, 360.0), true, false);
        let ring = g::arc_points(round.center, round.r, 0.0, 360.0, 3.0);
        let mut callout = Callout::of_size(value, self.size_block(item, value, "⌀")?, Target::Round(round));
        callout.decor = Some(Box::new(move |placed| placed.lines.push((ring.clone(), Role::Phantom))));
        Ok(callout)
    }

    fn hole_callout(&self, rt: &ViewRT, item: &Map) -> Attempt<Callout<'_>> {
        let features = rt.features();
        let Some(hole) = features.hole(&word(item, "ref", "")) else { return unresolved(format!("hole {} is no longer in the model", word(item, "ref", "None"))) };
        if !parallel(hole.direction, rt.camera.eye) {
            return unresolved(format!("hole {} is seen from the side in view {}; put its callout on a view that shows it as a circle", hole.id, rt.id));
        }
        let away = dot(hole.direction, rt.camera.eye);
        let pattern = features.pattern(hole.pattern.as_deref().unwrap_or(""));
        let mut lines = match said(item, "text") {
            Some(own) => plain_lines(&own),
            None => {
                // Seen from behind, a blind or stepped hole is entered from the other face: the callout says so.
                let behind = away > 0.0 && (!hole.through || hole.cbore.is_some() || hole.csk.is_some());
                let mut described = item.clone();
                described.insert("far_side".into(), behind.into());
                hole_callout_lines(hole, &described, &self.pen, pattern)?
            }
        };
        let h = self.pen.height(item)?;
        let marks = self.finish_marks(item, h, &mut lines)?;
        lines.extend(self.frames_on(item_id(item)));
        let block = self.pen.block(&lines, h, BlockStyle::default());
        // Seen from its own side the hole shows its widest circle.
        let enlarged = hole.cbore.as_ref().map(|c| c.diameter).or(hole.csk.as_ref().map(|c| c.diameter)).filter(|_| away < 0.0);
        let radius = enlarged.unwrap_or(hole.diameter) / 2.0;
        let target = |hole: &Hole| Target::Round(on_sheet(rt, rt.whole().project(hole.entry), radius, (0.0, 360.0), true, false));
        let mut callout = Callout::of_size(hole.diameter, block, target(hole));
        if let Some(pattern) = pattern.filter(|_| given(item, "angle").is_none())
            && count_of(item)?.unwrap_or(1) > 1
        {
            let b = rt.bbox();
            let edge_distance = |hole: &Hole| {
                let p = rt.model_to_sheet(hole.entry);
                (p[0] - b[0]).min(b[2] - p[0]).min(p[1] - b[1]).min(b[3] - p[1])
            };
            let mut mates: Vec<&Hole> = pattern.holes.iter().filter_map(|id| features.hole(id)).collect();
            mates.sort_by(|a, b| order(&edge_distance(a), &edge_distance(b)));
            if !mates.is_empty() {
                callout.others = Others::Mates(mates.into_iter().take(6).map(target).collect());
            }
        }
        if !marks.is_empty() {
            callout.decor = Some(Box::new(move |placed| {
                for mark in &marks {
                    let text = &placed.texts[0];
                    let row = &text.block.rows[mark.line];
                    let tip = text.at([row.x + row.width - mark.width + 0.6 * h + 1.4 * mark.h * lean() + 0.3, row.mid - h / 2.0]);
                    finish_shapes(&mark.symbol, mark.h, tip, 0.0, &self.pen).add_to(placed);
                }
            }));
        }
        Ok(callout)
    }

    /// Surface texture symbols at the end of lines of a hole callout (ASME Y14.36 Figure 6-2 a): makes the room for them.
    fn finish_marks(&self, item: &Map, h: f64, lines: &mut [Line]) -> Result<Vec<FinishMark>> {
        let mut marks = Vec::new();
        for (key, symbol) in group(item, "finish").into_iter().flatten() {
            let Some(symbol) = symbol.as_object() else { continue };
            let number: usize = key.trim().parse().map_err(|_| Fault::NotANumber(quoted(key)))?;
            let Some(Line::Text(line)) = number.checked_sub(1).and_then(|n| lines.get_mut(n)) else { continue };
            let hs = h;
            let k = lean();
            let parts = Parts::new(symbol, hs, &self.pen);
            let mut width = 1.4 * hs * k + (parts.tall * k + parts.line).max(parts.x0 + parts.rows.as_ref().map_or(0.0, |b| b.width)) + 1.0;
            // The symbol stands on the line's base and is taller than the lettering: the line spacing opens so its long
            // leg, its shelf and a process note over the shelf clear the line above.
            let top = parts.tall + parts.process.as_ref().map_or(0.0, |p| 0.5 + p.height);
            width += 1.2 + 0.6 * h; // (clear of the line it ends)
            line.push(Fragment::Space { width, above: (top + 0.4 * h - 1.6 * h).max(0.0) });
            marks.push(FinishMark { line: number - 1, symbol: symbol.clone(), h: hs, width });
        }
        Ok(marks)
    }

    /// Frames, notes and symbols that point at an edge or a point.
    fn other_callout<'a>(&'a self, rt: &ViewRT, item: &'a Map) -> Attempt<Callout<'a>> {
        let pen = &self.pen;
        let h = pen.height(item)?;
        let (block, decor): (TextBlock, Option<Decor<'a>>) = match kind(item) {
            "gdt" => (pen.block(&gdt_frame_lines(item), h, BlockStyle::default()), None),
            "datum_target" => {
                let to = if on(item, "to") { Some(self.item_anchor(rt, item, "to", None)?) } else { None };
                let (block, decor) = datum_target_block(item, pen, rt.scale, to)?;
                (block, Some(decor))
            }
            "weld" => with_decor(weld_block(item, pen)?),
            "balloon" => with_decor(balloon_block(item, pen)?),
            "finish" => with_decor(finish_block(item, pen)?),
            // Datum feature symbol on a leader to the surface (ASME Y14.5, 6.3.2.1 c): the triangle sits on the surface.
            "datum" => (pen.boxed_line(word(item, "letter", "A"), h), Some(Box::new(move |placed| self.datum_triangle(placed, h)))),
            _ => (pen.block(&plain_lines(&house_words(&word(item, "text", ""), self.style())), h, BlockStyle { boxed: on(item, "box"), ..Default::default() }), None),
        };
        let Some(anchor) = group(item, "target") else { return unresolved("an anchor is missing") };
        let ent = anchor.get("ref").and_then(Value::as_str).and_then(|id| rt.entity(id));
        let whole = whole_feature(item).is_some();
        let mut callout = if let Some((ent, (center, radius))) = ent.as_ref().and_then(|e| Some((e, round_of(e)?))).filter(|_| place_word(anchor) == "auto") {
            let mut round = on_sheet(rt, center, radius, (ent.a0, ent.a1), ent.kind == EntKind::Circle, false);
            if kind(item) == "finish" {
                // A texture symbol points at its surface from the open side (ASME Y14.36 para. 4.5): into a bore or a hole the
                // leader comes from inside the circle, not through the material around it.
                round.open_inside = round.r >= 8.0 && is_bore(rt, ent, &round);
            }
            // An arc that lies behind something all the way: the arrow goes to the nearest line that can be seen.
            let mid = round.a0 + sweep_of(round.a0, round.a1) / 2.0;
            let seen = round.full || (0..=20).any(|n| self.drawn_at(g::polar(round.center, round.r, round.a0 + sweep_of(round.a0, round.a1) * f64::from(n) / 20.0)));
            if seen {
                Callout::new(block, Target::Round(round))
            } else {
                let (p, dot) = self.landed(rt, g::polar(round.center, round.r, mid), false);
                Callout::new(block, Target::Point { p, dot })
            }
        } else {
            let mut at = anchor.clone();
            if whole {
                at.insert("at".into(), "mid".into());
            }
            let mut p = self.anchor(rt, &at, None)?;
            // Moved along the edge it points at.
            if let (Some(along), Some(line)) = (number(item, "along")?, ent.as_ref().filter(|e| e.kind == EntKind::Line)) {
                p = g::lerp(rt.to_sheet(line.p0), rt.to_sheet(line.p1), rt.drawn_part(line.p0, line.p1, along.clamp(0.0, 1.0)));
            } else if let Some(line) = ent.as_ref().filter(|e| e.kind == EntKind::Line && ["mid", "auto"].contains(&place_word(&at))) {
                p = g::lerp(rt.to_sheet(line.p0), rt.to_sheet(line.p1), rt.drawn_part(line.p0, line.p1, 0.5));
            }
            let dot = item.get("end").is_some_and(|end| end == "dot");
            // A place given by its coordinates: the arrow has to touch something all the same.
            let free = anchor.contains_key("xy") && !anchor.contains_key("ref") && kind(item) != "datum_target";
            // An edge that something in front of it hides here: the arrow goes to the nearest line that can be seen.
            let bare = !free && !dot && anchor.contains_key("ref") && ent.is_some() && !["weld", "datum_target", "finish"].contains(&kind(item)) && !self.drawn_at(p);
            let (p, dot) = if bare { self.landed(rt, p, false) } else if free && !dot { self.landed(rt, p, ["leader_note", "gdt"].contains(&kind(item))) } else { (p, dot) };
            let mut callout = Callout::new(block, Target::Point { p, dot });
            // Moved along the joint it marks.
            if let (Some(along), "weld", true, false) = (number(item, "along")?, kind(item), free, dot)
                && let Some([a, b]) = joint(rt, p)
            {
                callout.target = Target::Point { p: g::lerp(a, b, along.clamp(0.0, 1.0)), dot };
            }
            // A direction chosen by hand keeps the place too, unless a datum hangs there.
            let fixed = given(item, "angle").is_some() && !self.on_datum(p, item_id(item));
            let mut along = if fixed { Vec::new() } else { slide_targets(rt, item, anchor, ent.as_deref(), p, self.thorough) };
            along.retain(|t| matches!(t, Target::Point { p, dot: false } if self.drawn_at(*p)));
            callout.others = Others::Along(along);
            callout
        };
        callout.decor = decor;
        Ok(callout)
    }

    /// The triangle of a datum lies flat on its surface; the leader goes on from its point.
    fn datum_triangle(&self, placed: &mut Placed, h: f64) {
        let (tip, next) = (placed.lines[0].0[0], placed.lines[0].0[1]);
        let toward = g::unit(g::sub(next, tip));
        let near = self.part.near_box(g::box_grow([tip[0], tip[1], tip[0], tip[1]], 0.5));
        let edge = near.into_iter().filter(|s| g::dist(s.a, s.b) > 1e-6).min_by(|a, b| g::point_seg_dist(tip, a.a, a.b).total_cmp(&g::point_seg_dist(tip, b.a, b.b)));
        let up = edge.map(|s| g::perp(g::unit(g::sub(s.b, s.a)))).map(|n| if g::dot(n, toward) < 0.0 { g::mul(n, -1.0) } else { n });
        let up = up.filter(|n| g::dot(*n, toward) > 0.2).unwrap_or(toward);
        let along = g::perp(up);
        let point = g::add(tip, g::mul(up, h));
        placed.arrows.clear();
        placed.lines[0].0[0] = point;
        // The line from the triangle runs level or at a clear slope: a nearly level one looks like a mistake, so the letter
        // moves up or down by the little that is missing.
        const SLIGHT: f64 = 0.36;
        if let [first, elbow, end] = placed.lines[0].0[..]
            && (elbow[1] - end[1]).abs() < 0.05
            && (elbow[1] - first[1]).abs() < SLIGHT * (elbow[0] - first[0]).abs()
        {
            let by = first[1] - elbow[1];
            placed.lines[0].0[1..].iter_mut().for_each(|p| p[1] += by);
            placed.lines[1..].iter_mut().flat_map(|(line, _)| line).for_each(|p| p[1] += by);
            placed.texts.iter_mut().for_each(|t| t.origin[1] += by);
        }
        placed.fills.push(vec![g::add(tip, g::mul(along, 0.58 * h)), g::add(tip, g::mul(along, -0.58 * h)), point]);
    }

    /// Is there a part line at this point of the sheet?
    pub(super) fn drawn_at(&self, p: Pt) -> bool {
        self.part.near_box(g::box_grow([p[0], p[1], p[0], p[1]], 0.3)).into_iter().any(|s| g::point_seg_dist(p, s.a, s.b) < 0.3)
    }

    /// Where an arrow aimed at a free point ends: on the line that is there or close by; inside the outline, away from any
    /// line, as a dot on the surface; else on the nearest line, so that it never points at nothing.
    fn landed(&self, rt: &ViewRT, p: Pt, may_dot: bool) -> (Pt, bool) {
        const NEAR: f64 = 1.5;
        const FAR: f64 = 15.0;
        let own = |far: f64| {
            let lines = self.part.near_box(g::box_grow([p[0], p[1], p[0], p[1]], far)).into_iter().filter(|s| *s.tag.view == rt.id);
            let on = |s: &g::Seg<super::PartTag>| g::lerp(s.a, s.b, g::seg_param(p, s.a, s.b).clamp(0.0, 1.0));
            min_by(lines.map(on), |q| g::dist(*q, p)).filter(|q| g::dist(*q, p) <= far)
        };
        if let Some(q) = own(NEAR) {
            return (q, false);
        }
        if may_dot && rt.on_material(p) {
            return (p, true);
        }
        own(FAR).map_or((p, false), |q| (q, false))
    }
}

/// A way the leader of an item can run: `along` is where on its edge the arrow stands, from 0 to 1.
#[derive(Clone, Copy, Debug)]
pub struct Way {
    pub angle: f64,
    pub length: f64,
    pub along: Option<f64>,
}

fn with_decor<'a>((block, decor): (TextBlock, Decor<'a>)) -> (TextBlock, Option<Decor<'a>>) {
    (block, Some(decor))
}

/// A texture symbol at the end of a line of a hole callout.
struct FinishMark {
    /// Which line, from 0.
    line: usize,
    symbol: Map,
    h: f64,
    width: f64,
}

/// Is there material outside this circle or arc and none inside?
pub(super) fn is_bore(rt: &ViewRT, ent: &Ent2, round: &Round) -> bool {
    let mid = if ent.kind == EntKind::Arc { ent.a0 + sweep_of(ent.a0, ent.a1) * 0.5 } else { 45.0 };
    let on = g::polar(round.center, round.r, mid + rt.rotation);
    let radial = g::unit(g::sub(on, round.center));
    rt.on_material(g::add(on, g::mul(radial, 0.8))) && !rt.on_material(g::add(on, g::mul(radial, -0.8)))
}


/// The true centre of a radius is off the sheet or in the way: the leader jogs on its way to a false centre.
fn jog(placed: &mut Placed) {
    let line = &mut placed.lines[0].0;
    let (tip, elbow) = (line[0], line[1]);
    let u = g::unit(g::sub(elbow, tip));
    let run = g::dist(tip, elbow);
    if run <= 3.0 {
        return;
    }
    let jog = (run * 0.35).min(3.0);
    let shift = g::mul(g::perp(u), jog);
    let a = g::add(tip, g::mul(u, run * 0.45));
    let b = g::add(g::add(tip, g::mul(u, run * 0.45 + jog * 0.6)), shift);
    *line = [tip, a, b].into_iter().chain(line[1..].iter().map(|&q| g::add(q, shift))).collect();
    for text in &mut placed.texts {
        text.origin = g::add(text.origin, shift);
    }
}

/// Other points of the edge a callout points at, for a callout that names the edge as a whole (an edge id without an end or
/// 'mid', or a taper or slope symbol): tried when the middle of the edge is taken.
fn slide_targets(rt: &ViewRT, item: &Map, anchor: &Map, ent: Option<&Ent2>, p: Pt, fine: bool) -> Vec<Target> {
    const ON_LINE: f64 = 0.05;
    if item.get("end").is_some_and(|end| end == "dot") || anchor.is_empty() {
        return Vec::new();
    }
    let along = |line: &Ent2| {
        let (a, b) = (rt.to_sheet(line.p0), rt.to_sheet(line.p1));
        if g::dist(a, b) < 8.0 {
            Vec::new()
        } else {
            let more: &[f64] = if fine { &[0.22, 0.78, 0.38, 0.62, 0.11, 0.89] } else { &[] };
            [0.3, 0.7, 0.15, 0.85, 0.07, 0.93].iter().chain(more).map(|f| Target::edge(g::lerp(a, b, *f))).collect()
        }
    };
    let named = anchor.contains_key("ref");
    if let Some(line) = ent.filter(|e| e.kind == EntKind::Line && named && whole_feature(item).is_some()) {
        return along(line);
    }
    let near = || nearest_line(rt, rt.from_sheet(p));
    match kind(item) {
        "leader_note" if word(item, "text", "").starts_with(['⌲', '⌳']) => match near() {
            Some((line, off)) if off < ON_LINE => along(line),
            _ => Vec::new(),
        },
        "weld" if !named => joint(rt, p).map_or(Vec::new(), |ends| ends.map(Target::edge).into()),
        _ => Vec::new(),
    }
}

/// A welding symbol marks a joint, and its arrow may touch the joint anywhere along it: the two ends of the joint line are as
/// good as the point given. These are the ends; None where the point is on no joint, or on a short one. The joint line is the stretch of the part line through that point which has material on both sides
/// (the two pieces that meet there).
fn joint(rt: &ViewRT, p: Pt) -> Option<[Pt; 2]> {
    const ON_LINE: f64 = 0.05;
    let (line, _) = nearest_line(rt, rt.from_sheet(p)).filter(|(_, off)| *off <= ON_LINE)?;
    let (a, b) = (rt.to_sheet(line.p0), rt.to_sheet(line.p1));
    if g::dist(a, b) < 1e-6 {
        return None;
    }
    let d = g::unit(g::sub(b, a));
    let n = g::perp(d);
    let joined = |q: Pt| rt.on_material(g::add(q, g::mul(n, 0.7))) && rt.on_material(g::add(q, g::mul(n, -0.7)));
    if !joined(p) {
        return None;
    }
    let ends = [1.0, -1.0].map(|way| {
        let mut t = 0.0;
        while t < 200.0 && joined(g::add(p, g::mul(d, way * (t + 0.5)))) {
            t += 0.5;
        }
        g::add(p, g::mul(d, way * t))
    });
    (g::dist(ends[0], ends[1]) >= 4.0).then_some(ends)
}
