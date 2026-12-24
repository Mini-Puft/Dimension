//! (Rational) B-spline curves and surfaces, evaluated from the recurrence of de Boor and Cox.

use crate::math::*;

/// Highest degree that is evaluated; the reader refuses anything above it.
pub const MAX_DEGREE: usize = 25;
type Row = [f64; MAX_DEGREE + 1];

/// The values and slopes of the `degree + 1` basis functions that are not zero at `t`, and the first one's number.
struct Basis {
    first: usize,
    value: Row,
    slope: Row,
}

/// Degree and flat knot vector (every knot as often as its multiplicity) of one parameter direction.
#[derive(Debug, Clone, PartialEq)]
pub struct Knots {
    pub degree: usize,
    pub flat: Vec<f64>,
}

impl Knots {
    /// `None` when the numbers do not describe a spline with `poles` poles.
    pub fn new(degree: usize, multiplicities: &[usize], values: &[f64], poles: usize) -> Option<Knots> {
        let rising = values.windows(2).all(|w| w[0] < w[1]);
        let flat: Vec<f64> = values.iter().zip(multiplicities).flat_map(|(&v, &m)| std::iter::repeat_n(v, m)).collect();
        let fits = (1..=MAX_DEGREE).contains(&degree) && values.len() == multiplicities.len() && rising && flat.len() == poles + degree + 1 && poles > degree;
        let knots = Knots { degree, flat };
        (fits && knots.domain()[0] < knots.domain()[1]).then_some(knots)
    }

    pub fn domain(&self) -> [f64; 2] {
        [self.flat[self.degree], self.flat[self.flat.len() - 1 - self.degree]]
    }

    /// The ends of the smooth pieces within `range`.
    pub fn stops(&self, range: [f64; 2]) -> Vec<f64> {
        let mut stops = vec![range[0]];
        let slack = (range[1] - range[0]).abs() * 1e-9;
        for &k in &self.flat {
            if k > stops[stops.len() - 1] + slack && k < range[1] - slack {
                stops.push(k);
            }
        }
        stops.push(range[1]);
        stops
    }

    fn basis(&self, t: f64) -> Basis {
        let (p, k) = (self.degree, &self.flat);
        let [a, b] = self.domain();
        let t = t.clamp(a, b);
        let last = k.len() - 2 - p;
        // The knot interval that holds t; the end of the domain belongs to the last interval with a length.
        let mut span = k[p..=last].partition_point(|&x| x <= t) + p - 1;
        while k[span + 1] <= k[span] {
            span -= 1;
        }
        let mut value: Row = [0.0; MAX_DEGREE + 1];
        let mut lower: Row = [0.0; MAX_DEGREE + 1];
        value[0] = 1.0;
        for d in 1..=p {
            if d == p {
                lower = value;
            }
            let mut carried = 0.0;
            for r in 0..d {
                let (left, right) = (k[span + 1 + r - d], k[span + 1 + r]);
                let share = value[r] / (right - left);
                value[r] = carried + (right - t) * share;
                carried = (t - left) * share;
            }
            value[d] = carried;
        }
        let mut slope: Row = [0.0; MAX_DEGREE + 1];
        for r in 0..p {
            let share = p as f64 * lower[r] / (k[span + 1 + r] - k[span + 1 + r - p]);
            slope[r] -= share;
            slope[r + 1] += share;
        }
        Basis { first: span - p, value, slope }
    }
}

impl Knots {
    /// The point (with its weight) at `t` of the curve that has these knots and the given poles.
    pub fn blend(&self, t: f64, poles: impl Iterator<Item = Pole>) -> Pole {
        let b = self.basis(t);
        let mut sum = [0.0; 4];
        for (p, k) in poles.skip(b.first).zip(&b.value[..=self.degree]) {
            accumulate(&mut sum, &p, *k);
        }
        sum
    }
}

/// A pole times its weight, and the weight.
pub type Pole = [f64; 4];

pub fn pole(p: Vec3, weight: f64) -> Pole {
    [p[0] * weight, p[1] * weight, p[2] * weight, weight]
}

