//! Vectors, frames, placements and the few numeric methods the kernel rests on.

use std::f64::consts::{PI, TAU};

pub type Vec3 = [f64; 3];
pub type Vec2 = [f64; 2];

pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn mul(a: Vec3, k: f64) -> Vec3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

/// `a + b * k`
pub fn along(a: Vec3, b: Vec3, k: f64) -> Vec3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

pub fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn norm(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}

pub fn dist(a: Vec3, b: Vec3) -> f64 {
    norm(sub(a, b))
}

/// The direction of `a`, or `None` when it has no length to speak of.
pub fn unit(a: Vec3) -> Option<Vec3> {
    let n = norm(a);
    (n > 1e-300 && n.is_finite()).then(|| mul(a, 1.0 / n))
}

/// A direction square to the unit vector `z`, for placements that name none. Any would do; this is the one
/// OpenCascade was seen to take, so that angles are counted from the same place: the smallest part of `z` is left out
/// and the other two change places.
pub fn any_normal(z: Vec3) -> Vec3 {
    let [a, b, c] = z.map(f64::abs);
    let (p, q) = if b <= a && b <= c {
        (0, 2)
    } else if a <= b && a <= c {
        (1, 2)
    } else {
        (0, 1)
    };
    let sign = if z[p].abs() > z[q].abs() { -1.0 } else { 1.0 };
    let mut x = [0.0; 3];
    x[p] = z[q] * sign;
    x[q] = -z[p] * sign;
    unit(x).unwrap_or([1.0, 0.0, 0.0])
}

/// A place with three directions square to each other. `y` is kept, because a mirrored placement makes a left-handed
/// frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub o: Vec3,
    pub x: Vec3,
    pub y: Vec3,
    pub z: Vec3,
}

impl Frame {
    pub const WORLD: Frame = Frame { o: [0.0; 3], x: [1.0, 0.0, 0.0], y: [0.0, 1.0, 0.0], z: [0.0, 0.0, 1.0] };

    /// The frame of an axis placement: `z` counts, `x` is turned square to it.
    pub fn new(o: Vec3, z: Vec3, x: Option<Vec3>) -> Frame {
        let z = unit(z).unwrap_or([0.0, 0.0, 1.0]);
        let x = x.and_then(unit).and_then(|x| {
            let flat = along(x, z, -dot(x, z));
            // Already square: keep the file's own digits.
            if dot(x, z).abs() < 1e-15 { Some(x) } else { (norm(flat) > 1e-9).then(|| unit(flat)).flatten() }
        });
        let x = x.unwrap_or_else(|| any_normal(z));
        Frame { o, x, y: cross(z, x), z }
    }

    pub fn point(&self, p: Vec3) -> Vec3 {
        add(self.o, self.vector(p))
    }

    pub fn vector(&self, p: Vec3) -> Vec3 {
        std::array::from_fn(|i| self.x[i] * p[0] + self.y[i] * p[1] + self.z[i] * p[2])
    }

    /// Coordinates of a point in this frame.
    pub fn local(&self, p: Vec3) -> Vec3 {
        self.local_vector(sub(p, self.o))
    }

    pub fn local_vector(&self, d: Vec3) -> Vec3 {
        [dot(d, self.x), dot(d, self.y), dot(d, self.z)]
    }

    pub fn right_handed(&self) -> bool {
        dot(cross(self.x, self.y), self.z) > 0.0
    }
}

/// A movement: turn (or mirror), even scale, shift.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Columns of the turning part, unit vectors.
    pub turn: [Vec3; 3],
    pub scale: f64,
    pub shift: Vec3,
}

impl Placement {
    pub const IDENTITY: Placement = Placement { turn: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], scale: 1.0, shift: [0.0; 3] };

    /// Takes what is described in `from` to the same place in `to`.
    pub fn between(from: &Frame, to: &Frame, scale: f64) -> Placement {
        let turn = std::array::from_fn(|k| {
            // Row k of the turned-back frame: what the world axis k is in `from`, carried over to `to`.
            let local = [from.x[k], from.y[k], from.z[k]];
            to.vector(local)
        });
        let mut made = Placement { turn, scale, shift: [0.0; 3] };
        made.shift = sub(to.o, made.point(from.o));
        made
    }

    /// Turned by `angle` about the axis through `at`, then moved by `offset`.
    pub fn turned(at: Vec3, axis: Vec3, angle: f64, offset: Vec3) -> Placement {
        let mut made = Placement::IDENTITY;
        if angle != 0.0 {
            let f = Frame::new(at, axis, None);
            let (s, c) = angle.sin_cos();
            let to = Frame { x: along(mul(f.x, c), f.y, s), y: along(mul(f.y, c), f.x, -s), ..f };
            made = Placement::between(&f, &to, 1.0);
        }
        made.shift = add(made.shift, offset);
        made
    }

    pub fn is_identity(&self) -> bool {
        *self == Placement::IDENTITY
    }

    pub fn direction(&self, d: Vec3) -> Vec3 {
        std::array::from_fn(|i| self.turn[0][i] * d[0] + self.turn[1][i] * d[1] + self.turn[2][i] * d[2])
    }

    pub fn point(&self, p: Vec3) -> Vec3 {
        add(mul(self.direction(p), self.scale), self.shift)
    }

    pub fn frame(&self, f: &Frame) -> Frame {
        Frame { o: self.point(f.o), x: self.direction(f.x), y: self.direction(f.y), z: self.direction(f.z) }
    }

    /// First `inner`, then this one.
    pub fn after(&self, inner: &Placement) -> Placement {
        Placement { turn: std::array::from_fn(|k| self.direction(inner.turn[k])), scale: self.scale * inner.scale, shift: self.point(inner.shift) }
    }
}

