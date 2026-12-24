//! Whether a point lies in the material.
//!
//! A ray is sent from the point and its passages through the faces are added up, out counting plus one and in minus
//! one. The sum tells how many solids hold the point, also where solids overlap or touch. A ray that grazes a face or
//! comes too close to an edge is given up for another one.

use crate::curve::Curve;
use crate::math::*;
use crate::region::{Region, Side};
use crate::spline::Patch;
use crate::surface::Surface;
use crate::topology::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Inside,
    Outside,
    OnSurface,
    /// Every ray grazed something.
    Unknown,
}

/// Rays tried before giving up.
const RAYS: usize = 40;
/// Sine of the angle between ray and surface below which the ray grazes.
const GRAZING: f64 = 1e-3;

struct Wall<'a> {
    region: Region<'a>,
    bounds: Bounds,
    reversed: bool,
    /// The Bezier pieces of a spline surface.
    patches: Vec<Patch>,
}

/// Answers whether points lie in the material of one shape.
pub struct Classifier<'a> {
    shape: &'a Shape,
    walls: Vec<Wall<'a>>,
    bounds: Bounds,
}

impl Shape {
    pub fn classifier(&self) -> Classifier<'_> {
        let mut bounds = Bounds::EMPTY;
        let cracks = self.cracks();
        let walls = self.face_uses().map(|(id, reversed)| {
            let wall = self.face_bounds(id);
            bounds.join(&wall);
            let surface = &self.faces[id].surface;
            let patches = if let Surface::Spline(s) = surface { s.patches() } else { Vec::new() };
            // A flat box would be missed by a ray through rounding alone.
            Wall { region: self.region_with(id, &cracks), bounds: wall.grown(1e-6), reversed, patches }
        });
        let walls = walls.collect();
        Classifier { shape: self, walls, bounds }
    }
}

impl Classifier<'_> {
    pub fn place(&self, point: Vec3, tolerance: f64) -> Place {
        crate::limit::check();
        if !self.bounds.grown(tolerance).holds(point) {
            return Place::Outside;
        }
        if self.walls.iter().any(|w| w.bounds.grown(tolerance).holds(point) && self.touches(w, point, tolerance)) {
            return Place::OnSurface;
        }
        match (0..RAYS).find_map(|k| self.solids_round(point, ray(k))) {
            Some(0) => Place::Outside,
            Some(_) => Place::Inside,
            None => Place::Unknown,
        }
    }

    fn touches(&self, wall: &Wall, point: Vec3, tolerance: f64) -> bool {
        let surface = &wall.region.face.surface;
        let uv = surface.invert(point, None);
        if dist(surface.point(uv), point) > tolerance {
            return false;
        }
        wall.region.side(uv) != Side::Out
            || wall.region.face.wires.iter().flat_map(|w| &w.coedges).any(|c| {
                let edge = &self.shape.edges[c.edge];
                edge.curve.as_ref().is_some_and(|curve| dist(curve.point(curve.nearest_within(point, edge.range)), point) <= tolerance)
            })
    }

    /// How many solids lie round the point, or `None` when the ray along `d` does not tell for sure.
    fn solids_round(&self, o: Vec3, d: Vec3) -> Option<i32> {
        let mut sum = 0;
        for wall in self.walls.iter().filter(|w| w.bounds.meets_ray(o, d)) {
            let surface = &wall.region.face.surface;
            for (t, uv) in crossings(wall, o, d)? {
                if t < 0.0 {
                    continue;
                }
                let n = dot(surface.normal(uv), d);
                match wall.region.side(uv) {
                    Side::Border => return None,
                    Side::Out => {}
                    Side::In if n.abs() < GRAZING => return None,
                    Side::In => sum += if (n > 0.0) != wall.reversed { 1 } else { -1 },
                }
            }
        }
        Some(sum)
    }
}

/// Directions spread evenly over the ball, none along an axis or a usual angle.
fn ray(k: usize) -> Vec3 {
    let z = 1.0 - 2.0 * ((k * 17 % RAYS) as f64 + 0.618) / RAYS as f64;
    let (s, c) = (k as f64 * 2.399_963_229_728_653 + 0.4567).sin_cos();
    let r = (1.0 - z * z).sqrt();
    [r * c, r * s, z]
}

