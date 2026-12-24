//! Follows the curve in which two surfaces meet when no formula names it.
//!
//! One surface is spread out in its parameters and the signed distance of its points from the other is looked at on a
//! grid. Where the sign changes the curve passes; the crossings of the grid lines, linked cell by cell, give a chain of
//! exact points. Between two of them the curve is replaced by a polynomial of degree five that has its ends, its
//! directions there and two more of its points, halved until it stays within a hair of both surfaces.

use std::f64::consts::TAU;
use std::sync::Arc;

use rustc_hash::FxHashMap;

use crate::curve::Curve;
use crate::math::*;
use crate::spline::{Knots, SplineCurve, pole};
use crate::surface::Surface;

/// The fitted curve stays this close to the true one, in millimetres.
const FIT: f64 = 2e-8;

/// A hill that reaches through the other surface by less than this, in millimetres, only touches it.
const LEAST_HILL: f64 = 1e-6;
/// Points found on a small ring.
const RAYS: usize = 24;

/// The curves in which `a` meets `b` for the parameters of `a` in `area`, and the points at which they cross: there the
/// surfaces touch, and every curve is made to end.
pub fn trace(a: &Surface, area: [[f64; 2]; 2], b: &Surface) -> (Vec<Curve>, Vec<Vec3>) {
    let mut grid = Grid::new(a, area, b);
    let rings = grid.look_between();
    let boxes = grid.touching();
    let pair = Pair { a, b };
    // Of a small ring the grid sees no more than a few points.
    let chains = grid.chains().into_iter().filter(|chain| !rings.iter().any(|r| r.holds(chain)));
    let mut curves: Vec<Curve> = chains.flat_map(|chain| parted(chain, &boxes)).filter_map(|chain| pair.curve(&chain, true)).collect();
    curves.extend(rings.iter().filter_map(|r| pair.curve(&r.points, false)));
    (curves, boxes.into_iter().map(|b| b.at).collect())
}

/// A touching point with a small box round it in the parameters.
struct Touch {
    uv: Vec2,
    at: Vec3,
    half: Vec2,
}

impl Touch {
    fn holds(&self, uv: Vec2) -> bool {
        (0..2).all(|k| (uv[k] - self.uv[k]).abs() < self.half[k] * (1.0 - 1e-6))
    }
}

/// A small closed curve round a hill of one surface that reaches through the other, found from the top of the hill.
struct Ring {
    /// Closed: the first point comes again at the end.
    points: Vec<Vec3>,
    bounds: [[f64; 2]; 2],
}

impl Ring {
    /// Whether a chain of the grid is part of this ring.
    fn holds(&self, chain: &[(Vec2, Vec3)]) -> bool {
        chain.iter().all(|(uv, _)| (0..2).all(|k| {
            let [lo, hi] = self.bounds[k];
            (lo - (hi - lo) * 0.1..=hi + (hi - lo) * 0.1).contains(&uv[k])
        }))
    }
}

/// Cuts a chain where it runs through the box of a touching point and leads the ends into that point.
fn parted(chain: Vec<(Vec2, Vec3)>, boxes: &[Touch]) -> Vec<Vec<Vec3>> {
    let mut parts: Vec<Vec<Vec3>> = vec![Vec::new()];
    let closed = chain.len() > 2 && chain[0].0 == chain[chain.len() - 1].0;
    let mut cuts = 0;
    let mut inside = false;
    for (i, &(uv, p)) in chain.iter().enumerate() {
        let through = i > 0 && {
            let before = chain[i - 1].0;
            boxes.iter().any(|b| b.holds([(uv[0] + before[0]) / 2.0, (uv[1] + before[1]) / 2.0]))
        };
        let here = boxes.iter().find(|b| b.holds(uv) || through && b.holds([(uv[0] + chain[i - 1].0[0]) / 2.0, (uv[1] + chain[i - 1].0[1]) / 2.0]));
        if let Some(touch) = here
            && !inside
        {
            if let Some(last) = parts.last_mut().filter(|l| !l.is_empty()) {
                last.push(touch.at);
            }
            cuts += 1;
            parts.push(vec![touch.at]);
        }
        inside = boxes.iter().any(|b| b.holds(uv));
        if !inside && let Some(last) = parts.last_mut() {
            last.push(p);
        }
    }
    if closed && cuts > 0 && parts.len() > 1 && !inside {
        // The chain began in the middle of a branch.
        let first = parts.remove(0);
        if let Some(last) = parts.last_mut() {
            last.extend(first.into_iter().skip(1));
        }
    }
    parts.retain(|p| p.len() > 1);
    parts
}

