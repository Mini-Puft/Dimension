//! Cutting polylines off at a circle or at a line.

use dimension_geom::geom2d::{self as g, Pt};

use crate::view::HalfPlane;

pub type Polyline = Vec<Pt>;

/// Keeps the parts of each polyline that lie inside a circle.
pub fn clip_circle(lines: &[Polyline], center: Pt, radius: f64) -> Vec<Polyline> {
    let r2 = radius * radius;
    let inside = |p: Pt| (p[0] - center[0]) * (p[0] - center[0]) + (p[1] - center[1]) * (p[1] - center[1]) <= r2;
    // Where the segment meets the circle, as shares of its length: none, one or two.
    let hits = |a: Pt, b: Pt| -> Vec<f64> {
        let (ax, ay) = (a[0] - center[0], a[1] - center[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let aa = dx * dx + dy * dy;
        if aa < 1e-18 {
            return Vec::new();
        }
        let bb = 2.0 * (ax * dx + ay * dy);
        let cc = ax * ax + ay * ay - r2;
        let disc = bb * bb - 4.0 * aa * cc;
        if disc <= 0.0 {
            return Vec::new();
        }
        let root = disc.sqrt();
        [(-bb - root) / (2.0 * aa), (-bb + root) / (2.0 * aa)].into_iter().filter(|t| (0.0..=1.0).contains(t)).collect()
    };
    let mut out = Vec::new();
    for line in lines {
        let mut run: Polyline = Vec::new();
        for (a, b) in line.windows(2).map(|w| (w[0], w[1])) {
            let ts = hits(a, b);
            match (inside(a), inside(b)) {
                (true, true) => {
                    if run.is_empty() {
                        run.push(a);
                    }
                    run.push(b);
                }
                (true, false) => {
                    if run.is_empty() {
                        run.push(a);
                    }
                    run.extend(ts.last().map(|&t| g::lerp(a, b, t)));
                    if run.len() >= 2 {
                        out.push(std::mem::take(&mut run));
                    }
                    run.clear();
                }
                (false, true) => run = vec![ts.first().map_or(a, |&t| g::lerp(a, b, t)), b],
                (false, false) => {
                    if let [t0, t1] = ts[..] {
                        out.push(vec![g::lerp(a, b, t0), g::lerp(a, b, t1)]);
                    }
                }
            }
        }
        if run.len() >= 2 {
            out.push(run);
        }
    }
    out
}

/// Keeps the parts of each polyline on one side of a line parallel to an axis.
pub fn clip_half(lines: &[Polyline], half: HalfPlane) -> Vec<Polyline> {
    let HalfPlane { axis, sign, limit } = half;
    let keep = |p: Pt| p[axis] * sign >= limit;
    let mut out = Vec::new();
    for line in lines {
        let mut run: Polyline = Vec::new();
        for (a, b) in line.windows(2).map(|w| (w[0], w[1])) {
            let cut = || g::lerp(a, b, (limit * sign - a[axis]) / (b[axis] - a[axis]));
            match (keep(a), keep(b)) {
                (true, stays) => {
                    if run.is_empty() {
                        run.push(a);
                    }
                    run.push(if stays { b } else { cut() });
                    if !stays {
                        out.push(std::mem::take(&mut run));
                    }
                }
                (false, true) => run = vec![cut(), b],
                (false, false) => {
                    if run.len() >= 2 {
                        out.push(std::mem::take(&mut run));
                    }
                    run.clear();
                }
            }
        }
        if run.len() >= 2 {
            out.push(run);
        }
    }
    out
}
