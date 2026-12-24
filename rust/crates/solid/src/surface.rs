//! Surfaces with the parameters OpenCascade gives them, so that u and v mean the same in both kernels.

use std::f64::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

use crate::curve::Curve;
use crate::math::*;
use crate::spline::SplineSurface;

/// Below this many millimetres a circle of the surface counts as shrunk to a point.
const POINTLIKE: f64 = 1e-6;

#[derive(Debug, Clone, PartialEq)]
pub enum Surface {
    Plane { frame: Frame },
    /// u round the axis, v along it.
    Cylinder { frame: Frame, radius: f64 },
    /// `radius` where the frame sits; v along the slanted line.
    Cone { frame: Frame, radius: f64, angle: f64 },
    /// v is the latitude.
    Sphere { frame: Frame, radius: f64 },
    Torus { frame: Frame, major: f64, minor: f64 },
    /// u along the curve, v along the unit vector `dir`.
    Extrusion { curve: Curve, dir: Vec3 },
    /// u round the axis `frame.z`, v along the curve.
    Revolution { curve: Curve, frame: Frame },
    Spline(Arc<SplineSurface>),
}

/// Where a surface shrinks to a point along one side of its parameter rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pole {
    /// The parameter that runs on the spot: 0 for u, 1 for v.
    pub free: usize,
    /// Whether a boundary with the material on its left runs along that side towards greater values.
    pub rising: bool,
}

/// A circle of a surface of revolution at one v: centre on the axis, radius, and the (unit) normal split into its part
/// away from the axis and its part along it.
pub struct Ring {
    pub centre: Vec3,
    pub radius: f64,
    pub out: f64,
    pub up: f64,
    /// Length of the surface's step along v.
    pub step: f64,
}

impl Surface {
    /// The point and the slopes along u and v.
    pub fn d1(&self, uv: Vec2) -> (Vec3, Vec3, Vec3) {
        let [u, v] = uv;
        // Every ring-shaped surface: out from the axis by `r`, up by `h`, with their slopes along v.
        let ring = |f: &Frame, r: f64, h: f64, dr: f64, dh: f64| {
            let (s, c) = u.sin_cos();
            (f.point([r * c, r * s, h]), f.vector([-r * s, r * c, 0.0]), f.vector([dr * c, dr * s, dh]))
        };
        match self {
            Surface::Plane { frame } => (frame.point([u, v, 0.0]), frame.x, frame.y),
            Surface::Cylinder { frame, radius } => ring(frame, *radius, v, 0.0, 1.0),
            Surface::Cone { frame, radius, angle } => {
                let (s, c) = angle.sin_cos();
                ring(frame, radius + v * s, v * c, s, c)
            }
            Surface::Sphere { frame, radius } => {
                let (s, c) = v.sin_cos();
                ring(frame, radius * c, radius * s, -radius * s, radius * c)
            }
            Surface::Torus { frame, major, minor } => {
                let (s, c) = v.sin_cos();
                ring(frame, major + minor * c, minor * s, -minor * s, minor * c)
            }
            Surface::Extrusion { curve, dir } => {
                let (p, d) = curve.d1(u);
                (along(p, *dir, v), d, *dir)
            }
            Surface::Revolution { curve, frame } => {
                let (p, d) = curve.d1(v);
                let (p, d) = (frame.local(p), frame.local_vector(d));
                let (s, c) = u.sin_cos();
                let turned = |q: Vec3| [q[0] * c - q[1] * s, q[0] * s + q[1] * c, q[2]];
                let q = turned(p);
                (frame.point(q), frame.vector([-q[1], q[0], 0.0]), frame.vector(turned(d)))
            }
            Surface::Spline(s) => s.d1(u, v),
        }
    }

    pub fn point(&self, uv: Vec2) -> Vec3 {
        crate::limit::check();
        self.d1(uv).0
    }

