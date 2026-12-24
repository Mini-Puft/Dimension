//! Curves and surfaces of an IGES file, moved to their place.

use std::collections::BTreeMap;
use std::f64::consts::TAU;

use crate::curve::Curve;
use crate::file::{Entity, File, Id};
use crate::maths::*;
use crate::spline::{MAX_DEGREE, Patch, Pole, Spline, pole};
use crate::surface::{Surface, turning};

/// Entities that name each other deeper than this name themselves.
pub const DEEPEST: usize = 24;

/// A curve drawn in the parameters of a surface is followed this closely in space, in millimetres.
const FOLLOWED: f64 = 1e-6;

pub struct Geometry<'a> {
    pub file: &'a File,
    /// Kinds of entities met that this reader does not know, and how often.
    pub unknown: BTreeMap<i64, usize>,
}

impl<'a> Geometry<'a> {
    pub fn new(file: &'a File) -> Self {
        Geometry { file, unknown: BTreeMap::new() }
    }

    pub fn entity(&self, id: Id) -> Option<&'a Entity> {
        self.file.get(id)
    }

    /// Where the matrix with the given number takes things. Matrices may themselves be moved by others.
    fn matrix(&self, id: Id, depth: usize) -> Option<Move> {
        if id == 0 {
            return Some(Move::NONE);
        }
        let e = self.file.get(id).filter(|e| e.kind == 124 && depth < DEEPEST)?;
        let n = e.numbers::<12>(0)?;
        let own = Move { rows: [[n[0], n[1], n[2]], [n[4], n[5], n[6]], [n[8], n[9], n[10]]], shift: [n[3], n[7], n[11]] };
        Some(self.matrix(e.matrix, depth + 1)?.after(&own))
    }

    /// The movement for what an entity holds, when the entity itself is moved by `by`.
    pub fn within(&self, e: &Entity, by: &Move) -> Option<Move> {
        Some(by.after(&self.matrix(e.matrix, 0)?))
    }

    fn not_known<T>(&mut self, e: &Entity) -> Option<T> {
        *self.unknown.entry(e.kind).or_default() += 1;
        None
    }

    pub fn position(&self, id: Id, by: &Move) -> Option<V3> {
        let e = self.entity(id).filter(|e| e.kind == 116)?;
        Some(self.within(e, by)?.point(e.numbers::<3>(0)?))
    }

    fn direction(&self, id: Id, by: &Move) -> Option<V3> {
        let e = self.entity(id).filter(|e| e.kind == 123)?;
        Some(self.within(e, by)?.vector(e.numbers::<3>(0)?))
    }

    /// The curves an entity stands for; a composite one gives several, in walking order.
    pub fn curves(&mut self, id: Id, by: &Move, depth: usize) -> Option<Vec<Curve>> {
        let e = self.entity(id).filter(|_| depth < DEEPEST)?;
        let by = self.within(e, by)?;
        if e.kind == 102 {
            let mut all = Vec::new();
            for part in e.ids(1, e.count(0, 1)?) {
                let part = part?;
                // Points may stand between the curves to name the joints.
                if self.entity(part).is_some_and(|e| matches!(e.kind, 116 | 132)) {
                    continue;
                }
                all.extend(self.curves(part, &by, depth + 1)?);
            }
            return (!all.is_empty()).then_some(all);
        }
        let curve = match e.kind {
            100 => arc(e)?,
            104 => conic(e)?,
            106 => Curve::Spline(Spline::broken_line(&copious(e)?)?),
            110 => {
                let n = e.numbers::<6>(0)?;
                Curve::Line { from: [n[0], n[1], n[2]], to: [n[3], n[4], n[5]] }
            }
            112 => parametric(e)?,
            126 => Curve::Spline(spline_curve(e)?),
            142 => return self.curves(e.id(3)?, &by, depth + 1),
            _ => return self.not_known(e),
        };
        Some(vec![curve.moved(&by)?])
    }

    /// One curve for an entity that is to be a single one: the pieces of a composite are joined.
    fn curve(&mut self, id: Id, by: &Move, depth: usize) -> Option<Curve> {
        let mut all = self.curves(id, by, depth)?;
        if all.len() == 1 {
            return all.pop();
        }
        let splines: Vec<Spline> = all.iter().map(Curve::as_spline).collect::<Option<_>>()?;
        Some(Curve::Spline(Spline::joined(&splines)?))
    }

    pub fn surface(&mut self, id: Id, by: &Move, depth: usize) -> Option<Surface> {
        let e = self.entity(id).filter(|_| depth < DEEPEST)?;
        let by = self.within(e, by)?;
        // What the analytic surfaces are placed by: a point, an axis, a direction for where the angle begins.
        let placed = |g: &Self, axis: usize, start: usize| {
            let x = if e.form == 1 { Some(g.direction(e.id(start)?, &Move::NONE)?) } else { None };
            Frame::new(g.position(e.id(0)?, &Move::NONE)?, g.direction(e.id(axis)?, &Move::NONE)?, x)
        };
        let size = |i: usize| e.number(i).filter(|r| *r > 0.0);
        let surface = match e.kind {
            108 => {
                let [a, b, c, d] = e.numbers::<4>(0)?;
                let n = [a, b, c];
                // It begins where the plane meets the axis it is most square to; so does OpenCascade's.
                let axis = (0..3).max_by(|&i, &j| n[i].abs().total_cmp(&n[j].abs()))?;
                let mut o = [0.0; 3];
                o[axis] = d / n[axis];
                Surface::Plane { frame: Frame::new(o, n, None).filter(|f| f.o[axis].is_finite())? }
            }
            114 => Surface::Free(parametric_patch(e)?),
            118 => {
                let (a, b) = (self.curve(e.id(0)?, &Move::NONE, depth + 1)?.as_spline()?, self.curve(e.id(1)?, &Move::NONE, depth + 1)?.as_spline()?);
                let b = if e.whole(2)? == 1 { b.reversed() } else { b };
                Surface::Free(Patch::ruled(&a, &b)?)
            }
            120 => {
                let Curve::Line { from, to } = self.curve(e.id(0)?, &Move::NONE, depth + 1)? else { return None };
                let [start, end] = e.numbers::<2>(2)?;
                let curve = self.curve(e.id(1)?, &Move::NONE, depth + 1)?;
                // IGES names the curve before the angle, STEP the other way round. So that the normal stays on the same
                // side, the angle is counted backwards from where the turn ends.
                let frame = Frame::new(from, sub(from, to), None)?;
                let angle = end - start;
                let angle = if angle > TAU - 1e-6 { TAU } else { angle };
                let curve = on_one_side(curve, &frame)?;
                Surface::Turned { curve: curve.moved(&turning(&frame, -end))?, frame, angle: (angle > 1e-9).then_some(angle)? }
            }
            122 => {
                let curve = self.curve(e.id(0)?, &Move::NONE, depth + 1)?;
                let way = sub(e.numbers::<3>(1)?, curve.ends()[0]);
                Surface::Swept { curve, way: (norm(way) > 1e-9).then_some(way)? }
            }
            128 => Surface::Free(spline_patch(e)?),
            140 => {
                let base = self.surface(e.id(4)?, &Move::NONE, depth + 1)?;
                let Some(moved) = offset(&base, e.numbers::<3>(0)?, e.number(3)?) else { return self.not_known(e) };
                moved
            }
            190 => Surface::Plane { frame: placed(self, 1, 2)? },
            192 => Surface::Cylinder { frame: placed(self, 1, 3)?, radius: size(2)? },
            194 => Surface::Cone { frame: placed(self, 1, 4)?, radius: e.number(2).filter(|r| *r >= 0.0)?, angle: size(3).filter(|a| *a < 90.0)?.to_radians() },
            196 => {
                // A ball needs no axis; one is only named to say where the angles begin.
                let frame = if e.form == 1 { placed(self, 2, 3)? } else { Frame::new(self.position(e.id(0)?, &Move::NONE)?, [0.0, 0.0, 1.0], Some([1.0, 0.0, 0.0]))? };
                Surface::Sphere { frame, radius: size(1)? }
            }
            198 => Surface::Torus { frame: placed(self, 1, 4)?, major: size(2)?, minor: size(3)? },
            _ => return self.not_known(e),
        };
        surface.moved(&by)
    }

    /// The curves in space of curves that are only drawn in the parameters of a surface.
    pub fn drawn_on(&mut self, surface: Id, curves: Id, by: &Move) -> Option<Vec<Curve>> {
        let e = self.entity(surface)?;
        // The parameters are in units of the file, so the surface is taken as it is written and moved afterwards.
        let at_home = self.surface(surface, &Move::NONE, 0)?;
        let end = if e.kind == 120 { e.number(3)? } else { 0.0 };
        if e.kind == 108 || (e.kind == 190 && e.form == 0) {
            return None;
        }
        let point = |uv: V3| {
            let [u, v, _] = uv;
            by.point(match &at_home {
                // The angle comes second and runs the other way, see above.
                Surface::Turned { .. } => at_home.point([end - v, u]),
                Surface::Cylinder { .. } | Surface::Cone { .. } => at_home.point([u.to_radians(), v]),
                Surface::Sphere { .. } | Surface::Torus { .. } => at_home.point([u.to_radians(), v.to_radians()]),
                // Here the curve that is moved always counts from 0 to 1.
                Surface::Swept { curve, .. } => {
                    let [a, b] = curve.range();
                    at_home.point([a + (b - a) * u, v])
                }
                _ => at_home.point([u, v]),
            })
        };
        let flat = self.curves(curves, &Move::NONE, 0)?;
        flat.iter().map(|c| Curve::along_path(&c.stops(), FOLLOWED, &|t| point(c.point(t)))).collect()
    }
}

