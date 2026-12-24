//! Curves in view coordinates: the edges of the part and the outlines of its round faces.

use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

use dimension_solid::Shape;

use crate::roots::{close_in, crossings, turn_after, wave};
use crate::trace::Trace;
use crate::vec::*;

#[derive(Clone)]
pub enum Path<'a> {
    Line { o: V3, d: V3 },
    /// A circle or an ellipse: `c + a cos t + b sin t`.
    Round { c: V3, a: V3, b: V3 },
    /// Any other edge, asked from the shape.
    Edge { shape: &'a Shape, edge: usize, view: View },
    Rim(Rim),
    Trace(Arc<Trace<'a>>),
}

/// One of the two outlines of a ring, with the angle round its axis as the parameter.
#[derive(Clone, Copy)]
pub struct Rim {
    pub o: V3,
    pub x: V3,
    pub y: V3,
    pub z: V3,
    pub major: f64,
    pub minor: f64,
    /// Half a turn added to the angle round the tube.
    pub far: bool,
}

impl Rim {
    /// The angle round the tube at which the surface is seen edge-on, and its slope.
    pub fn tube(&self, u: f64) -> (f64, f64) {
        let (s, c) = u.sin_cos();
        // The normal is `cos v (x cos u + y sin u) + sin v z`; its part towards the viewer has to vanish.
        let (a, da, up) = (self.x[2] * c + self.y[2] * s, self.y[2] * c - self.x[2] * s, self.z[2]);
        let v = (-a).atan2(up) + if self.far { PI } else { 0.0 };
        (v, -da * up / (a * a + up * up).max(1e-300))
    }

    fn d1(&self, u: f64) -> (V3, V3) {
        let (v, dv) = self.tube(u);
        let ((su, cu), (sv, cv)) = (u.sin_cos(), v.sin_cos());
        let r = self.major + self.minor * cv;
        let (dr, dh) = (-self.minor * sv * dv, self.minor * cv * dv);
        let mix = |a: f64, b: f64, c: f64| std::array::from_fn(|i| self.x[i] * a + self.y[i] * b + self.z[i] * c);
        (add(self.o, mix(r * cu, r * su, self.minor * sv)), mix(dr * cu - r * su, dr * su + r * cu, dh))
    }
}

impl Path<'_> {
    /// The point and the slope.
    pub fn d1(&self, t: f64) -> (V3, V3) {
        match self {
            Path::Line { o, d } => (along(*o, *d, t), *d),
            Path::Round { c, a, b } => {
                let (sin, cos) = t.sin_cos();
                (std::array::from_fn(|i| c[i] + a[i] * cos + b[i] * sin), std::array::from_fn(|i| b[i] * cos - a[i] * sin))
            }
            Path::Edge { shape, edge, view } => match &shape.edges[*edge].curve {
                Some(curve) => {
                    let (p, d) = curve.d1(t);
                    (view.turn(p), view.turn(d))
                }
                None => (view.turn(shape.vertices[shape.edges[*edge].ends[0]]), [0.0; 3]),
            },
            Path::Rim(rim) => rim.d1(t),
            Path::Trace(trace) => trace.d1(t),
        }
    }

    pub fn at(&self, t: f64) -> V3 {
        if let Path::Trace(trace) = self {
            return trace.at(t);
        }
        self.d1(t).0
    }

    /// Places close enough together that the curve is simple between two of them.
    pub fn stops(&self, range: [f64; 2]) -> Vec<f64> {
        let even = |from: f64, to: f64, n: usize| (0..n).map(move |k| from + (to - from) * k as f64 / n as f64);
        let mut out: Vec<f64> = match self {
            Path::Line { .. } => vec![range[0]],
            Path::Round { .. } | Path::Rim(_) => {
                let n = ((range[1] - range[0]) / (TAU / 24.0) - 1e-9).ceil().max(1.0) as usize;
                even(range[0], range[1], n).collect()
            }
            Path::Edge { shape, edge, .. } => match &shape.edges[*edge].curve {
                Some(curve) => curve.stops(range).windows(2).flat_map(|w| even(w[0], w[1], 4)).collect(),
                None => vec![range[0]],
            },
            Path::Trace(trace) => trace.stops(range),
        };
        out.push(range[1]);
        out
    }
}