/// An axis-aligned box. Starts out empty.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

impl Bounds {
    pub const EMPTY: Bounds = Bounds { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };

    pub fn is_empty(&self) -> bool {
        self.min[0] > self.max[0]
    }

    pub fn include(&mut self, p: Vec3) {
        for (i, v) in p.into_iter().enumerate() {
            self.min[i] = self.min[i].min(v);
            self.max[i] = self.max[i].max(v);
        }
    }

    pub fn join(&mut self, other: &Bounds) {
        if !other.is_empty() {
            self.include(other.min);
            self.include(other.max);
        }
    }

    pub fn grown(&self, by: f64) -> Bounds {
        Bounds { min: self.min.map(|v| v - by), max: self.max.map(|v| v + by) }
    }

    pub fn holds(&self, p: Vec3) -> bool {
        (0..3).all(|i| self.min[i] <= p[i] && p[i] <= self.max[i])
    }

    pub fn diagonal(&self) -> f64 {
        if self.is_empty() { 0.0 } else { dist(self.min, self.max) }
    }

    /// Whether the ray from `o` along `d` passes through the box ahead of its start.
    pub fn meets_ray(&self, o: Vec3, d: Vec3) -> bool {
        let (mut near, mut far) = (0.0_f64, f64::INFINITY);
        for i in 0..3 {
            if d[i].abs() < 1e-300 {
                if o[i] < self.min[i] || o[i] > self.max[i] {
                    return false;
                }
                continue;
            }
            let (a, b) = ((self.min[i] - o[i]) / d[i], (self.max[i] - o[i]) / d[i]);
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        near <= far
    }
}

/// `angle` brought into one turn from zero. A hair below zero counts as zero, not as a whole turn.
pub fn one_turn(angle: f64) -> f64 {
    into_period(angle, TAU)
}

pub fn into_period(value: f64, period: f64) -> f64 {
    let v = value - period * (value / period).floor();
    if v > period * (1.0 - 1e-10) { v - period } else { v }
}

/// `value` moved by whole periods to lie as close as possible to `near`.
pub fn close_to(value: f64, near: f64, period: f64) -> f64 {
    value - period * ((value - near) / period).round()
}

/// Points and weights of the Gauss-Legendre rule on -1..1, found by Newton's method on the Legendre polynomial.
pub struct Gauss<const N: usize> {
    pub x: [f64; N],
    pub w: [f64; N],
}

impl<const N: usize> Gauss<N> {
    pub fn new() -> Self {
        let (mut x, mut w) = ([0.0; N], [0.0; N]);
        for i in 0..N {
            let mut z = (PI * (i as f64 + 0.75) / (N as f64 + 0.5)).cos();
            let mut slope = 1.0;
            for _ in 0..100 {
                let (mut p, mut before) = (1.0, 0.0);
                for k in 0..N {
                    let next = ((2 * k + 1) as f64 * z * p - k as f64 * before) / (k + 1) as f64;
                    before = p;
                    p = next;
                }
                slope = N as f64 * (z * p - before) / (z * z - 1.0);
                let step = p / slope;
                z -= step;
                if step.abs() < 1e-16 {
                    break;
                }
            }
            x[i] = z;
            w[i] = 2.0 / ((1.0 - z * z) * slope * slope);
        }
        Gauss { x, w }
    }