/// Where the line `o + d t` (with `d` of length 1) meets the whole surface: `t` and the parameters there. `None` when
/// it cannot be told.
fn crossings(wall: &Wall, o: Vec3, d: Vec3) -> Option<Vec<(f64, Vec2)>> {
    let region = &wall.region;
    let surface = &region.face.surface;
    // The parameters follow from the point. Points that are not on the surface come from a cone's second half.
    let found = |ts: Vec<f64>| -> Vec<(f64, Vec2)> {
        let on = |t: f64| {
            let p = along(o, d, t);
            let uv = surface.invert(p, None);
            (dist(surface.point(uv), p) < 1e-6 * (1.0 + norm(p))).then_some((t, uv))
        };
        ts.into_iter().filter_map(on).collect()
    };
    Some(match surface {
        Surface::Plane { frame } => {
            let slope = dot(d, frame.z);
            if slope == 0.0 { Vec::new() } else { found(vec![dot(sub(frame.o, o), frame.z) / slope]) }
        }
        Surface::Cylinder { frame, radius } => {
            let (p, q) = (frame.local(o), frame.local_vector(d));
            found(quadratic(q[0] * q[0] + q[1] * q[1], p[0] * q[0] + p[1] * q[1], p[0] * p[0] + p[1] * p[1] - radius * radius))
        }
        Surface::Sphere { frame, radius } => {
            let p = sub(o, frame.o);
            found(quadratic(1.0, dot(p, d), dot(p, p) - radius * radius))
        }
        Surface::Cone { frame, radius, angle } => {
            // x² + y² = (radius + z tan)²
            let (p, q, k) = (frame.local(o), frame.local_vector(d), angle.tan());
            let (r, dr) = (radius + p[2] * k, q[2] * k);
            found(quadratic(q[0] * q[0] + q[1] * q[1] - dr * dr, p[0] * q[0] + p[1] * q[1] - r * dr, p[0] * p[0] + p[1] * p[1] - r * r))
        }
        Surface::Torus { frame, major, minor } => {
            // From the point of the line nearest to the centre the numbers stay small:
            // (|p + d t|² + major² - minor²)² = 4 major² (x² + y²)
            let begin = -dot(sub(o, frame.o), d);
            let (p, q) = (frame.local(along(o, d, begin)), frame.local_vector(d));
            let reach = major.abs() + minor;
            let near = dot(p, p);
            if near >= reach * reach {
                return Some(Vec::new());
            }
            let c = near + major * major - minor * minor;
            let four = 4.0 * major * major;
            let flat = [p[0] * p[0] + p[1] * p[1], 2.0 * (p[0] * q[0] + p[1] * q[1]), q[0] * q[0] + q[1] * q[1]];
            let quartic = [c * c - four * flat[0], -four * flat[1], 2.0 * c - four * flat[2], 0.0, 1.0];
            found(poly_roots(&quartic, -reach, reach).into_iter().map(|t| t + begin).collect())
        }
        Surface::Extrusion { curve, dir } => {
            // Seen along `dir` the surface is its curve and the ray a line.
            let side = unit(cross(*dir, d))?;
            let flat = unit(along(d, *dir, -dot(d, *dir)))?;
            let roots = zeros(&curve_stops(curve, region.u), |u| dot(sub(curve.point(u), o), side));
            let slope = dot(d, flat);
            let hit = |u: f64| {
                let c = curve.point(u);
                let t = dot(sub(c, o), flat) / slope;
                (t, [u, dot(sub(along(o, d, t), c), *dir)])
            };
            roots.into_iter().map(hit).collect()
        }
        Surface::Revolution { curve, frame } => {
            let (p, q) = (frame.local(o), frame.local_vector(d));
            if q[2].abs() < 0.05 {
                return None;
            }
            // The ray reaches the height of each point of the curve once; there its distance from the axis must fit.
            let at = |v: f64| {
                let c = frame.local(curve.point(v));
                let t = (c[2] - p[2]) / q[2];
                (c, t, [p[0] + q[0] * t, p[1] + q[1] * t])
            };
            let roots = zeros(&curve_stops(curve, region.v), |v| {
                let (c, _, m) = at(v);
                m[0].hypot(m[1]) - c[0].hypot(c[1])
            });
            let hit = |v: f64| {
                let (c, t, m) = at(v);
                (t, [one_turn(m[1].atan2(m[0]) - c[1].atan2(c[0])), v])
            };
            roots.into_iter().map(hit).collect()
        }
        Surface::Spline(_) => {
            let a = any_normal(d);
            let across = [a, cross(d, a)];
            let mut hits: Vec<(f64, Vec2)> = Vec::new();
            for patch in &wall.patches {
                follow(surface, patch.seen(o, across), [o, d], &across, 0, &mut hits)?;
            }
            hits
        }
    })
}