/// The part of a wave between a crest and the next trough (or back), on which its height names the parameter.
#[derive(Clone, Copy, Debug)]
pub struct Half {
    crest: f64,
    odd: bool,
}

impl Half {
    /// Of the wave with its crest at `crest`, the half that `t` lies on.
    pub fn new(crest: f64, t: f64) -> Half {
        let k = ((t - crest) / PI).floor();
        Half { crest: crest + k * PI, odd: k.rem_euclid(2.0) == 1.0 }
    }

    /// Where the wave of size 1 has this height; beyond its ends, the nearest end.
    pub fn at(&self, height: f64) -> f64 {
        let h = height.clamp(-1.0, 1.0);
        self.crest + if self.odd { (-h).acos() } else { h.acos() }
    }
}

/// How a piece of a curve looks in the view.
#[derive(Clone, Debug)]
pub enum Look {
    /// A straight line; for a circle seen edge-on with the wave that runs along it: centre, reach, half.
    Straight { a: V2, b: V2, wave: Option<(V2, V2, Half)> },
    Round { c: V2, a: V2, b: V2 },
    Free,
}

/// A short stretch of a piece with its chord.
#[derive(Clone, Copy, Debug)]
pub struct Chord {
    pub t: [f64; 2],
    pub p: [V3; 2],
    /// How far the curve may leave the chord in the view.
    pub bulge: f64,
}

/// A circle that is thinner than this in the view, in millimetres, is seen as a line.
const EDGE_ON: f64 = 1e-7;

/// Whether a circle or ellipse is seen edge-on: then its direction in the view, as long as it reaches, and the
/// parameter where it reaches farthest.
pub fn edge_on(a: V3, b: V3) -> Option<(V2, f64)> {
    let (a, b) = (flat(a), flat(b));
    let (aa, ab, bb) = (dot2(a, a), dot2(a, b), dot2(b, b));
    let crest = 0.5 * (2.0 * ab).atan2(aa - bb);
    let (s, c) = crest.sin_cos();
    let reach = [a[0] * c + b[0] * s, a[1] * c + b[1] * s];
    let size = norm2(reach);
    (cross2(a, b).abs() <= EDGE_ON * size.max(1e-300)).then_some((reach, crest))
}

impl Look {
    pub fn new(path: &Path, t: [f64; 2]) -> Look {
        match path {
            Path::Line { .. } => Look::Straight { a: flat(path.at(t[0])), b: flat(path.at(t[1])), wave: None },
            Path::Round { c, a, b } => match edge_on(*a, *b) {
                Some((reach, crest)) => {
                    let half = Half::new(crest, (t[0] + t[1]) / 2.0);
                    Look::Straight { a: flat(path.at(t[0])), b: flat(path.at(t[1])), wave: Some((flat(*c), reach, half)) }
                }
                None => Look::Round { c: flat(*c), a: flat(*a), b: flat(*b) },
            },
            _ => Look::Free,
        }
    }
}

/// Divides a stretch of a path until its chords tell its shape.
pub fn chords(path: &Path, range: [f64; 2]) -> Vec<Chord> {
    if let Path::Line { .. } = path {
        return vec![Chord { t: range, p: range.map(|t| path.at(t)), bulge: 0.0 }];
    }
    let stops = path.stops(range);
    let mut out = Vec::with_capacity(stops.len());
    let mut from = (stops[0], path.at(stops[0]));
    for &to in &stops[1..] {
        divide(path, from, (to, path.at(to)), 0, &mut out);
        from = (to, out[out.len() - 1].p[1]);
    }
    out
}

fn divide(path: &Path, from: (f64, V3), to: (f64, V3), depth: usize, out: &mut Vec<Chord>) {
    let chord = chord(path, from, to);
    let length = dist2(flat(from.1), flat(to.1));
    // Pieces that run mostly along the line of sight are short in the view and may be blunt.
    if depth < 7 && chord.bulge > 0.03 * length && chord.bulge > 1e-6 {
        let m = (from.0 + to.0) / 2.0;
        let mid = (m, path.at(m));
        divide(path, from, mid, depth + 1, out);
        divide(path, mid, to, depth + 1, out);
    } else {
        out.push(chord);
    }
}

