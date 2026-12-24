//! Callouts that hang on a leader: what each says, and what it points at.

use dimension_geom::features::Hole;
use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::{min_by, order};
use dimension_geom::project::{Ent2, EntKind, Seen};
use dimension_geom::vec::dot;
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::textblock::{Align, BlockStyle, Fragment, Line, TextBlock, plain_lines};
use dimension_sheet::value::{Fault, float, quoted};
use dimension_sheet::{Map, Result, Value};

use super::anchor::place_word;
use super::fixed::parallel;
use super::leader::{NO_WAY, Round, Target};
use super::surface::{round_of, sweep_of};
use super::value_text::Measured;
use super::{Attempt, Layout, give_way, unresolved, whole_feature};
use crate::callout::{count_of, hole_callout_lines};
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
    pub(super) fn place_leader_item(&self, item: &Map) -> Attempt<Placed> {
        let rt = self.view_of(item)?;
        let callout = match kind(item) {
            "diameter" | "radius" => self.size_callout(rt, item)?,
            "envelope" => self.envelope_callout(rt, item)?,
            "hole_callout" | "thread" => self.hole_callout(rt, item)?,
            _ => self.other_callout(rt, item)?,
        };
        let Callout { block, target, value, decor, others } = callout;
        let of_pattern = matches!(others, Others::Mates(_));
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
                        best = candidate;
                    }
                }
                best
            }
            Others::Along(points) => {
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
                self.off_the_part(item, rt, &block, best, [target].into_iter().chain(points))?
            }
            Others::Opposite(other) => {
                // The outline line on the other side of the axis serves as well: use it when this one can only be reached
                // through the part or across other lettering.
                let mut best = self.leader(item, rt, target, &block)?;
                let first = self.trouble(rt, &best);
                if first > 0 {
                    let again = self.leader(item, rt, other, &block)?;
                    if self.trouble(rt, &again) < first {
                        best = again;
                    }
                }
                best
            }
            Others::None => self.leader(item, rt, target, &block)?,
        };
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
            let again = self.leader_kept(item, rt, target, block, true)?;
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
                let (mut here, there) = (rt.to_sheet(ent.mid()), rt.to_sheet(twin.mid()));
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
            let mid = ent.pts.get(ent.pts.len() / 2).copied().unwrap_or_else(|| ent.mid());
            return Ok(Callout::of_size(value, block, Target::edge(rt.to_sheet(mid))));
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
        Ok(Callout::of_size(value, self.size_block(item, value, symbol)?, Target::Round(round)))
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
                    let tip = text.at([row.x + row.width - mark.width + 1.4 * mark.h * lean() + 0.3, row.mid - h / 2.0]);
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
            let hs = 0.75 * h;
            let k = lean();
            let parts = Parts::new(symbol, hs, &self.pen);
            let mut width = 1.4 * hs * k + (parts.tall * k + parts.line).max(parts.x0 + parts.rows.as_ref().map_or(0.0, |b| b.width)) + 1.0;
            // The symbol stands on the line's base and is taller than the lettering: the line spacing opens so its long
            // leg, its shelf and a process note over the shelf clear the line above.
            let top = parts.tall + parts.process.as_ref().map_or(0.0, |p| 0.5 + p.height);
            width += 1.2;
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
            "datum" => (pen.boxed_line(word(item, "letter", "A"), h), Some(Box::new(move |placed| datum_triangle(placed, h)))),
            _ => (pen.block(&plain_lines(&word(item, "text", "")), h, BlockStyle { boxed: on(item, "box"), ..Default::default() }), None),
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
            Callout::new(block, Target::Round(round))
        } else {
            let mut at = anchor.clone();
            if whole {
                at.insert("at".into(), "mid".into());
            }
            let p = self.anchor(rt, &at, None)?;
            let dot = item.get("end").is_some_and(|end| end == "dot");
            let mut callout = Callout::new(block, Target::Point { p, dot });
            callout.others = Others::Along(slide_targets(rt, item, anchor, ent.as_deref(), p));
            callout
        };
        callout.decor = decor;
        Ok(callout)
    }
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

fn datum_triangle(placed: &mut Placed, h: f64) {
    let line = &placed.lines[0].0;
    let (tip, next) = (line[0], line[1]);
    let u = g::unit(g::sub(next, tip));
    let n = g::perp(u);
    placed.arrows.clear();
    placed.fills.push(vec![g::add(tip, g::mul(n, 0.58 * h)), g::add(tip, g::mul(n, -0.58 * h)), g::add(tip, g::mul(u, h))]);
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
fn slide_targets(rt: &ViewRT, item: &Map, anchor: &Map, ent: Option<&Ent2>, p: Pt) -> Vec<Target> {
    const ON_LINE: f64 = 0.05;
    if given(item, "angle").is_some() || item.get("end").is_some_and(|end| end == "dot") || anchor.is_empty() {
        return Vec::new();
    }
    let along = |line: &Ent2| {
        let (a, b) = (rt.to_sheet(line.p0), rt.to_sheet(line.p1));
        if g::dist(a, b) < 8.0 { Vec::new() } else { [0.3, 0.7, 0.15, 0.85, 0.07, 0.93].map(|f| Target::edge(g::lerp(a, b, f))).into() }
    };
    let named = anchor.contains_key("ref");
    if let Some(line) = ent.filter(|e| e.kind == EntKind::Line && named && place_word(anchor) == "auto") {
        return along(line);
    }
    let near = || nearest_line(rt, rt.from_sheet(p));
    match kind(item) {
        "leader_note" if word(item, "text", "").starts_with(['⌲', '⌳']) => match near() {
            Some((line, off)) if off < ON_LINE => along(line),
            _ => Vec::new(),
        },
        "weld" if !named => match near() {
            Some((line, off)) if off <= ON_LINE => joint_ends(rt, line, p),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// A welding symbol marks a joint, and its arrow may touch the joint anywhere along it: the two ends of the joint line are as
/// good as the point given. The joint line is the stretch of the part line through that point which has material on both sides
/// (the two pieces that meet there).
fn joint_ends(rt: &ViewRT, line: &Ent2, p: Pt) -> Vec<Target> {
    let (a, b) = (rt.to_sheet(line.p0), rt.to_sheet(line.p1));
    if g::dist(a, b) < 1e-6 {
        return Vec::new();
    }
    let d = g::unit(g::sub(b, a));
    let n = g::perp(d);
    let joined = |q: Pt| rt.on_material(g::add(q, g::mul(n, 0.7))) && rt.on_material(g::add(q, g::mul(n, -0.7)));
    if !joined(p) {
        return Vec::new();
    }
    let ends = [1.0, -1.0].map(|way| {
        let mut t = 0.0;
        while t < 200.0 && joined(g::add(p, g::mul(d, way * (t + 0.5)))) {
            t += 0.5;
        }
        g::add(p, g::mul(d, way * t))
    });
    if g::dist(ends[0], ends[1]) < 4.0 { Vec::new() } else { ends.map(Target::edge).into() }
}
