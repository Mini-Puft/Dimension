//! The shape of one linear dimension: extension lines, arrows, and where the value stands.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::modulo;
use dimension_sheet::Result;
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::style::{Style, TextMode};
use dimension_sheet::textblock::{BlockAnchor, PlacedText, RowKind, TextBlock};
use serde_json::json;

use super::Layout;
use super::linear::{Prep, extent, is_dim_line};
use crate::item::number;

/// Which way the value stands off the span it measures.
#[derive(Clone, Copy, PartialEq)]
enum Text {
    /// Between the extension lines, the arrows pointing outward or, `flipped`, inward from outside.
    Between { flipped: bool },
    /// Beyond the second end.
    After,
    /// Beyond the first.
    Before,
}

struct Shape<'a> {
    prep: &'a Prep,
    style: &'a Style,
    block: &'a TextBlock,
    /// The points measured between, in order along `d`.
    p1: Pt,
    p2: Pt,
    /// The ends of the dimension line.
    a: Pt,
    b: Pt,
    d: Pt,
    normal: Pt,
    /// The value stands above an unbroken line; otherwise in a gap in it.
    above: bool,
    /// Turn of the value, and how far it is lifted off the line.
    rot: f64,
    lift: Pt,
    /// Room the value takes along the line, corners and all, and how much of the line itself it covers.
    along: f64,
    covers: f64,
    /// Extension lines only: what every way of drawing it starts from.
    bare: Placed,
}

