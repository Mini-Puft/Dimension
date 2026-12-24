//! The surfaces of the faces, in view coordinates: which way they lean, how deep they are, where they are seen
//! edge-on.

use std::f64::consts::TAU;
use std::sync::Arc;

use crate::path::{Path, Rim, meets_plane};
use crate::roots::{crossings, polynomial};
use crate::trace::{Net, Trace};
use crate::vec::*;

/// A surface by what it is, not by how the file writes it. Its normal is the one that points away from the axis, or
/// the centre; for a plane the one stated.
#[derive(Clone, Copy, Debug)]
pub enum Form {
    Plane { o: V3, n: V3 },
    Cylinder { o: V3, z: V3, r: f64 },
    /// The half that opens along `z`; `angle` between axis and side.
    Cone { apex: V3, z: V3, angle: f64 },
    Sphere { o: V3, r: f64 },
    Torus { o: V3, x: V3, y: V3, z: V3, major: f64, minor: f64 },
    /// Anything else is asked through its parameters; the normal is then the surface's own.
    Free,
}

/// A surface leaning by less than this (the sine of the angle) is seen edge-on.
const LEAN: f64 = 1e-8;
/// Below this much lean all along an edge, the edge is part of the outline: the strip between it and the true outline
/// would be thinner than a millionth of a millimetre.
pub const ON_OUTLINE: f64 = 2e-5;

/// A curve along which a face is seen edge-on, before it is cut to the face.
pub struct Branch<'a> {
    pub path: Path<'a>,
    /// Comes back to its start after a whole turn.
    pub closed: bool,
}

impl Form {
    pub fn seen(&self, view: &View) -> Form {
        let t = |p: V3| view.turn(p);
        match *self {
            Form::Plane { o, n } => Form::Plane { o: t(o), n: t(n) },
            Form::Cylinder { o, z, r } => Form::Cylinder { o: t(o), z: t(z), r },
            Form::Cone { apex, z, angle } => Form::Cone { apex: t(apex), z: t(z), angle },
            Form::Sphere { o, r } => Form::Sphere { o: t(o), r },
            Form::Torus { o, x, y, z, major, minor } => Form::Torus { o: t(o), x: t(x), y: t(y), z: t(z), major, minor },
            Form::Free => Form::Free,
        }
    }

    /// The unit normal at a point on, or next to, the surface.
    pub fn normal(&self, p: V3) -> V3 {
        match *self {
            Form::Plane { n, .. } => n,
            Form::Cylinder { o, z, .. } => {
                let w = sub(p, o);
                unit(along(w, z, -dot(w, z)))
            }
            Form::Cone { apex, z, angle } => {
                let w = sub(p, apex);
                let (s, c) = angle.sin_cos();
                along(mul(unit(along(w, z, -dot(w, z))), c), z, -s)
            }
            Form::Sphere { o, .. } => unit(sub(p, o)),
            Form::Torus { o, z, major, .. } => {
                let w = sub(p, o);
                let out = unit(along(w, z, -dot(w, z)));
                unit(along(w, out, -major))
            }
            Form::Free => [0.0; 3],
        }
    }

    /// The whole surface is seen edge-on.
    pub fn edge_on(&self) -> bool {
        match self {
            Form::Plane { n, .. } => n[2].abs() < LEAN,
            Form::Cylinder { z, .. } => z[0].hypot(z[1]) < LEAN,
            _ => false,
        }
    }

    pub fn is_flat(&self) -> bool {
        matches!(self, Form::Plane { .. })
    }

    /// At most one point of the front, and one of the back, on every line of sight.
    pub fn single(&self) -> bool {
        !matches!(self, Form::Torus { .. } | Form::Free)
    }

    /// A length that tells how strongly the surface bends.
    pub fn size(&self, p: V3) -> f64 {
        match *self {
            Form::Cylinder { r, .. } | Form::Sphere { r, .. } => r,
            Form::Torus { minor, .. } => minor,
            Form::Cone { apex, angle, .. } => (dist(p, apex) * angle.sin()).max(1e-3),
            _ => 1.0,
        }
    }

    /// Where a path that lies on the surface crosses from its front to its back.
    pub fn turns(&self, path: &Path, range: [f64; 2]) -> Vec<f64> {
        let eye = [0.0, 0.0, 1.0];
        match *self {
            Form::Cylinder { o, z, .. } => meets_plane(path, along(eye, z, -z[2]), o, range),
            Form::Sphere { o, .. } => meets_plane(path, eye, o, range),
            Form::Cone { apex, z, angle } => meets_plane(path, along(mul(eye, angle.cos().powi(2)), z, -z[2]), apex, range),
            Form::Torus { .. } => {
                let at: Vec<f64> = path.stops(range).windows(2).flat_map(|w| [w[0], (w[0] + w[1]) / 2.0]).chain([range[1]]).collect();
                crossings(&at, |t| self.normal(path.at(t))[2])
            }
            Form::Plane { .. } | Form::Free => Vec::new(),
        }
    }

