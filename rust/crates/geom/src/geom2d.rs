//! Plane geometry used by placement and by the rule checker. Sheet millimetres throughout, angles in degrees.

use std::cell::RefCell;
use std::ops::ControlFlow;

use indexmap::IndexMap;
use rustc_hash::{FxBuildHasher, FxHashSet};

use crate::num::{self, modulo, round0};

pub type Pt = [f64; 2];
/// xmin, ymin, xmax, ymax
pub type Box2 = [f64; 4];

pub fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}

pub fn mul(a: Pt, s: f64) -> Pt {
    [a[0] * s, a[1] * s]
}

pub fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn cross(a: Pt, b: Pt) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

pub fn length(a: Pt) -> f64 {
    num::hypot(a[0], a[1])
}

pub fn dist(a: Pt, b: Pt) -> f64 {
    num::hypot(a[0] - b[0], a[1] - b[1])
}

/// Length one; a zero vector becomes +X.
pub fn unit(a: Pt) -> Pt {
    let n = length(a);
    if n < 1e-12 { [1.0, 0.0] } else { [a[0] / n, a[1] / n] }
}

/// Rotate 90 degrees counter-clockwise.
pub fn perp(a: Pt) -> Pt {
    [-a[1], a[0]]
}

pub fn lerp(a: Pt, b: Pt, t: f64) -> Pt {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

pub fn polar(center: Pt, radius: f64, degrees: f64) -> Pt {
    let a = degrees.to_radians();
    [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
}

/// Direction of a vector, 0 up to 360.
pub fn angle_deg(v: Pt) -> f64 {
    modulo(v[1].atan2(v[0]).to_degrees(), 360.0)
}

pub fn rotate(p: Pt, degrees: f64, about: Pt) -> Pt {
    let (s, c) = (degrees.to_radians().sin(), degrees.to_radians().cos());
    let (x, y) = (p[0] - about[0], p[1] - about[1]);
    [about[0] + x * c - y * s, about[1] + x * s + y * c]
}

/// Smallest box round the points. Without points the box is empty: its minimum is +infinity, its maximum -infinity.
pub fn box_of<'a>(points: impl IntoIterator<Item = &'a Pt>) -> Box2 {
    points
        .into_iter()
        .fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}

pub fn box_union(a: Box2, b: Box2) -> Box2 {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

pub fn box_grow(b: Box2, d: f64) -> Box2 {
    [b[0] - d, b[1] - d, b[2] + d, b[3] + d]
}

/// Boxes that only touch do not overlap; `gap` asks for that much air between them as well.
pub fn box_overlap(a: Box2, b: Box2, gap: f64) -> bool {
    !(a[2] + gap <= b[0] || b[2] + gap <= a[0] || a[3] + gap <= b[1] || b[3] + gap <= a[1])
}

pub fn box_contains(b: Box2, p: Pt, pad: f64) -> bool {
    b[0] - pad <= p[0] && p[0] <= b[2] + pad && b[1] - pad <= p[1] && p[1] <= b[3] + pad
}

pub fn box_inside(inner: Box2, outer: Box2, pad: f64) -> bool {
    inner[0] >= outer[0] + pad && inner[1] >= outer[1] + pad && inner[2] <= outer[2] - pad && inner[3] <= outer[3] - pad
}

pub fn box_center(b: Box2) -> Pt {
    [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]
}

pub fn box_poly(b: Box2) -> [Pt; 4] {
    [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]]
}

pub fn point_seg_dist(p: Pt, a: Pt, b: Pt) -> f64 {
    let (ab, ap) = (sub(b, a), sub(p, a));
    let denom = dot(ab, ab);
    let t = if denom < 1e-18 { 0.0 } else { (dot(ap, ab) / denom).clamp(0.0, 1.0) };
    num::hypot(ap[0] - ab[0] * t, ap[1] - ab[1] * t)
}

/// Where along a-b the foot of `p` lies: 0 at a, 1 at b.
pub fn seg_param(p: Pt, a: Pt, b: Pt) -> f64 {
    let ab = sub(b, a);
    let denom = dot(ab, ab);
    if denom < 1e-18 { 0.0 } else { dot(sub(p, a), ab) / denom }
}

/// Crossing point of two segments, or None. Touching end to end counts.
pub fn seg_intersection(a: Pt, b: Pt, c: Pt, d: Pt) -> Option<Pt> {
    let (r, s) = (sub(b, a), sub(d, c));
    let denom = cross(r, s);
    if denom.abs() < 1e-12 {
        return None;
    }
    let qp = sub(c, a);
    let (t, u) = (cross(qp, s) / denom, cross(qp, r) / denom);
    let on = -1e-9..=1.0 + 1e-9;
    (on.contains(&t) && on.contains(&u)).then(|| [a[0] + r[0] * t, a[1] + r[1] * t])
}

/// Crossing of two infinite lines given as point and direction.
pub fn line_intersection(a: Pt, da: Pt, c: Pt, dc: Pt) -> Option<Pt> {
    let denom = cross(da, dc);
    if denom.abs() < 1e-12 {
        return None;
    }
    let t = cross(sub(c, a), dc) / denom;
    Some([a[0] + da[0] * t, a[1] + da[1] * t])
}

pub fn seg_seg_dist(a: Pt, b: Pt, c: Pt, d: Pt) -> f64 {
    if seg_intersection(a, b, c, d).is_some() {
        return 0.0;
    }
    point_seg_dist(a, c, d).min(point_seg_dist(b, c, d)).min(point_seg_dist(c, a, b)).min(point_seg_dist(d, a, b))
}

/// The sides of a polygon, the closing one last.
fn sides(poly: &[Pt]) -> impl Iterator<Item = (Pt, Pt)> + '_ {
    (0..poly.len()).map(|i| (poly[i], poly[(i + 1) % poly.len()]))
}