fn unweighted(p: Pole) -> Vec3 {
    [p[0] / p[3], p[1] / p[3], p[2] / p[3]]
}

/// Slope of the quotient `h / weight`, from the values and slopes with weights.
fn quotient_slope(at: Vec3, w: f64, slope: Pole) -> Vec3 {
    std::array::from_fn(|i| (slope[i] - slope[3] * at[i]) / w)
}

fn accumulate(sum: &mut Pole, p: &Pole, k: f64) {
    for (s, v) in sum.iter_mut().zip(p) {
        *s += v * k;
    }
}

fn place(p: &Pole, by: &Placement) -> Pole {
    pole(by.point(unweighted(*p)), p[3])
}

#[derive(Debug, Clone, PartialEq)]
pub struct SplineCurve {
    pub knots: Knots,
    pub poles: Vec<Pole>,
}

impl SplineCurve {
    /// A broken line through the points, its corners at whole parameters.
    pub fn polyline(points: &[Vec3]) -> Option<SplineCurve> {
        let n = points.len();
        let values: Vec<f64> = (0..n).map(|i| i as f64).collect();
        let mut multiplicities = vec![1; n];
        *multiplicities.first_mut()? = 2;
        *multiplicities.last_mut()? = 2;
        Some(SplineCurve { knots: Knots::new(1, &multiplicities, &values, n)?, poles: points.iter().map(|&p| pole(p, 1.0)).collect() })
    }

    pub fn d1(&self, t: f64) -> (Vec3, Vec3) {
        let b = self.knots.basis(t);
        let (mut at, mut slope) = ([0.0; 4], [0.0; 4]);
        for (r, p) in self.poles[b.first..=b.first + self.knots.degree].iter().enumerate() {
            accumulate(&mut at, p, b.value[r]);
            accumulate(&mut slope, p, b.slope[r]);
        }
        let p = unweighted(at);
        (p, quotient_slope(p, at[3], slope))
    }

    pub fn placed(&self, by: &Placement) -> SplineCurve {
        SplineCurve { knots: self.knots.clone(), poles: self.poles.iter().map(|p| place(p, by)).collect() }
    }

    /// The same curve run through the other way.
    pub fn reversed(&self) -> SplineCurve {
        let [a, b] = self.knots.domain();
        let flat = self.knots.flat.iter().rev().map(|k| a + b - k).collect();
        SplineCurve { knots: Knots { degree: self.knots.degree, flat }, poles: self.poles.iter().rev().copied().collect() }
    }

    /// A closed curve that starts and ends at `t` instead; its parameter runs on from there.
    pub fn restarted(&self, t: f64) -> Option<SplineCurve> {
        let (p, [a, b]) = (self.knots.degree, self.knots.domain());
        let slack = (b - a) * 1e-12;
        if t <= a + slack || t >= b - slack {
            return Some(self.clone());
        }
        let mut parts: Vec<([f64; 2], Vec<Pole>)> = Vec::new();
        for (lo, hi, by) in [(t, b, 0.0), (a, t, b - a)] {
            for span in self.knots.spans() {
                let (from, to) = (self.knots.flat[span].max(lo), self.knots.flat[span + 1].min(hi));
                if to > from + slack {
                    parts.push(([from + by, to + by], self.knots.bezier_between(span, [from, to], |i| self.poles[i])));
                }
            }
        }
        let mut values = vec![parts[0].0[0]];
        let mut poles = vec![parts[0].1[0]];
        for (range, piece) in &parts {
            values.push(range[1]);
            poles.extend(&piece[1..]);
        }
        let mut times = vec![p; values.len()];
        *times.first_mut()? = p + 1;
        *times.last_mut()? = p + 1;
        Some(SplineCurve { knots: Knots::new(p, &times, &values, poles.len())?, poles })
    }