/// A profile that a surface can be turned from. An arc whose circle goes round to the other side of the axis would name
/// each point of the surface twice once it stands for the whole circle, so it becomes a spline, which ends where it ends.
fn on_one_side(curve: Curve, axis: &Frame) -> Option<Curve> {
    let Curve::Round { frame, major, range, .. } = &curve else { return Some(curve) };
    let [x, y, _] = axis.local(frame.o);
    let part = range[1] - range[0] < TAU - 1e-9;
    if part && x.hypot(y) < *major { Some(Curve::Spline(curve.as_spline()?)) } else { Some(curve) }
}

fn arc(e: &Entity) -> Option<Curve> {
    let [z, cx, cy, ax, ay, bx, by] = e.numbers::<7>(0)?;
    let frame = Frame { o: [cx, cy, z], x: [1.0, 0.0, 0.0], y: [0.0, 1.0, 0.0] };
    let radius = (ax - cx).hypot(ay - cy);
    let angle = |x: f64, y: f64| (y - cy).atan2(x - cx).rem_euclid(TAU);
    // A chord without length to speak of is a whole turn.
    let whole = (ax - bx).hypot(ay - by) < radius * 1e-7;
    let range = turn_between(angle(ax, ay), angle(bx, by), whole);
    // The end has to lie on the circle too, or one of the numbers is wrong.
    let fits = ((bx - cx).hypot(by - cy) - radius).abs() < radius * 0.05;
    (radius > 0.0 && fits).then_some(Curve::Round { frame, major: radius, minor: radius, range })
}

