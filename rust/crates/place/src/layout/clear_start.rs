//! Lines that would run along other lines: where an extension line may start, and what is left of a centre line.
//!
//! An extension line starts with a gap that can be seen. Measured from the point it stands for, the gap is lost where the
//! outline goes on the same way (the end of a rounded edge, a point of tangency), and a thin line drawn over the dashes of
//! a centre line fills them up. So such a line starts after what it would run along.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::order;
use dimension_sheet::placed::Role;

use super::Layout;

/// This close, two lines read as one.
pub const AS_ONE: f64 = 0.15;
/// Lines that leave each other faster than this are told apart at once (the sine of the angle between them).
const ALONG: f64 = 0.6;
/// What is left of an extension line at its dimension line, however far the outline runs with it.
const LEAST: f64 = 1.0;
/// Between the end of a centre line and what goes on from it.
const BREAK: f64 = 1.0;

/// A curve that comes as near as `AS_ONE` for less than this only touches the line.
const GLANCE: f64 = 2.5;
/// A straight edge of this length exactly under the line is seen; the chords of a round are shorter or lie off it.
const EDGE: f64 = 0.8;
/// Exactly under it.
const EXACT: f64 = 0.01;

/// A stretch along a line, in mm from its start.
type Stretch = (f64, f64);

/// Centre lines, centre marks and cutting lines: an extension line may go on from their end, not run over them.
fn is_dashed(role: Role) -> bool {
    matches!(role, Role::Center | Role::CenterSolid | Role::Cut)
}

/// The part of the piece `a`-`b` that lies within `reach` of the line from `p` along `u`, and how near it comes.
fn beside(p: Pt, u: Pt, a: Pt, b: Pt, reach: f64) -> Option<(Stretch, f64)> {
    let n = g::perp(u);
    let (ta, tb) = (g::dot(g::sub(a, p), u), g::dot(g::sub(b, p), u));
    let (da, db) = (g::dot(g::sub(a, p), n), g::dot(g::sub(b, p), n));
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    // da + (db - da) * k stays between -reach and reach.
    for (from, to) in [(da, db), (-da, -db)] {
        let (start, slope) = (from - reach, to - from);
        if slope.abs() < 1e-12 {
            if start > 0.0 {
                return None;
            }
        } else if slope > 0.0 {
            hi = hi.min(-start / slope);
        } else {
            lo = lo.max(-start / slope);
        }
    }
    if lo > hi {
        return None;
    }
    let at = |k: f64| ta + (tb - ta) * k;
    let off = |k: f64| da + (db - da) * k;
    let near = if off(lo) * off(hi) <= 0.0 { 0.0 } else { off(lo).abs().min(off(hi).abs()) };
    Some(((at(lo).min(at(hi)), at(lo).max(at(hi))), near))
}