    pub fn is_closed(&self) -> bool {
        let [a, b] = self.knots.domain();
        dist(self.d1(a).0, self.d1(b).0) < 1e-7
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SplineSurface {
    pub u: Knots,
    pub v: Knots,
    /// Row by row: all poles along v for the first u, then for the next.
    pub poles: Vec<Pole>,
    /// Whether the first and last rows meet, so that the surface closes in u (and in v).
    pub closed: [bool; 2],
    pub(crate) samples: Samples,
}

/// Points spread over a surface, from which the search for the nearest place begins. Made when first needed, and kept:
/// a long thread has thousands.
#[derive(Clone, Default)]
pub(crate) struct Samples(std::sync::Arc<std::sync::OnceLock<Vec<Sample>>>);

/// Parameters, the point there, and whether the surface is shrunk to a point there.
pub(crate) type Sample = (Vec2, Vec3, bool);

impl Samples {
    pub fn get(&self, make: impl FnOnce() -> Vec<Sample>) -> &[Sample] {
        self.0.get_or_init(make)
    }
}

impl std::fmt::Debug for Samples {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Samples")
    }
}

/// They follow from the surface, and never tell two apart.
impl PartialEq for Samples {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl SplineSurface {
    pub fn new(u: Knots, v: Knots, poles: Vec<Pole>) -> SplineSurface {
        let mut made = SplineSurface { u, v, poles, closed: [false; 2], samples: Samples::default() };
        let ([u0, u1], [v0, v1]) = (made.u.domain(), made.v.domain());
        let meets = |a: Vec3, b: Vec3| dist(a, b) < 1e-7;
        made.closed = [
            (0..=16).map(|k| v0 + (v1 - v0) * k as f64 / 16.0).all(|v| meets(made.d1(u0, v).0, made.d1(u1, v).0)),
            (0..=16).map(|k| u0 + (u1 - u0) * k as f64 / 16.0).all(|u| meets(made.d1(u, v0).0, made.d1(u, v1).0)),
        ];
        made
    }

    /// The point and the slopes along u and v.
    pub fn d1(&self, u: f64, v: f64) -> (Vec3, Vec3, Vec3) {
        let (bu, bv) = (self.u.basis(u), self.v.basis(v));
        let width = self.v.flat.len() - 1 - self.v.degree;
        let (mut at, mut du, mut dv) = ([0.0; 4], [0.0; 4], [0.0; 4]);
        for i in 0..=self.u.degree {
            let row = &self.poles[(bu.first + i) * width + bv.first..][..=self.v.degree];
            let (mut value, mut slope) = ([0.0; 4], [0.0; 4]);
            for (j, p) in row.iter().enumerate() {
                accumulate(&mut value, p, bv.value[j]);
                accumulate(&mut slope, p, bv.slope[j]);
            }
            accumulate(&mut at, &value, bu.value[i]);
            accumulate(&mut du, &value, bu.slope[i]);
            accumulate(&mut dv, &slope, bu.value[i]);
        }
        let p = unweighted(at);
        (p, quotient_slope(p, at[3], du), quotient_slope(p, at[3], dv))
    }

    pub fn placed(&self, by: &Placement) -> SplineSurface {
        SplineSurface { u: self.u.clone(), v: self.v.clone(), poles: self.poles.iter().map(|p| place(p, by)).collect(), closed: self.closed, samples: Samples::default() }
    }
}

/// A piece of a spline surface between neighbouring knots, by the poles of its Bezier form.
#[derive(Debug, Clone)]
pub struct Patch {
    pub u: [f64; 2],
    pub v: [f64; 2],
    /// Row by row, as in the surface.
    pub poles: Vec<Pole>,
    width: usize,
}

impl Knots {
    /// The Bezier poles of the piece over the knot interval that starts at `flat[span]`: the polar form of the piece,
    /// taken at `k` times its end and otherwise its start.
    fn bezier(&self, span: usize, poles: impl Fn(usize) -> Pole) -> Vec<Pole> {
        self.bezier_between(span, [self.flat[span], self.flat[span + 1]], poles)
    }

