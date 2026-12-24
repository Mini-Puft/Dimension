//! Number rules of Python that the reference version relies on: rounding, remainder, sum and hypot.
//!
//! Saved drawings hold rounded values, and grouping goes by rounded keys, so these must agree to the last digit.

/// Python's `round(x)`: halves go to the even neighbour.
pub fn round0(x: f64) -> f64 {
    x.round_ties_even()
}

/// Python's `round(x, digits)`: the exact binary value decides, not the value as printed.
pub fn round_nd(x: f64, digits: i32) -> f64 {
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    if digits < 0 {
        let p = 10f64.powi(-digits);
        return (x / p).round_ties_even() * p;
    }
    let p = 10f64.powi(digits);
    let scaled = x * p;
    // The product is exact enough unless it lies next to a half; only then is the decimal expansion needed.
    if scaled.abs() < 1e9 && digits <= 22 && ((scaled.abs().fract()) - 0.5).abs() > 1e-6 {
        return scaled.round() / p;
    }
    format!("{x:.*}", digits as usize).parse().unwrap_or(x)
}

/// The integer behind `round_nd`: equal for equal rounded values, so it can be a key.
pub fn key_nd(x: f64, digits: i32) -> i64 {
    (round_nd(x, digits) * 10f64.powi(digits)).round() as i64
}

/// Python's `a % b` for a positive `b`: the result is never negative.
pub fn modulo(a: f64, b: f64) -> f64 {
    let r = a % b;
    if r == 0.0 {
        0.0
    } else if r < 0.0 {
        r + b
    } else {
        r
    }
}

/// Python's `sum` of floats, which carries the rounding error along (Neumaier).
pub fn sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let (mut total, mut carry) = (0.0f64, 0.0f64);
    for x in values {
        let t = total + x;
        carry += if total.abs() >= x.abs() { (total - t) + x } else { (x - t) + total };
        total = t;
    }
    if carry != 0.0 && carry.is_finite() { total + carry } else { total }
}

/// `a * a` as a value and the exact rest.
fn square(a: f64) -> (f64, f64) {
    let hi = a * a;
    let c = 134_217_729.0 * a;
    let big = c - (c - a);
    let small = a - big;
    (hi, ((big * big - hi) + 2.0 * big * small) + small * small)
}

fn fast_sum(a: f64, b: f64) -> (f64, f64) {
    let x = a + b;
    (x, (a - x) + b)
}

/// Python's `math.hypot` of two numbers. The C library's differs in the last bit, which decides ties the other way.
pub fn hypot(x: f64, y: f64) -> f64 {
    let max = x.abs().max(y.abs());
    if !(1e-290..1e290).contains(&max) || !x.is_finite() || !y.is_finite() {
        return x.hypot(y);
    }
    // The power of two that brings `max` into [0.5, 1).
    let exponent = ((max.to_bits() >> 52) & 0x7ff) as i64 - 1022;
    let scale = f64::from_bits(((1023 - exponent) as u64) << 52);
    let (mut csum, mut frac1, mut frac2) = (1.0, 0.0, 0.0);
    for v in [x, y] {
        let (hi, lo) = square(v * scale);
        let (s, rest) = fast_sum(csum, hi);
        csum = s;
        frac1 += lo;
        frac2 += rest;
    }
    let h = (csum - 1.0 + (frac1 + frac2)).sqrt();
    let (hi, lo) = square(h);
    let (s, rest) = fast_sum(csum, -hi);
    csum = s;
    frac1 -= lo;
    frac2 += rest;
    let left = csum - 1.0 + (frac1 + frac2);
    (h + left / (2.0 * h)) / scale
}

/// First item with the smallest key, as Python's `min(items, key=...)`.
pub fn min_by<T, K: PartialOrd>(items: impl IntoIterator<Item = T>, key: impl Fn(&T) -> K) -> Option<T> {
    let mut best: Option<(K, T)> = None;
    for item in items {
        let k = key(&item);
        if best.as_ref().is_none_or(|(b, _)| k < *b) {
            best = Some((k, item));
        }
    }
    best.map(|(_, item)| item)
}

/// First item with the largest key, as Python's `max(items, key=...)`.
pub fn max_by<T, K: PartialOrd>(items: impl IntoIterator<Item = T>, key: impl Fn(&T) -> K) -> Option<T> {
    let mut best: Option<(K, T)> = None;
    for item in items {
        let k = key(&item);
        if best.as_ref().is_none_or(|(b, _)| k > *b) {
            best = Some((k, item));
        }
    }
    best.map(|(_, item)| item)
}

/// Order of two floats for a stable sort; values here are never NaN.
pub fn order<T: PartialOrd>(a: &T, b: &T) -> std::cmp::Ordering {
    a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
}

/// Python's `repr`/`str` of a float where a message shows one (`{:g}` with six significant digits).
pub fn general(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        return if x == 0.0 { "0".into() } else { format!("{x}") };
    }
    let text = format!("{x:.5e}");
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let trim = |s: &str| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.to_string() };
    if (-4..6).contains(&exponent) {
        trim(&format!("{x:.*}", (5 - exponent) as usize))
    } else {
        format!("{}e{}{:02}", trim(mantissa), if exponent < 0 { '-' } else { '+' }, exponent.abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_like_python() {
        for (x, nd, want) in [(2.675, 2, 2.67), (0.5, 0, 0.0), (1.5, 0, 2.0), (0.125, 2, 0.12), (0.375, 2, 0.38), (2.5, 0, 2.0), (-0.0005, 3, -0.001), (1.0005, 3, 1.0), (12345678.12345, 4, 12345678.1234), (1e12 + 0.25, 1, 1e12 + 0.2), (0.0625, 3, 0.062)] {
            assert_eq!(round_nd(x, nd), want, "round({x}, {nd})");
        }
        assert_eq!(round_nd(25.0, -1), 20.0);
        assert_eq!((round0(2.5), round0(-3.5)), (2.0, -4.0));
        assert_eq!(key_nd(-0.0001, 3), key_nd(0.0001, 3));
    }

    #[test]
    fn remainder_and_sum_like_python() {
        assert_eq!(modulo(-90.0, 360.0), 270.0);
        assert!(modulo(-360.0, 360.0).is_sign_positive());
        assert_eq!(sum([0.1; 10]), 1.0);
        assert_eq!(sum([1e16, 1.0, -1e16]), 1.0);
    }

    #[test]
    fn hypot_is_close_to_exact() {
        assert_eq!(hypot(3.0, 4.0), 5.0);
        assert_eq!(hypot(0.0, -7.25), 7.25);
        assert_eq!(hypot(0.0, 0.0), 0.0);
    }

    #[test]
    fn general_format() {
        for (x, want) in [(90.0, "90"), (0.5, "0.5"), (1234567.0, "1.23457e+06"), (0.00001, "1e-05"), (100000.0, "100000"), (999999.5, "1e+06")] {
            assert_eq!(general(x), want);
        }
    }
}