    /// Calls `f` with each point of the rule on `a..b` and its weight.
    pub fn each(&self, a: f64, b: f64, mut f: impl FnMut(f64, f64)) {
        let (mid, half) = ((a + b) / 2.0, (b - a) / 2.0);
        for (x, w) in self.x.iter().zip(&self.w) {
            f(mid + half * x, half * w);
        }
    }
}

impl<const N: usize> Default for Gauss<N> {
    fn default() -> Self {
        Self::new()
    }
}

/// Real roots of a polynomial (lowest power first) in `lo..hi`, in rising order. Between two neighbouring roots of its
/// slope a polynomial has at most one root, so each is closed in by halving.
pub fn poly_roots(c: &[f64], lo: f64, hi: f64) -> Vec<f64> {
    let largest = c.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    let mut c = c;
    while let Some((&top, rest)) = c.split_last() {
        if top.abs() > largest * 1e-14 {
            break;
        }
        c = rest;
    }
    let value = |x: f64| c.iter().rev().fold(0.0, |sum, k| sum * x + k);
    match c.len() {
        0 | 1 => Vec::new(),
        2 => Some(-c[0] / c[1]).filter(|x| (lo..=hi).contains(x)).into_iter().collect(),
        _ => {
            let slope: Vec<f64> = c.iter().enumerate().skip(1).map(|(k, v)| v * k as f64).collect();
            let mut stops = vec![lo];
            stops.extend(poly_roots(&slope, lo, hi));
            stops.push(hi);
            let mut found: Vec<f64> = Vec::new();
            for pair in stops.windows(2) {
                let (mut a, mut b) = (pair[0], pair[1]);
                let (fa, fb) = (value(a), value(b));
                if fa == 0.0 {
                    found.push(a);
                }
                if fa * fb < 0.0 {
                    for _ in 0..200 {
                        let m = (a + b) / 2.0;
                        if m <= a || m >= b {
                            break;
                        }
                        if value(m) * fa > 0.0 { a = m } else { b = m }
                    }
                    found.push((a + b) / 2.0);
                }
            }
            if value(hi) == 0.0 {
                found.push(hi);
            }
            found.dedup();
            found
        }
    }
}

/// The lowest and highest value of a smooth function on `stops[0]..stops[last]`. Each piece between two stops is
/// scanned, then the best places are closed in by golden section.
pub fn extremes(stops: &[f64], scan: usize, f: impl Fn(f64) -> f64) -> [f64; 2] {
    let mut at: Vec<f64> = Vec::with_capacity((stops.len() - 1) * scan + 1);
    for pair in stops.windows(2) {
        at.extend((0..scan).map(|k| pair[0] + (pair[1] - pair[0]) * k as f64 / scan as f64));
    }
    at.extend(stops.last());
    let values: Vec<f64> = at.iter().map(|&t| f(t)).collect();
    let mut best = [f64::INFINITY, f64::NEG_INFINITY];
    for (side, sign) in [(0, 1.0), (1, -1.0)] {
        let mut low = values.iter().fold(f64::INFINITY, |m, v| m.min(v * sign));
        for i in 0..at.len() {
            let here = values[i] * sign;
            let left = if i > 0 { values[i - 1] * sign } else { here };
            let right = if i + 1 < at.len() { values[i + 1] * sign } else { here };
            // Only a dip whose neighbours could still lead below the best value so far.
            if here > left || here > right || here - (left - here).max(right - here) > low {
                continue;
            }
            let (mut a, mut b) = (at[i.saturating_sub(1)], at[(i + 1).min(at.len() - 1)]);
            const G: f64 = 0.618_033_988_749_894_9;
            let (mut c, mut d) = (b - G * (b - a), a + G * (b - a));
            let (mut fc, mut fd) = (f(c) * sign, f(d) * sign);
            for _ in 0..60 {
                if fc < fd {
                    (b, d, fd) = (d, c, fc);
                    c = b - G * (b - a);
                    fc = f(c) * sign;
                } else {
                    (a, c, fc) = (c, d, fd);
                    d = a + G * (b - a);
                    fd = f(d) * sign;
                }
            }
            low = low.min(fc).min(fd);
        }
        best[side] = low * sign;
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roots_of_a_quartic() {
        // (x-1)(x-2)(x+3)(x-4)
        let r = poly_roots(&[-24.0, 34.0, -7.0, -4.0, 1.0], -10.0, 10.0);
        for (a, b) in r.iter().zip([-3.0, 1.0, 2.0, 4.0]) {
            assert!((a - b).abs() < 1e-12, "{r:?}");
        }
        assert_eq!(r.len(), 4);
        assert!(poly_roots(&[1.0, 0.0, 1.0], -10.0, 10.0).is_empty());
    }

    #[test]
    fn gauss_rule_is_exact_for_its_degree() {
        let mut sum = 0.0;
        Gauss::<8>::new().each(0.0, 2.0, |x, w| sum += w * x.powi(15));
        assert!((sum / 4096.0 - 1.0).abs() < 1e-13);
    }

    #[test]
    fn extremes_are_found_between_the_scan_points() {
        let [lo, hi] = extremes(&[0.0, 7.0], 9, f64::sin);
        assert!((lo + 1.0).abs() < 1e-14 && (hi - 1.0).abs() < 1e-14);
    }

    #[test]
    fn placements_undo_and_chain() {
        let a = Frame::new([1.0, 2.0, 3.0], [0.0, 1.0, 1.0], Some([1.0, 0.0, 0.0]));
        let b = Frame::new([-4.0, 0.0, 9.0], [1.0, 0.0, 0.0], None);
        let there = Placement::between(&a, &b, 1.0);
        let back = Placement::between(&b, &a, 1.0);
        let p = [0.3, -7.0, 2.0];
        assert!(dist(back.after(&there).point(p), p) < 1e-14);
        assert!(dist(there.point(a.o), b.o) < 1e-14);
        assert!(dist(there.direction(a.z), b.z) < 1e-14);
        let turned = Placement::turned([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], PI / 2.0, [0.0, 0.0, 5.0]);
        assert!(dist(turned.point([2.0, 0.0, 0.0]), [1.0, 1.0, 5.0]) < 1e-14);
    }
}