    /// The unit normal, `du` cross `dv`. At a pole it is taken a little way off.
    pub fn normal(&self, uv: Vec2) -> Vec3 {
        let at = |uv| {
            let (_, du, dv) = self.d1(uv);
            let n = cross(du, dv);
            (norm(n) > 1e-9 * (dot(du, du) + dot(dv, dv))).then(|| unit(n)).flatten()
        };
        let [[u0, u1], [v0, v1]] = self.domain();
        let inward = |x: f64, a: f64, b: f64| if a.is_finite() && b.is_finite() { x + ((a + b) / 2.0 - x) * 1e-4 } else { x + 1e-4 };
        at(uv).or_else(|| at([inward(uv[0], u0, u1), inward(uv[1], v0, v1)])).unwrap_or([0.0, 0.0, 1.0])
    }

    /// The distance after which u, and v, come round again.
    pub fn periods(&self) -> [Option<f64>; 2] {
        match self {
            Surface::Plane { .. } => [None, None],
            Surface::Cylinder { .. } | Surface::Cone { .. } | Surface::Sphere { .. } => [Some(TAU), None],
            Surface::Torus { .. } => [Some(TAU), Some(TAU)],
            Surface::Extrusion { curve, .. } => [curve.period(), None],
            Surface::Revolution { curve, .. } => [Some(TAU), curve.period()],
            Surface::Spline(s) => {
                let whole = |k: &crate::spline::Knots| k.domain()[1] - k.domain()[0];
                [s.closed[0].then(|| whole(&s.u)), s.closed[1].then(|| whole(&s.v))]
            }
        }
    }

    pub fn domain(&self) -> [[f64; 2]; 2] {
        const ALL: [f64; 2] = [f64::NEG_INFINITY, f64::INFINITY];
        match self {
            Surface::Plane { .. } => [ALL, ALL],
            Surface::Cylinder { .. } | Surface::Cone { .. } => [[0.0, TAU], ALL],
            Surface::Sphere { .. } => [[0.0, TAU], [-FRAC_PI_2, FRAC_PI_2]],
            Surface::Torus { .. } => [[0.0, TAU], [0.0, TAU]],
            Surface::Extrusion { curve, .. } => [curve.domain(), ALL],
            Surface::Revolution { curve, .. } => [[0.0, TAU], curve.domain()],
            Surface::Spline(s) => [s.u.domain(), s.v.domain()],
        }
    }

    /// Ends of the smooth pieces of the surface within a parameter range.
    pub fn stops(&self, along: usize, range: [f64; 2]) -> Vec<f64> {
        match (self, along) {
            (Surface::Spline(s), 0) => s.u.stops(range),
            (Surface::Spline(s), _) => s.v.stops(range),
            (Surface::Extrusion { curve, .. }, 0) | (Surface::Revolution { curve, .. }, 1) => curve.stops(range),
            _ => range.to_vec(),
        }
    }

    /// Whether the surface is shrunk to a point at `uv`.
    pub fn pole(&self, uv: Vec2) -> Option<Pole> {
        match self {
            Surface::Plane { .. } | Surface::Cylinder { .. } | Surface::Torus { .. } | Surface::Extrusion { .. } => return None,
            // The cone is used on the side where its radius grows, which is above the tip when it opens upwards.
            Surface::Cone { radius, angle, .. } => {
                let shrunk = (radius + uv[1] * angle.sin()).abs() < POINTLIKE;
                return shrunk.then_some(Pole { free: 0, rising: *angle > 0.0 });
            }
            _ => {}
        }
        let (_, du, dv) = self.d1(uv);
        let domain = self.domain();
        let low = |k: usize| uv[k] - domain[k][0] < domain[k][1] - uv[k];
        if norm(du) < POINTLIKE {
            Some(Pole { free: 0, rising: low(1) })
        } else if matches!(self, Surface::Spline(_)) && norm(dv) < POINTLIKE {
            Some(Pole { free: 1, rising: !low(0) })
        } else {
            None
        }
    }

