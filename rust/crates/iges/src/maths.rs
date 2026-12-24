//! Vectors and movements.

pub type V3 = [f64; 3];
pub type V2 = [f64; 2];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn mul(a: V3, k: f64) -> V3 {
    a.map(|x| x * k)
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

pub fn middle(a: V3, b: V3) -> V3 {
    mul(add(a, b), 0.5)
}

pub fn unit(a: V3) -> Option<V3> {
    let n = norm(a);
    (n > 1e-100 && n.is_finite()).then(|| mul(a, 1.0 / n))
}

/// A direction square to the unit vector `z`. Any would do; this is the one OpenCascade was seen to take, so that the
/// parameters of a plane begin at the same place: the smallest part of `z` is left out, the other two change places.
pub fn any_square(z: V3) -> V3 {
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

/// A place with three directions square to each other; `z` is always `x` cross `y`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub o: V3,
    pub x: V3,
    pub y: V3,
}

impl Frame {
    pub fn new(o: V3, z: V3, x: Option<V3>) -> Option<Frame> {
        let z = unit(z)?;
        let x = x.and_then(|x| unit(along(x, z, -dot(x, z)))).unwrap_or_else(|| any_square(z));
        Some(Frame { o, x, y: cross(z, x) })
    }

    pub fn z(&self) -> V3 {
        cross(self.x, self.y)
    }

    pub fn point(&self, p: V3) -> V3 {
        let z = self.z();
        std::array::from_fn(|i| self.o[i] + self.x[i] * p[0] + self.y[i] * p[1] + z[i] * p[2])
    }

    pub fn local(&self, p: V3) -> V3 {
        let d = sub(p, self.o);
        [dot(d, self.x), dot(d, self.y), dot(d, self.z())]
    }
}

/// A movement as a transformation matrix entity gives it; it may mirror, and with a subfigure also scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Move {
    pub rows: [V3; 3],
    pub shift: V3,
}

impl Move {
    pub const NONE: Move = Move { rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], shift: [0.0; 3] };

    pub fn scaled(k: f64, shift: V3) -> Move {
        Move { rows: [[k, 0.0, 0.0], [0.0, k, 0.0], [0.0, 0.0, k]], shift }
    }

    pub fn vector(&self, v: V3) -> V3 {
        self.rows.map(|r| dot(r, v))
    }

    pub fn point(&self, p: V3) -> V3 {
        add(self.vector(p), self.shift)
    }

    /// First `inner`, then this one.
    pub fn after(&self, inner: &Move) -> Move {
        let column = |k: usize| self.vector([inner.rows[0][k], inner.rows[1][k], inner.rows[2][k]]);
        let c = [column(0), column(1), column(2)];
        Move { rows: std::array::from_fn(|i| [c[0][i], c[1][i], c[2][i]]), shift: self.point(inner.shift) }
    }

    /// The factor by which all lengths grow; `None` when the matrix stretches or skews.
    pub fn scale(&self) -> Option<f64> {
        let c: [V3; 3] = std::array::from_fn(|k| self.rows.map(|r| r[k]));
        let k = norm(c[0]);
        // The matrices of real files are rounded to a few digits.
        let slack = k * 1e-4;
        let even = c.iter().all(|v| (norm(*v) - k).abs() < slack) && [(0, 1), (0, 2), (1, 2)].iter().all(|&(i, j)| dot(c[i], c[j]).abs() < slack * k);
        (even && k > 1e-100 && k.is_finite()).then_some(k)
    }

    pub fn frame(&self, f: &Frame) -> Option<Frame> {
        let x = unit(self.vector(f.x))?;
        let y = self.vector(f.y);
        Some(Frame { o: self.point(f.o), x, y: unit(along(y, x, -dot(x, y)))? })
    }
}