fn turn_between(from: f64, to: f64, whole: bool) -> [f64; 2] {
    if whole {
        [from, from + TAU]
    } else if to > from {
        [from, to]
    } else {
        [from, to + TAU]
    }
}

/// `A x² + B x y + C y² + D x + E y + F = 0` between two points.
fn conic(e: &Entity) -> Option<Curve> {
    let [a, b, c, d, f, g, z, x1, y1, x2, y2] = e.numbers::<11>(0)?;
    let size = a.abs().max(b.abs()).max(c.abs());
    let theta = 0.5 * b.atan2(a - c);
    let (s, k) = theta.sin_cos();
    // The numbers of the conic in axes turned along its own.
    let (mut p, mut q) = (a * k * k + b * s * k + c * s * s, a * s * s - b * s * k + c * k * k);
    let (mut dx, mut dy) = (d * k + f * s, f * k - d * s);
    let mut x = [k, s, 0.0];
    // Along x is to be the longer half axis, or the open side of a parabola; that one has the smaller number.
    if p.abs() > q.abs() {
        (p, q, dx, dy, x) = (q, p, dy, -dx, [-s, k, 0.0]);
    }
    if x[0] < -1e-9 || (x[0] < 1e-9 && x[1] < 0.0) {
        (dx, dy, x) = (-dx, -dy, mul(x, -1.0));
    }
    if size == 0.0 || q == 0.0 {
        return None;
    }
    let y = [-x[1], x[0], 0.0];
    let place = |u: f64, v: f64| [x[0] * u + y[0] * v, x[1] * u + y[1] * v, z];
    let (start, end) = ([x1, y1, z], [x2, y2, z]);
    if p.abs() < q.abs() * 1e-9 {
        // q v² + dx u + dy v + g = 0
        let v0 = -dy / (2.0 * q);
        let u0 = (q * v0 * v0 - g) / dx;
        let four = -dx / q;
        let sign = four.signum();
        let frame = Frame { o: place(u0, v0), x: mul(x, sign), y: mul(y, sign) };
        if !four.is_finite() || !u0.is_finite() || four == 0.0 {
            return None;
        }
        let (frame, range) = rising(frame, frame.local(start)[1], frame.local(end)[1])?;
        return Some(Curve::Parabola { frame, focal: four.abs() / 4.0, range });
    }
    let (u0, v0) = (-dx / (2.0 * p), -dy / (2.0 * q));
    let rest = p * u0 * u0 + q * v0 * v0 - g;
    let (along_x, along_y) = (rest / p, rest / q);
    let mut frame = Frame { o: place(u0, v0), x, y };
    if along_x > 0.0 && along_y > 0.0 {
        let (major, minor) = (along_x.sqrt(), along_y.sqrt());
        let angle = |at: V3| (frame.local(at)[1] / minor).atan2(frame.local(at)[0] / major).rem_euclid(TAU);
        let range = turn_between(angle(start), angle(end), dist(start, end) < major * 1e-7);
        return Some(Curve::Round { frame, major, minor, range });
    }
    if along_x * along_y >= 0.0 {
        return None;
    }
    let (major, minor) = (along_x.abs().sqrt(), along_y.abs().sqrt());
    let (major, minor) = if along_x > 0.0 {
        (major, minor)
    } else {
        frame = Frame { x: y, y: mul(x, -1.0), ..frame };
        (minor, major)
    };
    if frame.local(start)[0] < 0.0 {
        frame = Frame { x: mul(frame.x, -1.0), y: mul(frame.y, -1.0), ..frame };
    }
    let at = |p: V3| (frame.local(p)[1] / minor).asinh();
    let (frame, range) = rising(frame, at(start), at(end))?;
    Some(Curve::Hyperbola { frame, major, minor, range })
}

