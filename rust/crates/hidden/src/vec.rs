//! Small vectors: in space `[x, y, z]`, in the view `[x, y]`. In view coordinates z points to the viewer.

pub type V3 = [f64; 3];
pub type V2 = [f64; 2];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

/// `a + b * k`
pub fn along(a: V3, b: V3, k: f64) -> V3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

pub fn dist(a: V3, b: V3) -> f64 {
    norm(sub(a, b))
}

/// The direction of `a`; the zero vector stays as it is.
pub fn unit(a: V3) -> V3 {
    let n = norm(a);
    if n > 1e-300 { mul(a, 1.0 / n) } else { a }
}

pub fn flat(a: V3) -> V2 {
    [a[0], a[1]]
}

pub fn sub2(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn along2(a: V2, b: V2, k: f64) -> V2 {
    [a[0] + b[0] * k, a[1] + b[1] * k]
}

pub fn dot2(a: V2, b: V2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn cross2(a: V2, b: V2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

pub fn norm2(a: V2) -> f64 {
    a[0].hypot(a[1])
}

pub fn dist2(a: V2, b: V2) -> f64 {
    norm2(sub2(a, b))
}

/// Which way the viewer looks: `x` across the paper, `y` up, `z` from the part to the viewer.
#[derive(Debug, Clone, Copy)]
pub struct View {
    pub x: V3,
    pub y: V3,
    pub z: V3,
}

impl View {
    /// `right` need not be square to `eye`. `None` when the two do not span a view.
    pub fn new(eye: V3, right: V3) -> Option<View> {
        let z = unit(eye);
        let x = along(right, z, -dot(right, z));
        if norm(z) < 0.5 || norm(x) < 1e-9 * norm(right) || norm(x) == 0.0 || !norm(x).is_finite() {
            return None;
        }
        let x = unit(x);
        Some(View { x, y: cross(z, x), z })
    }

    /// A point or a direction in view coordinates.
    pub fn turn(&self, p: V3) -> V3 {
        [dot(p, self.x), dot(p, self.y), dot(p, self.z)]
    }

    /// Back from view coordinates.
    pub fn back(&self, p: V3) -> V3 {
        std::array::from_fn(|i| self.x[i] * p[0] + self.y[i] * p[1] + self.z[i] * p[2])
    }
}