impl Layout {
    /// How far from `p` an extension line to `foot` starts: past the gap, and past what it would run along.
    pub(super) fn extension_start(&self, view: &str, p: Pt, foot: Pt) -> f64 {
        let gap = self.style().ext_gap;
        let length = g::dist(p, foot);
        let most = (length - LEAST).max(gap);
        let u = g::unit(g::sub(foot, p));
        // Stretches where a visible line of the view runs along; whether exactly under it.
        let mut runs: Vec<(f64, f64, bool)> = Vec::new();
        // Straight edges exactly under it: the same shoulder on the near side of a turned part, however low it is.
        let mut edges: Vec<Stretch> = Vec::new();
        for seg in self.part.near_box(g::box_grow(g::box_of(&[p, foot]), gap)) {
            let slant = g::cross(u, g::unit(g::sub(seg.b, seg.a))).abs();
            if seg.tag.hidden || *seg.tag.view != *view || slant > ALONG {
                continue;
            }
            if let Some(((from, to), near)) = beside(p, u, seg.a, seg.b, gap * 0.95).filter(|((_, to), _)| *to > 1e-6) {
                runs.push((from, to, slant < 0.05 && near < AS_ONE));
                let off = |q: Pt| g::cross(u, g::sub(q, p)).abs();
                if off(seg.a) < EXACT && off(seg.b) < EXACT && to - from > EDGE {
                    edges.push((from, to));
                }
            }
        }
        runs.sort_by(order);
        // Further on, a round that only touches the line on its way past it is no line it runs along.
        let along_there = |from: f64, to: f64| {
            let (mut lo, mut hi) = (from, to);
            for &(a, b, under) in &runs {
                if under && a <= hi + 0.05 && b >= lo - 0.05 {
                    (lo, hi) = (lo.min(a), hi.max(b));
                }
            }
            hi - lo > GLANCE || edges.iter().any(|&(a, b)| a <= hi + 0.05 && b >= lo - 0.05)
        };
        // Beside the line only what goes on from the start counts; exactly under it anything does, wherever it is (the same
        // height on another part of the outline).
        let mut end = 0.0f64;
        for &(from, to, under) in &runs {
            if under && along_there(from, to) || from <= end + if end > 0.0 { 0.3 } else { gap } {
                end = end.max(to);
            }
        }
        let mut start = gap;
        if end > 0.0 {
            // A curve that has left the line by about the gap needs no more room after it; an edge that ends does.
            let q = g::add(p, g::mul(u, end));
            let touched = self.part.near_box(g::box_grow([q[0], q[1], q[0], q[1]], gap)).into_iter().any(|s| !s.tag.hidden && *s.tag.view == *view && g::point_seg_dist(q, s.a, s.b) < gap * 0.6);
            start = if touched { end + gap } else { end.max(gap) };
        }
        // Centre lines and marks: the line goes on after them.
        let mut covered: Vec<Stretch> = Vec::new();
        for seg in self.ann.near_box(g::box_grow(g::box_of(&[p, foot]), 1.0)) {
            let along = g::cross(u, g::unit(g::sub(seg.b, seg.a))).abs() < 0.02;
            if is_dashed(seg.tag.role) && along && let Some((stretch, _)) = beside(p, u, seg.a, seg.b, AS_ONE) {
                covered.push(stretch);
            }
        }
        for (from, to) in covered {
            if to > start - BREAK && from < length {
                start = to + BREAK;
            }
        }
        start.min(most)
    }

    /// The straight line `a`-`b` without the stretches where a centre mark, another centre line or a cutting line runs
    /// already: two dashed lines on top of each other look like a solid one.
    pub(super) fn off_other_lines(&self, own: &str, a: Pt, b: Pt, apart: f64) -> Vec<(Pt, Pt)> {
        let length = g::dist(a, b);
        if length < 1e-9 {
            return vec![(a, b)];
        }
        let u = g::unit(g::sub(b, a));
        let mut covered: Vec<Stretch> = Vec::new();
        for seg in self.ann.near_box(g::box_grow(g::box_of(&[a, b]), 1.0)) {
            let along = g::cross(u, g::unit(g::sub(seg.b, seg.a))).abs() < 0.02;
            if *seg.tag.item != *own && is_dashed(seg.tag.role) && along && let Some((stretch, _)) = beside(a, u, seg.a, seg.b, AS_ONE) {
                covered.push((stretch.0 - apart, stretch.1 + apart));
            }
        }
        covered.sort_by(order);
        let (mut left, mut from) = (Vec::new(), 0.0f64);
        for (lo, hi) in covered.into_iter().chain([(length, length)]) {
            if lo - from > 1.5 || from == 0.0 && lo >= length {
                left.push((from, lo.min(length)));
            }
            from = from.max(hi);
        }
        left.into_iter().filter(|(lo, hi)| hi > lo).map(|(lo, hi)| (g::add(a, g::mul(u, lo)), g::add(a, g::mul(u, hi)))).collect()
    }
}