/// Turns the frame of an open conic over where the curve would run against its parameter.
fn rising(frame: Frame, from: f64, to: f64) -> Option<(Frame, [f64; 2])> {
    if from == to || !(to - from).is_finite() {
        return None;
    }
    Some(if from < to { (frame, [from, to]) } else { (Frame { y: mul(frame.y, -1.0), ..frame }, [-from, -to]) })
}

/// Points in a row: pairs at one height, triples, or triples with a direction each.
fn copious(e: &Entity) -> Option<Vec<V3>> {
    let (from, each) = match e.whole(0)? {
        1 => (3, 2),
        2 => (2, 3),
        3 => (2, 6),
        _ => return None,
    };
    let height = if each == 2 { e.number(2)? } else { 0.0 };
    let mut points: Vec<V3> = Vec::new();
    for i in 0..e.count(1, each)? {
        let at = from + i * each;
        let p = [e.number(at)?, e.number(at + 1)?, if each == 2 { height } else { e.number(at + 2)? }];
        // A point named twice would be a piece without length.
        if points.last().is_none_or(|&q| dist(p, q) > 1e-9) {
            points.push(p);
        }
    }
    Some(points)
}

/// The poles of the cubic `c0 + c1 s + c2 s² + c3 s³` for s from 0 to `h`.
fn cubic_poles(c: [f64; 4], h: f64) -> [f64; 4] {
    let [a, b, c, d] = [c[0], c[1] * h, c[2] * h * h, c[3] * h * h * h];
    [a, a + b / 3.0, a + (2.0 * b + c) / 3.0, a + b + c + d]
}

/// Cubic pieces given by their coefficients.
fn parametric(e: &Entity) -> Option<Curve> {
    let count = e.count(3, 13)?;
    let stops: Vec<f64> = (4..=4 + count).map(|i| e.number(i)).collect::<Option<_>>()?;
    let mut pieces: Vec<Vec<Pole>> = Vec::with_capacity(count);
    for (i, w) in stops.windows(2).enumerate() {
        let n = e.numbers::<12>(5 + count + 12 * i)?;
        let axis = |k: usize| cubic_poles([n[4 * k], n[4 * k + 1], n[4 * k + 2], n[4 * k + 3]], w[1] - w[0]);
        let (x, y, z) = (axis(0), axis(1), axis(2));
        pieces.push((0..4).map(|j| pole([x[j], y[j], z[j]], 1.0)).collect());
    }
    Some(Curve::Spline(Spline::from_pieces(3, &stops, &pieces)?.eased()))
}

