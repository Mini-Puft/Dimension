//! Curves in space, each with its two ends.

use std::f64::consts::TAU;

use crate::maths::*;
use crate::spline::{Pole, Spline, pole};

#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    Line { from: V3, to: V3 },
    /// Circle (both half axes equal) or ellipse, over a range of angles.
    Round { frame: Frame, major: f64, minor: f64, range: [f64; 2] },
    /// Points `(t² / 4 focal, t)`.
    Parabola { frame: Frame, focal: f64, range: [f64; 2] },
    /// Points `(major cosh t, minor sinh t)`.
    Hyperbola { frame: Frame, major: f64, minor: f64, range: [f64; 2] },
    Spline(Spline),
}

impl Curve {
    pub fn range(&self) -> [f64; 2] {
        match self {
            Curve::Line { .. } => [0.0, 1.0],
            Curve::Round { range, .. } | Curve::Parabola { range, .. } | Curve::Hyperbola { range, .. } => *range,
            Curve::Spline(s) => s.knots.domain(),
        }
    }

    /// The parameters are those of IGES: 0 to 1 on a line, the angle on a circle.
    pub fn point(&self, t: f64) -> V3 {
        match self {
            Curve::Line { from, to } => along(*from, sub(*to, *from), t),
            Curve::Round { frame, major, minor, .. } => frame.point([major * t.cos(), minor * t.sin(), 0.0]),
            Curve::Parabola { frame, focal, .. } => frame.point([t * t / (4.0 * focal), t, 0.0]),
            Curve::Hyperbola { frame, major, minor, .. } => frame.point([major * t.cosh(), minor * t.sinh(), 0.0]),
            Curve::Spline(s) => s.point(t),
        }
    }

    pub fn ends(&self) -> [V3; 2] {
        self.range().map(|t| self.point(t))
    }

    /// Parameters between which the curve is smooth and does not bend far.
    pub fn stops(&self) -> Vec<f64> {
        let [a, b] = self.range();
        let even = |n: usize| (0..=n).map(|k| if k == n { b } else { a + (b - a) * k as f64 / n as f64 }).collect();
        match self {
            Curve::Line { .. } => vec![a, b],
            Curve::Round { .. } => even(((b - a) / (TAU / 8.0) - 1e-9).ceil().max(1.0) as usize),
            Curve::Spline(s) => s.knots.stops(),
            _ => even(4),
        }
    }

    /// Points along the curve, close enough together to follow it, without its ends.
    pub fn samples(&self, each: usize) -> Vec<V3> {
        let mut all = Vec::new();
        for w in self.stops().windows(2) {
            all.extend((0..each).map(|k| self.point(w[0] + (w[1] - w[0]) * (k as f64 + 0.5) / each as f64)));
        }
        all
    }

    /// How far the curve gets from its start.
    pub fn width(&self) -> f64 {
        let start = self.ends()[0];
        self.samples(2).iter().map(|&p| dist(p, start)).fold(0.0, f64::max)
    }

    /// No longer than `size` all over.
    pub fn is_point(&self, size: f64) -> bool {
        let [start, end] = self.ends();
        dist(start, end) <= size && self.width() <= size
    }

    /// `None` when a matrix that skews meets a curve that cannot follow.
    pub fn moved(&self, by: &Move) -> Option<Curve> {
        match self {
            Curve::Line { from, to } => return Some(Curve::Line { from: by.point(*from), to: by.point(*to) }),
            Curve::Spline(s) => return Some(Curve::Spline(s.moved(by))),
            _ => {}
        }
        let k = by.scale()?;
        // The frame takes the mirroring in; the points keep their parameters.
        Some(match self {
            Curve::Round { frame, major, minor, range } => Curve::Round { frame: by.frame(frame)?, major: major * k, minor: minor * k, range: *range },
            Curve::Parabola { frame, focal, range } => Curve::Parabola { frame: by.frame(frame)?, focal: focal * k, range: range.map(|t| t * k) },
            Curve::Hyperbola { frame, major, minor, range } => Curve::Hyperbola { frame: by.frame(frame)?, major: major * k, minor: minor * k, range: *range },
            Curve::Line { .. } | Curve::Spline(_) => return None,
        })
    }

    /// The same points as a spline.
    pub fn as_spline(&self) -> Option<Spline> {
        // A piece of a conic is one with three poles, the middle one where the tangents at its ends meet.
        let conic = |corner: V3, w: f64, [a, b]: [f64; 2]| {
            let poles = vec![pole(self.point(a), 1.0), pole(corner, w), pole(self.point(b), 1.0)];
            Spline::new(2, vec![a, a, a, b, b, b], poles)
        };
        match self {
            Curve::Line { from, to } => Spline::broken_line(&[*from, *to]),
            Curve::Spline(s) => Some(s.clone()),
            Curve::Round { frame, major, minor, range } => {
                let pieces = ((range[1] - range[0]) / (TAU / 4.0) - 1e-9).ceil().max(1.0);
                let half = (range[1] - range[0]) / pieces / 2.0;
                let w = half.cos();
                let stops: Vec<f64> = (0..=pieces as usize).map(|k| range[0] + 2.0 * half * k as f64).collect();
                let at = |t: f64, k: f64| frame.point([major * t.cos() / k, minor * t.sin() / k, 0.0]);
                let arcs: Vec<Vec<Pole>> = stops.windows(2).map(|s| vec![pole(at(s[0], 1.0), 1.0), pole(at(s[0] + half, w), w), pole(at(s[1], 1.0), 1.0)]).collect();
                Spline::from_pieces(2, &stops, &arcs)
            }
            Curve::Parabola { frame, focal, range: [a, b] } => conic(frame.point([a * b / (4.0 * focal), (a + b) / 2.0, 0.0]), 1.0, [*a, *b]),
            Curve::Hyperbola { frame, major, minor, range: [a, b] } => {
                let (m, w) = ((a + b) / 2.0, ((b - a) / 2.0).cosh());
                conic(frame.point([major * m.cosh() / w, minor * m.sinh() / w, 0.0]), w, [*a, *b])
            }
        }
    }

