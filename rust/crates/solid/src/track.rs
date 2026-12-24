//! An edge as seen in the parameters of a face.
//!
//! No curve is fitted there. The exact parameters of a point follow from the edge's own curve and the inverse of the
//! surface; the track only remembers a coarse line through them, which tells the turn a periodic parameter is in and
//! gives a quick first answer to containment questions.

use crate::curve::Curve;
use crate::math::*;
use crate::surface::Surface;

#[derive(Debug, Clone)]
pub struct Track {
    /// Rising parameters of the edge's curve.
    pub t: Vec<f64>,
    pub uv: Vec<Vec2>,
    /// How far the true line may leave the straight piece from point `i` to `i + 1`, in parameters.
    pub bulge: Vec<f64>,
    /// Straight in the parameters: the point-like edge at a pole, which has no curve.
    pub straight: bool,
}

/// A piece may leave its chord by this share of its length before it is halved.
const FLATNESS: f64 = 0.05;
/// Halvings allowed for one edge. An edge that brushes a pole a hair beside it can make the turn jump at every step.
pub(crate) const HALVINGS: usize = 1000;

impl Track {
    /// The point-like edge at a pole.
    pub fn along_pole(from: Vec2, to: Vec2) -> Track {
        Track { t: vec![0.0, 1.0], uv: vec![from, to], bulge: vec![0.0], straight: true }
    }

    pub fn trace(surface: &Surface, curve: &Curve, range: [f64; 2]) -> Track {
        let periods = surface.periods();
        let whole = range[1] - range[0];
        let find = |t: f64, before: Option<Vec2>| -> Vec2 {
            let mut uv = surface.invert(curve.point(t), before);
            if let Some(pole) = surface.pole(uv) {
                // The parameter that runs on the spot is the one the edge arrives with.
                let inside = if t - range[0] < whole / 2.0 { t + whole * 1e-6 } else { t - whole * 1e-6 };
                uv[pole.free] = surface.invert(curve.point(inside), before)[pole.free];
            }
            if let Some(b) = before {
                for k in 0..2 {
                    if let Some(period) = periods[k] {
                        uv[k] = close_to(uv[k], b[k], period);
                    }
                }
            }
            uv
        };
        let flat = matches!((surface, curve), (Surface::Plane { .. }, Curve::Line { .. }));
        let mut made = Track { t: vec![range[0]], uv: vec![find(range[0], None)], bulge: Vec::new(), straight: false };
        let stops = curve.stops(range);
        let most = stops.len() + HALVINGS;
        for w in stops.windows(2) {
            if flat {
                made.push(w[1], find(w[1], made.uv.last().copied()), 0.0);
            } else {
                made.follow(surface, &find, &periods, w[1], most, 0);
            }
        }
        made
    }

    fn push(&mut self, t: f64, uv: Vec2, bulge: f64) {
        self.t.push(t);
        self.uv.push(uv);
        self.bulge.push(bulge);
    }

    /// Adds points up to `to`, halving until the pieces are nearly straight and no jump of a period can hide in one.
    fn follow(&mut self, surface: &Surface, find: &impl Fn(f64, Option<Vec2>) -> Vec2, periods: &[Option<f64>; 2], to: f64, most: usize, depth: usize) {
        let (from, a) = (self.t[self.t.len() - 1], self.uv[self.uv.len() - 1]);
        let mid = find((from + to) / 2.0, Some(a));
        let b = find(to, Some(mid));
        let quarter = [find(from + (to - from) * 0.25, Some(a)), find(from + (to - from) * 0.75, Some(mid))];
        let off = |p: Vec2, k: f64| [p[0] - a[0] - (b[0] - a[0]) * k, p[1] - a[1] - (b[1] - a[1]) * k];
        let (_, du, dv) = surface.d1(mid);
        let size = |d: Vec2| (d[0] * norm(du)).hypot(d[1] * norm(dv));
        let offs = [off(quarter[0], 0.25), off(mid, 0.5), off(quarter[1], 0.75)];
        let bent = offs.iter().map(|&d| size(d)).fold(0.0, f64::max);
        let jump = (0..2).any(|k| periods[k].is_some_and(|p| (mid[k] - a[k]).abs().max((b[k] - mid[k]).abs()) > p / 8.0));
        if depth < 30 && self.bulge.len() < most && (jump || (depth < 12 && bent > 1e-9 && bent > FLATNESS * size([b[0] - a[0], b[1] - a[1]]))) {
            self.follow(surface, find, periods, (from + to) / 2.0, most, depth + 1);
            self.follow(surface, find, periods, to, most, depth + 1);
        } else {
            let bulge = offs.iter().map(|d| d[0].abs().max(d[1].abs())).fold(0.0, f64::max);
            self.push(to, b, bulge * 2.0);
        }
    }

