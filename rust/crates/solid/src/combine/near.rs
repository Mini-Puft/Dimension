//! How far a point is from a surface, with a sign that tells the side.

use crate::math::*;
use crate::surface::Surface;

/// The surface as seen from a point: distance along the normal (positive on the normal's side), the normal there, and
/// on free-form surfaces the parameters of the nearest place, which start the next search nearby.
#[derive(Clone, Copy)]
pub struct Foot {
    pub off: f64,
    pub normal: Vec3,
    pub uv: Option<Vec2>,
}

impl Surface {
    pub fn foot(&self, p: Vec3, hint: Option<Vec2>) -> Foot {
        crate::limit::check();
        let away = |x: f64, y: f64| {
            let r = x.hypot(y);
            if r > 0.0 { (r, [x / r, y / r]) } else { (r, [1.0, 0.0]) }
        };
        match self {
            Surface::Plane { frame } => Foot { off: dot(sub(p, frame.o), frame.z), normal: frame.z, uv: None },
            Surface::Cylinder { frame, radius } => {
                let q = frame.local(p);
                let (r, e) = away(q[0], q[1]);
                Foot { off: r - radius, normal: frame.vector([e[0], e[1], 0.0]), uv: None }
            }
            Surface::Cone { frame, radius, angle } => {
                let q = frame.local(p);
                let (r, e) = away(q[0], q[1]);
                let (s, c) = angle.sin_cos();
                Foot { off: (r - radius) * c - q[2] * s, normal: frame.vector([e[0] * c, e[1] * c, -s]), uv: None }
            }
            Surface::Sphere { frame, radius } => {
                let d = sub(p, frame.o);
                Foot { off: norm(d) - radius, normal: unit(d).unwrap_or(frame.z), uv: None }
            }
            Surface::Torus { frame, major, minor } => {
                let q = frame.local(p);
                let (r, e) = away(q[0], q[1]);
                let (l, m) = away(r - major, q[2]);
                Foot { off: l - minor, normal: frame.vector([e[0] * m[0], e[1] * m[0], m[1]]), uv: None }
            }
            _ => {
                let uv = self.invert(p, hint);
                let normal = self.normal(uv);
                Foot { off: dot(sub(p, self.point(uv)), normal), normal, uv: Some(uv) }
            }
        }
    }

    /// Whether the side of a point follows from a formula.
    pub fn is_plain(&self) -> bool {
        matches!(self, Surface::Plane { .. } | Surface::Cylinder { .. } | Surface::Cone { .. } | Surface::Sphere { .. } | Surface::Torus { .. })
    }

    /// Distance between the point and the surface.
    pub fn away(&self, p: Vec3) -> f64 {
        dist(self.point(self.invert(p, None)), p)
    }
}