struct Grid<'a> {
    a: &'a Surface,
    b: &'a Surface,
    lines: [Vec<f64>; 2],
    /// Signed distances, row by row along v.
    off: Vec<f64>,
}

/// A side of a grid cell: the axis it runs along and its lower corner.
type Bar = (usize, usize, usize);

impl<'a> Grid<'a> {
    fn new(a: &'a Surface, area: [[f64; 2]; 2], b: &'a Surface) -> Self {
        let lines = std::array::from_fn(|axis| {
            let range = area[axis];
            let stops = a.stops(axis, range);
            let turning = match a {
                Surface::Cylinder { .. } | Surface::Cone { .. } | Surface::Revolution { .. } => axis == 0,
                Surface::Sphere { .. } | Surface::Torus { .. } => true,
                _ => false,
            };
            // Twelve steps to a right angle; on other surfaces a few to each smooth piece.
            let each = if turning { ((range[1] - range[0]) / (TAU / 48.0)).ceil() as usize } else { (24 / (stops.len() - 1)).max(5) };
            let mut all: Vec<f64> = stops.windows(2).flat_map(|w| (0..each.max(4)).map(|k| w[0] + (w[1] - w[0]) * k as f64 / each.max(4) as f64).collect::<Vec<_>>()).collect();
            all.push(range[1]);
            all
        });
        let mut grid = Grid { a, b, lines, off: Vec::new() };
        grid.fill();
        grid
    }

    fn fill(&mut self) {
        let mut hint = None;
        let mut off = Vec::with_capacity(self.lines[0].len() * self.lines[1].len());
        for &u in &self.lines[0] {
            for &v in &self.lines[1] {
                let foot = self.b.foot(self.a.point([u, v]), hint);
                hint = foot.uv;
                off.push(foot.off);
            }
        }
        self.off = off;
    }

    fn at(&self, i: usize, j: usize) -> f64 {
        self.off[i * self.lines[1].len() + j]
    }

    fn off(&self, uv: Vec2) -> f64 {
        self.b.foot(self.a.point(uv), None).off
    }

    /// Finds hills that reach through to the other side between the grid points, or at a single one of them. Most cut a
    /// small ring; through the others grid lines are put.
    fn look_between(&mut self) -> Vec<Ring> {
        let (n, m) = (self.lines[0].len(), self.lines[1].len());
        let mut more: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
        let mut rings: Vec<Ring> = Vec::new();
        for i in 0..n {
            for j in 0..m {
                let here = self.at(i, j);
                let around: Vec<f64> = (i.saturating_sub(1)..=(i + 1).min(n - 1)).flat_map(|a| (j.saturating_sub(1)..=(j + 1).min(m - 1)).map(move |b| (a, b))).filter(|&at| at != (i, j)).map(|(a, b)| self.at(a, b)).collect();
                // The side the hill comes from: counted as positive.
                let side = if here > 0.0 { 1.0 } else { -1.0 };
                let island = around.iter().all(|&x| x * side < 0.0);
                let sign = if island { -side } else { side };
                let low = here * sign;
                let high = around.iter().map(|x| x * sign).fold(0.0, f64::max);
                if around.iter().any(|&x| x * sign < low) || low > high - low {
                    continue;
                }
                let mut area = [[0.0; 2]; 2];
                for (axis, k) in [(0, i), (1, j)] {
                    let l = &self.lines[axis];
                    area[axis] = [l[k.saturating_sub(1)], l[(k + 1).min(l.len() - 1)]];
                }
                let top = self.top([self.lines[0][i], self.lines[1][j]], low, sign, area);
                if top.1 > -LEAST_HILL {
                    continue;
                }
                if rings.iter().any(|r| (0..2).all(|k| (r.bounds[k][0]..=r.bounds[k][1]).contains(&top.0[k]))) {
                    continue;
                }
                match self.ring(top.0, sign, area) {
                    Some(ring) => rings.push(ring),
                    None if !island => (0..2).for_each(|k| more[k].push(top.0[k])),
                    None => {}
                }
            }
        }
        if !more[0].is_empty() {
            for (line, more) in self.lines.iter_mut().zip(more) {
                line.extend(more);
                line.sort_by(f64::total_cmp);
                line.dedup();
            }
            self.fill();
        }
        rings
    }