impl<'a> Shape<'a> {
    /// The dimension line passes through `through`.
    fn new(prep: &'a Prep, block: &'a TextBlock, layout: &'a Layout, through: Pt) -> Shape<'a> {
        let style = layout.style();
        let d = prep.d;
        let normal = g::perp(d);
        let (mut p1, mut p2) = (prep.pts[0], prep.pts[1]);
        if g::dot(p2, d) < g::dot(p1, d) {
            (p1, p2) = (p2, p1);
        }
        let foot = |p: Pt| g::add(p, g::mul(normal, g::dot(g::sub(through, p), normal)));
        let (a, b) = (foot(p1), foot(p2));
        let mut bare = Placed::new(item_id(&prep.item), "linear", Some(&prep.view));
        bare.value = prep.value;
        bare.info.insert("points".into(), json!([p1, p2]));
        for (p, foot) in [(p1, a), (p2, b)] {
            if g::dist(p, foot) > style.ext_gap + 0.2 {
                let u = g::unit(g::sub(foot, p));
                let start = layout.extension_start(&prep.view, p, foot);
                bare.lines.push((vec![g::add(p, g::mul(u, start)), g::add(foot, g::mul(u, style.ext_over))], Role::Ext));
            }
        }
        // A feature control frame hangs under this dimension. Frames read from the bottom of the sheet, so on an upright or
        // sloping dimension the value is lettered level too, in a gap in the line, with its frame.
        let framed = block.rows.iter().any(|r| matches!(r.kind, RowKind::Frame { .. }));
        let above = style.text_mode == TextMode::Above && !(d[1].abs() > 0.02 && framed);
        let (mut rot, mut lift, mut along) = (0.0, [0.0, 0.0], d[0].abs() * block.width + d[1].abs() * block.height);
        if above {
            rot = d[1].atan2(d[0]).to_degrees();
            if rot > 90.0 + 1e-6 || rot <= -90.0 + 1e-6 {
                rot += 180.0;
            }
            rot = modulo(rot + 180.0, 360.0) - 180.0;
            along = block.width;
            lift = g::mul(g::rotate([0.0, 1.0], rot, [0.0, 0.0]), style.text_gap + block.height / 2.0);
        }
        let covers = if above { along } else { (block.width / d[0].abs().max(1e-9)).min(block.height / d[1].abs().max(1e-9)) };
        Shape { prep, style, block, p1, p2, a, b, d, normal, above, rot, lift, along, covers, bare }
    }

    /// So far along the line from a point.
    fn go(&self, from: Pt, t: f64) -> Pt {
        g::add(from, g::mul(self.d, t))
    }

    fn text_at(&self, on_line: Pt) -> PlacedText {
        self.block.clone().place(g::add(on_line, self.lift), BlockAnchor::Center, self.rot)
    }

    fn dot(&self, end: Pt) -> Vec<Pt> {
        g::arc_points(end, 0.55, 0.0, 360.0, 30.0)
    }

    /// The dimension with its value at `on_line`, a point on the line.
    fn finish(&self, on_line: Pt, how: Text) -> Placed {
        let Shape { a, b, d, along, covers, above, .. } = *self;
        let gap = self.style.text_gap;
        let arrow = self.style.arrow_len;
        let in_chain = self.prep.chain().is_some();
        let mut out = self.bare.clone();
        out.texts.push(self.text_at(on_line));
        let lo_cut = self.go(on_line, -(covers / 2.0 + gap));
        let hi_cut = self.go(on_line, covers / 2.0 + gap);
        let mut line = |from: Pt, to: Pt| out.lines.push((vec![from, to], Role::Dim));
        let run_through = |line: &mut dyn FnMut(Pt, Pt)| {
            if above {
                line(a, b);
            } else {
                line(a, lo_cut);
                line(hi_cut, b);
            }
        };
        let back = g::mul(d, -1.0);
        let fits = above || g::dist(a, b) > covers + 2.0 * gap + 0.5;
        // The tail behind an outside arrow stops short of a neighbour's extension line.
        let tail = 2.0 * arrow;
        let (ta, tb) = (g::dot(a, d), g::dot(b, d));
        let marks = &self.prep.marks;
        let near_a = marks.iter().filter(|&&t| t < ta - 0.05).map(|t| ta - t).reduce(f64::min).unwrap_or(1e9);
        let near_b = marks.iter().filter(|&&t| t > tb + 0.05).map(|t| t - tb).reduce(f64::min).unwrap_or(1e9);
        let short = |near: f64| tail.min(arrow.max(near - 0.5));
        let a_out = self.go(a, -if how == Text::Before { tail } else { short(near_a) });
        let b_out = self.go(b, if how == Text::After { tail } else { short(near_b) });
        match how {
            Text::Between { flipped: false } => {
                run_through(&mut line);
                out.arrows = vec![(a, back), (b, d)];
            }
            Text::Between { flipped: true } if in_chain => {
                // A short member of a chain: its neighbours take up the space where outside arrows would go. The ends are
                // marked with dots, the usual way where arrowheads do not fit.
                if fits {
                    run_through(&mut line);
                }
                out.fills.extend([a, b].map(|end| self.dot(end)));
            }
            Text::Between { flipped: true } => {
                line(a_out, a);
                line(b, b_out);
                if fits {
                    run_through(&mut line);
                }
                out.arrows = vec![(a, d), (b, back)];
            }
            Text::After => {
                line(a, b);
                if !in_chain {
                    line(a_out, a);
                }
                line(b, if above { self.go(on_line, along / 2.0) } else { lo_cut });
                out.arrows = vec![(a, d), (b, back)];
            }
            Text::Before => {
                line(a, b);
                if !in_chain {
                    line(b, b_out);
                }
                line(if above { self.go(on_line, -along / 2.0) } else { hi_cut }, a);
                out.arrows = vec![(a, d), (b, back)];
            }
        }
        if in_chain && matches!(how, Text::After | Text::Before) {
            // The end that meets a neighbour in the chain gets a dot, not an arrow reaching into the neighbour.
            let inner = usize::from(how == Text::Before);
            out.arrows.remove(inner);
            out.fills.push(self.dot([a, b][inner]));
        }
        out.info.insert("text_inside".into(), json!(matches!(how, Text::Between { .. })));
        out.info.insert("arrows_flipped".into(), json!(how != Text::Between { flipped: false }));
        out.dxf = Some(json!({"kind": "linear", "p1": self.p1, "p2": self.p2, "line": on_line, "angle": d[1].atan2(d[0]).to_degrees()}));
        out
    }

    /// The value stands off the dimension line, away from the part, on a short leader to the middle of the span. `k` is how
    /// far off, `slide` how far along.
    fn on_leader(&self, k: f64, slide: f64) -> Placed {
        let Shape { a, b, d, along, block, .. } = *self;
        let mid = g::lerp(a, b, 0.5);
        let from = g::lerp(self.p1, self.p2, 0.5);
        let away = if g::dist(mid, from) > 1e-6 { g::unit(g::sub(mid, from)) } else { self.normal };
        let half = if away[0].abs() > 0.5 { block.width / 2.0 } else { block.height / 2.0 };
        let off = k * (block.height + 2.0 * self.style.text_gap + 1.0);
        let spot = self.go(g::add(mid, g::mul(away, off + half)), slide * (along / 2.0 + 2.0));
        let mut out = self.bare.clone();
        out.texts.push(block.clone().place(spot, BlockAnchor::Center, 0.0));
        if self.prep.chain().is_some() {
            // In a chain the neighbours' lines take the place of outside arrows: the ends are dots.
            out.fills.extend([a, b].map(|end| self.dot(end)));
        } else {
            let tail = 2.0 * self.style.arrow_len;
            out.arrows = vec![(a, d), (b, g::mul(d, -1.0))];
            out.lines.push((vec![self.go(a, -tail), a], Role::Dim));
            out.lines.push((vec![b, self.go(b, tail)], Role::Dim));
        }
        out.lines.push((vec![a, b], Role::Dim));
        out.lines.push((vec![mid, g::add(spot, g::mul(away, -(half + 0.6)))], Role::Leader));
        out.info.insert("text_inside".into(), json!(false));
        out.info.insert("arrows_flipped".into(), json!(true));
        out.info.insert("text_on_leader".into(), json!(true));
        out
    }
}

impl Layout {
    /// Geometry of one linear dimension whose dimension line passes through `through`, its text where it is in the way of
    /// the least. `avoid` are neighbours not yet on the sheet.
    pub(super) fn build_linear(&self, prep: &Prep, through: Pt, avoid: &[&Placed]) -> Result<Placed> {
        let style = self.style();
        let Some(block) = &prep.block else { return Ok(Placed::default()) };
        let shape = Shape::new(prep, block, self, through);
        let Shape { a, b, d, along, .. } = shape;
        let (gap, arrow) = (style.text_gap, style.arrow_len);
        let span = g::dist(a, b);
        // Lettering over the line takes no room from the arrows.
        let flipped = if shape.above { 4.0 * arrow > span } else { along + 2.0 * gap + 2.0 * arrow + 1.0 > span };
        let fits = along + 2.0 * gap <= span;
        let shift = number(&prep.item, "text_shift")?.unwrap_or(0.0);
        let reach = 2.0 * arrow + gap + along / 2.0;
        let beyond = |after: bool, more: f64| {
            let (base, sign) = if after { (b, 1.0) } else { (a, -1.0) };
            shape.finish(shape.go(base, sign * (reach + more)), if after { Text::After } else { Text::Before })
        };
        if shift != 0.0 && !fits {
            // The text does not fit between the extension lines: a shift slides it farther out along the line, to the side
            // its sign names.
            return Ok(beyond(shift > 0.0, shift.abs()));
        }
        let mut shifts = Vec::new();
        if fits {
            shifts.push(shift);
            let room = (span - along - 2.0 * gap - if flipped || shape.above { 0.0 } else { 2.0 * arrow }) / 2.0;
            let step = (along / 3.0).max(1.5);
            let mut k = 1.0;
            while shift == 0.0 && k * step <= room + 1e-6 {
                shifts.extend([k * step, -k * step]);
                k += 1.0;
            }
            shifts.iter_mut().for_each(|s| *s = s.min(room).max(-room));
        }
        let mid = g::lerp(a, b, 0.5);
        let between = shifts.into_iter().map(|s| shape.finish(shape.go(mid, s), Text::Between { flipped }));
        let after_first = g::dot(d, [1.0, 1.0]) >= 0.0;
        let outside = [after_first, !after_first].into_iter().map(|after| beyond(after, 0.0));
        // A short member of a chain has neighbours at both ends, so text beyond an end lands on their lines. Then the text
        // stands off the dimension line on a short leader.
        let off = (1..=if fits { 0 } else { 4 }).flat_map(|k| [0.0, 1.0, -1.0, 2.0, -2.0].map(|slide| (f64::from(k), slide)));
        let on_leader = off.map(|(k, slide)| shape.on_leader(k, slide));
        let mut best: Option<(usize, Placed)> = None;
        for candidate in between.chain(outside).chain(on_leader) {
            let n = self.conflicts(&candidate) + neighbours_met(prep, &candidate, avoid);
            if best.as_ref().is_none_or(|(least, _)| n < *least) {
                best = Some((n, candidate));
            }
            if n == 0 {
                break;
            }
        }
        Ok(best.map(|(_, placed)| placed).unwrap_or_default())
    }
}

/// How many things of its neighbours on the same level a dimension meets.
fn neighbours_met(prep: &Prep, candidate: &Placed, avoid: &[&Placed]) -> usize {
    const ROOM: f64 = 0.4;
    let lines_through = |of: &Placed, outline: &[Pt]| of.segments(None).filter(|&(p, q, role)| is_dim_line(role) && g::seg_poly_hit(p, q, outline)).count();
    let mut n = 0;
    for other in avoid {
        for mine in &candidate.texts {
            let outline = mine.polygon(ROOM);
            n += other.texts.iter().filter(|t| g::box_overlap(g::box_of(&outline), t.bounds(ROOM), 0.0)).count();
            n += lines_through(other, &outline);
        }
        for theirs in &other.texts {
            n += lines_through(candidate, &theirs.polygon(ROOM));
        }
    }
    if !candidate.info.contains_key("text_on_leader") {
        for text in &candidate.texts {
            let (lo, hi) = extent(text.polygon(0.3).map(|q| g::dot(q, prep.d)));
            n += prep.spans.iter().filter(|(from, to)| lo < to - 0.05 && hi > from + 0.05).count();
            n += prep.marks.iter().filter(|&&t| lo < t && t < hi).count();
        }
    }
    n
}