pub fn chord(path: &Path, from: (f64, V3), to: (f64, V3)) -> Chord {
    let (a, b) = (flat(from.1), flat(to.1));
    let along = sub2(b, a);
    let length = norm2(along);
    let mut off = 0.0_f64;
    for k in [0.25, 0.5, 0.75] {
        let d = sub2(flat(path.at(from.0 + (to.0 - from.0) * k)), a);
        off = off.max(if length > 0.0 { cross2(along, d).abs() / length } else { norm2(d) });
    }
    Chord { t: [from.0, to.0], p: [from.1, to.1], bulge: off * 1.5 }
}

/// A stretch of a curve on which the height in the view only rises or only falls, ready for counting crossings.
#[derive(Clone, Debug)]
pub struct Arc2 {
    /// Heights at the start and the end. Where curves meet they are the height of the common point, digit for digit,
    /// so that no line of sight can slip through between two of them.
    pub y: [f64; 2],
    pub x: [f64; 2],
    t: [f64; 2],
    kind: Kind,
}

#[derive(Clone, Debug)]
enum Kind {
    Line { a: V2, d: V2 },
    /// Centre, waves of x, height of the wave of y.
    Round { c: V2, a: V2, b: V2, high: f64, half: Half },
    /// Chords, by their place in the piece.
    Free { chords: Vec<Chord> },
}

/// Cuts a piece into stretches that rise or fall. `ends` are the points it shares with its neighbours.
pub fn arcs(path: &Path, look: &Look, chords: &[Chord], t: [f64; 2], ends: [V3; 2]) -> Vec<Arc2> {
    let ends = ends.map(|p| p[1]);
    let made = |t: [f64; 2], y: [f64; 2], x: [f64; 2], kind: Kind| Arc2 { y, x: [x[0].min(x[1]), x[0].max(x[1])], t, kind };
    match look {
        Look::Straight { a, b, .. } => vec![made(t, ends, [a[0], b[0]], Kind::Line { a: *a, d: sub2(*b, *a) })],
        Look::Round { c, a, b } => {
            let mut cuts = vec![t[0]];
            let top = b[1].atan2(a[1]);
            cuts.extend(halves(top, t));
            cuts.push(t[1]);
            let at = |t: f64| {
                let (s, k) = t.sin_cos();
                [c[0] + a[0] * k + b[0] * s, c[1] + a[1] * k + b[1] * s]
            };
            let heights: Vec<f64> = (0..cuts.len()).map(|i| if i == 0 { ends[0] } else if i + 1 == cuts.len() { ends[1] } else { at(cuts[i])[1] }).collect();
            let far = b[0].atan2(a[0]);
            cuts.windows(2)
                .zip(heights.windows(2))
                .map(|(w, y)| {
                    let w = [w[0], w[1]];
                    let mut x = [at(w[0])[0], at(w[1])[0]];
                    x = [x[0].min(x[1]), x[0].max(x[1])];
                    for m in halves(far, w) {
                        let v = at(m)[0];
                        x = [x[0].min(v), x[1].max(v)];
                    }
                    let half = Half::new(top, (w[0] + w[1]) / 2.0);
                    made(w, [y[0], y[1]], x, Kind::Round { c: *c, a: *a, b: *b, high: a[1].hypot(b[1]), half })
                })
                .collect()
        }
        Look::Free => {
            // Turning points of the height, then the chords between them.
            let at: Vec<f64> = chords.iter().map(|c| c.t[0]).chain([t[1]]).collect();
            let cuts = crossings(&at, |t| path.d1(t).1[1]);
            let mut out: Vec<Arc2> = Vec::new();
            let mut run: Vec<Chord> = Vec::new();
            let mut from = ends[0];
            let mut close = |run: &mut Vec<Chord>, to: f64| {
                let Some(last) = run.last() else { return };
                let bulge = run.iter().fold(0.0_f64, |m, c| m.max(c.bulge));
                let xs = run.iter().flat_map(|c| [c.p[0][0], c.p[1][0]]);
                let [lo, hi] = xs.fold([f64::INFINITY, f64::NEG_INFINITY], |r, x| [r[0].min(x), r[1].max(x)]);
                out.push(made([run[0].t[0], last.t[1]], [from, to], [lo - bulge, hi + bulge], Kind::Free { chords: std::mem::take(run) }));
                from = to;
            };
            let mut cuts = cuts.into_iter().peekable();
            for w in chords {
                let mut begin = (w.t[0], w.p[0]);
                while let Some(m) = cuts.next_if(|&m| m < w.t[1]) {
                    let p = path.at(m);
                    if m > begin.0 {
                        run.push(chord(path, begin, (m, p)));
                    }
                    close(&mut run, p[1]);
                    begin = (m, p);
                }
                run.push(if begin.0 == w.t[0] { *w } else { chord(path, begin, (w.t[1], w.p[1])) });
            }
            close(&mut run, ends[1]);
            out
        }
    }
}

