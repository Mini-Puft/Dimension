//! Curves in space, each with the parameter OpenCascade gives it: length on a line, angle on round curves, the knot
//! parameter on a spline.

use std::f64::consts::TAU;
use std::sync::Arc;

use crate::math::*;
use crate::spline::SplineCurve;

#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    Line { origin: Vec3, dir: Vec3 },
    Circle { frame: Frame, radius: f64 },
    Ellipse { frame: Frame, major: f64, minor: f64 },
    Parabola { frame: Frame, focal: f64 },
    Hyperbola { frame: Frame, major: f64, minor: f64 },
    Spline(Arc<SplineCurve>),
}

impl Curve {
    pub fn point(&self, t: f64) -> Vec3 {
        self.d1(t).0
    }

    /// The point and the slope.
    pub fn d1(&self, t: f64) -> (Vec3, Vec3) {
        let round = |f: &Frame, a: f64, b: f64| {
            let (s, c) = t.sin_cos();
            (f.point([a * c, b * s, 0.0]), f.vector([-a * s, b * c, 0.0]))
        };
        match self {
            Curve::Line { origin, dir } => (along(*origin, *dir, t), *dir),
            Curve::Circle { frame, radius } => round(frame, *radius, *radius),
            Curve::Ellipse { frame, major, minor } => round(frame, *major, *minor),
            Curve::Parabola { frame, focal } => (frame.point([t * t / (4.0 * focal), t, 0.0]), frame.vector([t / (2.0 * focal), 1.0, 0.0])),
            Curve::Hyperbola { frame, major, minor } => {
                (frame.point([major * t.cosh(), minor * t.sinh(), 0.0]), frame.vector([major * t.sinh(), minor * t.cosh(), 0.0]))
            }
            Curve::Spline(s) => s.d1(t),
        }
    }

    /// The parameter after which the curve comes round again.
    pub fn period(&self) -> Option<f64> {
        match self {
            Curve::Circle { .. } | Curve::Ellipse { .. } => Some(TAU),
            Curve::Spline(s) if s.is_closed() => {
                let [a, b] = s.knots.domain();
                Some(b - a)
            }
            _ => None,
        }
    }

    /// The whole curve as far as it has ends of its own.
    pub fn domain(&self) -> [f64; 2] {
        match self {
            Curve::Circle { .. } | Curve::Ellipse { .. } => [0.0, TAU],
            Curve::Spline(s) => s.knots.domain(),
            _ => [f64::NEG_INFINITY, f64::INFINITY],
        }
    }

    /// The ends of the smooth pieces within `range`, short enough that a few points tell the shape of each.
    pub fn stops(&self, range: [f64; 2]) -> Vec<f64> {
        match self {
            Curve::Line { .. } => range.to_vec(),
            Curve::Spline(s) => s.knots.stops(range),
            _ => {
                let pieces = ((range[1] - range[0]).abs() / (TAU / 8.0) - 1e-9).ceil().max(1.0) as usize;
                (0..=pieces).map(|k| if k == pieces { range[1] } else { range[0] + (range[1] - range[0]) * k as f64 / pieces as f64 }).collect()
            }
        }
    }

    /// The parameter of the point of the curve nearest to `p`.
    pub fn project(&self, p: Vec3) -> f64 {
        crate::limit::check();
        match self {
            Curve::Line { origin, dir } => dot(sub(p, *origin), *dir),
            Curve::Circle { frame, .. } => {
                let q = frame.local(p);
                one_turn(q[1].atan2(q[0]))
            }
            Curve::Ellipse { frame, major, minor } => {
                let q = frame.local(p);
                let t = (q[1] / minor).atan2(q[0] / major);
                one_turn(self.nearest_from(p, t, f64::NEG_INFINITY, f64::INFINITY))
            }
            Curve::Parabola { frame, .. } => self.nearest_from(p, frame.local(p)[1], f64::NEG_INFINITY, f64::INFINITY),
            Curve::Hyperbola { frame, minor, .. } => self.nearest_from(p, (frame.local(p)[1] / minor).asinh(), f64::NEG_INFINITY, f64::INFINITY),
            Curve::Spline(s) => {
                let [a, b] = s.knots.domain();
                self.nearest_within(p, [a, b])
            }
        }
    }

