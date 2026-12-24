//! Zeros of the few kinds of functions the method meets.

use std::f64::consts::{PI, TAU};

/// `t` moved by whole turns to lie at or after `from`; a hair before it counts as at it.
pub fn turn_after(t: f64, from: f64) -> f64 {
    let d = (t - from).rem_euclid(TAU);
    if d > TAU - 1e-10 { from + d - TAU } else { from + d }
}

/// The places within `range` (a little slack included) where `a cos t + b sin t = c`.
pub fn wave(a: f64, b: f64, c: f64, range: [f64; 2], slack: f64) -> Vec<f64> {
    let size = a.hypot(b);
    if size == 0.0 || c.abs() > size * (1.0 + 1e-12) {
        return Vec::new();
    }
    let (middle, half) = (b.atan2(a), (c / size).clamp(-1.0, 1.0).acos());
    let mut found = Vec::with_capacity(2);
    for t in [middle - half, middle + half] {
        let mut t = turn_after(t, range[0] - slack);
        while t <= range[1] + slack {
            found.push(t);
            t += TAU;
        }
    }
    found
}

/// The places on a whole turn from `-PI` where `a0 + a1 cos t + b1 sin t + a2 cos 2t + b2 sin 2t = 0`.
pub fn wave2([a0, a1, b1, a2, b2]: [f64; 5]) -> Vec<f64> {
    // With x = tan(t/2) it is a polynomial of degree four. One half turn at a time keeps x within -1..1.
    let mut found = Vec::with_capacity(4);
    for (a1, b1, middle) in [(a1, b1, 0.0), (-a1, -b1, PI)] {
        // cos t = (1-x²)/(1+x²), sin t = 2x/(1+x²), all times (1+x²)²
        let c = [a0 + a1 + a2, 2.0 * b1 + 4.0 * b2, 2.0 * a0 - 6.0 * a2, 2.0 * b1 - 4.0 * b2, a0 - a1 + a2];
        found.extend(polynomial(&c, -1.0, 1.0).into_iter().map(|x| middle + 2.0 * x.atan()));
    }
    found
}

/// Real zeros of a polynomial (lowest power first) in `lo..hi`, rising. Between two zeros of its slope a polynomial
/// has at most one zero, so each can be closed in safely.
pub fn polynomial(c: &[f64], lo: f64, hi: f64) -> Vec<f64> {
    let largest = c.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    let mut c = c;
    while let Some((&top, rest)) = c.split_last() {
        if top.abs() > largest * 1e-15 {
            break;
        }
        c = rest;
    }
    match *c {
        [] | [_] => return Vec::new(),
        [b, a] => return Some(-b / a).filter(|x| (lo..=hi).contains(x)).into_iter().collect(),
        [c, b, a] => {
            let under = b * b - 4.0 * a * c;
            if under < 0.0 {
                return Vec::new();
            }
            let q = -0.5 * (b + under.sqrt().copysign(b));
            let mut both = if q == 0.0 { [0.0, 0.0] } else { [q / a, c / q] };
            both.sort_by(f64::total_cmp);
            return both.into_iter().filter(|x| (lo..=hi).contains(x)).collect();
        }
        _ => {}
    }
    let value = |x: f64| c.iter().rev().fold(0.0, |sum, k| sum * x + k);
    let slope: Vec<f64> = c.iter().enumerate().skip(1).map(|(k, v)| v * k as f64).collect();
    let mut stops = vec![lo];
    stops.extend(polynomial(&slope, lo, hi));
    stops.push(hi);
    let mut found: Vec<f64> = Vec::with_capacity(4);
    for pair in stops.windows(2) {
        let (fa, fb) = (value(pair[0]), value(pair[1]));
        if fa == 0.0 {
            found.push(pair[0]);
        } else if fa * fb < 0.0 {
            found.push(close_in(pair[0], pair[1], fa, fb, value));
        }
    }
    if value(hi) == 0.0 {
        found.push(hi);
    }
    found.dedup();
    found
}

/// The zero of `f` between `a` and `b`, where it has values of opposite sign: false position kept safe by halving
/// (the "Illinois" rule).
pub fn close_in(mut a: f64, mut b: f64, mut fa: f64, mut fb: f64, f: impl Fn(f64) -> f64) -> f64 {
    let mut side = 0;
    for step in 0..200 {
        let width = b - a;
        let mut m = if step % 8 == 7 { a + width * 0.5 } else { (a * fb - b * fa) / (fb - fa) };
        if !(m > a.min(b) && m < a.max(b)) {
            m = a + width * 0.5;
            if m == a || m == b {
                return m;
            }
        }
        let fm = f(m);
        if fm == 0.0 || width.abs() < 1e-15 * (a.abs() + b.abs()) {
            return m;
        }
        if (fm > 0.0) == (fa > 0.0) {
            (a, fa) = (m, fm);
            if side == 1 {
                fb *= 0.5;
            }
            side = 1;
        } else {
            (b, fb) = (m, fm);
            if side == -1 {
                fa *= 0.5;
            }
            side = -1;
        }
    }
    (a + b) * 0.5
}

/// Zeros of a smooth function between neighbouring places of a row, seen by a change of sign.
pub fn crossings(at: &[f64], f: impl Fn(f64) -> f64) -> Vec<f64> {
    let values: Vec<f64> = at.iter().map(|&t| f(t)).collect();
    let mut found = Vec::new();
    for i in 1..at.len() {
        if (values[i - 1] > 0.0) != (values[i] > 0.0) {
            found.push(close_in(at[i - 1], at[i], values[i - 1], values[i], &f));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waves_are_solved() {
        for t in wave(3.0, 4.0, 2.0, [0.0, TAU], 0.0) {
            assert!((3.0 * t.cos() + 4.0 * t.sin() - 2.0).abs() < 1e-14);
        }
        assert_eq!(wave(3.0, 4.0, 2.0, [0.0, TAU], 0.0).len(), 2);
        assert!(wave(3.0, 4.0, 5.1, [0.0, TAU], 0.0).is_empty());
        let k = [0.1, 0.5, -0.7, 1.0, 0.3];
        let f = |t: f64| k[0] + k[1] * t.cos() + k[2] * t.sin() + k[3] * (2.0 * t).cos() + k[4] * (2.0 * t).sin();
        let found = wave2(k);
        let steps: Vec<f64> = (0..=1000).map(|i| -PI + TAU * i as f64 / 1000.0).collect();
        assert_eq!(found.len(), steps.windows(2).filter(|w| f(w[0]) * f(w[1]) < 0.0).count());
        assert!(found.iter().all(|&t| f(t).abs() < 1e-12), "{found:?}");
    }

    #[test]
    fn polynomials_are_solved() {
        let r = polynomial(&[-24.0, 34.0, -7.0, -4.0, 1.0], -10.0, 10.0);
        assert!(r.iter().zip([-3.0, 1.0, 2.0, 4.0]).all(|(a, b)| (a - b).abs() < 1e-12) && r.len() == 4);
    }
}