/// `crest` and every half turn from it, strictly within `t`.
fn halves(crest: f64, t: [f64; 2]) -> impl Iterator<Item = f64> {
    let first = crest + ((t[0] - crest) / PI).floor() * PI + PI;
    (0..).map(move |k| first + k as f64 * PI).take_while(move |&m| m < t[1] - 1e-12).filter(move |&m| m > t[0] + 1e-12)
}

/// What a horizontal line to the right of a point finds out about an arc.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pass {
    Beside,
    /// Crossed, and whether the arc rises there.
    Through(bool),
    /// The point lies on the arc.
    On,
}

impl Arc2 {
    /// `near` is the distance at which the point counts as lying on the arc.
    pub fn pass(&self, path: &Path, q: V2, near: f64) -> Pass {
        let [y0, y1] = self.y;
        if q[1] < y0.min(y1) - near || q[1] > y0.max(y1) + near || q[0] > self.x[1] + near {
            return Pass::Beside;
        }
        let between = (y0 <= q[1]) != (y1 <= q[1]);
        let crossed = if between { Pass::Through(y1 > y0) } else { Pass::Beside };
        if q[0] < self.x[0] - near {
            return crossed;
        }
        let x = match &self.kind {
            Kind::Line { a, d } => {
                let off = sub2(q, *a);
                let k = (dot2(off, *d) / dot2(*d, *d).max(1e-300)).clamp(0.0, 1.0);
                if dist2(off, [d[0] * k, d[1] * k]) < near {
                    return Pass::On;
                }
                if d[1] == 0.0 { a[0] } else { a[0] + d[0] * ((q[1] - a[1]) / d[1]).clamp(0.0, 1.0) }
            }
            Kind::Round { c, a, b, high, half } => {
                let t = half.at((q[1] - c[1]) / high).clamp(self.t[0], self.t[1]);
                let (s, k) = t.sin_cos();
                let p = [c[0] + a[0] * k + b[0] * s, c[1] + a[1] * k + b[1] * s];
                let d = [b[0] * k - a[0] * s, b[1] * k - a[1] * s];
                let radius = norm2(d).powi(3) / cross2(d, sub2(p, *c)).abs().max(1e-300);
                if on(p, d, radius, q, near) {
                    return Pass::On;
                }
                p[0]
            }
            Kind::Free { chords } => {
                let rising = y1 > y0;
                let i = chords.partition_point(|c| (c.p[1][1] <= q[1]) == rising && c.p[1][1] != q[1]).min(chords.len() - 1);
                let c = &chords[i];
                let k = ((q[1] - c.p[0][1]) / (c.p[1][1] - c.p[0][1])).clamp(0.0, 1.0);
                let k = if k.is_finite() { k } else { 0.5 };
                let x = c.p[0][0] + (c.p[1][0] - c.p[0][0]) * k;
                // Far from the chord the exact place does not matter.
                let steep = norm2(sub2(flat(c.p[1]), flat(c.p[0]))) / (c.p[1][1] - c.p[0][1]).abs().max(1e-300);
                if (x - q[0]).abs() > (c.bulge + near) * steep * 2.0 + near {
                    x
                } else {
                    let t = self.level(path, c, q[1]);
                    let (p, d) = path.d1(t);
                    let radius = dist2(flat(c.p[0]), flat(c.p[1])).powi(2) / (8.0 * c.bulge).max(1e-300);
                    if on(flat(p), flat(d), radius, q, near) {
                        return Pass::On;
                    }
                    p[0]
                }
            }
        };
        if x > q[0] { crossed } else { Pass::Beside }
    }

