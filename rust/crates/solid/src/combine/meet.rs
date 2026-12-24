//! The curves in which two surfaces meet, where school geometry names them: lines, circles and the other conics.
//! Everything else is left to `trace`.

use std::f64::consts::TAU;

use crate::border::iso_curve;
use crate::curve::Curve;
use crate::math::*;
use crate::surface::Surface;

pub enum Meet {
    /// Both are the same surface where the faces lie.
    Same,
    /// Whole curves, not yet cut to the faces.
    Curves(Vec<Curve>),
    /// A line or circle along which the surfaces only touch.
    Touching(Curve),
    /// The same, with the points where the curves cross each other.
    Crossing(Vec<Curve>, Vec<Vec3>),
    /// No formula; to be followed step by step.
    Unknown,
}

/// The part of space that matters: how near counts as the same, and where the faces are.
#[derive(Clone, Copy)]
pub struct Scope {
    pub middle: Vec3,
    pub size: f64,
    pub same: f64,
}

/// Directions whose angle has a smaller sine than this are parallel.
const PARALLEL: f64 = 1e-10;

/// Half of a surface of revolution cut open: a line or a circle in the plane of distance from the axis and height.
#[derive(Clone, Copy)]
enum Profile {
    Line { at: Vec2, dir: Vec2 },
    Round { at: Vec2, radius: f64 },
}

struct Turned {
    frame: Frame,
    profile: Profile,
}

/// Older programs write a cylinder, a cone, a ring or a ball as a line or a circle turned about an axis. Its proper name,
/// when it has one; as only places count here, it does not matter that the two count their parameters differently.
fn named(s: &Surface, scope: Scope) -> Option<Surface> {
    const FLAT: f64 = 1e-9;
    let Surface::Revolution { curve, frame } = s else { return None };
    match curve {
        Curve::Line { origin, dir } => {
            let (o, d) = (frame.local(*origin), frame.local_vector(unit(*dir)?));
            // The line has to lie in one plane with the axis.
            if (o[0] * d[1] - o[1] * d[0]).abs() > FLAT {
                return None;
            }
            let out = d[0].hypot(d[1]);
            if out < PARALLEL {
                let radius = o[0].hypot(o[1]);
                return (radius > FLAT).then_some(Surface::Cylinder { frame: *frame, radius });
            }
            if d[2].abs() < PARALLEL {
                return Some(Surface::Plane { frame: Frame { o: along(frame.o, frame.z, o[2]), ..*frame } });
            }
            // Where the line meets the axis is the tip. The line goes on beyond it, a cone does not: it opens to the side
            // where the faces are.
            let tip = o[2] - d[2] * (o[0] * d[0] + o[1] * d[1]) / (out * out);
            let angle = (out / d[2].abs()).atan();
            let side = if frame.local(scope.middle)[2] < tip { -1.0 } else { 1.0 };
            Some(Surface::Cone { frame: Frame { o: along(frame.o, frame.z, tip + side), ..*frame }, radius: angle.tan(), angle: angle * side })
        }
        Curve::Circle { frame: ring, radius } => {
            let (c, n) = (frame.local(ring.o), frame.local_vector(ring.z));
            let major = c[0].hypot(c[1]);
            if n[2].abs() > PARALLEL || (n[0] * c[0] + n[1] * c[1]).abs() > FLAT {
                return None;
            }
            let frame = Frame { o: along(frame.o, frame.z, c[2]), ..*frame };
            Some(if major < FLAT { Surface::Sphere { frame, radius: *radius } } else { Surface::Torus { frame, major, minor: *radius } })
        }
        _ => None,
    }
}

pub fn meet(a: &Surface, b: &Surface, scope: Scope) -> Meet {
    let (first, second) = (named(a, scope), named(b, scope));
    let (a, b) = (first.as_ref().unwrap_or(a), second.as_ref().unwrap_or(b));
    if let (Surface::Plane { frame: f }, Surface::Plane { frame: g }) = (a, b) {
        return planes(f, g, scope);
    }
    if let Some(found) = coaxial(a, b, scope) {
        return found;
    }
    match (a, b) {
        (Surface::Plane { frame }, other) | (other, Surface::Plane { frame }) => plane_with(frame, other, scope),
        (Surface::Cylinder { frame: f, radius: r }, Surface::Cylinder { frame: g, radius: s }) => cylinders((f, *r), (g, *s), scope),
        _ if a == b => Meet::Same,
        _ => Meet::Unknown,
    }
}

