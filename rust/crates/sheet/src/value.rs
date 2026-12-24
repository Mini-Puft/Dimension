//! Python's rules for turning values into numbers and text. Saved files, messages and lettering follow them, so they
//! must agree with the Python version to the letter.

use serde_json::Value;

use crate::{Error, Map};

/// Why a value in a file cannot be used, in the terms the reader of the file needs. `sentence` says it to a person.
#[derive(Debug, Clone, PartialEq)]
pub enum Fault {
    /// An entry that must be there is not.
    Missing(String),
    /// Text where a number belongs; holds the text, quoted.
    NotANumber(String),
    /// A list or group where a single value belongs, or the other way round.
    Shape,
    /// Anything else, said as it is.
    Said(String),
}

impl Fault {
    /// What is wrong with a drawing file, in words a person can act on.
    pub fn sentence(&self) -> String {
        match self {
            Fault::Missing(key) => format!("an entry is missing its '{key}' value. Open an earlier saved copy, or fix that entry in the file."),
            Fault::NotANumber(bad) => format!("a number is expected where the file says {bad}. Open an earlier saved copy, or put a number there."),
            Fault::Shape => "part of it has the wrong shape (a list or a group of values where a single value belongs, or the other way round). Open an earlier saved copy.".into(),
            Fault::Said(text) => format!("{}. Open an earlier saved copy if this file was edited by hand or cut short.", text.trim_end_matches('.')),
        }
    }
}

impl From<Fault> for Error {
    fn from(fault: Fault) -> Self {
        Error(match fault {
            Fault::Missing(key) => format!("The value '{key}' is missing."),
            Fault::NotANumber(bad) => format!("A number is expected; got {bad}."),
            Fault::Shape => "A list or a group of values stands where a single value belongs, or the other way round.".into(),
            Fault::Said(text) => text,
        })
    }
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        Fault::Said(error.0)
    }
}

/// Python's truth of a value: null, false, zero and everything empty are false.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
    }
}

/// The entry `key` when there is one and it holds something, as Python's `data.get(key) or ...`.
pub fn filled<'a>(data: &'a Map, key: &str) -> Option<&'a Value> {
    data.get(key).filter(|v| truthy(v))
}

fn kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n) if n.is_f64() => "float",
        Value::Number(_) => "int",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

/// Python's `float(value)`.
pub fn float(v: &Value) -> Result<f64, Fault> {
    match v {
        Value::Bool(b) => Ok(f64::from(u8::from(*b))),
        Value::Number(n) => Ok(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => parse_float(s).ok_or_else(|| Fault::NotANumber(quoted(s))),
        _ => Err(Fault::Said(format!("float() argument must be a string or a real number, not '{}'", kind(v)))),
    }
}

/// A number written as text. `.inf` and `.nan` are how a drawing file writes numbers that are none (see `yaml`).
fn parse_float(text: &str) -> Option<f64> {
    let t = text.trim();
    let bare = t.trim_start_matches(['+', '-']).to_ascii_lowercase();
    match bare.as_str() {
        ".inf" => return Some(if t.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY }),
        ".nan" => return Some(f64::NAN),
        _ => {}
    }
    // An underscore is allowed between two digits only.
    let c: Vec<char> = t.chars().collect();
    let digit = |i: usize| c.get(i).is_some_and(char::is_ascii_digit);
    if c.iter().enumerate().any(|(i, ch)| *ch == '_' && !(i > 0 && digit(i - 1) && digit(i + 1))) {
        return None;
    }
    t.replace('_', "").parse().ok()
}

/// Python's `int(value)`.
pub fn int(v: &Value) -> Result<i64, Fault> {
    match v {
        Value::Bool(b) => Ok(i64::from(*b)),
        Value::Number(n) => Ok(n.as_i64().unwrap_or_else(|| n.as_f64().unwrap_or(0.0) as i64)),
        Value::String(s) => s.trim().replace('_', "").parse().map_err(|_| Fault::NotANumber(quoted(s))),
        _ => Err(Fault::Said(format!("int() argument must be a string, a bytes-like object or a real number, not '{}'", kind(v)))),
    }
}

/// Python's `str(value)`.
pub fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        _ => repr(v),
    }
}