/// Where a line passes through a whole spline surface; `None` when that cannot be told.
pub fn line_through(surface: &Surface, o: Vec3, d: Vec3) -> Option<Vec<f64>> {
    let Surface::Spline(s) = surface else { return None };
    let a = any_normal(d);
    let across = [a, cross(d, a)];
    let mut hits: Vec<(f64, Vec2)> = Vec::new();
    for patch in s.patches() {
        follow(surface, patch.seen(o, across), [o, d], &across, 0, &mut hits)?;
    }
    Some(hits.into_iter().map(|h| h.0).collect())
}

pub fn curve_stops(curve: &Curve, range: [f64; 2]) -> Vec<f64> {
    let stops = curve.stops(range);
    let mut fine: Vec<f64> = stops.windows(2).flat_map(|w| (0..12).map(move |k| w[0] + (w[1] - w[0]) * k as f64 / 12.0)).collect();
    fine.push(range[1]);
    fine
}

/// Roots of `a t² + 2 b t + c`.
fn quadratic(a: f64, b: f64, c: f64) -> Vec<f64> {
    if a.abs() < 1e-12 {
        return if b == 0.0 { Vec::new() } else { vec![-c / (2.0 * b)] };
    }
    let under = b * b - a * c;
    if under < 0.0 {
        return Vec::new();
    }
    // Adding numbers of the same sign keeps all digits; the other root follows from the product of both.
    let q = -(b + under.sqrt().copysign(b));
    if q == 0.0 { vec![0.0, 0.0] } else { vec![q / a, c / q] }
}

/// Where a smooth function is zero, seen on a fine row of places. Two zeros between neighbours are found as well when
/// the values dip towards zero there.
pub fn zeros(at: &[f64], f: impl Fn(f64) -> f64) -> Vec<f64> {
    let values: Vec<f64> = at.iter().map(|&t| f(t)).collect();
    let mut found = Vec::new();
    let mut close = |mut a: f64, mut b: f64, fa: f64| {
        for _ in 0..100 {
            let m = (a + b) / 2.0;
            if m <= a || m >= b {
                break;
            }
            if (f(m) > 0.0) == (fa > 0.0) { a = m } else { b = m }
        }
        found.push((a + b) / 2.0);
    };
    for i in 1..at.len() {
        if (values[i - 1] > 0.0) != (values[i] > 0.0) {
            close(at[i - 1], at[i], values[i - 1]);
        }
    }
    for i in 1..at.len().saturating_sub(1) {
        let sign = values[i].signum();
        let [l, m, r] = [values[i - 1], values[i], values[i + 1]].map(|v| v * sign);
        if l > 0.0 && r > 0.0 && m <= l && m <= r && m < (l - m).max(r - m) {
            let (mut a, mut b) = (at[i - 1], at[i + 1]);
            for _ in 0..60 {
                let (c, d) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
                if f(c) * sign < f(d) * sign { b = d } else { a = c }
            }
            let low = (a + b) / 2.0;
            if f(low) * sign <= 0.0 {
                close(at[i - 1], low, sign);
                close(low, at[i + 1], -sign);
            }
        }
    }
    found
}