    /// The same for a part `a..b` of the interval.
    fn bezier_between(&self, span: usize, [a, b]: [f64; 2], poles: impl Fn(usize) -> Pole) -> Vec<Pole> {
        let (p, k) = (self.degree, &self.flat);
        let one = |ends: usize| {
            let mut row: Vec<Pole> = (span - p..=span).map(&poles).collect();
            for level in 1..=p {
                let t = if level <= ends { b } else { a };
                for r in (level..=p).rev() {
                    let (lo, hi) = (k[span - p + r], k[span + 1 + r - level]);
                    let share = (t - lo) / (hi - lo);
                    row[r] = std::array::from_fn(|i| row[r - 1][i] * (1.0 - share) + row[r][i] * share);
                }
            }
            row[p]
        };
        (0..=p).map(one).collect()
    }

    /// Numbers of the knot intervals that have a length.
    fn spans(&self) -> impl Iterator<Item = usize> {
        (self.degree..self.flat.len() - 1 - self.degree).filter(|&i| self.flat[i] < self.flat[i + 1])
    }
}

impl SplineSurface {
    pub fn patches(&self) -> Vec<Patch> {
        let width = self.v.flat.len() - 1 - self.v.degree;
        let rows = self.u.flat.len() - 1 - self.u.degree;
        let mut made = Vec::new();
        for j in self.v.spans() {
            // First along v in every row, then along u.
            let strip: Vec<Vec<Pole>> = (0..rows).map(|i| self.v.bezier(j, |k| self.poles[i * width + k])).collect();
            for i in self.u.spans() {
                let columns: Vec<Vec<Pole>> = (0..=self.v.degree).map(|c| self.u.bezier(i, |k| strip[k][c])).collect();
                let poles = (0..=self.u.degree).flat_map(|r| columns.iter().map(move |c| c[r])).collect();
                made.push(Patch { u: [self.u.flat[i], self.u.flat[i + 1]], v: [self.v.flat[j], self.v.flat[j + 1]], poles, width: self.v.degree + 1 });
            }
        }
        made
    }
}

impl Patch {
    /// The patch as seen along a ray from `o`: the first two numbers of each pole are its offsets `across` the ray.
    pub fn seen(&self, o: Vec3, across: [Vec3; 2]) -> Patch {
        let turn = |p: &Pole| {
            let from = [p[0] - o[0] * p[3], p[1] - o[1] * p[3], p[2] - o[2] * p[3]];
            [dot(from, across[0]), dot(from, across[1]), 0.0, p[3]]
        };
        Patch { poles: self.poles.iter().map(turn).collect(), ..*self }
    }

    /// Whether a ray surely passes a patch seen along it at most once: all steps between neighbouring poles along u
    /// lie to the same side of all those along v, so the patch does not fold over.
    pub fn passes_once(&self) -> bool {
        let (w, n) = (self.width, self.poles.len());
        let step = |a: usize, b: usize| [self.poles[b][0] - self.poles[a][0], self.poles[b][1] - self.poles[a][1]];
        let along_u = || (w..n).map(|i| step(i - w, i));
        let along_v = || (0..n).filter(|i| i % w != 0).map(|i| step(i - 1, i));
        let mut sides = along_u().flat_map(|a| along_v().map(move |b| a[0] * b[1] - a[1] * b[0]));
        let Some(first) = sides.next() else { return false };
        first != 0.0 && sides.all(|s| s * first > 0.0)
    }