    /// The parameter within a chord at which the curve has the given height.
    fn level(&self, path: &Path, c: &Chord, y: f64) -> f64 {
        let (a, b) = (c.p[0][1] - y, c.p[1][1] - y);
        if a * b >= 0.0 {
            return if a.abs() < b.abs() { c.t[0] } else { c.t[1] };
        }
        close_in(c.t[0], c.t[1], a, b, |t| path.at(t)[1] - y)
    }
}

/// Whether `q` lies on a curve that passes `p`, the point nearest in height, along `d` and bends with this radius.
fn on(p: V2, d: V2, radius: f64, q: V2, near: f64) -> bool {
    let off = sub2(q, p);
    let far = dot2(off, off);
    far < near * near || cross2(off, d).abs() < near * norm2(d) && far < 2.0 * near * radius
}

/// The box round a piece in view coordinates.
pub fn reach(path: &Path, chords: &[Chord], t: [f64; 2]) -> [V3; 2] {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut take = |p: V3, by: f64| {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i] - by);
            hi[i] = hi[i].max(p[i] + by);
        }
    };
    match path {
        Path::Round { a, b, .. } => {
            take(path.at(t[0]), 0.0);
            take(path.at(t[1]), 0.0);
            for i in 0..3 {
                for m in halves(b[i].atan2(a[i]), t) {
                    take(path.at(m), 0.0);
                }
            }
        }
        Path::Line { .. } => {
            take(path.at(t[0]), 0.0);
            take(path.at(t[1]), 0.0);
        }
        _ => {
            for c in chords {
                // The bulge is measured in the view only; in depth a share of the chord stands in for it.
                let by = c.bulge + 0.05 * dist(c.p[0], c.p[1]);
                take(c.p[0], by);
                take(c.p[1], by);
            }
        }
    }
    [lo, hi]
}

/// The places strictly within `t` where a curve seen edge-on turns back on itself.
pub fn turns_back(path: &Path, t: [f64; 2]) -> Vec<f64> {
    match path {
        Path::Line { .. } => Vec::new(),
        Path::Round { a, b, .. } => edge_on(*a, *b).map_or(Vec::new(), |(_, crest)| halves(crest, t).collect()),
        _ => {
            // Where the speed in the view dips to nothing.
            let speed = |t: f64| {
                let d = path.d1(t).1;
                norm2(flat(d)) / norm(d).max(1e-300)
            };
            let stops: Vec<f64> = path.stops(t).windows(2).flat_map(|w| [w[0], (w[0] + w[1]) / 2.0]).chain([t[1]]).collect();
            let v: Vec<f64> = stops.iter().map(|&t| speed(t)).collect();
            let mut found = Vec::new();
            for i in 1..stops.len().saturating_sub(1) {
                if v[i] <= v[i - 1] && v[i] <= v[i + 1] && v[i] < 0.2 {
                    let (mut a, mut b) = (stops[i - 1], stops[i + 1]);
                    for _ in 0..80 {
                        let (c, d) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
                        if speed(c) < speed(d) { b = d } else { a = c }
                    }
                    let m = (a + b) / 2.0;
                    if speed(m) < 1e-4 {
                        found.push(m);
                    }
                }
            }
            found
        }
    }
}