fn planes(f: &Frame, g: &Frame, scope: Scope) -> Meet {
    let dir = cross(f.z, g.z);
    let sine = norm(dir);
    let off = dot(sub(scope.middle, g.o), g.z) - dot(sub(scope.middle, f.o), f.z) * dot(f.z, g.z);
    if off.abs() + sine * scope.size < scope.same {
        return Meet::Same;
    }
    let Some(d) = unit(dir).filter(|_| sine > PARALLEL) else { return Meet::Curves(Vec::new()) };
    // The point of the line nearest to the middle, from the two distances there.
    let (da, db, c) = (dot(sub(scope.middle, f.o), f.z), dot(sub(scope.middle, g.o), g.z), dot(f.z, g.z));
    let det = sine * sine;
    let (x, y) = ((da - db * c) / det, (db - da * c) / det);
    Meet::Curves(vec![Curve::Line { origin: along(along(scope.middle, f.z, -x), g.z, -y), dir: d }])
}

/// The surface seen as turned about an axis. A plane and a ball take the axis that suits the other one.
fn turned(s: &Surface, other: &Surface) -> Option<Turned> {
    let own = |frame: &Frame, profile| Some(Turned { frame: *frame, profile });
    match s {
        Surface::Cylinder { frame, radius } => own(frame, Profile::Line { at: [*radius, 0.0], dir: [0.0, 1.0] }),
        Surface::Cone { frame, radius, angle } => own(frame, Profile::Line { at: [*radius, 0.0], dir: [angle.sin(), angle.cos()] }),
        Surface::Torus { frame, major, minor } => own(frame, Profile::Round { at: [*major, 0.0], radius: *minor }),
        Surface::Plane { frame } => {
            let axis = axis_of(other)?;
            let c = dot(axis.z, frame.z);
            let away = norm(cross(axis.z, frame.z));
            (away < PARALLEL).then(|| Turned { frame: axis, profile: Profile::Line { at: [0.0, dot(sub(frame.o, axis.o), frame.z) / c], dir: [1.0, 0.0] } })
        }
        Surface::Sphere { frame, radius } => {
            let axis = axis_of(other).unwrap_or(*frame);
            let q = axis.local(frame.o);
            (q[0].hypot(q[1]) < 1e-9).then_some(Turned { frame: axis, profile: Profile::Round { at: [0.0, q[2]], radius: *radius } })
        }
        _ => None,
    }
}

fn axis_of(s: &Surface) -> Option<Frame> {
    match s {
        Surface::Cylinder { frame, .. } | Surface::Cone { frame, .. } | Surface::Torus { frame, .. } | Surface::Sphere { frame, .. } => Some(*frame),
        _ => None,
    }
}

/// Two surfaces turned about one axis meet in circles round it.
fn coaxial(a: &Surface, b: &Surface, scope: Scope) -> Option<Meet> {
    let (a, b) = match (a, b) {
        // Any line through a ball's centre is an axis of it.
        (Surface::Sphere { frame: f, radius }, Surface::Plane { frame: g }) | (Surface::Plane { frame: g }, Surface::Sphere { frame: f, radius }) => {
            let axis = Frame { o: f.o, ..*g };
            let height = dot(sub(g.o, f.o), g.z);
            (Turned { frame: axis, profile: Profile::Round { at: [0.0; 2], radius: *radius } }, Turned { frame: axis, profile: Profile::Line { at: [0.0, height], dir: [1.0, 0.0] } })
        }
        (Surface::Sphere { frame: f, radius: r }, Surface::Sphere { frame: g, radius: s }) => {
            let apart = sub(g.o, f.o);
            let axis = Frame::new(f.o, if norm(apart) < scope.same { f.z } else { apart }, None);
            let own = |at: f64, radius: f64| Turned { frame: axis, profile: Profile::Round { at: [0.0, at], radius } };
            (own(0.0, *r), own(if norm(apart) < scope.same { 0.0 } else { norm(apart) }, *s))
        }
        _ => (turned(a, b)?, turned(b, a)?),
    };
    let (f, g) = (a.frame, b.frame);
    let shift = f.local(g.o);
    let slant = norm(cross(f.z, g.z));
    if shift[0].hypot(shift[1]) + slant * scope.size > 1e-8 || slant > 1e-9 {
        return None;
    }
    // The second profile as the first axis measures heights.
    let up = dot(f.z, g.z).signum();
    let lift = |p: Vec2| [p[0], p[1] * up + shift[2]];
    let second = match b.profile {
        Profile::Line { at, dir } => Profile::Line { at: lift(at), dir: [dir[0], dir[1] * up] },
        Profile::Round { at, radius } => Profile::Round { at: lift(at), radius },
    };
    let (points, touching) = match profiles(a.profile, second, scope) {
        Profiles::Same => return Some(Meet::Same),
        Profiles::Points(p) => (p, false),
        Profiles::Touching(p) => (vec![p], true),
    };
    let circle = |p: Vec2| Curve::Circle { frame: Frame { o: along(f.o, f.z, p[1]), y: cross(f.z, f.x), ..f }, radius: p[0] };
    let mut circles: Vec<Curve> = points.into_iter().filter(|p| p[0] > scope.same).map(circle).collect();
    Some(if touching && circles.len() == 1 { Meet::Touching(circles.remove(0)) } else { Meet::Curves(circles) })
}