/// Python's `repr(value)`, for messages that quote what was given.
pub fn repr(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Number(n) if n.is_f64() => float_repr(n.as_f64().unwrap_or(f64::NAN)),
        Value::Number(n) => n.to_string(),
        Value::String(s) => quoted(s),
        Value::Array(a) => format!("[{}]", a.iter().map(repr).collect::<Vec<_>>().join(", ")),
        Value::Object(m) => format!("{{{}}}", m.iter().map(|(k, v)| format!("{}: {}", quoted(k), repr(v))).collect::<Vec<_>>().join(", ")),
    }
}

/// Python's `repr` of a text: single quotes unless the text holds one and no double quote.
pub fn quoted(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => out.extend(['\\', c]),
            c if c.is_control() || c == '\u{a0}' || c == '\u{ad}' => out.push_str(&format!("\\x{:02x}", c as u32)),
            '\u{e000}'..='\u{f8ff}' | '\u{2028}' | '\u{2029}' | '\u{feff}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Python's `repr` of a float: the shortest digits that read back as the same number.
pub fn float_repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let mut short = format!("{x:e}");
    // Where two shortest numbers are equally near, Python takes the even one; writing to a fixed length does too.
    let digits = short.split('e').next().unwrap_or("").chars().filter(char::is_ascii_digit).count();
    let even = format!("{x:.*e}", digits.saturating_sub(1));
    if even.parse() == Ok(x) {
        short = even;
    }
    let (mantissa, exponent) = short.split_once('e').unwrap_or((&short, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if x == 0.0 || (-4..16).contains(&exponent) {
        let plain = format!("{x:.*}", (digits as i32 - 1 - exponent).max(0) as usize);
        if plain.contains('.') { plain } else { plain + ".0" }
    } else {
        format!("{mantissa}e{}{:02}", if exponent < 0 { '-' } else { '+' }, exponent.abs())
    }
}

/// Python's `{x:.{digits}g}`.
pub fn general(x: f64, digits: usize) -> String {
    if x == 0.0 || !x.is_finite() {
        return if x == 0.0 { "0".into() } else { float_repr(x) };
    }
    let trim = |s: String| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    let sci = format!("{x:.*e}", digits - 1);
    let (mantissa, exponent) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if exponent >= -4 && exponent < digits as i32 {
        trim(format!("{x:.*}", (digits as i32 - 1 - exponent) as usize))
    } else {
        format!("{}e{}{:02}", trim(mantissa.to_string()), if exponent < 0 { '-' } else { '+' }, exponent.abs())
    }
}

/// `{x:g}`: six significant digits.
pub fn g(x: f64) -> String {
    general(x, 6)
}

/// Without the zeros and the point at the end of a decimal number.
pub fn trim_zeros(text: &str) -> &str {
    text.trim_end_matches('0').trim_end_matches('.')
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn floats_print_as_in_python() {
        for (x, want) in [(1.0, "1.0"), (-0.0, "-0.0"), (0.0001, "0.0001"), (0.00001, "1e-05"), (1e16, "1e+16"), (123456789012345680.0, "1.2345678901234568e+17"), (1e15, "1000000000000000.0"), (266.4986, "266.4986"), (5e-324, "5e-324")] {
            assert_eq!(float_repr(x), want);
        }
        assert_eq!((g(1234567.0), g(0.00001), g(850.0), general(0.123456, 4)), ("1.23457e+06".into(), "1e-05".into(), "850".into(), "0.1235".into()));
    }

    #[test]
    fn values_print_as_in_python() {
        assert_eq!(repr(&json!({"a": [1, 2.0, null, true], "b": "it's"})), "{'a': [1, 2.0, None, True], 'b': \"it's\"}");
        assert_eq!(quoted("a\u{e001}\n"), "'a\\ue001\\n'");
    }

    #[test]
    fn numbers_read_as_in_python() {
        assert_eq!(float(&json!(" 1_000.5 ")), Ok(1000.5));
        assert_eq!(float(&json!("1__0")), Err(Fault::NotANumber("'1__0'".into())));
        assert_eq!(int(&json!("2")), Ok(2));
        assert_eq!(int(&json!(2.9)), Ok(2));
        assert!(float(&json!(null)).is_err());
    }
}
