//! Free-form faces: a net of points tells roughly where the surface is seen edge-on and how deep it lies; Newton's
//! method makes both exact.

use std::sync::{Arc, OnceLock};

use dimension_solid::Shape;
use rustc_hash::FxHashMap;

use crate::form::ON_OUTLINE;
use crate::grid::Grid;
use crate::model::Model;
use crate::roots::close_in;
use crate::vec::*;

/// The surface of one face over the rectangle its border takes up in the parameters.
pub struct Net<'a> {
    shape: &'a Shape,
    face: usize,
    view: View,
    u: Vec<f64>,
    v: Vec<f64>,
    /// Row by row: all of v for the first u, then for the next.
    points: Vec<V3>,
    lean: Vec<f64>,
    /// Whether the surface faces the viewer at each point. Where it is seen edge-on, this goes by the points beside it.
    up: Vec<bool>,
    /// Seen edge-on all over, as a wall along the line of sight is.
    pub flat: bool,
    /// Where each cell lies in the view, made when the first line of sight asks for it.
    cells: OnceLock<Grid>,
}

/// Below this a lean is nothing but rounding.
const FLAT: f64 = 1e-9;

/// Pieces a smooth part of a surface is divided into, at least and at most.
const PIECES: [usize; 2] = [6, 48];