    /// The curves along which the surface is seen edge-on.
    pub fn branches<'a>(&self) -> Vec<Branch<'a>> {
        let eye = [0.0, 0.0, 1.0];
        let line = |o: V3, d: V3| Branch { path: Path::Line { o, d }, closed: false };
        let round = |c: V3, a: V3, b: V3| Branch { path: Path::Round { c, a, b }, closed: true };
        match *self {
            Form::Plane { .. } | Form::Free => Vec::new(),
            Form::Cylinder { o, z, r } => {
                let side = unit(cross(z, eye));
                vec![line(along(o, side, r), z), line(along(o, side, -r), z)]
            }
            Form::Cone { apex, z, angle } => {
                let lean = z[0].hypot(z[1]);
                let (s, c) = angle.sin_cos();
                let turn = s / c * z[2] / lean.max(1e-300);
                // Looked at from within the cone's own opening there is no outline.
                if turn.abs() >= 1.0 - 1e-12 {
                    return Vec::new();
                }
                let front = unit(along(eye, z, -z[2]));
                let side = cross(z, front);
                let up = (1.0 - turn * turn).sqrt();
                [up, -up].map(|k| line(apex, along(along(mul(z, c), front, s * turn), side, s * k))).into()
            }
            Form::Sphere { o, r } => vec![round(o, [r, 0.0, 0.0], [0.0, r, 0.0])],
            Form::Torus { o, x, y, z, major, minor } => {
                if z[2].abs() > LEAN {
                    [false, true].map(|far| Branch { path: Path::Rim(Rim { o, x, y, z, major, minor, far }), closed: true }).into()
                } else {
                    let side = unit(cross(z, eye));
                    let tube = |s: f64| round(along(o, side, major * s), mul(side, minor * s), mul(z, minor));
                    let top = |s: f64| round(along(o, z, minor * s), mul(x, major), mul(y, major));
                    vec![tube(1.0), tube(-1.0), top(1.0), top(-1.0)]
                }
            }
        }
    }

    /// How strongly the surface bends along the line of sight at a point of its outline: positive when it bends away
    /// from its normal there, as a ball does.
    pub fn bend(&self, p: V3) -> f64 {
        let Form::Torus { o, z, major, minor, .. } = *self else { return 1.0 };
        let w = sub(p, o);
        let out = unit(along(w, z, -dot(w, z)));
        let level = dot(w, out);
        let round = cross(z, out)[2];
        (1.0 - round * round) / minor + round * round * (level - major) / minor / level
    }

    /// How deep the front (`side` 1) or back (-1) of the surface is at a place in the view, for forms with one layer.
    pub fn depth(&self, q: V2, side: f64) -> Option<f64> {
        // Points on the line of sight are `w + z * eye`; a quadric gives `a z² + 2 b z + c = 0`, and its normal's part
        // towards the viewer has the sign of `a z + b`, which picks the root.
        let pick = |a: f64, b: f64, c: f64| {
            let square = b * b - a * c;
            if square <= 0.0 && a != 0.0 {
                return Some(-b / a); // On the outline, or a hair beside it.
            }
            let under = square.max(0.0).sqrt() * side;
            // Of the two ways to write the root, the one that does not subtract like numbers.
            if (b > 0.0) == (side > 0.0) && b != 0.0 { Some(-c / (b + under)) } else { (a != 0.0).then(|| (under - b) / a) }
        };
        match *self {
            Form::Plane { o, n } => Some(o[2] - (n[0] * (q[0] - o[0]) + n[1] * (q[1] - o[1])) / n[2]),
            Form::Sphere { o, r } => {
                let w = sub2(q, flat(o));
                Some(o[2] + side * (r * r - dot2(w, w)).max(0.0).sqrt())
            }
            Form::Cylinder { o, z, r } => {
                let w = [q[0] - o[0], q[1] - o[1], 0.0];
                let h = dot(w, z);
                pick(1.0 - z[2] * z[2], -h * z[2], dot(w, w) - h * h - r * r).map(|d| d + o[2])
            }
            Form::Cone { apex, z, angle } => {
                let w = [q[0] - apex[0], q[1] - apex[1], 0.0];
                let (h, k) = (dot(w, z), angle.cos().powi(2));
                pick(k - z[2] * z[2], -h * z[2], k * dot(w, w) - h * h).map(|d| d + apex[2])
            }
            _ => None,
        }
    }