    /// The part between two parameters.
    pub fn cut(&self, a: f64, b: f64) -> Option<Curve> {
        let mut part = self.clone();
        match &mut part {
            Curve::Line { from, to } => (*from, *to) = (self.point(a), self.point(b)),
            Curve::Round { range, .. } | Curve::Parabola { range, .. } | Curve::Hyperbola { range, .. } => *range = [a, b],
            Curve::Spline(s) => *s = s.cut(a, b)?,
        }
        (b > a).then_some(part)
    }

    /// Pieces without corners. A curve without corners comes back as it is.
    pub fn smooth_pieces(self) -> Vec<Curve> {
        let pieces = if let Curve::Spline(s) = &self { s.smooth_pieces() } else { Vec::new() };
        if pieces.len() < 2 { vec![self] } else { pieces.into_iter().map(Curve::Spline).collect() }
    }

    /// The places inside where the knots would let the curve have a corner, as shares of its range.
    pub fn loose_places(&self) -> Vec<f64> {
        let [a, b] = self.range();
        if let Curve::Spline(s) = self { s.loose_knots().into_iter().map(|t| (t - a) / (b - a)).collect() } else { Vec::new() }
    }

    /// The pieces between places given as rising shares of the range.
    pub fn divided(self, places: &[f64]) -> Vec<Curve> {
        let [a, b] = self.range();
        let stops: Vec<f64> = [a].into_iter().chain(places.iter().map(|k| a + (b - a) * k)).chain([b]).collect();
        let pieces: Option<Vec<Curve>> = stops.windows(2).map(|w| self.cut(w[0], w[1])).collect();
        pieces.filter(|p| p.len() > 1).unwrap_or_else(|| vec![self])
    }

    /// A curve through the points of a path that is given by a function, within `size` of it everywhere.
    pub fn along_path(stops: &[f64], size: f64, path: &impl Fn(f64) -> V3) -> Option<Curve> {
        let mut knots = vec![*stops.first()?];
        let mut pieces = Vec::new();
        // Halve each stretch until the cubic through its ends with the right slopes keeps to the path.
        let mut open: Vec<(f64, f64, usize)> = stops.windows(2).rev().map(|w| (w[0], w[1], 0)).collect();
        while let Some((a, b, depth)) = open.pop() {
            let h = b - a;
            let slope = |t: f64, step: f64| {
                let (here, one, two) = (path(t), path(t + step), path(t + 2.0 * step));
                std::array::from_fn::<f64, 3, _>(|i| (4.0 * one[i] - two[i] - 3.0 * here[i]) / (2.0 * step))
            };
            let (p, q, dp, dq) = (path(a), path(b), slope(a, h * 1e-4), slope(b, -h * 1e-4));
            let piece: Vec<Pole> = [p, along(p, dp, h / 3.0), along(q, dq, -h / 3.0), q].map(|x| pole(x, 1.0)).to_vec();
            let one = Spline::from_pieces(3, &[a, b], std::slice::from_ref(&piece))?;
            let off = [0.25, 0.5, 0.75].iter().map(|k| dist(one.point(a + h * k), path(a + h * k))).fold(0.0, f64::max);
            if !off.is_finite() {
                return None;
            }
            if off > size && depth < 10 {
                open.extend([((a + b) / 2.0, b, depth + 1), (a, (a + b) / 2.0, depth + 1)]);
            } else {
                knots.push(b);
                pieces.push(piece);
            }
        }
        Some(Curve::Spline(Spline::from_pieces(3, &knots, &pieces)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conics_as_splines_keep_their_points() {
        let frame = Frame::new([1.0, 2.0, 3.0], [1.0, 1.0, 0.3], None).unwrap();
        let on_ellipse = |p: V3| ((frame.local(p)[0] / 5.0).powi(2) + (frame.local(p)[1] / 3.0).powi(2) - 1.0).abs();
        let on_hyperbola = |p: V3| ((frame.local(p)[0] / 5.0).powi(2) - (frame.local(p)[1] / 3.0).powi(2) - 1.0).abs();
        let on_parabola = |p: V3| (frame.local(p)[0] - frame.local(p)[1].powi(2) / 8.0).abs();
        let arc = Curve::Round { frame, major: 5.0, minor: 3.0, range: [0.3, 5.9] };
        let branch = Curve::Hyperbola { frame, major: 5.0, minor: 3.0, range: [-0.4, 1.2] };
        let bow = Curve::Parabola { frame, focal: 2.0, range: [-3.0, 8.0] };
        for (c, off) in [(&arc, &on_ellipse as &dyn Fn(V3) -> f64), (&branch, &on_hyperbola), (&bow, &on_parabola)] {
            let s = Curve::Spline(c.as_spline().unwrap());
            assert!(dist(s.ends()[0], c.ends()[0]) < 1e-12 && dist(s.ends()[1], c.ends()[1]) < 1e-12);
            assert!(s.samples(5).into_iter().all(|p| off(p) < 1e-12));
        }
    }

    #[test]
    fn a_path_is_followed() {
        let path = |t: f64| [10.0 * t.cos(), 10.0 * t.sin(), t * t];
        let c = Curve::along_path(&[0.0, 1.0, 4.0], 1e-6, &path).unwrap();
        for k in 0..=100 {
            let t = 4.0 * k as f64 / 100.0;
            assert!(dist(c.point(t), path(t)) < 2e-6);
        }
    }
}
