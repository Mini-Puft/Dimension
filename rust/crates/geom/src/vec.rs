//! Small vector helpers for points and directions in space.

use crate::num::round_nd;

pub type Vec3 = [f64; 3];

pub fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn mul(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub fn norm(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}

/// Length one; a zero vector becomes +Z.
pub fn unit(a: Vec3) -> Vec3 {
    let n = norm(a);
    if n < 1e-15 { [0.0, 0.0, 1.0] } else { mul(a, 1.0 / n) }
}

pub fn quant<const N: usize>(p: [f64; N], digits: i32) -> [f64; N] {
    p.map(|c| round_nd(c, digits))
}

pub fn almost(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basics() {
        assert_eq!(cross([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]), [0.0, 0.0, 1.0]);
        assert_eq!(unit([0.0, 0.0, 0.0]), [0.0, 0.0, 1.0]);
        assert_eq!(unit([0.0, 3.0, 0.0]), [0.0, 1.0, 0.0]);
        assert_eq!(quant([1.00049, -2.0006], 3), [1.0, -2.001]);
        assert!(almost(1.0, 1.0 + 1e-7, 1e-6));
    }
}