    /// The v of the tips of the surface, for the caps that a file leaves without a boundary there.
    pub fn tips(&self) -> Vec<f64> {
        match self {
            Surface::Cone { radius, angle, .. } if angle.sin().abs() > 1e-12 => vec![-radius / angle.sin()],
            Surface::Sphere { .. } => vec![-FRAC_PI_2, FRAC_PI_2],
            Surface::Revolution { .. } | Surface::Spline(_) => {
                self.domain()[1].into_iter().filter(|v| v.is_finite() && self.pole([self.domain()[0][0], *v]).is_some_and(|p| p.free == 0)).collect()
            }
            _ => Vec::new(),
        }
    }

    pub fn ring(&self, v: f64) -> Option<(&Frame, Ring)> {
        let (s, c) = v.sin_cos();
        Some(match self {
            Surface::Cylinder { frame, radius } => (frame, Ring { centre: along(frame.o, frame.z, v), radius: *radius, out: 1.0, up: 0.0, step: 1.0 }),
            Surface::Cone { frame, radius, angle } => {
                let (s, c) = angle.sin_cos();
                (frame, Ring { centre: along(frame.o, frame.z, v * c), radius: radius + v * s, out: c, up: -s, step: 1.0 })
            }
            Surface::Sphere { frame, radius } => (frame, Ring { centre: along(frame.o, frame.z, radius * s), radius: radius * c, out: c, up: s, step: *radius }),
            Surface::Torus { frame, major, minor } => {
                (frame, Ring { centre: along(frame.o, frame.z, minor * s), radius: major + minor * c, out: c, up: s, step: *minor })
            }
            _ => return None,
        })
    }

    /// The parameters of the point of the surface nearest to `p`. `hint` picks the start on free-form surfaces and
    /// stands in for a parameter that has no meaning at a pole; periodic parameters come back within one period of
    /// zero, whatever the hint.
    pub fn invert(&self, p: Vec3, hint: Option<Vec2>) -> Vec2 {
        crate::limit::check();
        let turn = |q: Vec3| if q[0].hypot(q[1]) < 1e-12 { hint.map_or(0.0, |h| h[0]) } else { one_turn(q[1].atan2(q[0])) };
        match self {
            Surface::Plane { frame } => {
                let q = frame.local(p);
                [q[0], q[1]]
            }
            Surface::Cylinder { frame, .. } => {
                let q = frame.local(p);
                [turn(q), q[2]]
            }
            Surface::Cone { frame, radius, angle } => {
                let q = frame.local(p);
                let (s, c) = angle.sin_cos();
                [turn(q), (q[0].hypot(q[1]) - radius) * s + q[2] * c]
            }
            Surface::Sphere { frame, .. } => {
                let q = frame.local(p);
                [turn(q), q[2].atan2(q[0].hypot(q[1]))]
            }
            Surface::Torus { frame, major, .. } => {
                let q = frame.local(p);
                [turn(q), one_turn(q[2].atan2(q[0].hypot(q[1]) - major))]
            }
            Surface::Extrusion { curve, dir } => {
                let u = match hint {
                    Some(h) => h[0],
                    None => self.scan(p, 0),
                };
                let first = [u, dot(sub(p, curve.point(u)), *dir)];
                self.refine(p, first)
            }
            Surface::Revolution { .. } => {
                let first = hint.unwrap_or_else(|| [0.0, self.scan(p, 1)]);
                self.revolved(p, first)
            }
            Surface::Spline(s) => {
                let Some(h) = hint else { return self.nearest_of_grid(s, p) };
                let near = self.refine(p, h);
                // A start that is far off can run to the wrong place; then search the whole surface.
                if dist(self.point(near), p) > 1e-3 {
                    let other = self.nearest_of_grid(s, p);
                    if dist(self.point(other), p) < dist(self.point(near), p) {
                        return other;
                    }
                }
                near
            }
        }
    }

