//! How Python spells values. Messages quote them, so the spelling has to agree with the Python version.

use serde_json::Value;

/// `repr` of a text: in single quotes, unless it holds one and no double quote.
pub fn quoted(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => out.extend(['\\', c]),
            c if unprintable(c) => out.push_str(&match u32::from(c) {
                code @ ..0x100 => format!("\\x{code:02x}"),
                code @ ..0x10000 => format!("\\u{code:04x}"),
                code => format!("\\U{code:08x}"),
            }),
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

fn unprintable(c: char) -> bool {
    // Controls, spaces other than the plain one, and characters without a shape of their own.
    c.is_control()
        || (c.is_whitespace() && c != ' ')
        || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{e000}'..='\u{f8ff}' | '\u{feff}' | '\u{f0000}'..)
}

/// `repr` of a float: the shortest digits that read back the same.
pub fn float(x: f64) -> String {
    let short = format!("{x:e}");
    match short.split_once('e') {
        Some((digits, exponent)) if x != 0.0 && !(1e-4..1e16).contains(&x.abs()) => {
            let (sign, exponent) = exponent.strip_prefix('-').map_or(('+', exponent), |e| ('-', e));
            format!("{digits}e{sign}{exponent:0>2}")
        }
        _ => format!("{x:?}"),
    }
}

pub fn repr(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(yes) => if *yes { "True" } else { "False" }.into(),
        Value::Number(n) if n.is_f64() => float(n.as_f64().unwrap_or(f64::NAN)),
        Value::Number(n) => n.to_string(),
        Value::String(s) => quoted(s),
        Value::Array(items) => format!("[{}]", items.iter().map(repr).collect::<Vec<_>>().join(", ")),
        Value::Object(map) => {
            let entries: Vec<_> = map.iter().map(|(k, v)| format!("{}: {}", quoted(k), repr(v))).collect();
            format!("{{{}}}", entries.join(", "))
        }
    }
}

/// `str(value)`: a text as it is, anything else as `repr` has it.
pub fn text(value: &Value) -> String {
    value.as_str().map_or_else(|| repr(value), str::to_owned)
}

/// Whether Python counts the value as true: not nothing, no, zero or empty.
pub fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(yes)) => *yes,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
    }
}

/// `f"{x:.3g}"`: three significant digits.
pub fn three_digits(x: f64) -> String {
    let short = format!("{x:.2e}");
    let (digits, exponent) = short.split_once('e').unwrap_or((&short, "0"));
    let trim = |s: &str| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_owned() } else { s.to_owned() };
    match exponent.parse::<i32>().unwrap_or(0) {
        power @ -4..3 => trim(&format!("{x:.*}", usize::try_from(2 - power).unwrap_or(0))),
        power => format!("{}e{}{:02}", trim(digits), if power < 0 { '-' } else { '+' }, power.abs()),
    }
}

/// `round(x, 2)`.
pub fn round2(x: f64) -> f64 {
    format!("{x:.2}").parse().unwrap_or(x)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn values_are_spelled_as_in_python() {
        assert_eq!(repr(&json!({"a": [1, 2.0, 1e20, null, true], "b": "it's"})), r#"{'a': [1, 2.0, 1e+20, None, True], 'b': "it's"}"#);
        assert_eq!(quoted("a\\b\n\u{7}\u{a0}é\u{2028}⌀"), r"'a\\b\n\x07\xa0é\u2028⌀'");
        assert_eq!(quoted("'\""), r#"'\'"'"#);
        assert_eq!((text(&json!("x")), text(&json!(7.5))), ("x".into(), "7.5".into()));
    }

    #[test]
    fn three_significant_digits() {
        let cases = [(0.412, "0.412"), (2.7, "2.7"), (12.0, "12"), (123.456, "123"), (999.9, "1e+03"), (1234.5, "1.23e+03"), (0.00012345, "0.000123"), (0.000012345, "1.23e-05")];
        for (x, expected) in cases {
            assert_eq!(three_digits(x), expected);
        }
    }
}