    /// Two halves, cut across the longer side.
    pub fn halves(&self) -> [Patch; 2] {
        let (w, h) = (self.width, self.poles.len() / self.width);
        let step = |a: usize, b: usize| {
            let (p, q) = (self.poles[a], self.poles[b]);
            (p[0] - q[0]).hypot(p[1] - q[1])
        };
        let along_v: f64 = (0..h).map(|r| (1..w).map(|c| step(r * w + c, r * w + c - 1)).sum()).fold(0.0, f64::max);
        let along_u: f64 = (0..w).map(|c| (1..h).map(|r| step(r * w + c, r * w - w + c)).sum()).fold(0.0, f64::max);
        let cut_v = w > 1 && (along_v >= along_u || h == 1);
        let mut parts = [self.clone(), self.clone()];
        let (lines, count) = if cut_v { (h, w) } else { (w, h) };
        for line in 0..lines {
            let place = |k: usize| if cut_v { line * w + k } else { k * w + line };
            let mut row: Vec<Pole> = (0..count).map(|k| self.poles[place(k)]).collect();
            // The outer sides of the triangle of midpoints are the poles of the halves.
            for k in 0..count {
                parts[0].poles[place(k)] = row[0];
                parts[1].poles[place(count - 1 - k)] = row[count - 1 - k];
                for i in 0..count - 1 - k {
                    row[i] = std::array::from_fn(|x| (row[i][x] + row[i + 1][x]) / 2.0);
                }
            }
        }
        let range = if cut_v { self.v } else { self.u };
        let middle = (range[0] + range[1]) / 2.0;
        let [a, b] = &mut parts;
        if cut_v {
            (a.v[1], b.v[0]) = (middle, middle);
        } else {
            (a.u[1], b.u[0]) = (middle, middle);
        }
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patches_and_their_halves_keep_the_surface() {
        let u = Knots::new(2, &[3, 1, 3], &[0.0, 0.4, 1.0], 4).unwrap();
        let v = Knots::new(3, &[4, 1, 4], &[-1.0, 0.5, 2.0], 5).unwrap();
        let poles = (0..20).map(|k| pole([(k / 5) as f64, (k % 5) as f64, ((k * 7) % 5) as f64], 1.0 + (k % 3) as f64)).collect();
        let s = SplineSurface::new(u, v, poles);
        let patches = s.patches();
        assert_eq!(patches.len(), 4);
        for whole in patches {
            for p in [whole.clone()].into_iter().chain(whole.halves()) {
                let corners = [(p.poles[0], p.u[0], p.v[0]), (p.poles[p.width - 1], p.u[0], p.v[1]), (p.poles[p.poles.len() - 1], p.u[1], p.v[1])];
                for (q, u, v) in corners {
                    assert!(dist(unweighted(q), s.d1(u, v).0) < 1e-13);
                }
            }
        }
    }

    #[test]
    fn rational_quarter_circle() {
        let w = 0.5f64.sqrt();
        let c = SplineCurve { knots: Knots::new(2, &[3, 3], &[0.0, 1.0], 3).unwrap(), poles: vec![pole([1.0, 0.0, 0.0], 1.0), pole([1.0, 1.0, 0.0], w), pole([0.0, 1.0, 0.0], 1.0)] };
        for k in 0..=10 {
            let (p, d) = c.d1(k as f64 / 10.0);
            assert!((norm(p) - 1.0).abs() < 1e-15);
            assert!(dot(p, d).abs() < 1e-14);
        }
        assert_eq!(c.d1(1.0).0, [0.0, 1.0, 0.0]);
    }

    #[test]
    fn slopes_agree_with_differences() {
        let c = SplineCurve {
            knots: Knots::new(3, &[4, 1, 2, 4], &[0.0, 0.3, 0.5, 1.0], 7).unwrap(),
            poles: (0..7).map(|i| pole([i as f64, (i * i % 5) as f64, (i % 3) as f64], 1.0 + 0.2 * (i % 2) as f64)).collect(),
        };
        for t in [0.1, 0.3, 0.42, 0.77] {
            let h = 1e-6;
            let numeric = mul(sub(c.d1(t + h).0, c.d1(t - h).0), 0.5 / h);
            assert!(dist(numeric, c.d1(t).1) < 1e-4, "{t}");
        }
    }

    #[test]
    fn unclamped_knots_keep_to_their_domain() {
        let k = Knots::new(2, &[1; 7], &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 4).unwrap();
        assert_eq!(k.domain(), [2.0, 4.0]);
        let c = SplineCurve { knots: k, poles: vec![pole([1.0, 2.0, 3.0], 1.0); 4] };
        assert!(dist(c.d1(3.3).0, [1.0, 2.0, 3.0]) < 1e-15);
    }
}