    /// For a surface that is swept from a curve: the best start among points along the curve.
    fn scan(&self, p: Vec3, axis: usize) -> f64 {
        let (curve, off): (&Curve, Box<dyn Fn(f64) -> f64>) = match self {
            Surface::Extrusion { curve, dir } => (
                curve,
                Box::new(move |t| {
                    let d = sub(p, curve.point(t));
                    norm(along(d, *dir, -dot(d, *dir)))
                }),
            ),
            Surface::Revolution { curve, frame } => {
                let q = frame.local(p);
                let target = [q[0].hypot(q[1]), q[2]];
                (
                    curve,
                    Box::new(move |t| {
                        let c = frame.local(curve.point(t));
                        (c[0].hypot(c[1]) - target[0]).hypot(c[2] - target[1])
                    }),
                )
            }
            _ => return 0.0,
        };
        let [a, b] = self.domain()[axis];
        if let (Surface::Revolution { frame, .. }, Curve::Line { origin, dir }) = (self, curve) {
            // The point turned into the plane of the line, once to each side of the axis: a line that passes the axis goes on
            // beyond it, and from there no small step leads back.
            let (o, d, q) = (frame.local(*origin), frame.local_vector(*dir), frame.local(p));
            let side = if o[0].hypot(o[1]) > d[0].hypot(d[1]) * 1e-9 { [o[0], o[1], 0.0] } else { [d[0], d[1], 0.0] };
            let side = unit(side).unwrap_or([1.0, 0.0, 0.0]);
            let r = q[0].hypot(q[1]);
            let ways = [r, -r].map(|r| curve.project(frame.point([side[0] * r, side[1] * r, q[2]])));
            return if off(ways[1]) < off(ways[0]) { ways[1] } else { ways[0] };
        }
        if !a.is_finite() || !b.is_finite() {
            return curve.project(p);
        }
        let mut best = (f64::INFINITY, a);
        for w in curve.stops([a, b]).windows(2) {
            for k in 0..=16 {
                let t = w[0] + (w[1] - w[0]) * k as f64 / 16.0;
                let d = off(t);
                if d < best.0 {
                    best = (d, t);
                }
            }
        }
        best.1
    }

    /// Surface of revolution: v from the shape of the curve in the half plane through the axis, then u from the angle.
    fn revolved(&self, p: Vec3, start: Vec2) -> Vec2 {
        let Surface::Revolution { curve, frame } = self else { return start };
        let q = frame.local(p);
        let target = [q[0].hypot(q[1]), q[2]];
        let [lo, hi] = curve.domain();
        let closed = curve.period().is_some();
        let mut v = start[1];
        for _ in 0..50 {
            let (c, d) = curve.d1(v);
            let (c, d) = (frame.local(c), frame.local_vector(d));
            let r = c[0].hypot(c[1]);
            // On the axis itself the curve can only lead away from it, into its own range. Curves of files miss the axis by
            // a hair, and seen from so close they pass it by: going along them would seem to change nothing.
            let away = if v > (lo + hi) / 2.0 { -1.0 } else { 1.0 };
            let dr = if r > 1e-6 { (c[0] * d[0] + c[1] * d[1]) / r } else { away * d[0].hypot(d[1]) };
            let step = ((target[0] - r) * dr + (target[1] - c[2]) * d[2]) / (dr * dr + d[2] * d[2]).max(1e-300);
            let next = if closed { v + step } else { (v + step).clamp(lo, hi) };
            let moved = (next - v).abs();
            v = next;
            if moved < 1e-15 * (1.0 + v.abs()) {
                break;
            }
        }
        if let Some(period) = curve.period() {
            v = lo + into_period(v - lo, period);
        }
        let c = frame.local(curve.point(v));
        let u = if target[0] < 1e-9 || c[0].hypot(c[1]) < 1e-9 { start[0] } else { one_turn(q[1].atan2(q[0]) - c[1].atan2(c[0])) };
        [u, v]
    }