/// Points along a stretch of a path that leave it by no more than `deflection` in the view.
pub fn draw(path: &Path, look: &Look, t: [f64; 2], deflection: f64) -> Vec<V2> {
    match look {
        Look::Straight { wave: None, .. } => t.map(|t| flat(path.at(t))).to_vec(),
        Look::Straight { .. } => (0..=14).map(|k| flat(path.at(if k == 14 { t[1] } else { t[0] + (t[1] - t[0]) * k as f64 / 14.0 }))).collect(),
        Look::Round { a, b, .. } => {
            let size = (norm2(*a).powi(2) + norm2(*b).powi(2)).max(1e-24);
            let size = ((size + (size * size - 4.0 * cross2(*a, *b).powi(2)).max(0.0).sqrt()) / 2.0).sqrt();
            let step = (2.0 * (1.0 - (deflection / size).min(0.5)).acos()).min(FRAC_PI_2 / 4.0);
            // An even number: the same arc drawn from the other end then has the same middle point.
            let n = 2 * ((t[1] - t[0]) / step / 2.0).ceil().max(1.0) as usize;
            let mut at: Vec<f64> = (0..=n).map(|k| if k == n { t[1] } else { t[0] + (t[1] - t[0]) * k as f64 / n as f64 }).collect();
            // The outermost points belong to it: the size of a view is measured there. Each with its mirror image in the
            // arc, which keeps the middle point.
            for q in 0..4 {
                let outermost = f64::atan2(b[q % 2], a[q % 2]) + if q < 2 { 0.0 } else { PI };
                if let Some(s) = within(outermost, t, 0.0) {
                    for s in [s, t[0] + t[1] - s] {
                        let i = at.partition_point(|&x| x < s);
                        if i > 0 && i < at.len() && s - at[i - 1] > 1e-6 && at[i] - s > 1e-6 {
                            at.insert(i, s);
                        }
                    }
                }
            }
            at.into_iter().map(|t| flat(path.at(t))).collect()
        }
        Look::Free => {
            let stops = path.stops(t);
            let mut out = vec![flat(path.at(t[0]))];
            for w in stops.windows(2) {
                refine(path, (w[0], flat(path.at(w[0]))), (w[1], flat(path.at(w[1]))), deflection, 0, &mut out);
            }
            out
        }
    }
}

fn refine(path: &Path, from: (f64, V2), to: (f64, V2), deflection: f64, depth: usize, out: &mut Vec<V2>) {
    let at = |k: f64| flat(path.at(from.0 + (to.0 - from.0) * k));
    let d = sub2(to.1, from.1);
    let length = norm2(d);
    let off = |p: V2| if length > 1e-12 { cross2(d, sub2(p, from.1)).abs() / length } else { dist2(p, from.1) };
    let mid = at(0.5);
    if depth < 12 && off(at(0.25)).max(off(mid)).max(off(at(0.75))) > deflection {
        let m = ((from.0 + to.0) / 2.0, mid);
        refine(path, from, m, deflection, depth + 1, out);
        refine(path, m, to, deflection, depth + 1, out);
    } else {
        out.push(to.1);
    }
}

/// The places in `range` where `dot(way, path - from)` is zero.
pub fn meets_plane(path: &Path, way: V3, from: V3, range: [f64; 2]) -> Vec<f64> {
    match path {
        Path::Line { o, d } => {
            let slope = dot(way, *d);
            let t = dot(way, sub(from, *o)) / slope;
            if slope != 0.0 && t >= range[0] && t <= range[1] { vec![t] } else { Vec::new() }
        }
        Path::Round { c, a, b } => wave(dot(way, *a), dot(way, *b), dot(way, sub(from, *c)), range, 0.0),
        _ => {
            let at: Vec<f64> = path.stops(range).windows(2).flat_map(|w| [w[0], (w[0] + w[1]) / 2.0]).chain([range[1]]).collect();
            crossings(&at, |t| dot(way, sub(path.at(t), from)))
        }
    }
}

/// The parameter of a round path within `range` (with slack), if the angle lies there.
pub fn within(t: f64, range: [f64; 2], slack: f64) -> Option<f64> {
    let t = turn_after(t, range[0] - slack);
    (t <= range[1] + slack).then_some(t)
}