impl<'a> Net<'a> {
    pub fn new(model: &Model<'a>, face: usize, view: View) -> Net<'a> {
        let shape = model.shape;
        let [u, v] = model.range(face);
        let surface = &shape.faces[face].surface;
        let row = |axis: usize, range: [f64; 2], other: [f64; 2]| -> Vec<f64> {
            let at = |t: f64, k: f64| {
                let o = other[0] + (other[1] - other[0]) * k;
                surface.point(if axis == 0 { [t, o] } else { [o, t] })
            };
            let mut out = Vec::new();
            for w in surface.stops(axis, range).windows(2) {
                // As many pieces as it takes for a chord to be nearly as good as the curve.
                let mut n = PIECES[0];
                while n < PIECES[1] {
                    let place = |i: f64| w[0] + (w[1] - w[0]) * i / n as f64;
                    let blunt = (0..n).any(|i| {
                        [0.1, 0.5, 0.9].iter().any(|&k| {
                            let [a, m, b] = [0.0, 0.5, 1.0].map(|s| at(place(i as f64 + s), k));
                            dist(mul(add(a, b), 0.5), m) > 0.02 * dist(a, b)
                        })
                    });
                    if !blunt {
                        break;
                    }
                    n *= 2;
                }
                out.extend((0..n).map(|i| w[0] + (w[1] - w[0]) * i as f64 / n as f64));
            }
            out.push(range[1]);
            out
        };
        let (us, vs) = (row(0, u, v), row(1, v, u));
        let mut made = Net { shape, face, view, points: Vec::new(), lean: Vec::new(), up: Vec::new(), flat: false, u: us, v: vs, cells: OnceLock::new() };
        for &u in &made.u {
            for &v in &made.v {
                made.points.push(view.turn(surface.point([u, v])));
            }
        }
        made.lean = made.u.iter().flat_map(|&u| made.v.iter().map(move |&v| [u, v])).map(|uv| made.leans(uv)).collect();
        made.sides();
        made
    }

    /// Sorts the points by the side the viewer sees. Without the rule for points seen edge-on, rounding would draw
    /// outlines all over a wall that lies along the line of sight.
    fn sides(&mut self) {
        let (rows, w) = (self.u.len(), self.v.len());
        // On the rim the edge itself is the outline when it is seen as nearly edge-on as this.
        let least = |i: usize| if i < w || i >= (rows - 1) * w || i.is_multiple_of(w) || i % w == w - 1 { ON_OUTLINE } else { FLAT };
        let mut side: Vec<Option<bool>> = self.lean.iter().enumerate().map(|(i, l)| (l.abs() > least(i)).then_some(*l > 0.0)).collect();
        let mut queue: std::collections::VecDeque<usize> = (0..side.len()).filter(|&i| side[i].is_some()).collect();
        self.flat = queue.is_empty();
        while let Some(i) = queue.pop_front() {
            let beside = [(i >= w).then(|| i - w), (i + w < rows * w).then_some(i + w), (!i.is_multiple_of(w)).then(|| i - 1), (i % w != w - 1).then_some(i + 1)];
            for k in beside.into_iter().flatten() {
                if side[k].is_none() {
                    side[k] = side[i];
                    queue.push_back(k);
                }
            }
        }
        self.up = side.into_iter().map(|s| s.unwrap_or(false)).collect();
    }

    /// How far the surface faces the viewer: the part of its normal towards him.
    pub fn leans(&self, uv: V2) -> f64 {
        dot(self.shape.faces[self.face].surface.normal(uv), self.view.z)
    }

    fn point(&self, uv: V2) -> V3 {
        self.view.turn(self.shape.faces[self.face].surface.point(uv))
    }

    fn d1(&self, uv: V2) -> [V3; 3] {
        let (p, du, dv) = self.shape.faces[self.face].surface.d1(uv);
        [p, du, dv].map(|p| self.view.turn(p))
    }

    /// How the surface bends along the line of sight at a place where it is seen edge-on; positive when it bends away
    /// from its normal.
    pub fn bend(&self, uv: V2) -> f64 {
        let [_, du, dv] = self.d1(uv);
        // The line of sight as a mix of both slopes.
        let (a, b, c, f, g) = (dot(du, du), dot(du, dv), dot(dv, dv), du[2], dv[2]);
        let det = a * c - b * b;
        if det <= 0.0 {
            return 1.0;
        }
        let way = [(f * c - g * b) / det, (g * a - f * b) / det];
        let h = 1e-4 * self.size();
        self.leans(along2(uv, way, h)) - self.leans(along2(uv, way, -h))
    }

    fn size(&self) -> f64 {
        dist(self.points[0], self.points[self.points.len() - 1]).max(dist(self.points[0], self.points[self.points.len() / 2])).max(1e-3)
    }

    /// The greatest depth, with a margin for what lies between the points.
    pub fn top(&self) -> f64 {
        let w = self.v.len();
        let step = (0..self.points.len()).filter(|i| i % w != 0).map(|i| (self.points[i][2] - self.points[i - 1][2]).abs());
        let other = (w..self.points.len()).map(|i| (self.points[i][2] - self.points[i - w][2]).abs());
        self.points.iter().fold(f64::NEG_INFINITY, |m, p| m.max(p[2])) + 0.25 * step.chain(other).fold(0.0, f64::max)
    }

    /// The depths, with their parameters, at which the line of sight through `q` passes the side of the surface that
    /// faces the viewer (`side` 1) or away from him.
    pub fn layers(&self, q: V2, side: f64) -> Vec<(f64, V2)> {
        let w = self.v.len();
        let mut found: Vec<(f64, V2)> = Vec::new();
        let cells = self.cells.get_or_init(|| Grid::new(&(0..(self.u.len() - 1) * (w - 1)).map(|c| self.cell(c)).collect::<Vec<_>>()));
        for &c in cells.at(q) {
            let (i, j) = (c as usize / (w - 1) + 1, c as usize % (w - 1) + 1);
            let corner = [(i - 1) * w + j - 1, (i - 1) * w + j, i * w + j - 1, i * w + j];
            let [lo, hi] = self.cell(c as usize);
            if corner.iter().all(|&c| self.lean[c] * side < -0.3) || (0..2).any(|k| q[k] < lo[k] || q[k] > hi[k]) {
                continue;
            }
            let cell = [[self.u[i - 1], self.u[i]], [self.v[j - 1], self.v[j]]];
            // Near a fold two answers lie in one cell; starts from its corners find both.
            let fold = corner.iter().any(|&c| self.lean[c] * side < 0.1);
            let starts = [(0.5, 0.5), (0.1, 0.1), (0.9, 0.9), (0.1, 0.9), (0.9, 0.1)];
            for (a, b) in &starts[..if fold { 5 } else { 1 }] {
                let Some((z, uv)) = self.close(q, [mix(cell[0], *a), mix(cell[1], *b)], cell) else { continue };
                if (0..2).any(|k| beside(uv[k], cell[k], 0.3)) || self.leans(uv) * side <= 0.0 {
                    continue;
                }
                if found.iter().all(|f| (f.0 - z).abs() > 1e-6 || dist2(f.1, uv) > 1e-3 * dist2([cell[0][0], cell[1][0]], [cell[0][1], cell[1][1]])) {
                    found.push((z, uv));
                }
            }
        }
        found
    }

    /// Where a cell of the net lies in the view, with a margin as the surface bulges between the points.
    fn cell(&self, c: usize) -> [V2; 2] {
        let w = self.v.len();
        let (i, j) = (c / (w - 1), c % (w - 1));
        let corner = [i * w + j, i * w + j + 1, (i + 1) * w + j, (i + 1) * w + j + 1].map(|c| self.points[c]);
        let lo: V2 = std::array::from_fn(|k| corner.iter().fold(f64::INFINITY, |m, p| m.min(p[k])));
        let hi: V2 = std::array::from_fn(|k| corner.iter().fold(f64::NEG_INFINITY, |m, p| m.max(p[k])));
        let slack = 0.1 * (hi[0] - lo[0]).max(hi[1] - lo[1]);
        [lo.map(|x| x - slack), hi.map(|x| x + slack)]
    }

    /// Newton's method for the point of the surface behind `q`; gives up when it strays far from the cell.
    fn close(&self, q: V2, start: V2, cell: [[f64; 2]; 2]) -> Option<(f64, V2)> {
        let mut uv = start;
        let span = [self.u[self.u.len() - 1] - self.u[0], self.v[self.v.len() - 1] - self.v[0]];
        let mut strayed = 0;
        for _ in 0..20 {
            if (0..2).any(|k| beside(uv[k], cell[k], 1.0)) {
                strayed += 1;
                if strayed == 3 {
                    return None;
                }
            }
            let [p, du, dv] = self.d1(uv);
            let r = [q[0] - p[0], q[1] - p[1]];
            let det = du[0] * dv[1] - du[1] * dv[0];
            if det == 0.0 {
                return None;
            }
            if r[0].hypot(r[1]) < 1e-9 {
                return Some((p[2], uv));
            }
            let step = [(r[0] * dv[1] - r[1] * dv[0]) / det, (r[1] * du[0] - r[0] * du[1]) / det];
            uv = std::array::from_fn(|k| (uv[k] + step[k].clamp(-0.1 * span[k], 0.1 * span[k])).clamp([self.u[0], self.v[0]][k], [self.u[self.u.len() - 1], self.v[self.v.len() - 1]][k]));
        }
        let [p, ..] = self.d1(uv);
        (dist2(q, flat(p)) < 1e-6).then_some((p[2], uv))
    }
}

fn mix(range: [f64; 2], k: f64) -> f64 {
    range[0] + (range[1] - range[0]) * k
}

/// Whether `x` lies outside the range by more than `by` times its width.
fn beside(x: f64, range: [f64; 2], by: f64) -> bool {
    let slack = by * (range[1] - range[0]);
    x < range[0] - slack || x > range[1] + slack
}

/// The side of a cell of a net: its first point, and 0 when it runs along u or 1 along v.
type Crossing = (usize, usize, usize);

/// A curve on a free-form surface along which it is seen edge-on. The parameter counts the points of a rough chain;
/// in between, the exact place is found square to the chain.
pub struct Trace<'a> {
    net: Arc<Net<'a>>,
    chain: Vec<V2>,
    /// The points of the chain in space.
    places: Vec<V3>,
    pub closed: bool,
}