    pub fn first(&self) -> Vec2 {
        self.uv[0]
    }

    pub fn last(&self) -> Vec2 {
        self.uv[self.uv.len() - 1]
    }

    /// The end the walk starts from, when the edge is taken in the given sense.
    pub fn start(&self, reversed: bool) -> Vec2 {
        if reversed { self.last() } else { self.first() }
    }

    pub fn end(&self, reversed: bool) -> Vec2 {
        self.start(!reversed)
    }

    pub fn shift(&mut self, axis: usize, by: f64) {
        for uv in &mut self.uv {
            uv[axis] += by;
        }
    }

    /// The exact parameters on the surface at `t`.
    pub fn at(&self, surface: &Surface, curve: Option<&Curve>, t: f64) -> Vec2 {
        let i = self.t.partition_point(|&x| x <= t).clamp(1, self.t.len() - 1) - 1;
        let k = ((t - self.t[i]) / (self.t[i + 1] - self.t[i])).clamp(0.0, 1.0);
        let (a, b) = (self.uv[i], self.uv[i + 1]);
        let near = [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
        let Some(curve) = curve.filter(|_| !self.straight) else { return near };
        if t == self.t[i] {
            return a;
        }
        if t == self.t[i + 1] {
            return b;
        }
        let mut uv = surface.invert(curve.point(t), Some(near));
        for (axis, period) in surface.periods().into_iter().enumerate() {
            if let Some(period) = period {
                uv[axis] = close_to(uv[axis], near[axis], period);
            }
        }
        if let Some(pole) = surface.pole(uv) {
            uv[pole.free] = near[pole.free];
        }
        uv
    }

    /// The part between two parameters.
    pub fn cut(&self, surface: &Surface, curve: Option<&Curve>, range: [f64; 2]) -> Track {
        let mut made = Track { t: vec![range[0]], uv: vec![self.at(surface, curve, range[0])], bulge: Vec::new(), straight: self.straight };
        for i in 0..self.bulge.len() {
            if self.t[i + 1] > range[0] && self.t[i] < range[1] {
                let to = self.t[i + 1].min(range[1]);
                made.push(to, self.at(surface, curve, to), self.bulge[i]);
            }
        }
        made
    }

    /// Lowest and highest value of u (axis 0) or v (axis 1).
    pub fn reach(&self, surface: &Surface, curve: Option<&Curve>, axis: usize) -> [f64; 2] {
        let mut out = [f64::INFINITY, f64::NEG_INFINITY];
        for uv in &self.uv {
            out[0] = out[0].min(uv[axis]);
            out[1] = out[1].max(uv[axis]);
        }
        for (i, &bulge) in self.bulge.iter().enumerate() {
            let (a, b) = (self.uv[i][axis], self.uv[i + 1][axis]);
            // Only pieces that bulge over the best corner so far can go further.
            if bulge > 1e-13 && (a.min(b) - bulge < out[0] || a.max(b) + bulge > out[1]) {
                let found = extremes(&[self.t[i], self.t[i + 1]], 4, |t| self.at(surface, curve, t)[axis]);
                out[0] = out[0].min(found[0]);
                out[1] = out[1].max(found[1]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    #[test]
    fn a_slanted_cut_of_a_cylinder_keeps_its_turn() {
        let s = Surface::Cylinder { frame: Frame::WORLD, radius: 10.0 };
        let k = 0.5f64;
        let m = (1.0 + k * k).sqrt();
        let c = Curve::Ellipse { frame: Frame::new([0.0, 0.0, 20.0], [-k / m, 0.0, 1.0 / m], Some([1.0 / m, 0.0, k / m])), major: 10.0 * m, minor: 10.0 };
        let track = Track::trace(&s, &c, [1.0, 1.0 + TAU]);
        assert!((track.first()[0] - 1.0).abs() < 1e-12 && (track.last()[0] - 1.0 - TAU).abs() < 1e-12);
        assert!((track.at(&s, Some(&c), 7.0)[0] - 7.0).abs() < 1e-12);
        let [lo, hi] = track.reach(&s, Some(&c), 1);
        assert!((lo - 15.0).abs() < 1e-12 && (hi - 25.0).abs() < 1e-12);
    }
}