enum Profiles {
    Same,
    Points(Vec<Vec2>),
    Touching(Vec2),
}

/// Where two profiles cross.
fn profiles(a: Profile, b: Profile, scope: Scope) -> Profiles {
    let less = |p: Vec2, q: Vec2| [p[0] - q[0], p[1] - q[1]];
    let turn = |p: Vec2, q: Vec2| p[0] * q[1] - p[1] * q[0];
    let on = |p: Vec2, d: Vec2, t: f64| [p[0] + d[0] * t, p[1] + d[1] * t];
    match (a, b) {
        (Profile::Line { at: p, dir: d }, Profile::Line { at: q, dir: e }) => {
            let sine = turn(d, e);
            let off = turn(less(q, p), d).abs();
            if sine.abs() * scope.size + off < scope.same {
                return Profiles::Same;
            }
            Profiles::Points(if sine.abs() < PARALLEL { Vec::new() } else { vec![on(p, d, turn(less(q, p), e) / sine)] })
        }
        (Profile::Line { at: p, dir: d }, Profile::Round { at: c, radius }) | (Profile::Round { at: c, radius }, Profile::Line { at: p, dir: d }) => {
            let foot = on(p, d, (c[0] - p[0]) * d[0] + (c[1] - p[1]) * d[1]);
            let off = turn(less(c, p), d);
            let half = radius * radius - off * off;
            if (radius - off.abs()).abs() < scope.same * 0.1 {
                return Profiles::Touching(foot);
            }
            Profiles::Points(if half < 0.0 { Vec::new() } else { [half.sqrt(), -half.sqrt()].map(|t| on(foot, d, t)).to_vec() })
        }
        (Profile::Round { at: p, radius: r }, Profile::Round { at: q, radius: s }) => {
            let d = less(q, p);
            let apart = d[0].hypot(d[1]);
            if apart + (r - s).abs() < scope.same {
                return Profiles::Same;
            }
            let k = (r * r - s * s + apart * apart) / (2.0 * apart);
            if (apart - r - s).abs() < scope.same * 0.1 || (apart - (r - s).abs()).abs() < scope.same * 0.1 {
                return Profiles::Touching(on(p, d, k / apart));
            }
            if apart > r + s || apart < (r - s).abs() {
                return Profiles::Points(Vec::new());
            }
            let h = (r * r - k * k).max(0.0).sqrt();
            let d = [d[0] / apart, d[1] / apart];
            let foot = on(p, d, k);
            Profiles::Points([h, -h].map(|h| on(foot, [-d[1], d[0]], h)).to_vec())
        }
    }
}