impl<'a> Trace<'a> {
    /// All such curves within the net.
    pub fn all(net: &Arc<Net<'a>>) -> Vec<Trace<'a>> {
        let (rows, w) = (net.u.len(), net.v.len());
        let up = |i: usize, j: usize| net.up[i * w + j];
        // Crossings on the sides of the cells: side 0 runs along u from (i, j), side 1 along v.
        let mut at: FxHashMap<Crossing, V2> = FxHashMap::default();
        let mut on = |i: usize, j: usize, k: usize| {
            let (a, b) = ([net.u[i], net.v[j]], if k == 0 { [net.u[i + 1], net.v[j]] } else { [net.u[i], net.v[j + 1]] });
            let mix = |t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let (fa, fb) = (net.lean[i * w + j], if k == 0 { net.lean[(i + 1) * w + j] } else { net.lean[i * w + j + 1] });
            at.entry((i, j, k)).or_insert_with(|| {
                if (fa > 0.0) != (fb > 0.0) && fa != 0.0 {
                    mix(close_in(0.0, 1.0, fa, fb, |t| net.leans(mix(t))))
                } else if fa.abs() < fb.abs() {
                    a
                } else {
                    b
                }
            });
            (i, j, k)
        };
        let mut links: FxHashMap<Crossing, Vec<Crossing>> = FxHashMap::default();
        let mut order = Vec::new();
        for i in 0..rows - 1 {
            for j in 0..w - 1 {
                let c = [up(i, j), up(i + 1, j), up(i + 1, j + 1), up(i, j + 1)];
                let sides = [(i, j, 0), (i + 1, j, 1), (i, j + 1, 0), (i, j, 1)];
                let crossed: Vec<usize> = (0..4).filter(|&k| c[k] != c[(k + 1) % 4]).collect();
                let pairs: Vec<[usize; 2]> = match crossed.len() {
                    2 => vec![[crossed[0], crossed[1]]],
                    4 => {
                        // Two curves pass; the middle tells which corners belong together.
                        let middle = net.leans([(net.u[i] + net.u[i + 1]) / 2.0, (net.v[j] + net.v[j + 1]) / 2.0]) > 0.0;
                        if middle == c[0] { vec![[0, 1], [2, 3]] } else { vec![[3, 0], [1, 2]] }
                    }
                    _ => Vec::new(),
                };
                for pair in pairs {
                    let [a, b] = pair.map(|k| on(sides[k].0, sides[k].1, sides[k].2));
                    links.entry(a).or_default().push(b);
                    links.entry(b).or_default().push(a);
                    order.extend([a, b]);
                }
            }
        }
        let mut used: rustc_hash::FxHashSet<Crossing> = Default::default();
        let mut out = Vec::new();
        // Chains with ends first, so that what is left are loops.
        let starts: Vec<_> = order.iter().filter(|s| links[s].len() == 1).chain(order.iter()).copied().collect();
        for start in starts {
            if !used.insert(start) {
                continue;
            }
            let mut chain = vec![at[&start]];
            let mut here = start;
            while let Some(&next) = links[&here].iter().find(|n| !used.contains(n)) {
                used.insert(next);
                chain.push(at[&next]);
                here = next;
            }
            let closed = chain.len() > 2 && links[&start].len() == 2;
            if closed {
                chain.push(chain[0]);
            }
            chain.dedup();
            // Round a face that closes on itself the curve ends where it began, on the other side of the seam.
            let places: Vec<V3> = chain.iter().map(|&uv| net.point(uv)).collect();
            let closed = closed || (chain.len() > 3 && dist(places[0], places[chain.len() - 1]) < 1e-6);
            if chain.len() > 1 {
                out.push(Trace { net: net.clone(), chain, places, closed });
            }
        }
        out
    }

    pub fn length(&self) -> f64 {
        (self.chain.len() - 1) as f64
    }

    /// The parameters on the surface at `t`; on a loop `t` may run on past its end.
    pub fn uv(&self, t: f64) -> V2 {
        let n = self.length();
        let t = if self.closed { t.rem_euclid(n) } else { t.clamp(0.0, n) };
        let i = (t.floor() as usize).min(self.chain.len() - 2);
        let (a, b) = (self.chain[i], self.chain[i + 1]);
        let k = t - i as f64;
        if k == 0.0 {
            return a;
        }
        if k == 1.0 {
            return b;
        }
        let start = [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
        let way = self.square(a, b, start);
        let f = |s: f64| self.net.leans(along2(start, way, s));
        let (mut s0, mut f0, mut s1) = (0.0, f(0.0), 1e-3);
        for _ in 0..30 {
            let f1 = f(s1);
            // On nearly flat walls the last digits are noise that would keep it searching.
            if f1 == f0 || f1.abs() < 1e-14 {
                break;
            }
            let next = (s1 - f1 * (s1 - s0) / (f1 - f0)).clamp(-1.0, 1.0);
            (s0, f0, s1) = (s1, f1, next);
            if (s1 - s0).abs() < 1e-14 {
                break;
            }
        }
        along2(start, way, s1)
    }

    /// The way square to the link from `a` to `b`, as lengths in space go.
    fn square(&self, a: V2, b: V2, at: V2) -> V2 {
        let [_, du, dv] = self.net.d1(at);
        let (lu, lv) = (norm(du).max(1e-12), norm(dv).max(1e-12));
        [-(b[1] - a[1]) * lv / lu, (b[0] - a[0]) * lu / lv]
    }

    pub fn d1(&self, t: f64) -> (V3, V3) {
        let n = self.length();
        let r = if self.closed { t.rem_euclid(n) } else { t.clamp(0.0, n) };
        let i = (r.floor() as usize).min(self.chain.len() - 2);
        let (a, b) = (self.chain[i], self.chain[i + 1]);
        let (along, k) = (sub2(b, a), r - i as f64);
        let uv = self.uv(t);
        let [p, du, dv] = self.net.d1(uv);
        // Going on along the link the lean must stay nought: so much has to be added square to it.
        let way = self.square(a, b, along2(a, along, k));
        let slope = |d: V2| self.net.leans(along2(uv, d, 1e-4)) - self.net.leans(along2(uv, d, -1e-4));
        let (ahead, aside) = (slope(along), slope(way));
        let s = if aside.abs() > 0.05 * ahead.abs() { -ahead / aside } else { 0.0 };
        let d = along2(along, way, s);
        (p, add(mul(du, d[0]), mul(dv, d[1])))
    }

    pub fn bend(&self, t: f64) -> f64 {
        self.net.bend(self.uv(t))
    }

    pub fn stops(&self, range: [f64; 2]) -> Vec<f64> {
        let first = range[0].floor() + 1.0;
        std::iter::once(range[0]).chain((0..).map(|k| first + k as f64).take_while(|&t| t < range[1])).collect()
    }

    pub fn at(&self, t: f64) -> V3 {
        self.net.point(self.uv(t))
    }

    /// A distance from `p` below which no point of the curve lies: between two points of the chain it strays from them by
    /// less than they are apart.
    pub fn at_least(&self, p: V3) -> f64 {
        self.places.windows(2).map(|w| dist(w[0], p).min(dist(w[1], p)) - dist(w[0], w[1])).fold(f64::INFINITY, f64::min)
    }

    pub fn nearest(&self, p: V3) -> f64 {
        let best = (0..self.places.len()).min_by(|&i, &j| dist(self.places[i], p).total_cmp(&dist(self.places[j], p))).unwrap_or(0) as f64;
        let (mut a, mut b) = (best - 1.0, best + 1.0);
        if !self.closed {
            (a, b) = (a.max(0.0), b.min(self.length()));
        }
        for _ in 0..45 {
            let (c, d) = (a + (b - a) * 0.382, a + (b - a) * 0.618);
            if dist(self.at(c), p) < dist(self.at(d), p) { b = d } else { a = c }
        }
        (a + b) / 2.0
    }
}