    /// The place next to `from` where the distance, times `sign`, is least.
    fn top(&self, from: Vec2, low: f64, sign: f64, area: [[f64; 2]; 2]) -> (Vec2, f64) {
        let mut best = (from, low);
        let mut step = area.map(|a| (a[1] - a[0]) / 4.0);
        for _ in 0..60 {
            let tries = [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0], [0.7, 0.7], [-0.7, 0.7], [0.7, -0.7], [-0.7, -0.7]];
            let found = tries.iter().map(|d| [0, 1].map(|k| (best.0[k] + d[k] * step[k]).clamp(area[k][0], area[k][1]))).map(|uv| (uv, self.off(uv) * sign)).min_by(|x, y| x.1.total_cmp(&y.1));
            match found {
                Some(f) if f.1 < best.1 => best = f,
                _ => step = step.map(|s| s / 2.0),
            }
        }
        best
    }

    /// The ring round the top of a hill. Near its top a hill is a bowl, which the other surface cuts in an ellipse; rays
    /// spread evenly round that ellipse meet the true ring. There is none when the hill is no bowl or leaves `area`.
    fn ring(&self, top: Vec2, sign: f64, area: [[f64; 2]; 2]) -> Option<Ring> {
        let off = |d: Vec2| self.off([top[0] + d[0], top[1] + d[1]]) * sign;
        let depth = -off([0.0; 2]);
        // Second slopes, taken over ever shorter steps until they speak of the hill itself.
        let mut h = area.map(|a| (a[1] - a[0]) / 8.0);
        let mut axes = None;
        for _ in 0..12 {
            let mid = -depth;
            let uu = (off([h[0], 0.0]) + off([-h[0], 0.0]) - 2.0 * mid) / (h[0] * h[0]);
            let vv = (off([0.0, h[1]]) + off([0.0, -h[1]]) - 2.0 * mid) / (h[1] * h[1]);
            let uv = (off([h[0], h[1]]) + off([-h[0], -h[1]]) - off([h[0], -h[1]]) - off([-h[0], h[1]])) / (4.0 * h[0] * h[1]);
            let det = uu * vv - uv * uv;
            if uu <= 0.0 || det <= 0.0 {
                return None;
            }
            // The columns of the matrix that makes the ellipse of the unit circle.
            let (a, b) = ((2.0 * depth / uu).sqrt(), (2.0 * depth * uu / det).sqrt());
            axes = Some([[a, 0.0], [-b * uv / uu, b]]);
            let size = [a.hypot(b * uv / uu), b];
            if (0..2).all(|k| h[k] < size[k] * 2.0) {
                break;
            }
            h = [0, 1].map(|k| h[k].min(size[k] * 1.5).max(h[k] / 16.0));
        }
        let axes = axes?;
        let mut points = Vec::with_capacity(RAYS + 1);
        let mut bounds = [[f64::MAX, f64::MIN]; 2];
        for k in 0..RAYS {
            let (s, c) = (TAU * (k as f64 + 0.3) / RAYS as f64).sin_cos();
            let way = [0, 1].map(|x| axes[0][x] * c + axes[1][x] * s);
            let at = |r: f64| [way[0] * r, way[1] * r];
            let (mut a, mut b) = (0.0, 1.0);
            while off(at(b)) < 0.0 {
                (a, b) = (b, b * 1.3);
                if b > 8.0 {
                    return None;
                }
            }
            for _ in 0..60 {
                let m = (a + b) / 2.0;
                if off(at(m)) < 0.0 { a = m } else { b = m }
            }
            let uv = [0, 1].map(|x| top[x] + at(b)[x]);
            let whole = [0, 1].map(|x| [self.lines[x][0], self.lines[x][self.lines[x].len() - 1]]);
            // Beyond the end of the face a ring may go on for long; only round a whole turn there is no end.
            let round = [0, 1].map(|x| self.a.periods()[x].is_some_and(|p| whole[x][1] - whole[x][0] > p * (1.0 - 1e-9)));
            if (0..2).any(|x| !round[x] && !(whole[x][0]..=whole[x][1]).contains(&uv[x])) {
                return None;
            }
            bounds = [0, 1].map(|x| [bounds[x][0].min(uv[x]), bounds[x][1].max(uv[x])]);
            points.push(self.a.point(uv));
        }
        points.push(points[0]);
        Some(Ring { points, bounds })
    }

    /// Finds the places where the surfaces touch and lays grid lines through and close round them.
    fn touching(&mut self) -> Vec<Touch> {
        let (n, m) = (self.lines[0].len(), self.lines[1].len());
        let sine = |uv: Vec2| {
            let p = self.a.point(uv);
            norm(cross(self.a.normal(uv), self.b.foot(p, None).normal))
        };
        let sines: Vec<f64> = self.lines[0].iter().flat_map(|&u| self.lines[1].iter().map(move |&v| [u, v])).map(sine).collect();
        let mut found: Vec<Touch> = Vec::new();
        // Places where they nearly touch: two branches of the curve come close there and turn away sharply.
        let mut passes: Vec<(Vec2, [[f64; 2]; 2])> = Vec::new();
        for i in 0..n {
            for j in 0..m {
                let here = sines[i * m + j];
                let around = || (i.saturating_sub(1)..=(i + 1).min(n - 1)).flat_map(|a| (j.saturating_sub(1)..=(j + 1).min(m - 1)).map(move |b| (a, b)));
                if here > 0.4 || around().any(|(a, b)| sines[a * m + b] < here) {
                    continue;
                }
                let sides = |axis: usize, k: usize| {
                    let l = &self.lines[axis];
                    [l[k.saturating_sub(1)], l[(k + 1).min(l.len() - 1)]]
                };
                let area = [sides(0, i), sides(1, j)];
                let mut best = ([self.lines[0][i], self.lines[1][j]], here);
                let mut step = area.map(|a| (a[1] - a[0]) / 4.0);
                for _ in 0..200 {
                    if step[0] < 1e-13 && step[1] < 1e-13 {
                        break;
                    }
                    let tries = [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0], [0.7, 0.7], [-0.7, 0.7], [0.7, -0.7], [-0.7, -0.7]];
                    let next = tries.iter().map(|d| [0, 1].map(|k| (best.0[k] + d[k] * step[k]).clamp(area[k][0], area[k][1]))).map(|uv| (uv, sine(uv))).min_by(|x, y| x.1.total_cmp(&y.1));
                    match next {
                        Some(f) if f.1 < best.1 => best = f,
                        _ => step = step.map(|s| s / 2.0),
                    }
                }
                let uv = best.0;
                if best.1 < 1e-6 && self.off(uv).abs() > 1e-7 {
                    passes.push((uv, area));
                }
                if best.1 > 1e-7 || self.off(uv).abs() > 1e-7 || found.iter().any(|t| (0..2).all(|k| (t.uv[k] - uv[k]).abs() < t.half[k] * 4.0)) {
                    continue;
                }
                found.push(Touch { uv, at: self.a.point(uv), half: area.map(|a| (a[1] - a[0]) * 0.02) });
            }
        }
        self.look_closer(&passes);
        if found.len() > 8 {
            // They touch along a line, and nothing crosses.
            return Vec::new();
        }
        if !found.is_empty() {
            for (axis, line) in self.lines.iter_mut().enumerate() {
                let [lo, hi] = [line[0], line[line.len() - 1]];
                line.retain(|x| found.iter().all(|t| (x - t.uv[axis]).abs() > t.half[axis] * 1.5) || *x == lo || *x == hi);
                line.extend(found.iter().flat_map(|t| [-1.0, 0.0, 1.0].map(|k| t.uv[axis] + k * t.half[axis])).filter(|x| *x > lo && *x < hi));
                line.sort_by(f64::total_cmp);
                line.dedup();
            }
            self.fill();
        }
        found
    }

    /// Lays grid lines round places where the surfaces nearly touch, ever closer to them, where the grid is too coarse to
    /// tell the branches there apart.
    fn look_closer(&mut self, passes: &[(Vec2, [[f64; 2]; 2])]) {
        let mut more: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
        for &(uv, area) in passes.iter().take(8) {
            let depth = self.off(uv);
            for axis in 0..2 {
                let size = (area[axis][1] - area[axis][0]) / 2.0;
                let at = |x: f64| {
                    let mut p = uv;
                    p[axis] += x;
                    p
                };
                // How far off along this axis the distance changes by as much again.
                let h = size * 0.05;
                let bend = (self.off(at(h)) + self.off(at(-h)) - 2.0 * depth).abs() / (h * h);
                let mut step = (2.0 * depth.abs() / bend.max(1e-300)).sqrt() / 2.0;
                if step > size * 0.5 {
                    continue;
                }
                more[axis].push(uv[axis]);
                while step < size {
                    more[axis].extend([uv[axis] - step, uv[axis] + step]);
                    step *= 1.6;
                }
            }
        }
        if more.iter().all(Vec::is_empty) {
            return;
        }
        for (line, more) in self.lines.iter_mut().zip(more) {
            let [lo, hi] = [line[0], line[line.len() - 1]];
            line.extend(more.into_iter().filter(|x| *x > lo && *x < hi));
            line.sort_by(f64::total_cmp);
            line.dedup();
        }
        self.fill();
    }

    /// The exact crossing on a side of a cell.
    fn crossing(&self, (axis, i, j): Bar) -> (Vec2, Vec3) {
        let from = [self.lines[0][i], self.lines[1][j]];
        let (mut a, mut b) = (from[axis], self.lines[axis][if axis == 0 { i } else { j } + 1]);
        let first = self.at(i, j) > 0.0;
        let mut uv = from;
        let mut hint = None;
        for _ in 0..60 {
            let m = (a + b) / 2.0;
            if m <= a || m >= b {
                break;
            }
            uv[axis] = m;
            let foot = self.b.foot(self.a.point(uv), hint);
            hint = foot.uv;
            if (foot.off > 0.0) == first { a = m } else { b = m }
        }
        (uv, self.a.point(uv))
    }

    /// The crossings in the order in which the curves pass them. A closed chain ends with its first point.
    fn chains(&self) -> Vec<Vec<(Vec2, Vec3)>> {
        let (n, m) = (self.lines[0].len(), self.lines[1].len());
        let up = |i: usize, j: usize| self.at(i, j) > 0.0;
        let mut links: FxHashMap<Bar, Vec<Bar>> = FxHashMap::default();
        let mut order: Vec<Bar> = Vec::new();
        let mut link = |a: Bar, b: Bar| {
            for (x, y) in [(a, b), (b, a)] {
                let list = links.entry(x).or_default();
                if list.is_empty() {
                    order.push(x);
                }
                list.push(y);
            }
        };
        for i in 0..n - 1 {
            for j in 0..m - 1 {
                // The sides in turn, each with the corners it joins.
                let sides: [(Bar, bool); 4] = [
                    ((0, i, j), up(i, j) != up(i + 1, j)),
                    ((1, i + 1, j), up(i + 1, j) != up(i + 1, j + 1)),
                    ((0, i, j + 1), up(i, j + 1) != up(i + 1, j + 1)),
                    ((1, i, j), up(i, j) != up(i, j + 1)),
                ];
                let cut: Vec<Bar> = sides.iter().filter(|s| s.1).map(|s| s.0).collect();
                match cut[..] {
                    [a, b] => link(a, b),
                    [a, b, c, d] => {
                        let middle = [(self.lines[0][i] + self.lines[0][i + 1]) / 2.0, (self.lines[1][j] + self.lines[1][j + 1]) / 2.0];
                        // The middle is on the side of the first corner: the other two corners are cut off.
                        if (self.off(middle) > 0.0) == up(i, j) {
                            link(a, b);
                            link(c, d);
                        } else {
                            link(d, a);
                            link(b, c);
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut chains = Vec::new();
        let mut done: FxHashMap<Bar, bool> = FxHashMap::default();
        let ends: Vec<Bar> = order.iter().copied().filter(|b| links[b].len() == 1).collect();
        for start in ends.into_iter().chain(order.iter().copied()) {
            if done.contains_key(&start) {
                continue;
            }
            let mut chain = vec![self.crossing(start)];
            done.insert(start, true);
            let mut at = start;
            while let Some(&next) = links[&at].iter().find(|b| !done.contains_key(b)) {
                done.insert(next, true);
                chain.push(self.crossing(next));
                at = next;
            }
            if links[&start].len() == 2 && chain.len() > 2 {
                chain.push(chain[0]);
            }
            if chain.len() > 1 {
                chains.push(chain);
            }
        }
        chains
    }
}

struct Pair<'a> {
    a: &'a Surface,
    b: &'a Surface,
}

/// A point on both surfaces and the direction of the curve there.
#[derive(Clone, Copy)]
struct Place {
    at: Vec3,
    dir: Vec3,
}

impl Pair<'_> {
    /// The point on both surfaces in the plane through `p` square to `across`, near `p`.
    fn on_both(&self, p: Vec3, across: Vec3) -> Option<Place> {
        let mut q = p;
        let (mut ha, mut hb) = (None, None);
        for _ in 0..30 {
            let (fa, fb) = (self.a.foot(q, ha), self.b.foot(q, hb));
            (ha, hb) = (fa.uv, fb.uv);
            let (m, n) = (fa.normal, fb.normal);
            let along_both = cross(m, n);
            let det = dot(along_both, across);
            if det.abs() < 1e-9 {
                return None;
            }
            // Cramer's rule for the step that takes all three distances away.
            let rest = dot(sub(p, q), across);
            let step = mul(add(add(mul(cross(n, across), -fa.off), mul(cross(across, m), -fb.off)), mul(along_both, rest)), 1.0 / det);
            q = add(q, step);
            if norm(step) < 1e-13 * (1.0 + norm(q)) {
                return Some(Place { at: q, dir: unit(along_both)? });
            }
        }
        (self.a.foot(q, ha).off.abs().max(self.b.foot(q, hb).off.abs()) < 1e-10).then_some(())?;
        let dir = unit(cross(self.a.foot(q, ha).normal, self.b.foot(q, hb).normal))?;
        Some(Place { at: q, dir })
    }

    /// The direction in which a curve leaves a point where the surfaces touch: the limit of the directions to points of
    /// the curve ever closer to it.
    fn leaving(&self, from: Vec3, to: Vec3) -> Option<Vec3> {
        let c = unit(sub(to, from))?;
        let size = dist(from, to);
        let mut row: Vec<Vec3> = Vec::new();
        for k in 0..5 {
            let near = self.on_both(along(from, c, size * 0.5f64.powi(k)), c)?;
            row.push(unit(sub(near.at, from))?);
        }
        for order in 1..5 {
            let f = 2f64.powi(order);
            row = row.windows(2).map(|w| mul(sub(mul(w[1], f), w[0]), 1.0 / (f - 1.0))).collect();
        }
        unit(row[0])
    }

    fn direction(&self, p: Vec3) -> Option<Vec3> {
        let c = cross(self.a.foot(p, None).normal, self.b.foot(p, None).normal);
        (norm(c) > 1e-7).then(|| unit(c)).flatten()
    }

    /// The curve through a chain of points. Crossings of the grid lines beside a corner of the grid come close together;
    /// with `thinned` one of them is enough.
    fn curve(&self, chain: &[Vec3], thinned: bool) -> Option<Curve> {
        let size: f64 = chain.windows(2).map(|w| dist(w[0], w[1])).sum();
        let least = if thinned { size / chain.len() as f64 * 0.3 } else { 0.0 };
        let mut points = vec![chain[0]];
        for &p in &chain[1..chain.len() - 1] {
            if dist(p, points[points.len() - 1]) > least && dist(p, chain[chain.len() - 1]) > least {
                points.push(p);
            }
        }
        points.push(chain[chain.len() - 1]);
        if size < 1e-9 {
            return None;
        }
        let mut places: Vec<(Vec3, Option<Vec3>)> = points.iter().map(|&p| (p, self.direction(p))).collect();
        let last = places.len() - 1;
        for (end, beside, sign) in [(0, 1, 1.0), (last, last - 1, -1.0)] {
            if places[end].1.is_none() {
                places[end].1 = self.leaving(places[end].0, places[beside].0).map(|d| mul(d, sign));
            }
        }
        let mut made = Pieces { poles: vec![places[0].0], ends: vec![0.0] };
        for w in places.windows(2) {
            self.fit(w[0], w[1], 0, &mut made);
        }
        made.curve()
    }

    /// Adds the piece from one point to the next, in halves where one polynomial does not follow the curve.
    fn fit(&self, from: (Vec3, Option<Vec3>), to: (Vec3, Option<Vec3>), depth: usize, made: &mut Pieces) {
        let (p, q) = (from.0, to.0);
        let size = dist(p, q);
        let Some(c) = unit(sub(q, p)) else { return };
        let at = |k: f64| self.on_both(along(p, c, size * k), c);
        // Slopes for a parameter that runs evenly along the chord.
        let slope = |d: Option<Vec3>, beside: Option<Place>, end: Vec3| {
            let d = d.or_else(|| beside.and_then(|b| unit(sub(b.at, end))))?;
            let run = dot(d, c);
            (run.abs() > 0.3).then(|| mul(d, size / run))
        };
        let piece = (|| {
            let (d0, d1) = (slope(from.1, at(1e-3), p)?, slope(to.1, at(1.0 - 1e-3), q)?);
            let (x, y) = (at(1.0 / 3.0)?.at, at(2.0 / 3.0)?.at);
            let b = [p, along(p, d0, 0.2), along(q, d1, -0.2), q];
            let sum = |k: [f64; 5], x: Vec3| -> Vec3 { std::array::from_fn(|i| k[0] * x[i] - k[1] * b[0][i] - k[2] * b[1][i] - k[3] * b[2][i] - k[4] * b[3][i]) };
            let (x, y) = (sum([243.0, 32.0, 80.0, 10.0, 1.0], x), sum([243.0, 1.0, 10.0, 80.0, 32.0], y));
            let two = [std::array::from_fn(|i| (2.0 * x[i] - y[i]) / 120.0), std::array::from_fn(|i| (2.0 * y[i] - x[i]) / 120.0)];
            Some([b[0], b[1], two[0], two[1], b[2], b[3]])
        })();
        let middle = at(0.5);
        if let (Some(piece), true) = (piece, middle.is_some()) {
            let off = [0.1, 0.5, 0.85].iter().map(|&k| at(k).map_or(f64::INFINITY, |t| dist(t.at, bezier(&piece, k)))).fold(0.0, f64::max);
            if off < FIT || depth >= 12 {
                made.push(&piece, size);
                return;
            }
        }
        let Some(middle) = middle.filter(|m| depth < 12 && dist(m.at, along(p, c, size / 2.0)) < size) else {
            // Nothing better to be had, next to a place where the surfaces touch: a straight piece.
            let piece = std::array::from_fn(|k| along(p, sub(q, p), k as f64 / 5.0));
            made.push(&piece, size);
            return;
        };
        let middle = (middle.at, Some(middle.dir));
        self.fit(from, middle, depth + 1, made);
        self.fit(middle, to, depth + 1, made);
    }
}

fn bezier(b: &[Vec3; 6], t: f64) -> Vec3 {
    let mut b = *b;
    for k in (1..6).rev() {
        for i in 0..k {
            b[i] = std::array::from_fn(|x| b[i][x] * (1.0 - t) + b[i + 1][x] * t);
        }
    }
    b[0]
}

/// Polynomial pieces of degree five laid end to end.
struct Pieces {
    poles: Vec<Vec3>,
    ends: Vec<f64>,
}

impl Pieces {
    fn push(&mut self, piece: &[Vec3; 6], size: f64) {
        self.poles.extend(&piece[1..]);
        self.ends.push(self.ends[self.ends.len() - 1] + size);
    }

    fn curve(self) -> Option<Curve> {
        let mut times = vec![5; self.ends.len()];
        *times.first_mut()? = 6;
        *times.last_mut()? = 6;
        let knots = Knots::new(5, &times, &self.ends, self.poles.len())?;
        Some(Curve::Spline(Arc::new(SplineCurve { knots, poles: self.poles.into_iter().map(|p| pole(p, 1.0)).collect() })))
    }
}