    /// All depths of the front or back of a ring at a place in the view.
    pub fn depths(&self, q: V2, side: f64) -> Vec<f64> {
        let Form::Torus { o, z, major, minor, .. } = *self else { return self.depth(q, side).into_iter().collect() };
        let w = [q[0] - o[0], q[1] - o[1], 0.0];
        let reach = major.abs() + minor;
        let near = dot(w, w);
        if near >= reach * reach {
            return Vec::new();
        }
        // (|p|² + major² - minor²)² = 4 major² (|p|² - (p·z)²)
        let (c, four, h) = (near + major * major - minor * minor, 4.0 * major * major, dot(w, z));
        let quartic = [c * c - four * (near - h * h), four * 2.0 * h * z[2], 2.0 * c - four * (1.0 - z[2] * z[2]), 0.0, 1.0];
        let on = polynomial(&quartic, -reach, reach).into_iter().map(|d| d + o[2]);
        on.filter(|&d| self.normal([q[0], q[1], d])[2] * side > 0.0).collect()
    }
}

/// The curves for a free-form face.
pub fn free_branches<'a>(net: &Arc<Net<'a>>) -> Vec<Branch<'a>> {
    Trace::all(net).into_iter().map(|t| Branch { closed: t.closed, path: Path::Trace(Arc::new(t)) }).collect()
}

impl Branch<'_> {
    pub fn period(&self) -> f64 {
        match &self.path {
            Path::Trace(t) => t.length(),
            _ => TAU,
        }
    }

    /// A distance from `p` below which no point of the curve lies, quickly.
    pub fn at_least(&self, p: V3) -> f64 {
        match &self.path {
            Path::Trace(trace) => trace.at_least(p),
            _ => 0.0,
        }
    }

    /// The parameter of the point of the curve next to `p`, and how far away it is.
    pub fn locate(&self, p: V3) -> (f64, f64) {
        let t = match &self.path {
            Path::Line { o, d } => dot(sub(p, *o), *d) / dot(*d, *d),
            Path::Round { c, a, b } => {
                let w = sub(p, *c);
                (dot(w, *b) / dot(*b, *b)).atan2(dot(w, *a) / dot(*a, *a)).rem_euclid(TAU)
            }
            Path::Rim(r) => {
                let w = sub(p, r.o);
                dot(w, r.y).atan2(dot(w, r.x)).rem_euclid(TAU)
            }
            Path::Trace(trace) => trace.nearest(p),
            Path::Edge { .. } => 0.0,
        };
        (t, dist(self.path.at(t), p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forms() -> Vec<Form> {
        let z = unit([0.3, 0.5, 0.4]);
        let x = unit(cross(z, [1.0, 0.0, 0.0]));
        vec![
            Form::Cylinder { o: [1.0, 2.0, 3.0], z, r: 4.0 },
            Form::Cone { apex: [1.0, 2.0, 3.0], z, angle: 0.4 },
            Form::Cone { apex: [1.0, 2.0, 3.0], z: mul(z, -1.0), angle: 1.1 },
            Form::Sphere { o: [1.0, 2.0, 3.0], r: 4.0 },
            Form::Torus { o: [1.0, 2.0, 3.0], x, y: cross(z, x), z, major: 9.0, minor: 2.0 },
        ]
    }

    #[test]
    fn outlines_are_seen_edge_on() {
        for form in forms() {
            for b in form.branches() {
                for k in 1..12 {
                    let p = b.path.at(k as f64 / 2.0);
                    assert!(form.normal(p)[2].abs() < 1e-12, "{form:?}");
                    assert!(b.locate(p).1 < 1e-12);
                    // The slope is the real one.
                    let h = 1e-6;
                    let d = mul(sub(b.path.at(k as f64 / 2.0 + h), b.path.at(k as f64 / 2.0 - h)), 0.5 / h);
                    assert!(dist(d, b.path.d1(k as f64 / 2.0).1) < 1e-6, "{form:?}");
                }
            }
        }
    }

    #[test]
    fn depths_lie_on_the_surface() {
        for form in forms() {
            for (i, j) in (0..20).flat_map(|i| (0..20).map(move |j| (i, j))) {
                let q = [i as f64 - 9.3, j as f64 - 8.7];
                for side in [1.0, -1.0] {
                    for d in form.depths(q, side) {
                        let p = [q[0], q[1], d];
                        let off = match form {
                            Form::Cylinder { o, z, r } => norm(cross(sub(p, o), z)) - r,
                            Form::Cone { apex, z, angle } => norm(cross(sub(p, apex), z)) * angle.cos() - dot(sub(p, apex), z).abs() * angle.sin(),
                            Form::Sphere { o, r } => dist(p, o) - r,
                            Form::Torus { o, z, major, minor, .. } => (norm(cross(sub(p, o), z)) - major).hypot(dot(sub(p, o), z)) - minor,
                            _ => 0.0,
                        };
                        // Beside the surface front and back both give the depth of the outline.
                        let beside = !matches!(form, Form::Torus { .. }) && form.depth(q, 1.0) == form.depth(q, -1.0);
                        assert!(beside || off.abs() < 1e-9, "{form:?} {q:?} {off}");
                        if off.abs() < 1e-9 && !matches!(form, Form::Cone { .. }) {
                            assert!(form.normal(p)[2] * side > -1e-9, "{form:?}");
                        }
                    }
                }
            }
        }
    }
}