pub fn seg_box_hit(a: Pt, b: Pt, bx: Box2) -> bool {
    if box_contains(bx, a, 0.0) || box_contains(bx, b, 0.0) {
        return true;
    }
    if a[0].max(b[0]) < bx[0] || a[0].min(b[0]) > bx[2] || a[1].max(b[1]) < bx[1] || a[1].min(b[1]) > bx[3] {
        return false;
    }
    sides(&box_poly(bx)).any(|(p, q)| seg_intersection(a, b, p, q).is_some())
}

pub fn point_in_poly(p: Pt, poly: &[Pt]) -> bool {
    let Some(&last) = poly.last() else { return false };
    let (mut inside, mut prev) = (false, last);
    for &q in poly {
        if (q[1] > p[1]) != (prev[1] > p[1]) && p[0] < q[0] + (p[1] - q[1]) * (prev[0] - q[0]) / (prev[1] - q[1]) {
            inside = !inside;
        }
        prev = q;
    }
    inside
}

/// True when the segment touches or enters a convex or simple polygon.
/// How far a point lies from a closed polygon; 0 inside it.
/// A polygon drawn in towards its middle, to this part of its size.
pub fn shrunk(poly: &[Pt], part: f64) -> Vec<Pt> {
    let middle = mul(poly.iter().fold([0.0, 0.0], |sum, p| add(sum, *p)), 1.0 / poly.len().max(1) as f64);
    poly.iter().map(|p| lerp(middle, *p, part)).collect()
}

pub fn poly_dist(p: Pt, poly: &[Pt]) -> f64 {
    if point_in_poly(p, poly) {
        return 0.0;
    }
    let next = poly.iter().cycle().skip(1);
    poly.iter().zip(next).map(|(a, b)| point_seg_dist(p, *a, *b)).fold(f64::INFINITY, f64::min)
}

pub fn seg_poly_hit(a: Pt, b: Pt, poly: &[Pt]) -> bool {
    point_in_poly(a, poly) || point_in_poly(b, poly) || sides(poly).any(|(p, q)| seg_intersection(a, b, p, q).is_some())
}