    /// The nearest point's parameter within `range`: the best of a scan, closed in by Newton's method.
    pub fn nearest_within(&self, p: Vec3, range: [f64; 2]) -> f64 {
        let stops = self.stops(range);
        let mut best = (f64::INFINITY, range[0]);
        let mut scan: Vec<f64> = Vec::new();
        for w in stops.windows(2) {
            scan.extend((0..8).map(|k| w[0] + (w[1] - w[0]) * k as f64 / 8.0));
        }
        scan.push(range[1]);
        for (i, &t) in scan.iter().enumerate() {
            // Following every local dip would be slow; two rounds of scanning are enough to pick the right one.
            let d = dist(self.point(t), p);
            if d < best.0 {
                best = (d, t);
            }
            if i > 0 {
                let m = (t + scan[i - 1]) / 2.0;
                let d = dist(self.point(m), p);
                if d < best.0 {
                    best = (d, m);
                }
            }
        }
        let t = self.nearest_from(p, best.1, range[0], range[1]);
        if dist(self.point(t), p) <= best.0 { t } else { best.1 }
    }

    fn nearest_from(&self, p: Vec3, start: f64, lo: f64, hi: f64) -> f64 {
        let mut t = start;
        for _ in 0..50 {
            let (q, d) = self.d1(t);
            let off = dot(sub(p, q), d);
            // Gauss-Newton: the points asked for lie on the curve or next to it, so the bend may be left out.
            let step = off / dot(d, d).max(1e-300);
            let next = (t + step).clamp(lo, hi);
            let moved = (next - t).abs();
            t = next;
            if moved < 1e-15 * (1.0 + t.abs()) {
                break;
            }
        }
        t
    }

    /// How far the curve reaches along `dir`: the least and the greatest `dot(point, dir)`.
    pub fn reach(&self, dir: Vec3, range: [f64; 2]) -> [f64; 2] {
        let at = |t: f64| dot(self.point(t), dir);
        let (a, b) = (at(range[0]), at(range[1]));
        let mut out = [a.min(b), a.max(b)];
        let mut take = |t: f64| {
            out[0] = out[0].min(at(t));
            out[1] = out[1].max(at(t));
        };
        match self {
            Curve::Line { .. } => {}
            Curve::Circle { frame, .. } | Curve::Ellipse { frame, .. } => {
                let (a, b) = match self {
                    Curve::Ellipse { major, minor, .. } => (*major, *minor),
                    _ => (1.0, 1.0),
                };
                let far = (b * dot(frame.y, dir)).atan2(a * dot(frame.x, dir));
                for turn in [far, far + TAU / 2.0] {
                    let t = range[0] + (turn - range[0]).rem_euclid(TAU);
                    if t < range[1] {
                        take(t);
                    }
                }
            }
            _ => out = extremes(&self.stops(range), 8, at),
        }
        out
    }

    pub fn length(&self, range: [f64; 2]) -> f64 {
        let rule = Gauss::<16>::new();
        let mut sum = 0.0;
        for w in self.stops(range).windows(2) {
            rule.each(w[0], w[1], |t, k| sum += k * norm(self.d1(t).1));
        }
        sum
    }

    /// The curve in its new place, and the factor by which its parameter grows (only lengths grow, angles do not).
    pub fn placed(&self, by: &Placement) -> (Curve, f64) {
        let k = by.scale;
        match self {
            Curve::Line { origin, dir } => (Curve::Line { origin: by.point(*origin), dir: by.direction(*dir) }, k),
            Curve::Circle { frame, radius } => (Curve::Circle { frame: by.frame(frame), radius: radius * k }, 1.0),
            Curve::Ellipse { frame, major, minor } => (Curve::Ellipse { frame: by.frame(frame), major: major * k, minor: minor * k }, 1.0),
            Curve::Parabola { frame, focal } => (Curve::Parabola { frame: by.frame(frame), focal: focal * k }, k),
            Curve::Hyperbola { frame, major, minor } => (Curve::Hyperbola { frame: by.frame(frame), major: major * k, minor: minor * k }, 1.0),
            Curve::Spline(s) => (Curve::Spline(Arc::new(s.placed(by))), 1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn reach_of_an_arc() {
        let c = Curve::Circle { frame: Frame::WORLD, radius: 2.0 };
        let [lo, hi] = c.reach([1.0, 0.0, 0.0], [0.5, 4.0]);
        assert!((lo + 2.0).abs() < 1e-15 && (hi - 2.0 * 0.5f64.cos()).abs() < 1e-15);
    }

    #[test]
    fn points_of_an_ellipse_are_found_again() {
        let e = Curve::Ellipse { frame: Frame::new([1.0, 2.0, 3.0], [1.0, 1.0, 0.0], None), major: 5.0, minor: 1.0 };
        for k in 0..20 {
            let t = k as f64 * TAU / 20.0;
            assert!((e.project(e.point(t)) - t).abs() < 1e-9);
        }
        assert!((e.length([0.0, PI]) * 2.0 - 21.010_044_539_689).abs() < 1e-6);
    }
}