/// Where a smooth function comes as near to zero as `slack` and turns back.
pub fn touches(at: &[f64], slack: f64, f: impl Fn(f64) -> f64) -> Vec<f64> {
    let values: Vec<f64> = at.iter().map(|&t| f(t)).collect();
    let mut found = Vec::new();
    for i in 1..at.len().saturating_sub(1) {
        let sign = values[i - 1].signum();
        let [l, m, r] = [values[i - 1], values[i], values[i + 1]].map(|v| v * sign);
        if l > slack && r > slack && m <= l && m <= r && m < (l - m).max(r - m).max(slack) {
            let (mut a, mut b) = (at[i - 1], at[i + 1]);
            for _ in 0..60 {
                let (c, d) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
                if f(c) * sign < f(d) * sign { b = d } else { a = c }
            }
            if f((a + b) / 2.0).abs() <= slack {
                found.push((a + b) / 2.0);
            }
        }
    }
    found
}

/// Halves a spline patch as long as the ray may pass through it more than once, then closes in by Newton's method.
fn follow(surface: &Surface, patch: Patch, ray: [Vec3; 2], across: &[Vec3; 2], depth: usize, hits: &mut Vec<(f64, Vec2)>) -> Option<()> {
    // The patch lies within the hull of its poles, seen along the ray as well.
    for k in 0..2 {
        let sides = patch.poles.iter().map(|p| p[k]);
        let [lo, hi] = sides.fold([f64::INFINITY, f64::NEG_INFINITY], |r, x| [r[0].min(x), r[1].max(x)]);
        if lo > 0.0 || hi < 0.0 {
            return Some(());
        }
    }
    let [o, d] = ray;
    if patch.passes_once() {
        let mut uv = [(patch.u[0] + patch.u[1]) / 2.0, (patch.v[0] + patch.v[1]) / 2.0];
        for _ in 0..12 {
            let (p, du, dv) = surface.d1(uv);
            let r = across.map(|a| dot(sub(p, o), a));
            let m = across.map(|a| [dot(du, a), dot(dv, a)]);
            let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
            if det.abs() < 1e-300 {
                break;
            }
            let step = [(r[0] * m[1][1] - r[1] * m[0][1]) / det, (r[1] * m[0][0] - r[0] * m[1][0]) / det];
            uv = [uv[0] - step[0], uv[1] - step[1]];
            let slack = |r: [f64; 2]| (r[1] - r[0]) * 1e-9;
            let inside = |x: f64, r: [f64; 2], by: f64| x >= r[0] - by && x <= r[1] + by;
            let (wide, high) = (patch.u[1] - patch.u[0], patch.v[1] - patch.v[0]);
            if !inside(uv[0], patch.u, wide) || !inside(uv[1], patch.v, high) {
                break;
            }
            if step[0].abs() < 1e-13 * (1.0 + uv[0].abs()) && step[1].abs() < 1e-13 * (1.0 + uv[1].abs()) {
                if !inside(uv[0], patch.u, slack(patch.u)) || !inside(uv[1], patch.v, slack(patch.v)) {
                    break;
                }
                let known = |h: &(f64, Vec2)| (h.1[0] - uv[0]).abs() < 1e-7 * wide.max(1e-9) * 16.0 && (h.1[1] - uv[1]).abs() < 1e-7 * high.max(1e-9) * 16.0;
                if !hits.iter().any(known) {
                    hits.push((dot(sub(surface.point(uv), o), d), uv));
                }
                return Some(());
            }
        }
    }
    if depth > 40 {
        // It stays on edge: the ray grazes.
        return None;
    }
    let [a, b] = patch.halves();
    follow(surface, a, ray, across, depth + 1, hits)?;
    follow(surface, b, ray, across, depth + 1, hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zeros_that_lie_between_two_places_are_seen() {
        let at: Vec<f64> = (0..=10).map(f64::from).collect();
        let z = zeros(&at, |x| (x - 4.3) * (x - 4.6) * (x - 8.5));
        assert_eq!(z.len(), 3);
        assert!(z.iter().zip([8.5, 4.3, 4.6]).all(|(a, b)| (a - b).abs() < 1e-9), "{z:?}");
    }

    #[test]
    fn quadratics_keep_their_small_root() {
        let r = quadratic(1.0, -5e7, 1.0);
        assert!(r.iter().any(|x| (x - 1e-8).abs() < 1e-20), "{r:?}");
    }
}