fn plane_with(plane: &Frame, other: &Surface, scope: Scope) -> Meet {
    let n = plane.z;
    match other {
        Surface::Cylinder { frame, radius } => {
            let c = dot(n, frame.z);
            let height = dot(sub(plane.o, frame.o), n);
            if c.abs() * scope.size < scope.same * 1e-3 || c.abs() < PARALLEL {
                // Along the axis: two lines at equal distance from it. The plane's distance is taken where the faces are.
                let middle = along(frame.o, frame.z, dot(sub(scope.middle, frame.o), frame.z));
                let off = dot(sub(plane.o, middle), n);
                if (radius - off.abs()).abs() < scope.same {
                    return Meet::Touching(Curve::Line { origin: along(middle, n, radius * off.signum()), dir: frame.z });
                }
                return Meet::Curves(chord(frame, n, off, *radius, scope).map_or_else(Vec::new, |p| p.map(|origin| Curve::Line { origin, dir: frame.z }).to_vec()));
            }
            let Some(across) = unit(cross(frame.z, n)) else { return Meet::Unknown };
            let Some(long) = unit(cross(n, across)) else { return Meet::Unknown };
            let o = along(frame.o, frame.z, height / c);
            Meet::Curves(vec![Curve::Ellipse { frame: Frame { o, x: long, y: cross(n, long), z: n }, major: radius / c.abs(), minor: *radius }])
        }
        Surface::Cone { frame, radius, angle } => cone(plane, frame, *radius, *angle, scope),
        Surface::Torus { frame, major, minor } => {
            let through = dot(sub(plane.o, frame.o), n).abs() < 1e-9 && dot(n, frame.z).abs() < PARALLEL;
            let Some(x) = unit(cross(frame.z, n)).filter(|_| through) else { return Meet::Unknown };
            let ring = |x: Vec3| Curve::Circle { frame: Frame { o: along(frame.o, x, *major), x, y: cross(n, x), z: n }, radius: *minor };
            Meet::Curves(vec![ring(x), ring(mul(x, -1.0))])
        }
        Surface::Extrusion { curve, dir } => {
            let c = dot(n, *dir);
            if (c.abs() - 1.0).abs() < 1e-15 {
                let at = dot(sub(plane.o, curve.point(curve_start(curve))), n) / c;
                let flat = [0.1, 0.35, 0.6, 0.85].iter().all(|&k| dot(sub(curve.point(within(curve, k)), curve.point(curve_start(curve))), n).abs() < 1e-9);
                return if flat { Meet::Curves(vec![iso_curve(other, 1, at)]) } else { Meet::Unknown };
            }
            Meet::Unknown
        }
        Surface::Revolution { curve, frame } => {
            let c = dot(n, frame.z);
            if (c.abs() - 1.0).abs() < 1e-15 {
                return Meet::Unknown;
            }
            // Through the axis: the curve itself, turned into the plane, if it lies in a plane with the axis.
            let through = c.abs() < PARALLEL && dot(sub(plane.o, frame.o), n).abs() < 1e-9;
            let angles: Vec<f64> = [0.1, 0.35, 0.6, 0.85].iter().map(|&k| frame.local(curve.point(within(curve, k)))).filter(|q| q[0].hypot(q[1]) > 1e-6).map(|q| q[1].atan2(q[0])).collect();
            let Some(&first) = angles.first().filter(|_| through) else { return Meet::Unknown };
            if angles.iter().any(|a| (close_to(*a, first, TAU) - first).abs() > 1e-9) {
                return Meet::Unknown;
            }
            let x = frame.local_vector(cross(frame.z, n));
            let to = x[1].atan2(x[0]);
            Meet::Curves([to, to + TAU / 2.0].map(|t| iso_curve(other, 0, one_turn(t - first))).to_vec())
        }
        _ => Meet::Unknown,
    }
}

fn curve_start(curve: &Curve) -> f64 {
    within(curve, 0.0)
}

/// A parameter some way along the curve.
fn within(curve: &Curve, k: f64) -> f64 {
    let [a, b] = curve.domain();
    if a.is_finite() && b.is_finite() { a + (b - a) * k } else { k * 10.0 }
}

/// Two points of a cylinder's circle at distance `off` from its axis along `n`; `None` when the line passes it by or
/// merely touches it.
fn chord(frame: &Frame, n: Vec3, off: f64, radius: f64, scope: Scope) -> Option<[Vec3; 2]> {
    if radius - off.abs() < scope.same {
        return None;
    }
    let half = ((radius - off) * (radius + off)).sqrt();
    let side = unit(cross(frame.z, n))?;
    let foot = along(frame.o, n, off);
    Some([along(foot, side, -half), along(foot, side, half)])
}

