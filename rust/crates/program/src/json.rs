//! JSON as the Python version read and wrote it, so that a client sees no difference.

use std::io::{self, Write};

use dimension_sheet::value::float_repr;
use dimension_tools::no_number;
use serde::Serialize;
use serde_json::ser::{Formatter, PrettyFormatter, Serializer};
use serde_json::{Value, from_slice, from_str};

/// The value of a text; None when it is not JSON.
pub fn read(text: &[u8]) -> Option<Value> {
    from_slice(text).ok().or_else(|| from_str(&within_reach(std::str::from_utf8(text).ok()?)).ok())
}

/// Python also takes `NaN`, `Infinity`, numbers beyond every limit and half a character written as `\ud83d`. The numbers
/// become what [`no_number`] stands for them with, so that the call is refused in words; the half character becomes the
/// sign for an unreadable one.
fn within_reach(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let length = match first {
            '"' => string_length(rest),
            'N' | 'I' | '-' | '0'..='9' => rest.find([',', ']', '}', ' ', '\t', ':']).unwrap_or(rest.len()),
            _ => first.len_utf8(),
        };
        let (token, after) = rest.split_at(length);
        let number = match token {
            "NaN" => Some(f64::NAN),
            "Infinity" => Some(f64::INFINITY),
            "-Infinity" => Some(f64::NEG_INFINITY),
            _ if first == '-' || first.is_ascii_digit() => token.parse().ok().filter(|n: &f64| n.is_infinite()),
            _ => None,
        };
        match number {
            Some(number) => out.push_str(&no_number(number).to_string()),
            None if first == '"' => out.push_str(&whole_characters(token)),
            None => out.push_str(token),
        }
        rest = after;
    }
    out
}

/// Up to and with the quote that ends the string at the start of the text.
fn string_length(text: &str) -> usize {
    let mut escaped = false;
    for (at, c) in text.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return at + 1,
            _ => {}
        }
    }
    text.len()
}

fn whole_characters(string: &str) -> String {
    let unit = |text: &str| text.strip_prefix("\\u").and_then(|hex| u32::from_str_radix(hex.get(..4)?, 16).ok());
    let mut out = String::with_capacity(string.len());
    let mut rest = string;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let high = unit(rest).is_some_and(|u| (0xd800..0xdc00).contains(&u));
        let low = unit(rest.get(6..).unwrap_or("")).is_some_and(|u| (0xdc00..0xe000).contains(&u));
        let length = match unit(rest) {
            Some(_) if high && low => 12,
            Some(_) => 6,
            // The backslash and what it stands before.
            None => 1 + rest[1..].chars().next().map_or(0, char::len_utf8),
        };
        let half = length == 6 && unit(rest).is_some_and(|u| (0xd800..0xe000).contains(&u));
        out.push_str(if half { "\\ufffd" } else { &rest[..length] });
        rest = &rest[length..];
    }
    out + rest
}

/// Writes numbers as Python does: `1.0`, `1e-05`.
struct Numbers<F>(F);

impl<F: Formatter> Formatter for Numbers<F> {
    fn write_f64<W: ?Sized + Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        writer.write_all(float_repr(value).as_bytes())
    }

    fn begin_array<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.begin_array(writer)
    }

    fn end_array<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_array(writer)
    }

    fn begin_array_value<W: ?Sized + Write>(&mut self, writer: &mut W, first: bool) -> io::Result<()> {
        self.0.begin_array_value(writer, first)
    }

    fn end_array_value<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_array_value(writer)
    }

    fn begin_object<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.begin_object(writer)
    }

    fn end_object<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_object(writer)
    }

    fn begin_object_key<W: ?Sized + Write>(&mut self, writer: &mut W, first: bool) -> io::Result<()> {
        self.0.begin_object_key(writer, first)
    }

    fn begin_object_value<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.begin_object_value(writer)
    }

    fn end_object_value<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_object_value(writer)
    }
}

fn written(value: &impl Serialize, layout: impl Formatter) -> String {
    let mut out = Vec::new();
    match value.serialize(&mut Serializer::with_formatter(&mut out, Numbers(layout))) {
        Ok(()) => String::from_utf8_lossy(&out).into_owned(),
        Err(e) => format!("{{\"error\":\"{e}\"}}"), // values of our own always serialise
    }
}

/// On one line, without spaces.
pub fn line(value: &impl Serialize) -> String {
    written(value, serde_json::ser::CompactFormatter)
}

/// For a person to read, indented by one space.
pub fn indented(value: &impl Serialize) -> String {
    written(value, PrettyFormatter::with_indent(b" "))
}

#[cfg(test)]
mod tests {
    use dimension_tools::is_no_number;
    use serde_json::json;

    use super::*;

    #[test]
    fn numbers_beyond_json_are_marked() {
        let value = read(br#"{"a": [NaN, -Infinity, 1e999], "b": "NaN \" Infinity", "c": -2.5e3}"#).unwrap();
        let shown: Vec<_> = value["a"].as_array().unwrap().iter().map(|v| is_no_number(v).unwrap()).collect();
        assert_eq!(shown, ["nan", "-inf", "inf"]);
        assert_eq!((&value["b"], &value["c"]), (&json!("NaN \" Infinity"), &json!(-2500.0)));
        assert_eq!(read(b"{\"a\": nope}"), None);
        assert_eq!(read(b"[1, 2"), None);
    }

    #[test]
    fn half_a_character_is_no_reason_to_refuse() {
        assert_eq!(read(br#"["\ud83d", "\ud83d\ude00", "a\\ud83d"]"#).unwrap(), json!(["\u{fffd}", "\u{1f600}", "a\\ud83d"]));
    }

    #[test]
    fn floats_keep_their_point() {
        assert_eq!(line(&json!({"a": 1.0, "b": 1e-5, "c": [1, "⌀\n"]})), "{\"a\":1.0,\"b\":1e-05,\"c\":[1,\"⌀\\n\"]}");
        assert_eq!(indented(&json!({"a": [], "b": [1.5]})), "{\n \"a\": [],\n \"b\": [\n  1.5\n ]\n}");
    }
}