    fn nearest_of_grid(&self, surface: &SplineSurface, p: Vec3) -> Vec2 {
        let samples = surface.samples.get(|| {
            let [us, vs] = [0, 1].map(|axis| {
                let d = self.domain()[axis];
                let mut all: Vec<f64> = self.stops(axis, d).windows(2).flat_map(|w| (0..6).map(|k| w[0] + (w[1] - w[0]) * k as f64 / 6.0).collect::<Vec<_>>()).collect();
                all.push(d[1]);
                all
            });
            us.iter().flat_map(|&u| vs.iter().map(move |&v| [u, v])).map(|uv| (uv, self.point(uv), self.pole(uv).is_some())).collect()
        });
        let mut best = (f64::INFINITY, [0.0; 2]);
        // The four nearest, best first. From a pole no direction leads on; its neighbours lead there if need be.
        let mut starts = [best; 4];
        for &(uv, at, pole) in samples {
            let d = dist(at, p);
            if d < best.0 {
                best = (d, uv);
            }
            if !pole && d < starts[3].0 {
                let place = starts.partition_point(|s| s.0 <= d);
                starts[place..].rotate_right(1);
                starts[place] = (d, uv);
            }
        }
        for (_, start) in starts.into_iter().filter(|s| s.0.is_finite()) {
            let uv = self.refine(p, start);
            let d = dist(self.point(uv), p);
            if d < best.0 {
                best = (d, uv);
            }
            if d < 1e-9 {
                break;
            }
        }
        best.1
    }

    /// Gauss-Newton steps towards the point of the surface nearest to `p`.
    fn refine(&self, p: Vec3, start: Vec2) -> Vec2 {
        let (domain, periods) = (self.domain(), self.periods());
        let mut uv = start;
        for _ in 0..50 {
            let (q, du, dv) = self.d1(uv);
            let r = sub(p, q);
            let (a, b, c) = (dot(du, du), dot(du, dv), dot(dv, dv));
            let (f, g) = (dot(r, du), dot(r, dv));
            let det = a * c - b * b;
            let step = if det > 1e-12 * a * c { [(f * c - g * b) / det, (g * a - f * b) / det] } else { [f / a.max(1e-300), g / c.max(1e-300)] };
            let mut moved = 0.0_f64;
            for k in 0..2 {
                let before = uv[k];
                uv[k] += step[k];
                match periods[k] {
                    Some(period) => uv[k] = domain[k][0] + into_period(uv[k] - domain[k][0], period),
                    None => uv[k] = uv[k].clamp(domain[k][0], domain[k][1]),
                }
                moved = moved.max((uv[k] - before).abs() / (1.0 + before.abs()));
            }
            if moved < 1e-15 {
                break;
            }
        }
        uv
    }