/// A grid of bicubic pieces given by their coefficients.
fn parametric_patch(e: &Entity) -> Option<Patch> {
    let (m, n) = (e.count(2, 1)?, e.count(3, 1)?);
    let row = |from: usize, count: usize| (from..=from + count).map(|i| e.number(i)).collect::<Option<Vec<f64>>>();
    let (us, vs) = (row(4, m)?, row(5 + m, n)?);
    let first = 6 + m + n;
    if m.checked_mul(n)?.checked_mul(48)? > e.values.len() {
        return None;
    }
    let width = 3 * n + 1;
    let mut poles = vec![[0.0, 0.0, 0.0, 1.0]; (3 * m + 1) * width];
    for i in 0..m {
        for j in 0..n {
            // Each row of pieces is followed by one more that carries no meaning.
            let at = first + 48 * (i * (n + 1) + j);
            for axis in 0..3 {
                let c = e.numbers::<16>(at + 16 * axis)?;
                let along_u: Vec<[f64; 4]> = (0..4).map(|t| cubic_poles([c[4 * t], c[4 * t + 1], c[4 * t + 2], c[4 * t + 3]], us[i + 1] - us[i])).collect();
                for a in 0..4 {
                    let both = cubic_poles([along_u[0][a], along_u[1][a], along_u[2][a], along_u[3][a]], vs[j + 1] - vs[j]);
                    for (b, value) in both.into_iter().enumerate() {
                        let pole = &mut poles[(3 * i + a) * width + 3 * j + b];
                        pole[axis] = value;
                    }
                }
            }
        }
    }
    let knots = |stops: &[f64]| -> Vec<f64> {
        let ends = [stops[0], stops[stops.len() - 1]];
        std::iter::once(ends[0]).chain(stops.iter().flat_map(|&t| [t; 3])).chain([ends[1]]).collect()
    };
    Patch::new([3, 3], [knots(&us), knots(&vs)], poles)
}

/// The degree at a place of a record, if it is one that can be worked with.
fn degree(e: &Entity, i: usize) -> Option<usize> {
    usize::try_from(e.whole(i)?).ok().filter(|m| (1..=MAX_DEGREE).contains(m))
}

fn spline_curve(e: &Entity) -> Option<Spline> {
    let (poles, m) = (e.count(0, 4)? + 1, degree(e, 1)?);
    let row = |from: usize, count: usize| (from..from + count).map(|i| e.number(i)).collect::<Option<Vec<f64>>>();
    let knots = poles + m + 1;
    let (flat, weights) = (row(6, knots)?, row(6 + knots, poles)?);
    let at = 6 + knots + poles;
    let made: Vec<Pole> = weights.iter().enumerate().map(|(i, &w)| Some(pole(e.numbers::<3>(at + 3 * i)?, w))).collect::<Option<_>>()?;
    let whole = Spline::new(m, flat, made)?;
    // Only the part between the two last numbers counts.
    let Some([from, to]) = e.numbers::<2>(at + 3 * poles).filter(|r| r[1] > r[0]) else { return Some(whole) };
    Some(whole.cut(from, to).unwrap_or(whole))
}

fn spline_patch(e: &Entity) -> Option<Patch> {
    let (nu, nv) = (e.count(0, 4)? + 1, e.count(1, 4)? + 1);
    let (mu, mv) = (degree(e, 2)?, degree(e, 3)?);
    let count = nu.checked_mul(nv).filter(|c| *c <= e.values.len())?;
    let row = |from: usize, count: usize| (from..from + count).map(|i| e.number(i)).collect::<Option<Vec<f64>>>();
    let (ku, kv) = (nu + mu + 1, nv + mv + 1);
    let (flat_u, flat_v) = (row(9, ku)?, row(9 + ku, kv)?);
    let weights = row(9 + ku + kv, count)?;
    let at = 9 + ku + kv + count;
    let mut poles = Vec::with_capacity(count);
    for i in 0..nu {
        for j in 0..nv {
            // In the file u runs fastest.
            let k = j * nu + i;
            poles.push(pole(e.numbers::<3>(at + 3 * k)?, weights[k]));
        }
    }
    Patch::new([mu, mv], [flat_u, flat_v], poles)
}

