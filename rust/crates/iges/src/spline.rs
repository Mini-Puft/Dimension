//! Rational B-spline curves and surfaces: evaluation, cutting, raising the degree.

use crate::maths::*;

pub const MAX_DEGREE: usize = 25;
/// A bend of less than this many radians is none.
const SMOOTH: f64 = 1e-3;

/// A pole times its weight, and the weight.
pub type Pole = [f64; 4];

pub fn pole(p: V3, w: f64) -> Pole {
    [p[0] * w, p[1] * w, p[2] * w, w]
}

pub fn place(p: Pole) -> V3 {
    [p[0] / p[3], p[1] / p[3], p[2] / p[3]]
}

fn mix(a: Pole, b: Pole, k: f64) -> Pole {
    std::array::from_fn(|i| a[i] * (1.0 - k) + b[i] * k)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Knots {
    pub degree: usize,
    /// Every knot as often as it counts.
    pub flat: Vec<f64>,
}

impl Knots {
    /// `None` unless the numbers make a spline with that many poles.
    pub fn new(degree: usize, mut flat: Vec<f64>, poles: usize) -> Option<Knots> {
        if !(1..=MAX_DEGREE).contains(&degree) || poles <= degree || flat.len() != poles + degree + 1 {
            return None;
        }
        let whole = (flat[flat.len() - 1] - flat[0]).abs();
        for i in 1..flat.len() {
            // Written with few digits, equal knots may differ in the last one.
            if flat[i] < flat[i - 1] + whole * 1e-13 {
                if flat[i] < flat[i - 1] - whole * 1e-9 {
                    return None;
                }
                flat[i] = flat[i - 1];
            }
        }
        let knots = Knots { degree, flat };
        let [a, b] = knots.domain();
        // A knot inside may count at most as often as the degree, or the curve falls apart.
        let sound = a < b && knots.distinct().iter().all(|&(t, m)| m <= degree || (m == degree + 1 && (t <= a || t >= b)));
        sound.then_some(knots)
    }

    pub fn domain(&self) -> [f64; 2] {
        [self.flat[self.degree], self.flat[self.flat.len() - 1 - self.degree]]
    }

    /// Each knot once, and how often it counts.
    pub fn distinct(&self) -> Vec<(f64, usize)> {
        let mut all: Vec<(f64, usize)> = Vec::new();
        for &k in &self.flat {
            match all.last_mut() {
                Some(l) if l.0 == k => l.1 += 1,
                _ => all.push((k, 1)),
            }
        }
        all
    }

    /// The knots inside the domain and its ends.
    pub fn stops(&self) -> Vec<f64> {
        let [a, b] = self.domain();
        self.distinct().into_iter().map(|k| k.0).filter(|&k| k >= a && k <= b).collect()
    }

    /// The number of the interval that holds `t`; the end of the domain belongs to the last one.
    fn span(&self, t: f64) -> usize {
        let (p, k) = (self.degree, &self.flat);
        let last = k.len() - 2 - p;
        let mut span = k[p..=last].partition_point(|&x| x <= t).max(1) + p - 1;
        while span > p && k[span + 1] <= k[span] {
            span -= 1;
        }
        span
    }

    /// Value and slope at `t` of the curve with these knots.
    fn blend(&self, t: f64, pole: impl Fn(usize) -> Pole) -> (Pole, Pole) {
        let [a, b] = self.domain();
        let t = t.clamp(a, b);
        let (p, k, span) = (self.degree, &self.flat, self.span(t));
        let mut d: Vec<Pole> = (0..=p).map(|j| pole(span - p + j)).collect();
        let mut slope = [0.0; 4];
        for r in 1..=p {
            if r == p {
                let width = k[span + 1] - k[span];
                slope = std::array::from_fn(|i| (d[p][i] - d[p - 1][i]) * p as f64 / width);
            }
            for j in (r..=p).rev() {
                let (lo, hi) = (k[span - p + j], k[span + 1 + j - r]);
                d[j] = mix(d[j - 1], d[j], (t - lo) / (hi - lo));
            }
        }
        (d[p], slope)
    }

    /// How the poles change when the knot `t` is put in once more: new pole `i` is the mixture of the old ones
    /// `i - 1` and `i` with the given share of the latter.
    fn insertion(&self, t: f64) -> (usize, Vec<f64>) {
        let (p, k) = (self.degree, &self.flat);
        let at = k.partition_point(|&x| x <= t);
        let poles = k.len() - p - 1;
        let share = |i: usize| {
            if i + p < at {
                1.0
            } else if i >= at || i == poles || k[i] >= t {
                0.0
            } else {
                (t - k[i]) / (k[i + p] - k[i])
            }
        };
        (at, (0..=poles).map(share).collect())
    }
}

fn mixed(old: &[Pole], shares: &[f64]) -> Vec<Pole> {
    shares
        .iter()
        .enumerate()
        .map(|(i, &s)| match s {
            1.0 => old[i],
            0.0 => old[i - 1],
            _ => mix(old[i - 1], old[i], s),
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spline {
    pub knots: Knots,
    pub poles: Vec<Pole>,
}

impl Spline {
    pub fn new(degree: usize, flat: Vec<f64>, poles: Vec<Pole>) -> Option<Spline> {
        let sound = poles.iter().all(|p| p[3] > 0.0 && p.iter().all(|x| x.is_finite()));
        let knots = Knots::new(degree, flat, poles.len())?;
        sound.then_some(Spline { knots, poles })
    }

    /// Straight from point to point.
    pub fn broken_line(points: &[V3]) -> Option<Spline> {
        let last = points.len().checked_sub(1)?;
        let mut flat = vec![0.0];
        flat.extend((0..=last).map(|i| i as f64));
        flat.push(last as f64);
        Spline::new(1, flat, points.iter().map(|&p| pole(p, 1.0)).collect())
    }

    /// Bezier pieces that follow each other, all of one degree.
    pub fn from_pieces(degree: usize, stops: &[f64], pieces: &[Vec<Pole>]) -> Option<Spline> {
        let mut flat = vec![*stops.first()?; degree + 1];
        for &t in &stops[1..] {
            flat.extend(std::iter::repeat_n(t, degree));
        }
        flat.push(*stops.last()?);
        let mut poles = vec![*pieces.first()?.first()?];
        pieces.iter().for_each(|p| poles.extend(&p[1..]));
        Spline::new(degree, flat, poles)
    }

    pub fn d1(&self, t: f64) -> (V3, V3) {
        let (p, s) = self.knots.blend(t, |i| self.poles[i]);
        let at = place(p);
        (at, std::array::from_fn(|i| (s[i] - s[3] * at[i]) / p[3]))
    }

    pub fn point(&self, t: f64) -> V3 {
        self.d1(t).0
    }

    fn insert(&mut self, t: f64) {
        let (at, shares) = self.knots.insertion(t);
        self.poles = mixed(&self.poles, &shares);
        self.knots.flat.insert(at, t);
    }

    fn count_of(&self, t: f64) -> usize {
        self.knots.flat.iter().filter(|&&k| k == t).count()
    }

    /// Makes `t` count as often as the degree, so that the curve passes through a pole there.
    fn saturate(&mut self, t: f64) {
        for _ in self.count_of(t)..self.knots.degree {
            self.insert(t);
        }
    }

    /// A curve whose ends all but meet, with its ends brought together.
    pub fn closed_up(&self) -> Spline {
        let mut made = self.clone();
        let (first, last) = (made.poles[0], made.poles[made.poles.len() - 1]);
        let gap = |k: usize| (first[k] / first[3] - last[k] / last[3]).abs();
        if (0..3).all(|k| gap(k) < 0.02) {
            let end = made.poles.len() - 1;
            made.poles[end] = [first[0] / first[3] * last[3], first[1] / first[3] * last[3], first[2] / first[3] * last[3], last[3]];
        }
        made
    }

    /// The part between two parameters, which keep their values.
    pub fn cut(&self, from: f64, to: f64) -> Option<Spline> {
        let [a, b] = self.knots.domain();
        let slack = (b - a) * 1e-9;
        // Snaps to a knot, so that no piece without length is made.
        let snap = |t: f64| self.knots.stops().into_iter().find(|k| (k - t).abs() <= slack).unwrap_or(t).clamp(a, b);
        let (from, to) = (snap(from), snap(to));
        if to - from <= slack {
            return None;
        }
        let p = self.knots.degree;
        let clamped = |t: f64, end: f64| t == end && self.count_of(t) > p;
        if clamped(from, a) && clamped(to, b) {
            return Some(self.clone());
        }
        let mut whole = self.clone();
        whole.saturate(from);
        whole.saturate(to);
        let k = &whole.knots.flat;
        let (first, last) = (k.partition_point(|&x| x <= from), k.partition_point(|&x| x < to));
        let mut flat = vec![from; p + 1];
        flat.extend(&k[first..last]);
        flat.extend(vec![to; p + 1]);
        let start = first - 1 - p;
        let poles = whole.poles.get(start..start + flat.len() - p - 1)?.to_vec();
        Spline::new(p, flat, poles)
    }

    /// The pieces between the places where the curve has a corner.
    pub fn smooth_pieces(&self) -> Vec<Spline> {
        let [a, b] = self.knots.domain();
        let corners = self.loose_knots().into_iter().filter(|&t| self.has_corner(t));
        let stops: Vec<f64> = [a].into_iter().chain(corners).chain([b]).collect();
        stops.windows(2).filter_map(|w| self.cut(w[0], w[1])).collect()
    }

    /// Where the knots would let the curve have a corner.
    pub fn loose_knots(&self) -> Vec<f64> {
        let [a, b] = self.knots.domain();
        self.knots.distinct().into_iter().filter(|&(t, m)| m >= self.knots.degree && t > a && t < b).map(|k| k.0).collect()
    }

    fn has_corner(&self, t: f64) -> bool {
        let at = self.knots.flat.partition_point(|&k| k <= t) - self.knots.degree - 1;
        let here = place(self.poles[at]);
        let ways = [unit(sub(here, place(self.poles[at - 1]))), unit(sub(place(self.poles[at + 1]), here))];
        let [Some(before), Some(after)] = ways else { return true };
        dist(before, after) > SMOOTH
    }

    pub fn moved(&self, by: &Move) -> Spline {
        Spline { knots: self.knots.clone(), poles: self.poles.iter().map(|&p| pole(by.point(place(p)), p[3])).collect() }
    }

    /// The same curve over 0 to 1.
    pub fn over_one(&self) -> Spline {
        let [a, b] = self.knots.domain();
        let flat = self.knots.flat.iter().map(|k| (k - a) / (b - a)).collect();
        Spline { knots: Knots { degree: self.knots.degree, flat }, poles: self.poles.clone() }
    }

    pub fn reversed(&self) -> Spline {
        let k = &self.knots.flat;
        let ends = k[0] + k[k.len() - 1];
        Spline { knots: Knots { degree: self.knots.degree, flat: k.iter().rev().map(|t| ends - t).collect() }, poles: self.poles.iter().rev().copied().collect() }
    }

    /// Curves that follow each other as one, each keeping the length of its parameter.
    pub fn joined(parts: &[Spline]) -> Option<Spline> {
        let degree = parts.iter().map(|s| s.knots.degree).max()?;
        let mut whole = parts[0].with_degree(degree)?.clamped()?;
        for part in &parts[1..] {
            let part = part.with_degree(degree)?.clamped()?;
            let by = whole.knots.domain()[1] - part.knots.domain()[0];
            // The last knot of one and the first of the other become one that counts as often as the degree.
            whole.knots.flat.pop();
            whole.knots.flat.extend(part.knots.flat[degree + 1..].iter().map(|k| k + by));
            whole.poles.extend(&part.poles[1..]);
        }
        Spline::new(degree, whole.knots.flat, whole.poles)
    }

    /// The same curve with its first and last pole as its ends.
    fn clamped(&self) -> Option<Spline> {
        let [a, b] = self.knots.domain();
        self.cut(a, b)
    }

    /// The curve in pieces of its own degree between its knots. It has to be clamped.
    fn beziers(&self) -> (Vec<f64>, Vec<Vec<Pole>>) {
        let p = self.knots.degree;
        let stops = self.knots.stops();
        let mut whole = self.clone();
        stops.iter().for_each(|&t| whole.saturate(t));
        let pieces = (0..stops.len() - 1).map(|i| whole.poles[i * p..=(i + 1) * p].to_vec()).collect();
        (stops, pieces)
    }

    /// Both curves with their weights multiplied by those of the other, so that they are the same.
    fn with_common_weights(a: &Spline, b: &Spline) -> Option<(Spline, Spline)> {
        let p = a.knots.degree;
        let ((stops, a), (_, b)) = (a.beziers(), b.beziers());
        let choose = |n: usize, k: usize| (0..k).fold(1.0, |c, i| c * (n - i) as f64 / (i + 1) as f64);
        // The product of a piece and the weights of another piece, both polynomials between the same knots.
        let product = |c: &[Pole], w: &[Pole]| -> Vec<Pole> {
            (0..=2 * p)
                .map(|k| {
                    let mut sum = [0.0; 4];
                    for i in k.saturating_sub(p)..=k.min(p) {
                        let share = choose(p, i) * choose(p, k - i) / choose(2 * p, k) * w[k - i][3];
                        sum = std::array::from_fn(|x| sum[x] + c[i][x] * share);
                    }
                    sum
                })
                .collect()
        };
        let all = |c: &[Vec<Pole>], w: &[Vec<Pole>]| Spline::from_pieces(2 * p, &stops, &c.iter().zip(w).map(|(c, w)| product(c, w)).collect::<Vec<_>>());
        Some((all(&a, &b)?, all(&b, &a)?))
    }

    /// The same curve without those knots that count as often as the degree where it runs on at an even pace.
    pub fn eased(mut self) -> Spline {
        let p = self.knots.degree;
        let size = self.poles.iter().flatten().fold(0.0, |m: f64, x| m.max(x.abs()));
        for t in self.loose_knots() {
            let flat = &self.knots.flat;
            let after = flat.partition_point(|&k| k <= t);
            let at = after - p - 1;
            let share = (t - flat[after - p - 1]) / (flat[after] - flat[after - p - 1]);
            let between = mix(self.poles[at - 1], self.poles[at + 1], share);
            if self.count_of(t) == p && (0..4).all(|k| (between[k] - self.poles[at][k]).abs() < size * 1e-8) {
                self.poles.remove(at);
                self.knots.flat.remove(after - 1);
            }
        }
        self
    }

    fn with_degree(&self, degree: usize) -> Option<Spline> {
        let p = self.knots.degree;
        if degree <= p {
            return Some(self.clone());
        }
        let (stops, pieces) = self.beziers();
        let pieces: Vec<Vec<Pole>> = pieces
            .into_iter()
            .map(|mut row| {
                while row.len() <= degree {
                    let n = row.len() as f64;
                    row = (0..=row.len())
                        .map(|j| match j {
                            0 => row[0],
                            j if j == row.len() => row[j - 1],
                            j => mix(row[j], row[j - 1], j as f64 / n),
                        })
                        .collect();
                }
                row
            })
            .collect();
        Spline::from_pieces(degree, &stops, &pieces)
    }
}

/// A free-form surface; pole `i, j` is at `i * width + j`, with `i` along u.
#[derive(Debug, Clone, PartialEq)]
pub struct Patch {
    pub u: Knots,
    pub v: Knots,
    pub poles: Vec<Pole>,
}

impl Patch {
    pub fn new(degrees: [usize; 2], flats: [Vec<f64>; 2], poles: Vec<Pole>) -> Option<Patch> {
        let [fu, fv] = flats;
        let sizes = [fu.len().checked_sub(degrees[0] + 1)?, fv.len().checked_sub(degrees[1] + 1)?];
        let sound = poles.iter().all(|p| p[3] > 0.0 && p.iter().all(|x| x.is_finite())) && poles.len() == sizes[0].checked_mul(sizes[1])?;
        let (u, v) = (Knots::new(degrees[0], fu, sizes[0])?, Knots::new(degrees[1], fv, sizes[1])?);
        sound.then_some(Patch { u, v, poles })
    }

    /// Straight lines between two curves, u along them and v across.
    pub fn ruled(a: &Spline, b: &Spline) -> Option<Patch> {
        let (a, b) = (a.over_one(), b.over_one());
        let degree = a.knots.degree.max(b.knots.degree);
        let (mut a, mut b) = (a.with_degree(degree)?.clamped()?, b.with_degree(degree)?.clamped()?);
        for i in 0..2 {
            let (one, other) = if i == 0 { (&mut a, &b) } else { (&mut b, &a) };
            for (t, m) in other.knots.distinct() {
                // Knots that differ by a hair are the same knot.
                let near = one.knots.flat.iter().copied().find(|k| (k - t).abs() < 1e-9);
                let t = near.unwrap_or(t);
                for _ in one.count_of(t)..m {
                    one.insert(t);
                }
            }
        }
        // Weights that differ would pull the straight lines out of step.
        if a.poles.iter().zip(&b.poles).any(|(p, q)| (p[3] / a.poles[0][3] - q[3] / b.poles[0][3]).abs() > 1e-12) {
            (a, b) = Spline::with_common_weights(&a, &b)?;
        }
        let degree = a.knots.degree;
        let poles = a.poles.iter().zip(&b.poles).flat_map(|(&p, &q)| [p, q]).collect();
        Patch::new([degree, 1], [a.knots.flat, vec![0.0, 0.0, 1.0, 1.0]], poles)
    }

    fn width(&self) -> usize {
        self.v.flat.len() - 1 - self.v.degree
    }

    pub fn point(&self, uv: V2) -> V3 {
        self.d1(uv).0
    }

    pub fn d1(&self, uv: V2) -> (V3, V3, V3) {
        let n = self.width();
        let row = |i: usize| self.v.blend(uv[1], |j| self.poles[i * n + j]);
        let (p, du) = self.u.blend(uv[0], |i| row(i).0);
        let (dv, _) = self.u.blend(uv[0], |i| row(i).1);
        let at = place(p);
        let slope = |s: Pole| std::array::from_fn(|i| (s[i] - s[3] * at[i]) / p[3]);
        (at, slope(du), slope(dv))
    }

    /// The curve on the surface with u (axis 0) or v (axis 1) fixed.
    pub fn line_at(&self, axis: usize, at: f64) -> Spline {
        let n = self.width();
        let m = self.poles.len() / n;
        if axis == 0 {
            let poles = (0..n).map(|j| self.u.blend(at, |i| self.poles[i * n + j]).0).collect();
            Spline { knots: self.v.clone(), poles }
        } else {
            let poles = (0..m).map(|i| self.v.blend(at, |j| self.poles[i * n + j]).0).collect();
            Spline { knots: self.u.clone(), poles }
        }
    }

    pub fn moved(&self, by: &Move) -> Patch {
        Patch { poles: self.poles.iter().map(|&p| pole(by.point(place(p)), p[3])).collect(), ..self.clone() }
    }

    /// The same surface with u running the other way.
    pub fn reversed(&self) -> Patch {
        let k = &self.u.flat;
        let ends = k[0] + k[k.len() - 1];
        let flat = k.iter().rev().map(|t| ends - t).collect();
        let poles = self.poles.chunks(self.width()).rev().flatten().copied().collect();
        Patch { u: Knots { degree: self.u.degree, flat }, v: self.v.clone(), poles }
    }

    /// Whether the surface meets itself again after the whole length of u, and of v.
    pub fn closed(&self) -> [bool; 2] {
        [0, 1].map(|axis| {
            let [a, b] = if axis == 0 { self.u.domain() } else { self.v.domain() };
            let (p, q) = (self.line_at(axis, a), self.line_at(axis, b));
            p.poles.iter().zip(&q.poles).all(|(&p, &q)| dist(place(p), place(q)) < 1e-4)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave() -> Spline {
        let points = [[0.0, 0.0, 0.0], [1.0, 2.0, 0.0], [3.0, -1.0, 1.0], [4.0, 0.0, 2.0], [6.0, 3.0, 0.0], [7.0, 0.0, 0.0]];
        let poles = points.iter().enumerate().map(|(i, &p)| pole(p, 1.0 + 0.3 * i as f64)).collect();
        Spline::new(3, vec![0.0, 0.0, 0.0, 0.0, 1.0, 2.5, 4.0, 4.0, 4.0, 4.0], poles).unwrap()
    }

    #[test]
    fn a_cut_piece_runs_along_the_whole() {
        let s = wave();
        for (a, b) in [(0.0, 1.0), (0.3, 3.9), (1.0, 2.5), (1.2, 4.0)] {
            let part = s.cut(a, b).unwrap();
            assert_eq!(part.knots.domain(), [a, b]);
            for k in 0..=10 {
                let t = a + (b - a) * k as f64 / 10.0;
                assert!(dist(part.point(t), s.point(t)) < 1e-12, "{a} {b} {t}");
            }
        }
        assert!(s.cut(1.0, 1.0).is_none());
    }

    #[test]
    fn unclamped_knots_are_cut_to_clamped_ones() {
        let poles = (0..7).map(|i| pole([i as f64, (i * i % 5) as f64, 0.0], 1.0)).collect();
        let s = Spline::new(3, (0..11).map(f64::from).collect(), poles).unwrap();
        let part = s.cut(3.0, 7.0).unwrap();
        assert_eq!(part.knots.flat[..4], [3.0; 4]);
        for t in [3.0, 3.5, 5.0, 6.9, 7.0] {
            assert!(dist(part.point(t), s.point(t)) < 1e-12);
        }
    }

    #[test]
    fn slopes_and_higher_degrees() {
        let s = wave();
        let higher = s.with_degree(5).unwrap();
        for t in [0.1, 0.9, 1.0, 2.2, 3.7] {
            let h = 1e-6;
            let slope = mul(sub(s.point(t + h), s.point(t - h)), 0.5 / h);
            assert!(dist(slope, s.d1(t).1) < 1e-6);
            assert!(dist(higher.point(t), s.point(t)) < 1e-12);
            assert!(dist(s.reversed().point(4.0 - t), s.point(t)) < 1e-12);
        }
    }

    #[test]
    fn a_ruled_surface_holds_both_curves() {
        let line = Spline::broken_line(&[[0.0, 0.0, 9.0], [5.0, 0.0, 9.0]]).unwrap();
        let s = Patch::ruled(&wave(), &line).unwrap();
        assert!(dist(s.point([0.25, 0.0]), wave().point(1.0)) < 1e-12);
        assert!(dist(s.point([0.25, 1.0]), [1.25, 0.0, 9.0]) < 1e-12);
        let (p, du, dv) = s.d1([0.4, 0.3]);
        let h = 1e-6;
        assert!(dist(mul(sub(s.point([0.4 + h, 0.3]), p), 1.0 / h), du) < 1e-3);
        assert!(dist(mul(sub(s.point([0.4, 0.3 + h]), p), 1.0 / h), dv) < 1e-3);
        assert!(dist(s.line_at(0, 0.4).point(0.3), p) < 1e-12 && dist(s.line_at(1, 0.3).point(0.4), p) < 1e-12);
    }
}