    /// The surface in its new place, and the factors by which u and v grow.
    pub fn placed(&self, by: &Placement) -> (Surface, [f64; 2]) {
        let k = by.scale;
        match self {
            Surface::Plane { frame } => (Surface::Plane { frame: by.frame(frame) }, [k, k]),
            Surface::Cylinder { frame, radius } => (Surface::Cylinder { frame: by.frame(frame), radius: radius * k }, [1.0, k]),
            Surface::Cone { frame, radius, angle } => (Surface::Cone { frame: by.frame(frame), radius: radius * k, angle: *angle }, [1.0, k]),
            Surface::Sphere { frame, radius } => (Surface::Sphere { frame: by.frame(frame), radius: radius * k }, [1.0, 1.0]),
            Surface::Torus { frame, major, minor } => (Surface::Torus { frame: by.frame(frame), major: major * k, minor: minor * k }, [1.0, 1.0]),
            Surface::Extrusion { curve, dir } => {
                let (curve, grown) = curve.placed(by);
                (Surface::Extrusion { curve, dir: by.direction(*dir) }, [grown, k])
            }
            Surface::Revolution { curve, frame } => {
                let (curve, grown) = curve.placed(by);
                (Surface::Revolution { curve, frame: by.frame(frame) }, [1.0, grown])
            }
            Surface::Spline(s) => (Surface::Spline(Arc::new(s.placed(by))), [1.0, 1.0]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Surface> {
        let frame = Frame::new([1.0, -2.0, 3.0], [1.0, 2.0, 2.0], Some([1.0, 0.0, 0.0]));
        let profile = Curve::Circle { frame: Frame::new(frame.point([9.0, 0.0, 0.0]), frame.y, Some(frame.x)), radius: 2.0 };
        vec![
            Surface::Plane { frame },
            Surface::Cylinder { frame, radius: 4.0 },
            Surface::Cone { frame, radius: 4.0, angle: 0.3 },
            Surface::Sphere { frame, radius: 5.0 },
            Surface::Torus { frame, major: 9.0, minor: 2.0 },
            Surface::Extrusion { curve: Curve::Ellipse { frame, major: 5.0, minor: 3.0 }, dir: frame.z },
            Surface::Revolution { curve: profile, frame },
        ]
    }

    #[test]
    fn parameters_are_found_again_and_slopes_are_right() {
        for s in all() {
            for (u, v) in [(0.4, 0.3), (2.0, 1.2), (5.5, -0.7), (3.3, 0.9)] {
                let (p, du, dv) = s.d1([u, v]);
                let back = s.invert(p, None);
                assert!(dist(s.point(back), p) < 1e-9, "{s:?} {u} {v} {back:?}");
                let h = 1e-6;
                let nu = mul(sub(s.point([u + h, v]), s.point([u - h, v])), 0.5 / h);
                let nv = mul(sub(s.point([u, v + h]), s.point([u, v - h])), 0.5 / h);
                assert!(dist(nu, du) < 1e-7 && dist(nv, dv) < 1e-7, "{s:?}");
            }
        }
    }

    #[test]
    fn rings_describe_the_same_surface() {
        for s in all() {
            let Some((frame, ring)) = s.ring(0.4) else { continue };
            let (u, v) = (1.1_f64, 0.4);
            let e = frame.vector([u.cos(), u.sin(), 0.0]);
            assert!(dist(s.point([u, v]), along(ring.centre, e, ring.radius)) < 1e-14);
            assert!(dist(s.normal([u, v]), along(mul(e, ring.out), frame.z, ring.up)) < 1e-14);
        }
    }

    #[test]
    fn poles_know_their_side() {
        let s = Surface::Sphere { frame: Frame::WORLD, radius: 3.0 };
        assert_eq!(s.pole([0.0, FRAC_PI_2]), Some(Pole { free: 0, rising: false }));
        assert_eq!(s.pole([0.0, -FRAC_PI_2]), Some(Pole { free: 0, rising: true }));
        assert_eq!(s.pole([0.0, 0.0]), None);
    }

    #[test]
    fn a_profile_that_misses_the_axis_by_a_hair() {
        // A disc: a line square to the axis, that passes it 2e-9 beside.
        let line = Curve::Line { origin: [0.0, 2e-9, 0.0], dir: [1.0, 0.0, 0.0] };
        let disc = Surface::Revolution { curve: line, frame: Frame::new([0.0; 3], [0.0, 0.0, 1.0], None) };
        let p = disc.point([1.0, 7.0]);
        for start in [0.0, 1e-9, 3.0] {
            assert!(dist(disc.point(disc.invert(p, Some([0.0, start]))), p) < 1e-9);
        }
    }

    #[test]
    fn a_turned_line_is_found_again_on_the_right_side_of_its_tip() {
        // Meets the axis at height 5 and goes on beyond.
        let line = Curve::Line { origin: [0.3, 0.0, 4.7], dir: [0.5f64.sqrt(), 0.0, -(0.5f64.sqrt())] };
        let cone = Surface::Revolution { curve: line, frame: Frame::WORLD };
        for (u, v) in [(0.2, 2.0), (3.1, 2.0), (3.1, 0.01), (6.0, 0.5)] {
            let found = cone.invert(cone.point([u, v]), None);
            assert!((found[0] - u).abs() < 1e-9 && (found[1] - v).abs() < 1e-9, "{found:?} for {u}, {v}");
        }
    }
}