/// A line or an arc shifted sideways within its plane, to the side where `side` points at its start.
fn beside(curve: &Curve, way: impl Fn(V3) -> V3, side: V3, by: f64) -> Option<Curve> {
    let [a, b] = curve.range();
    let start = curve.point(a);
    let out = |t: f64| {
        // Square to the curve and to the direction in which the surface goes on from there.
        let step = (b - a) * 1e-4;
        let along_curve = sub(curve.point(t + step), curve.point(t - step));
        unit(cross(along_curve, way(curve.point(t))))
    };
    let sign = if dot(out(a)?, side) < 0.0 { -1.0 } else { 1.0 };
    match curve {
        Curve::Line { from, to } => {
            let shift = mul(out(0.5)?, sign * by);
            Some(Curve::Line { from: add(*from, shift), to: add(*to, shift) })
        }
        Curve::Round { frame, major, minor, range } if major == minor => {
            let outwards = dot(sub(start, frame.o), out(a)?) * sign > 0.0;
            // Only where the arc lies in the plane it would be shifted in.
            let flat = dot(out(a)?, frame.z()).abs() < 1e-9;
            let radius = if outwards { major + by } else { major - by };
            (flat && radius > 0.0).then_some(Curve::Round { frame: *frame, major: radius, minor: radius, range: *range })
        }
        _ => None,
    }
}

