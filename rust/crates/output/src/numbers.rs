//! Numbers as the Python version writes them, so that both write the same files.

/// `repr(x)`: the shortest digits that read back the same, with a decimal point, and an exponent only for very
/// large and very small numbers.
pub fn repr(x: f64) -> String {
    if x != 0.0 && !(1e-4..1e16).contains(&x.abs()) {
        let short = format!("{x:e}");
        let (digits, exponent) = short.split_once('e').unwrap_or((&short, "0"));
        let (sign, exponent) = exponent.strip_prefix('-').map_or(('+', exponent), |e| ('-', e));
        return format!("{digits}e{sign}{exponent:0>2}");
    }
    format!("{x:?}")
}

/// `f"{x:.3f}"` without trailing zeros: 12.500 becomes 12.5 and 3.000 becomes 3.
pub fn trimmed(x: f64) -> String {
    let text = format!("{x:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_read_as_in_python() {
        for (x, text) in [(0.0, "0.0"), (12.0, "12.0"), (0.1 + 0.2, "0.30000000000000004"), (1e20, "1e+20"), (-2.5e-7, "-2.5e-07"), (1e-4, "0.0001"), (1e15, "1000000000000000.0"), (1e16, "1e+16")] {
            assert_eq!(repr(x), text);
        }
        assert_eq!(trimmed(12.5), "12.5");
        assert_eq!(trimmed(100.0), "100");
        assert_eq!(trimmed(-0.0001), "-0"); // as Python has it
    }

    #[test]
    fn ties_go_to_the_even_digit() {
        // Exact halves in binary: the formatter has to round them as Python does.
        assert_eq!(format!("{:.2} {:.2} {:.2} {:.0} {:.0}", 0.125, 0.375, 2.625, 0.5, 2.5), "0.12 0.38 2.62 0 2");
        assert_eq!(format!("{:.2}", -0.001), "-0.00");
    }
}