fn cone(plane: &Frame, frame: &Frame, radius: f64, angle: f64, scope: Scope) -> Meet {
    // Seen from the tip, with the axis pointing into the cone.
    let k = angle.tan().abs();
    let w = if angle > 0.0 { frame.z } else { mul(frame.z, -1.0) };
    let tip = along(frame.o, w, -radius / k);
    let n = plane.z;
    let c = dot(n, w);
    let across = along(n, w, -c);
    let s = norm(across);
    let Some(e1) = unit(across).filter(|_| s > PARALLEL) else { return Meet::Unknown };
    let e2 = cross(w, e1);
    let d = dot(sub(plane.o, tip), n);
    let on = |x: f64, h: f64| along(along(tip, e1, x), w, h);
    let steep = s * k;
    if d.abs() < scope.same.max(1e-9) {
        let cosine = -c / steep;
        if cosine.abs() > 1.0 - 1e-12 {
            return Meet::Curves(Vec::new());
        }
        let sine = (1.0 - cosine * cosine).sqrt();
        let line = |sine: f64| unit(add(w, add(mul(e1, k * cosine), mul(e2, k * sine)))).map(|dir| Curve::Line { origin: tip, dir });
        return Meet::Curves([line(sine), line(-sine)].into_iter().flatten().collect());
    }
    if (c.abs() - steep).abs() < 1e-9 {
        // One vertex; the curve opens along a line of the cone.
        let h = d / (2.0 * c);
        if h <= 0.0 {
            return Meet::Curves(Vec::new());
        }
        let x = h * k * c.signum();
        let Some(m) = unit(cross(n, e2)) else { return Meet::Unknown };
        let m = if dot(m, w) > 0.0 { m } else { mul(m, -1.0) };
        let focal = (k * k * h * dot(m, w) - x * dot(m, e1)) / 2.0;
        return Meet::Curves(vec![Curve::Parabola { frame: Frame { o: on(x, h), x: m, y: e2, z: cross(m, e2) }, focal }]);
    }
    let (h1, h2) = (d / (c + steep), d / (c - steep));
    let (p1, p2) = (on(h1 * k, h1), on(-h2 * k, h2));
    let middle = mul(add(p1, p2), 0.5);
    let (major, minor) = (dist(p1, p2) / 2.0, k * (h1 * h2).abs().sqrt());
    let near = if h1 > 0.0 { p1 } else { p2 };
    let Some(x) = unit(sub(near, middle)) else { return Meet::Unknown };
    let made = Frame { o: middle, x, y: e2, z: cross(x, e2) };
    if h1 * h2 < 0.0 {
        return Meet::Curves(vec![Curve::Hyperbola { frame: made, major, minor }]);
    }
    if h1 < 0.0 {
        return Meet::Curves(Vec::new());
    }
    // The minor axis can only seem the longer one through rounding, on a nearly square cut.
    Meet::Curves(vec![Curve::Ellipse { frame: made, major: major.max(minor), minor }])
}

fn cylinders((f, r): (&Frame, f64), (g, s): (&Frame, f64), scope: Scope) -> Meet {
    let apart = sub(g.o, f.o);
    let side = cross(f.z, g.z);
    let sine = norm(side);
    if sine < 1e-9 {
        // Side by side: seen along the axes two circles.
        let across = along(apart, f.z, -dot(apart, f.z));
        let d = norm(across);
        if d + (r - s).abs() + sine * scope.size < scope.same {
            return Meet::Same;
        }
        let Some(x) = unit(across) else { return Meet::Unknown };
        if (d - r - s).abs() < scope.same || (d - (r - s).abs()).abs() < scope.same {
            let k = if d > r.max(s) || r > s { r } else { -r };
            return Meet::Touching(Curve::Line { origin: along(f.o, x, k), dir: f.z });
        }
        if d >= r + s || d <= (r - s).abs() {
            return Meet::Curves(Vec::new());
        }
        let k = (r * r - s * s + d * d) / (2.0 * d);
        let h = (r * r - k * k).max(0.0).sqrt();
        let y = cross(f.z, x);
        return Meet::Curves([h, -h].map(|h| Curve::Line { origin: along(along(f.o, x, k), y, h), dir: f.z }).to_vec());
    }
    let Some(n) = unit(side) else { return Meet::Unknown };
    if dot(apart, n).abs() > 1e-9 || (r - s).abs() > 1e-9 {
        return Meet::Unknown;
    }
    // Equal pipes whose axes cross: two ellipses in the planes that halve the angles between the axes.
    let t = dot(cross(apart, g.z), n) / sine;
    let o = along(f.o, f.z, t);
    let c = dot(f.z, g.z);
    let made = |x: Vec3, half: f64| unit(x).map(|x| Curve::Ellipse { frame: Frame { o, x, y: n, z: cross(x, n) }, major: r / half, minor: r });
    let ellipses = [made(add(f.z, g.z), ((1.0 - c) / 2.0).sqrt()), made(sub(f.z, g.z), ((1.0 + c) / 2.0).sqrt())];
    Meet::Crossing(ellipses.into_iter().flatten().collect(), vec![along(o, n, r), along(o, n, -r)])
}