/// The surface a distance off another one, where that is a surface of the same kind. The direction only tells the side.
fn offset(base: &Surface, side: V3, by: f64) -> Option<Surface> {
    if let Surface::Plane { frame } = base {
        let z = frame.z();
        let z = if dot(z, side) < 0.0 { mul(z, -1.0) } else { z };
        return Some(Surface::Plane { frame: Frame { o: along(frame.o, z, by), ..*frame } });
    }
    if let Surface::Turned { curve, frame, angle } = base {
        let curve = beside(curve, |p| cross(frame.z(), sub(p, frame.o)), side, by)?;
        return Some(Surface::Turned { curve, frame: *frame, angle: *angle });
    }
    if let Surface::Swept { curve, way } = base {
        return Some(Surface::Swept { curve: beside(curve, |_| *way, side, by)?, way: *way });
    }
    // The side is told where both parameters begin.
    let (frame, out) = match base {
        Surface::Cylinder { frame, .. } | Surface::Cone { frame, .. } | Surface::Sphere { frame, .. } | Surface::Torus { frame, .. } => (frame, dot(frame.x, side)),
        _ => return None,
    };
    let by = if out < 0.0 { -by } else { by };
    let grown = |r: f64| Some(r + by).filter(|r| *r > 0.0);
    Some(match base {
        Surface::Cylinder { radius, .. } => Surface::Cylinder { frame: *frame, radius: grown(*radius)? },
        Surface::Sphere { radius, .. } => Surface::Sphere { frame: *frame, radius: grown(*radius)? },
        Surface::Torus { major, minor, .. } => Surface::Torus { frame: *frame, major: *major, minor: grown(*minor)? },
        Surface::Cone { radius, angle, .. } => {
            let at = along(frame.o, frame.z(), -by * angle.sin());
            Surface::Cone { frame: Frame { o: at, ..*frame }, radius: Some(radius + by * angle.cos()).filter(|r| *r >= 0.0)?, angle: *angle }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::Value;

    fn entity(kind: i64, values: &[f64]) -> Entity {
        Entity { kind, values: values.iter().map(|&v| Value::Number(v)).collect(), ..Default::default() }
    }

    /// Every point of the curve must satisfy its equation, and the ends must be those that were asked for.
    fn check_conic(n: [f64; 11]) -> Curve {
        let c = conic(&entity(104, &n)).unwrap();
        for p in c.samples(3) {
            let off = n[0] * p[0] * p[0] + n[1] * p[0] * p[1] + n[2] * p[1] * p[1] + n[3] * p[0] + n[4] * p[1] + n[5];
            assert!(off.abs() < 1e-9 && p[2] == n[6], "{c:?} {off}");
        }
        assert!(dist(c.ends()[0], [n[7], n[8], n[6]]) < 1e-9 && dist(c.ends()[1], [n[9], n[10], n[6]]) < 1e-9, "{c:?}");
        c
    }

    #[test]
    fn conics_from_their_equations() {
        // x²/25 + y²/9 = 1 and the same standing up.
        let c = check_conic([1.0 / 25.0, 0.0, 1.0 / 9.0, 0.0, 0.0, -1.0, 2.0, 5.0, 0.0, 0.0, 3.0]);
        assert!(matches!(c, Curve::Round { major, minor, .. } if (major - 5.0).abs() < 1e-12 && (minor - 3.0).abs() < 1e-12));
        let c = check_conic([1.0 / 9.0, 0.0, 1.0 / 25.0, 0.0, 0.0, -1.0, 2.0, 3.0, 0.0, 0.0, 5.0]);
        assert!(matches!(c, Curve::Round { major, range, .. } if (major - 5.0).abs() < 1e-12 && (range[1] - range[0] - TAU / 4.0).abs() < 1e-9));
        // x² - y² = 1 to both sides, y² - x² = 1, and x y = 1.
        let h = 2.0_f64.sqrt();
        for (from, to) in [([h, 1.0], [1.0, 0.0]), ([1.0, 0.0], [h, 1.0]), ([-h, -1.0], [-1.0, 0.0])] {
            check_conic([1.0, 0.0, -1.0, 0.0, 0.0, -1.0, 0.0, from[0], from[1], to[0], to[1]]);
            check_conic([-1.0, 0.0, 1.0, 0.0, 0.0, -1.0, 0.0, from[1], from[0], to[1], to[0]]);
        }
        check_conic([0.0, 1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.5, 2.0, 4.0, 0.25]);
        // y = x² and x = -y², moved, both ways.
        check_conic([1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, -1.0, 1.0, 2.0, 4.0]);
        check_conic([1.0, 0.0, 0.0, 0.0, -1.0, 3.0, 0.0, 2.0, 7.0, -1.0, 4.0]);
        check_conic([0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, -1.0, 1.0, -4.0, -2.0]);
    }

    #[test]
    fn power_series_become_splines() {
        // x = s, y = s², z = s³ over 0 to 2, then on from there in a straight line.
        let mut n = vec![3.0, 1.0, 3.0, 2.0, 0.0, 2.0, 3.0];
        n.extend([0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        n.extend([2.0, 1.0, 0.0, 0.0, 4.0, 1.0, 0.0, 0.0, 8.0, 1.0, 0.0, 0.0]);
        n.extend([0.0; 12]);
        let c = parametric(&entity(112, &n)).unwrap();
        assert!(dist(c.point(1.5), [1.5, 2.25, 3.375]) < 1e-12 && dist(c.point(2.5), [2.5, 4.5, 8.5]) < 1e-12);
        assert_eq!(c.smooth_pieces().len(), 2);
    }

    #[test]
    fn a_patch_of_power_series() {
        // One piece: x = s, y = 2 t, z = s t² over 0..2 by 0..3; the pieces behind it are zeros.
        let mut n = vec![3.0, 1.0, 1.0, 1.0, 0.0, 2.0, 0.0, 3.0];
        let one = |i: usize, k: f64| (0..16).map(move |j| if j == i { k } else { 0.0 });
        n.extend(one(1, 1.0).chain(one(4, 2.0)).chain(one(9, 1.0)));
        n.extend([0.0; 48 * 3]);
        let p = parametric_patch(&entity(114, &n)).unwrap();
        assert!(dist(p.point([1.5, 2.0]), [1.5, 4.0, 6.0]) < 1e-12);
    }

    #[test]
    fn an_even_spline_stays_in_one_piece() {
        let mut n = vec![3.0, 1.0, 2.0, 2.0, 0.0, 1.0, 2.0];
        n.extend([0.0, 10.0, 0.0, 0.0, 0.0, 5.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        n.extend([10.0, 10.0, 0.0, 0.0, 5.0, 5.0, -3.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let c = parametric(&entity(112, &n)).unwrap();
        assert!(c.loose_places().is_empty(), "{c:?}");
        assert!(dist(c.point(0.5), [5.0, 2.5, 0.0]) < 1e-12 && dist(c.point(1.5), [15.0, 6.75, 0.0]) < 1e-12);
    }
}
