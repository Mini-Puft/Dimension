//! The tight box round a shape: where it reaches farthest along each axis.

use crate::math::*;
use crate::region::Side;
use crate::surface::Surface;
use crate::topology::*;

impl Shape {
    pub fn bounds(&self) -> Bounds {
        let mut all = Bounds::EMPTY;
        for f in 0..self.faces.len() {
            all.join(&self.face_bounds(f));
        }
        all
    }

    pub fn face_bounds(&self, face: FaceId) -> Bounds {
        let f = &self.faces[face];
        let mut out = Bounds::EMPTY;
        for c in f.wires.iter().flat_map(|w| &w.coedges) {
            let edge = &self.edges[c.edge];
            match &edge.curve {
                Some(curve) => {
                    for axis in 0..3 {
                        let [lo, hi] = curve.reach(axis_dir(axis), edge.range);
                        out.min[axis] = out.min[axis].min(lo);
                        out.max[axis] = out.max[axis].max(hi);
                    }
                }
                None => out.include(self.vertices[edge.ends[0]]),
            }
        }
        // Surfaces made of straight lines reach farthest at their borders. The others may do so in between, where the
        // normal points along the axis.
        if !matches!(f.surface, Surface::Plane { .. } | Surface::Cylinder { .. } | Surface::Cone { .. } | Surface::Extrusion { .. }) {
            let region = self.region(face);
            for axis in 0..3 {
                for uv in summits(&f.surface, axis_dir(axis), region.u, region.v) {
                    let p = f.surface.point(uv);
                    if (p[axis] < out.min[axis] || p[axis] > out.max[axis]) && region.side(uv) != Side::Out {
                        out.min[axis] = out.min[axis].min(p[axis]);
                        out.max[axis] = out.max[axis].max(p[axis]);
                    }
                }
            }
        }
        out
    }
}

fn axis_dir(axis: usize) -> Vec3 {
    let mut d = [0.0; 3];
    d[axis] = 1.0;
    d
}

/// Places on the surface where its normal is along `dir`.
fn summits(surface: &Surface, dir: Vec3, u: [f64; 2], v: [f64; 2]) -> Vec<Vec2> {
    use std::f64::consts::PI;
    match surface {
        Surface::Sphere { frame, radius } => [1.0, -1.0].map(|s| surface.invert(along(frame.o, dir, radius * s), None)).to_vec(),
        Surface::Torus { frame, .. } => {
            let d = frame.local_vector(dir);
            let out = d[0].hypot(d[1]);
            // Seen along the axis every u is as good as another; one on the face will do.
            let first = if out < 1e-12 { (u[0] + u[1]) / 2.0 } else { d[1].atan2(d[0]) };
            let lift = d[2].atan2(out);
            vec![[first, lift], [first, lift + PI], [first + PI, PI - lift], [first + PI, -lift]]
        }
        _ => free_summits(surface, dir, u, v),
    }
}

/// On a free-form surface: the best corners of a grid, followed uphill by Newton's method.
fn free_summits(surface: &Surface, dir: Vec3, u: [f64; 2], v: [f64; 2]) -> Vec<Vec2> {
    // A face without extent reaches no farther than its border.
    if !(u[1] - u[0] > 0.0 && v[1] - v[0] > 0.0 && u[1] - u[0] < f64::INFINITY && v[1] - v[0] < f64::INFINITY) {
        return Vec::new();
    }
    let grid = |axis: usize, range: [f64; 2]| -> Vec<f64> {
        let mut all: Vec<f64> = surface.stops(axis, range).windows(2).flat_map(|w| (0..8).map(|k| w[0] + (w[1] - w[0]) * k as f64 / 8.0).collect::<Vec<_>>()).collect();
        all.push(range[1]);
        if axis == 0 && matches!(surface, Surface::Revolution { .. }) {
            all = (0..=32).map(|k| range[0] + (range[1] - range[0]) * k as f64 / 32.0).collect();
        }
        all
    };
    let (us, vs) = (grid(0, u), grid(1, v));
    let height = |uv: Vec2| dot(surface.point(uv), dir);
    let h: Vec<Vec<f64>> = us.iter().map(|&u| vs.iter().map(|&v| height([u, v])).collect()).collect();
    let mut found = Vec::new();
    for i in 0..us.len() {
        for j in 0..vs.len() {
            let around = || (i.saturating_sub(1)..=(i + 1).min(us.len() - 1)).flat_map(|a| (j.saturating_sub(1)..=(j + 1).min(vs.len() - 1)).map(move |b| (a, b)));
            if around().all(|(a, b)| h[a][b] <= h[i][j]) || around().all(|(a, b)| h[a][b] >= h[i][j]) {
                found.push(climb(surface, dir, [us[i], vs[j]], u, v));
            }
        }
    }
    found
}

fn climb(surface: &Surface, dir: Vec3, start: Vec2, u: [f64; 2], v: [f64; 2]) -> Vec2 {
    let slope = |uv: Vec2| {
        let (_, du, dv) = surface.d1(uv);
        [dot(du, dir), dot(dv, dir)]
    };
    let mut uv = start;
    let h = [(u[1] - u[0]) * 1e-5, (v[1] - v[0]) * 1e-5];
    for _ in 0..30 {
        let g = slope(uv);
        let (a, b) = (slope([uv[0] + h[0], uv[1]]), slope([uv[0], uv[1] + h[1]]));
        let (a0, b0) = (slope([uv[0] - h[0], uv[1]]), slope([uv[0], uv[1] - h[1]]));
        let m = [[(a[0] - a0[0]) / (2.0 * h[0]), (b[0] - b0[0]) / (2.0 * h[1])], [(a[1] - a0[1]) / (2.0 * h[0]), (b[1] - b0[1]) / (2.0 * h[1])]];
        let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
        if det.is_nan() || det.abs() < 1e-14 {
            break;
        }
        let step = [(g[0] * m[1][1] - g[1] * m[0][1]) / det, (g[1] * m[0][0] - g[0] * m[1][0]) / det];
        let next = [(uv[0] - step[0]).clamp(u[0], u[1]), (uv[1] - step[1]).clamp(v[0], v[1])];
        let moved = (next[0] - uv[0]).abs() / (u[1] - u[0]) + (next[1] - uv[1]).abs() / (v[1] - v[0]);
        uv = next;
        if moved < 1e-13 {
            break;
        }
    }
    uv
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::Curve;

    #[test]
    fn a_face_without_extent_has_no_summits() {
        let circle = Curve::Circle { frame: Frame::new([20.0, 0.0, 0.0], [0.0, 1.0, 0.0], None), radius: 5.0 };
        let ring = Surface::Revolution { curve: circle, frame: Frame::new([0.0; 3], [0.0, 0.0, 1.0], None) };
        assert!(!free_summits(&ring, [0.0, 0.0, 1.0], [0.0, 1.0], [0.0, 6.0]).is_empty());
        for (u, v) in [([1.0, 1.0], [0.0, 6.0]), ([0.0, 1.0], [2.0, 2.0]), ([f64::INFINITY, f64::NEG_INFINITY], [0.0, 1.0])] {
            assert!(free_summits(&ring, [0.0, 0.0, 1.0], u, v).is_empty());
        }
    }
}