pub fn poly_poly_hit(p: &[Pt], q: &[Pt]) -> bool {
    if p.is_empty() || q.is_empty() || !box_overlap(box_of(p), box_of(q), 0.0) {
        return false;
    }
    sides(p).any(|(a, b)| seg_poly_hit(a, b, q)) || point_in_poly(q[0], p)
}

/// Push the corners of a rectangle-like polygon away from its centre by `d`.
pub fn grow_poly(poly: &[Pt], d: f64) -> Vec<Pt> {
    let count = poly.len() as f64;
    let (cx, cy) = (num::sum(poly.iter().map(|p| p[0])) / count, num::sum(poly.iter().map(|p| p[1])) / count);
    poly.iter()
        .map(|&[x, y]| {
            let (vx, vy) = (x - cx, y - cy);
            let far = num::hypot(vx, vy);
            let n = if far == 0.0 { 1.0 } else { far };
            let k = (n + d * 2f64.sqrt()) / n;
            [cx + vx * k, cy + vy * k]
        })
        .collect()
}

/// Counter-clockwise sweep from a0 to a1; equal angles mean the full circle.
fn sweep_of(a0: f64, a1: f64) -> f64 {
    let sweep = modulo(a1 - a0, 360.0);
    if sweep < 1e-9 { 360.0 } else { sweep }
}

/// Is `angle` inside the counter-clockwise sweep from a0 to a1 (degrees)?
pub fn angle_in_sweep(angle: f64, a0: f64, a1: f64, margin: f64) -> bool {
    let sweep = sweep_of(a0, a1);
    if sweep >= 360.0 - 1e-9 {
        return true;
    }
    let rel = modulo(angle - a0, 360.0);
    margin <= rel && rel <= sweep - margin
}

/// Points along an arc, at most `step_deg` apart.
pub fn arc_points(center: Pt, radius: f64, a0: f64, a1: f64, step_deg: f64) -> Vec<Pt> {
    let sweep = sweep_of(a0, a1);
    let n = ((sweep / step_deg).ceil() as usize).max(2);
    (0..=n).map(|i| polar(center, radius, a0 + sweep * i as f64 / n as f64)).collect()
}

pub fn polyline_length(pts: &[Pt]) -> f64 {
    num::sum(pts.windows(2).map(|w| dist(w[0], w[1])))
}

/// The parts of segment a-b that lie outside an axis-aligned box.
pub fn clip_segment_outside_box(a: Pt, b: Pt, bx: Box2) -> Vec<(Pt, Pt)> {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    let d = sub(b, a);
    for axis in 0..2 {
        let (lo, hi) = (bx[axis], bx[axis + 2]);
        if d[axis].abs() < 1e-12 {
            if !(lo <= a[axis] && a[axis] <= hi) {
                return vec![(a, b)];
            }
            continue;
        }
        let (ta, tb) = ((lo - a[axis]) / d[axis], (hi - a[axis]) / d[axis]);
        t0 = t0.max(ta.min(tb));
        t1 = t1.min(ta.max(tb));
    }
    if t0 >= t1 {
        return vec![(a, b)];
    }
    let mut out = Vec::new();
    if t0 > 1e-9 {
        out.push((a, lerp(a, b, t0)));
    }
    if t1 < 1.0 - 1e-9 {
        out.push((lerp(a, b, t1), b));
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct Seg<T> {
    pub a: Pt,
    pub b: Pt,
    pub tag: T,
}

/// A place where a line meets a stored segment.
#[derive(Debug, Clone, PartialEq)]
pub struct Crossing<'g, T> {
    pub hit: Pt,
    pub seg: &'g Seg<T>,
}

type Cell = (i64, i64);

/// Segments in a uniform grid, so nearby-segment questions stay fast on big parts.
///
/// The tag is whatever the caller wants to know about a segment that was met.
#[derive(Debug, Clone)]
pub struct SegGrid<T = ()> {
    cell: f64,
    /// In the order the cells were first used: a question wider than the whole grid walks them in that order.
    cells: IndexMap<Cell, Vec<usize>, FxBuildHasher>,
    /// None once taken out.
    segs: Vec<Option<Seg<T>>>,
}

/// A count of the questions asked, and the last one that met each index.
type Met = RefCell<(u64, Vec<u64>)>;

impl<T> SegGrid<T> {
    pub fn new(cell: f64) -> Self {
        SegGrid { cell, cells: IndexMap::default(), segs: Vec::new() }
    }

    fn at(&self, c: f64) -> i64 {
        (c / self.cell).floor() as i64
    }

    pub fn add(&mut self, a: Pt, b: Pt, tag: T) {
        let index = self.segs.len();
        self.segs.push(Some(Seg { a, b, tag }));
        let (ix0, ix1) = (self.at(a[0].min(b[0])), self.at(a[0].max(b[0])));
        let (iy0, iy1) = (self.at(a[1].min(b[1])), self.at(a[1].max(b[1])));
        if (ix1 - ix0 + 1) * (iy1 - iy0 + 1) > 6 {
            // Long diagonal: walk the cells the segment really passes through.
            let steps = (ix1 - ix0).max(iy1 - iy0) * 2 + 2;
            let mut seen: FxHashSet<Cell> = FxHashSet::default();
            for k in 0..=steps {
                let p = lerp(a, b, k as f64 / steps as f64);
                let (x, y) = (self.at(p[0]), self.at(p[1]));
                for near in (x - 1..=x + 1).flat_map(|i| (y - 1..=y + 1).map(move |j| (i, j))) {
                    if seen.insert(near) {
                        self.cells.entry(near).or_default().push(index);
                    }
                }
            }
            return;
        }
        for key in (ix0..=ix1).flat_map(|i| (iy0..=iy1).map(move |j| (i, j))) {
            self.cells.entry(key).or_default().push(index);
        }
    }

    /// Take out every segment whose tag `gone` names: it is no longer met by any question.
    pub fn remove(&mut self, gone: impl Fn(&T) -> bool) {
        for slot in &mut self.segs {
            if slot.as_ref().is_some_and(|s| gone(&s.tag)) {
                *slot = None;
            }
        }
    }

    pub fn add_polyline(&mut self, pts: &[Pt], tag: T)
    where
        T: Clone,
    {
        for w in pts.windows(2) {
            self.add(w[0], w[1], tag.clone());
        }
    }

    /// Hands over the indices of the segments in the cells of a box, one of them possibly more than once.
    fn visit(&self, bx: Box2, mut each: impl FnMut(usize) -> ControlFlow<()>) {
        let (ix0, ix1, iy0, iy1) = (self.at(bx[0]), self.at(bx[2]), self.at(bx[1]), self.at(bx[3]));
        if (ix1.saturating_sub(ix0).saturating_add(1)).saturating_mul(iy1.saturating_sub(iy0).saturating_add(1)) > self.cells.len() as i64 + 4 {
            for (key, list) in &self.cells {
                if ix0 <= key.0 && key.0 <= ix1 && iy0 <= key.1 && key.1 <= iy1 && list.iter().try_for_each(|&i| each(i)).is_break() {
                    return;
                }
            }
            return;
        }
        for key in (ix0..=ix1).flat_map(|i| (iy0..=iy1).map(move |j| (i, j))) {
            if let Some(list) = self.cells.get(&key)
                && list.iter().try_for_each(|&i| each(i)).is_break()
            {
                return;
            }
        }
    }

    /// Segments in the grid cells that a box touches, each once.
    pub fn near_box(&self, bx: Box2) -> Vec<&Seg<T>> {
        let mut out = Vec::new();
        self.each_near(bx, |s| out.push(s));
        out
    }

    /// Hands over each of those segments once.
    fn each_near<'a>(&'a self, bx: Box2, mut each: impl FnMut(&'a Seg<T>)) {
        // Which question last met each index; asked millions of times, so the list is kept.
        thread_local!(static MET: Met = const { RefCell::new((0, Vec::new())) });
        let (now, mut met) = MET.with_borrow_mut(|(count, met)| {
            *count += 1;
            (*count, std::mem::take(met))
        });
        if met.len() < self.segs.len() {
            met.resize(self.segs.len(), 0);
        }
        self.visit(bx, |i| {
            if met[i] != now {
                met[i] = now;
                if let Some(seg) = &self.segs[i] {
                    each(seg);
                }
            }
            ControlFlow::Continue(())
        });
        MET.with_borrow_mut(|kept| kept.1 = met);
    }

    pub fn point_near(&self, p: Pt, tol: f64) -> bool {
        let mut found = false;
        self.visit(box_grow([p[0], p[1], p[0], p[1]], tol), |i| {
            found = self.segs[i].as_ref().is_some_and(|s| point_seg_dist(p, s.a, s.b) <= tol);
            if found { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
        });
        found
    }

    /// Segments crossed by a-b. `skip_ends` ignores hits that close to either end.
    pub fn crossings(&self, a: Pt, b: Pt, skip_ends: f64) -> Vec<Crossing<'_, T>> {
        let mut out = Vec::new();
        self.each_near(box_of(&[a, b]), |seg| {
            if let Some(hit) = seg_intersection(a, b, seg.a, seg.b)
                && (skip_ends == 0.0 || !(dist(hit, a) < skip_ends || dist(hit, b) < skip_ends))
            {
                out.push(Crossing { hit, seg });
            }
        });
        out
    }

    /// Segments crossed by the polyline `pts` (an arc drawn as short chords), each crossing once. `skip_ends`
    /// ignores hits that close to the two ends of the whole polyline only: a crossing at a joint between two chords
    /// counts like any other (chord by chord, with the ends of every chord skipped, most crossings would be missed).
    pub fn crossings_along(&self, pts: &[Pt], skip_ends: f64) -> Vec<Crossing<'_, T>>
    where
        T: PartialEq,
    {
        let mut out: Vec<Crossing<'_, T>> = Vec::new();
        let (Some(&first), Some(&last)) = (pts.first(), pts.last()) else { return out };
        let place = |hit: Pt| [round0(hit[0] * 4.0), round0(hit[1] * 4.0)];
        for w in pts.windows(2) {
            for c in self.crossings(w[0], w[1], 0.0) {
                if skip_ends != 0.0 && (dist(c.hit, first) < skip_ends || dist(c.hit, last) < skip_ends) {
                    continue;
                }
                if !out.iter().any(|o| place(o.hit) == place(c.hit) && o.seg.tag == c.seg.tag) {
                    out.push(c);
                }
            }
        }
        out
    }

    pub fn box_hits(&self, bx: Box2) -> Vec<&Seg<T>> {
        let mut out = Vec::new();
        self.each_near(bx, |s| out.extend(seg_box_hit(s.a, s.b, bx).then_some(s)));
        out
    }

    pub fn poly_hits(&self, poly: &[Pt]) -> Vec<&Seg<T>> {
        let mut out = Vec::new();
        self.each_near(box_of(poly), |s| out.extend(seg_poly_hit(s.a, s.b, poly).then_some(s)));
        out
    }

    /// Smallest distance from a-b to any stored segment, looking no further than `reach`.
    pub fn seg_clearance(&self, a: Pt, b: Pt, reach: f64) -> f64 {
        let mut best = reach;
        self.visit(box_grow(box_of(&[a, b]), reach), |i| {
            if let Some(s) = &self.segs[i] {
                best = best.min(seg_seg_dist(a, b, s.a, s.b));
            }
            ControlFlow::Continue(())
        });
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossings_along_a_polyline_sees_what_chord_by_chord_misses() {
        let mut grid = SegGrid::new(6.0);
        grid.add_polyline(&[[-50.0, 0.0], [50.0, 0.0]], ("V", "v"));
        let arc = arc_points([0.0, 10.0], 22.0, 200.0, 340.0, 2.0); // dips under the line y = 0 and comes back
        let chordwise: usize = arc.windows(2).map(|w| grid.crossings(w[0], w[1], 0.25).len()).sum();
        let along = grid.crossings_along(&arc, 0.3);
        assert_eq!(along.len(), 2);
        assert!(chordwise <= along.len());
        // The two ends of the whole line are still left alone: an arc that ends on an edge does not cross it.
        let touching = [[-10.0, 0.0], [-5.0, 3.0], [0.0, 4.0], [5.0, 3.0], [10.0, 0.0]];
        assert!(grid.crossings_along(&touching, 0.3).is_empty());
    }

    #[test]
    fn segments_taken_out_are_no_longer_met() {
        let mut grid = SegGrid::new(8.0);
        grid.add([0.0, 0.0], [100.0, 70.0], ("a", 1));
        grid.add([0.0, 10.0], [100.0, 10.0], ("b", 2));
        assert_eq!(grid.crossings([50.0, -10.0], [50.0, 90.0], 0.0).len(), 2);
        grid.remove(|tag| tag.0 == "a");
        let left = grid.crossings([50.0, -10.0], [50.0, 90.0], 0.0);
        assert_eq!(left.iter().map(|c| (c.hit, c.seg.tag)).collect::<Vec<_>>(), [([50.0, 10.0], ("b", 2))]);
        assert_eq!(grid.seg_clearance([0.0, 14.0], [100.0, 14.0], 9.0), 4.0);
        assert_eq!(grid.seg_clearance([0.0, 60.0], [100.0, 60.0], 9.0), 9.0, "no further than asked");
        assert!(grid.point_near([20.0, 11.0], 1.0) && !grid.point_near([20.0, 12.0], 1.0));
    }

    #[test]
    fn segments_and_boxes() {
        assert_eq!(seg_intersection([0.0, 0.0], [10.0, 0.0], [10.0, 0.0], [10.0, 5.0]), Some([10.0, 0.0]), "touching counts");
        assert_eq!(seg_intersection([0.0, 0.0], [10.0, 0.0], [0.0, 1.0], [10.0, 1.0]), None);
        assert_eq!(seg_seg_dist([0.0, 0.0], [10.0, 0.0], [13.0, 4.0], [13.0, 9.0]), 5.0);
        let b = [0.0, 0.0, 10.0, 5.0];
        assert!(!box_overlap(b, [10.0, 0.0, 12.0, 5.0], 0.0) && box_overlap(b, [10.0, 0.0, 12.0, 5.0], 0.1));
        assert!(seg_box_hit([-5.0, 2.0], [15.0, 2.0], b) && !seg_box_hit([-5.0, 0.0], [0.0, 9.0], b));
        assert_eq!(clip_segment_outside_box([-10.0, 2.0], [30.0, 2.0], b), [([-10.0, 2.0], [0.0, 2.0]), ([10.0, 2.0], [30.0, 2.0])]);
        assert_eq!(clip_segment_outside_box([-10.0, 7.0], [30.0, 7.0], b), [([-10.0, 7.0], [30.0, 7.0])]);
    }

    #[test]
    fn angles_run_counter_clockwise_through_zero() {
        assert!(angle_in_sweep(5.0, 350.0, 20.0, 0.0) && !angle_in_sweep(340.0, 350.0, 20.0, 0.0));
        assert!(angle_in_sweep(123.0, 45.0, 45.0, 0.0), "equal angles are the full circle");
        assert!(!angle_in_sweep(-8.0, 350.0, 20.0, 5.0), "closer to the end than the margin");
        let arc = arc_points([0.0, 0.0], 10.0, 0.0, 90.0, 4.0);
        assert_eq!(arc.len(), 24);
        assert_eq!(angle_deg([0.0, -1.0]), 270.0);
    }
}
