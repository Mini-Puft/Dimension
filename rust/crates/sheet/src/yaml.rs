//! The YAML text of a drawing file.
//!
//! Reading: `saphyr-parser` splits the text into events; what a plain word means (number, yes/no, date) is decided here
//! by the rules of YAML 1.1, because PyYAML wrote the files. The common crates follow YAML 1.2, where `on` is a word and
//! `1e5` a number: a fingerprint such as `123e4567` would come back as a number.
//!
//! Writing: no crate gives PyYAML's layout, so the writer below follows PyYAML's block style step by step. A file that
//! is opened and saved comes out as it was, byte for byte.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use saphyr_parser::{Event, Parser, ScalarStyle, Tag};
use serde_json::{Number, Value};

use crate::value::{float_repr, text};
use crate::{Error, Map, Result};

/// The widest line the writer aims for; longer text is folded at a space.
const WIDTH: usize = 120;
/// Nested deeper than this, a file is not a drawing (and would exhaust the stack).
const DEPTH: usize = 200;
/// More values than this after following every alias: a file made to exhaust the memory.
const MOST: usize = 20_000_000;

/// Which entries of a file were written once and referred to elsewhere (`&id001`, `*id001`). A value here holds no such
/// tie, so the places are kept aside: saved again, entries that are still equal are written the way they were.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shared(HashMap<String, usize>);

// ---- plain words -----------------------------------------------------------------

struct Words {
    int: Regex,
    float: Regex,
    date: Regex,
}

/// PyYAML's own patterns.
static WORDS: LazyLock<Words> = LazyLock::new(|| {
    let make = |p: &str| Regex::new(p).expect("fixed pattern");
    Words {
        int: make(r"^(?:[-+]?0b[0-1_]+|[-+]?0[0-7_]+|[-+]?(?:0|[1-9][0-9_]*)|[-+]?0x[0-9a-fA-F_]+|[-+]?[1-9][0-9_]*(?::[0-5]?[0-9])+)$"),
        float: make(r"^(?:[-+]?(?:[0-9][0-9_]*)\.[0-9_]*(?:[eE][-+][0-9]+)?|\.[0-9][0-9_]*(?:[eE][-+][0-9]+)?|[-+]?[0-9][0-9_]*(?::[0-5]?[0-9])+\.[0-9_]*|[-+]?\.(?:inf|Inf|INF)|\.(?:nan|NaN|NAN))$"),
        date: make(r"^(?:[0-9]{4}-[0-9]{2}-[0-9]{2}|[0-9]{4}-[0-9][0-9]?-[0-9][0-9]?(?:[Tt]|[ \t]+)[0-9][0-9]?:[0-9]{2}:[0-9]{2}(?:\.[0-9]*)?(?:[ \t]*(?:Z|[-+][0-9][0-9]?(?::[0-9]{2})?))?)$"),
    }
});

#[derive(PartialEq)]
enum Word {
    Text,
    Null,
    Bool,
    Int,
    Float,
    /// A date, `=` or `<<`: not a number, yet not plain text to PyYAML either, so text of this form is quoted.
    Other,
}

fn word(s: &str) -> Word {
    match s {
        "" | "~" | "null" | "Null" | "NULL" => Word::Null,
        "yes" | "Yes" | "YES" | "no" | "No" | "NO" | "true" | "True" | "TRUE" | "false" | "False" | "FALSE" | "on" | "On" | "ON" | "off" | "Off" | "OFF" => Word::Bool,
        "=" | "<<" => Word::Other,
        _ if !s.starts_with(|c: char| c.is_ascii_digit() || "+-.".contains(c)) => Word::Text,
        _ if WORDS.float.is_match(s) => Word::Float,
        _ if WORDS.int.is_match(s) => Word::Int,
        _ if WORDS.date.is_match(s) => Word::Other,
        _ => Word::Text,
    }
}

/// Digits in groups of sixty, `1:30`, as YAML 1.1 has them.
fn sixties(s: &str) -> f64 {
    s.split(':').fold(0.0, |sum, part| sum * 60.0 + part.parse::<f64>().unwrap_or(0.0))
}

fn sign_of(s: &str) -> (f64, &str) {
    match s.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, s.strip_prefix('+').unwrap_or(s)),
    }
}

fn whole(s: &str) -> Value {
    let clean = s.replace('_', "");
    let (sign, digits) = sign_of(&clean);
    let based = |digits: &str, base| i128::from_str_radix(digits, base).ok();
    let n = if let Some(b) = digits.strip_prefix("0b") {
        based(b, 2)
    } else if let Some(x) = digits.strip_prefix("0x") {
        based(x, 16)
    } else if digits.contains(':') {
        Some(sixties(digits) as i128)
    } else {
        based(digits, if digits.starts_with('0') { 8 } else { 10 })
    };
    let n = n.map(|n| if sign < 0.0 { -n } else { n });
    match n.and_then(|n| i64::try_from(n).map(Number::from).or_else(|_| u64::try_from(n).map(Number::from)).ok()) {
        Some(n) => Value::Number(n),
        None => real(sign * digits.parse::<f64>().unwrap_or(0.0)), // more digits than any whole number here can hold
    }
}

/// A number that is none has no place in a `Value`; it is kept as the text the file has for it.
fn real(x: f64) -> Value {
    match Number::from_f64(x) {
        Some(n) => Value::Number(n),
        None => Value::String(yaml_float(x)),
    }
}

fn decimal(s: &str) -> Value {
    let clean = s.replace('_', "").to_ascii_lowercase();
    let (sign, digits) = sign_of(&clean);
    real(match digits {
        ".inf" => sign * f64::INFINITY,
        ".nan" => f64::NAN,
        _ if digits.contains(':') => sign * sixties(digits),
        _ => sign * digits.parse::<f64>().unwrap_or(0.0),
    })
}

fn yaml_float(x: f64) -> String {
    match float_repr(x).as_str() {
        "nan" => ".nan".into(),
        "inf" => ".inf".into(),
        "-inf" => "-.inf".into(),
        // `1e+17` has no point, which the pattern above asks for.
        r if !r.contains('.') => r.replacen('e', ".0e", 1),
        r => r.into(),
    }
}

// ---- reading ---------------------------------------------------------------------

/// One step from the top of the file to a value.
#[derive(Clone)]
enum Step {
    Key(String),
    Row(usize),
}

struct Reader<'t> {
    events: Parser<'t, saphyr_parser::StrInput<'t>>,
    anchors: HashMap<usize, (Value, Vec<Step>)>,
    /// (where an entry is written out, where it is referred to)
    ties: Vec<(Vec<Step>, Vec<Step>)>,
    path: Vec<Step>,
    count: usize,
}

const SEPARATORS: [char; 2] = ['\u{2028}', '\u{2029}'];
/// Two characters Unicode keeps out of texts for good.
const STAND_INS: [char; 2] = ['\u{fdd0}', '\u{fdd1}'];

/// YAML 1.1 also ends a line at the two Unicode separators, and keeps them in the text; to the parser they are letters.
/// So each becomes a stand-in and an empty line, which folds to the stand-in and a line end.
fn set_aside(source: &str) -> String {
    // A stand-in that begins a line needs some indentation, or it would end the text it is in. Folding drops it again.
    let deepest = source.lines().map(|l| l.len() - l.trim_start_matches(' ').len()).max().unwrap_or(0) + 1;
    let mut out = String::with_capacity(source.len());
    for c in source.chars() {
        let Some(n) = SEPARATORS.iter().position(|s| *s == c) else {
            out.push(c);
            continue;
        };
        if out.rsplit('\n').next().is_none_or(|line| line.trim().is_empty()) {
            out.push_str(&" ".repeat(deepest));
        }
        out.push(STAND_INS[n]);
        out.push_str("\n\n");
    }
    out
}

/// Puts the separators back. Blanks before one belong to the end of a line and go; one that ended a text goes too.
fn put_back(s: &str) -> String {
    SEPARATORS.iter().zip(STAND_INS).fold(s.to_string(), |s, (sep, stand_in)| {
        let mut parts = s.split(stand_in).peekable();
        let mut out = String::new();
        while let Some(part) = parts.next() {
            let part = if out.is_empty() { part } else { part.strip_prefix('\n').unwrap_or(part) };
            if parts.peek().is_none() {
                out.push_str(part);
            } else {
                out.push_str(part.trim_end_matches([' ', '\t']));
                out.push(*sep);
            }
        }
        if s.ends_with(stand_in) { out.trim_end_matches(*sep).to_string() } else { out }
    })
}

/// The value a YAML text holds, and which entries it writes only once.
pub fn read(source: &str) -> Result<(Value, Shared)> {
    let source = crate::data::plain_ends(source.strip_prefix('\u{feff}').unwrap_or(source)).replace('\u{85}', "\n");
    if let Some(bad) = source.chars().find(|c| (c.is_control() && !"\t\n".contains(*c)) || matches!(c, '\u{fffe}' | '\u{ffff}')) {
        return Err(Error(format!("unacceptable character #x{:04x}: special characters are not allowed", bad as u32)));
    }
    let source = if source.contains(SEPARATORS) { set_aside(&source) } else { source };
    let mut reader = Reader { events: Parser::new_from_str(&source), anchors: HashMap::new(), ties: Vec::new(), path: Vec::new(), count: 0 };
    let mut found = None;
    loop {
        match reader.next()? {
            Event::StreamEnd => break,
            Event::DocumentStart(_) if found.is_some() => return Err(Error::new("expected a single document in the stream, but found another document")),
            Event::StreamStart | Event::DocumentStart(_) | Event::DocumentEnd | Event::Nothing => {}
            event => found = Some(reader.value(event)?),
        }
    }
    let value = found.unwrap_or(Value::Null);
    let mut shared = Shared::default();
    for (at, other) in &reader.ties {
        let next = shared.0.len();
        let group = *shared.0.entry(place(&value, at)).or_insert(next);
        shared.0.insert(place(&value, other), group);
    }
    Ok((value, shared))
}

impl<'t> Reader<'t> {
    fn next(&mut self) -> Result<Event<'t>> {
        match self.events.next_event() {
            Some(Ok((event, _))) => Ok(event),
            Some(Err(e)) => Err(Error(e.to_string())),
            None => Ok(Event::StreamEnd),
        }
    }

    fn value(&mut self, event: Event<'t>) -> Result<Value> {
        self.count += 1;
        if self.path.len() > DEPTH || self.count > MOST {
            return Err(Error::new("its values are nested too deeply"));
        }
        let (value, anchor) = match event {
            Event::Alias(id) => {
                let (value, at) = self.anchors.get(&id).ok_or_else(|| Error::new("found an alias inside the entry it stands for"))?.clone();
                self.count += size(&value);
                if matches!(value, Value::Array(_) | Value::Object(_)) {
                    self.ties.push((at, self.path.clone()));
                }
                return Ok(value);
            }
            Event::Scalar(s, style, anchor, tag) if s.contains(STAND_INS) => (scalar(&put_back(&s), style, tag.as_deref())?, anchor),
            Event::Scalar(s, style, anchor, tag) => (scalar(&s, style, tag.as_deref())?, anchor),
            Event::SequenceStart(anchor, tag) => {
                expect_tag(tag.as_deref(), "seq")?;
                let mut rows = Vec::new();
                loop {
                    match self.next()? {
                        Event::SequenceEnd => break,
                        event => {
                            self.path.push(Step::Row(rows.len()));
                            rows.push(self.value(event)?);
                            self.path.pop();
                        }
                    }
                }
                (Value::Array(rows), anchor)
            }
            Event::MappingStart(anchor, tag) => {
                expect_tag(tag.as_deref(), "map")?;
                (Value::Object(self.group()?), anchor)
            }
            _ => return Err(Error::new("the text ends in the middle of an entry")),
        };
        if anchor > 0 {
            self.anchors.insert(anchor, (value.clone(), self.path.clone()));
        }
        Ok(value)
    }

    fn group(&mut self) -> Result<Map> {
        let (mut own, mut merged) = (Map::new(), Map::new());
        loop {
            let event = self.next()?;
            if matches!(event, Event::MappingEnd) {
                break;
            }
            let merge = matches!(&event, Event::Scalar(s, ScalarStyle::Plain, _, None) if s == "<<");
            let key = match self.value(event)? {
                Value::Array(_) | Value::Object(_) => return Err(Error::new("found a list or a group where the name of an entry belongs")),
                key => text(&key),
            };
            self.path.push(Step::Key(key.clone()));
            let event = self.next()?;
            let value = self.value(event)?;
            self.path.pop();
            if !merge {
                own.insert(key, value);
                continue;
            }
            // `<<` takes over the entries of other groups; of several, the first one named wins.
            let groups = match value {
                Value::Array(rows) => rows,
                one => vec![one],
            };
            for group in groups.into_iter().rev() {
                match group {
                    Value::Object(m) => merged.extend(m),
                    _ => return Err(Error::new("expected a mapping for merging")),
                }
            }
        }
        if merged.is_empty() {
            return Ok(own);
        }
        merged.extend(own);
        Ok(merged)
    }
}

fn size(v: &Value) -> usize {
    match v {
        Value::Array(a) => 1 + a.iter().map(size).sum::<usize>(),
        Value::Object(m) => 1 + m.values().map(size).sum::<usize>(),
        _ => 1,
    }
}

fn expect_tag(tag: Option<&Tag>, own: &str) -> Result<()> {
    match tag {
        Some(t) if !(t.is_yaml_core_schema() && t.suffix == own || t.handle.is_empty() && t.suffix == "!") => Err(unknown_tag(t)),
        _ => Ok(()),
    }
}

fn unknown_tag(tag: &Tag) -> Error {
    Error(format!("could not determine a constructor for the tag '{}{}'", tag.handle, tag.suffix))
}

fn scalar(s: &str, style: ScalarStyle, tag: Option<&Tag>) -> Result<Value> {
    let plain = |found: Word| match found {
        Word::Null => Value::Null,
        Word::Bool => Value::Bool(matches!(s.to_ascii_lowercase().as_str(), "yes" | "true" | "on")),
        Word::Int => whole(s),
        Word::Float => decimal(s),
        Word::Text | Word::Other => Value::String(s.into()), // a date stays the text it is
    };
    let Some(tag) = tag else {
        return Ok(if style == ScalarStyle::Plain { plain(word(s)) } else { Value::String(s.into()) });
    };
    if !tag.is_yaml_core_schema() {
        return if tag.handle.is_empty() && tag.suffix == "!" { Ok(Value::String(s.into())) } else { Err(unknown_tag(tag)) };
    }
    let bad = || Error(format!("'{s}' is not of the kind its tag !!{} says", tag.suffix));
    match (tag.suffix.as_str(), word(s)) {
        ("str" | "timestamp", _) => Ok(Value::String(s.into())),
        ("null", _) => Ok(Value::Null),
        ("bool", w @ Word::Bool) | ("int", w @ Word::Int) | ("float", w @ Word::Float) => Ok(plain(w)),
        ("float", Word::Int) => Ok(decimal(s)),
        ("bool" | "int" | "float", _) => Err(bad()),
        _ => Err(unknown_tag(tag)),
    }
}

// ---- places ------------------------------------------------------------------------

/// One step of a place in words. A row that has an id goes by it, so the place holds when rows are added or removed.
fn step_into(place: &mut String, row: usize, value: &Value) {
    match value.get("id").and_then(Value::as_str) {
        Some(id) => place.extend(["\u{1}#", id]),
        None => place.push_str(&format!("\u{1}{row}")),
    }
}

fn place(top: &Value, path: &[Step]) -> String {
    let (mut out, mut here) = (String::new(), top);
    for step in path {
        let next = match step {
            Step::Key(key) => {
                out.extend(["\u{1}", key]);
                here.get(key)
            }
            Step::Row(n) => {
                let next = here.get(*n);
                step_into(&mut out, *n, next.unwrap_or(&Value::Null));
                next
            }
        };
        here = next.unwrap_or(&Value::Null);
    }
    out
}

/// How an entry is written that occurs more than once.
#[derive(Clone, Copy)]
enum Tie {
    Anchor(usize),
    Alias(usize),
}

/// Finds the entries to tie, in the order of writing. Entries are told apart by their address: they do not move.
struct Ties<'v> {
    shared: &'v Shared,
    first: HashMap<usize, (&'v Value, Option<usize>)>,
    named: usize,
    out: HashMap<*const Value, Tie>,
}

impl<'v> Ties<'v> {
    fn walk(&mut self, v: &'v Value, place: &mut String) {
        if let Some(&group) = self.shared.0.get(place.as_str())
            && matches!(v, Value::Array(_) | Value::Object(_))
        {
            match self.first.get_mut(&group) {
                None => {
                    self.first.insert(group, (v, None));
                }
                Some((first, name)) if *first == v => {
                    let name = *name.get_or_insert_with(|| {
                        self.named += 1;
                        self.named
                    });
                    self.out.insert(*first, Tie::Anchor(name));
                    self.out.insert(v, Tie::Alias(name));
                    return;
                }
                Some(_) => {} // one of the two was changed since: both are written out
            }
        }
        let length = place.len();
        match v {
            Value::Array(rows) => {
                for (n, row) in rows.iter().enumerate() {
                    step_into(place, n, row);
                    self.walk(row, place);
                    place.truncate(length);
                }
            }
            Value::Object(m) => {
                for (key, entry) in m {
                    place.extend(["\u{1}", key]);
                    self.walk(entry, place);
                    place.truncate(length);
                }
            }
            _ => {}
        }
    }
}

// ---- writing -----------------------------------------------------------------------

/// The text of a value, laid out as PyYAML's `safe_dump(value, sort_keys=False, allow_unicode=True, width=120)`.
pub fn write(value: &Value, shared: &Shared) -> String {
    let mut ties = Ties { shared, first: HashMap::new(), named: 0, out: HashMap::new() };
    if !shared.0.is_empty() {
        ties.walk(value, &mut String::new());
    }
    let mut w = Writer { ties: ties.out, out: String::new(), column: 0, whitespace: true, indention: true };
    w.node(value, None, false);
    w.new_line_at(0);
    w.out
}

struct Writer {
    ties: HashMap<*const Value, Tie>,
    out: String,
    column: usize,
    /// The last character written was a space (or the line is new).
    whitespace: bool,
    /// Only indentation and `-`, `?`, `:` stand on the line so far.
    indention: bool,
}

/// What a text looks like, which decides whether it needs quotes.
struct Looks {
    several_lines: bool,
    plain: bool,
    single_quotes: bool,
}

fn is_break(c: char) -> bool {
    matches!(c, '\n' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

fn looks(s: &[char]) -> Looks {
    let gap = |c: Option<&char>| c.is_none_or(|c| matches!(c, '\0' | ' ' | '\t' | '\r') || is_break(*c));
    let begins = |head: &str| s.len() >= 3 && head.chars().zip(s).all(|(a, b)| a == *b);
    let mut indicators = begins("---") || begins("...");
    let (mut several_lines, mut special, mut space_break, mut break_space) = (false, false, false, false);
    for (i, &c) in s.iter().enumerate() {
        let followed = gap(s.get(i + 1));
        let preceded = i == 0 || gap(s.get(i - 1));
        indicators |= match c {
            '#' => preceded,
            ':' => followed,
            '?' | '-' => i == 0 && followed,
            ',' | '[' | ']' | '{' | '}' | '&' | '*' | '!' | '|' | '>' | '\'' | '"' | '%' | '@' | '`' => i == 0,
            _ => false,
        };
        several_lines |= is_break(c);
        special |= !matches!(c, '\n' | ' '..='~' | '\u{85}' | '\u{a0}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10fffe}') || c == '\u{feff}';
        let before = i.checked_sub(1).map(|j| s[j]);
        break_space |= c == ' ' && before.is_some_and(is_break);
        space_break |= is_break(c) && before == Some(' ');
    }
    let edge = |c: Option<&char>| c.is_some_and(|c| *c == ' ' || is_break(*c));
    let single_quotes = !(break_space || space_break || special);
    Looks { several_lines, plain: single_quotes && !indicators && !several_lines && !edge(s.first()) && !edge(s.last()), single_quotes }
}

impl Writer {
    fn put(&mut self, s: &str) {
        self.column += s.chars().count();
        self.out.push_str(s);
    }

    fn put_chars(&mut self, s: &[char]) {
        self.column += s.len();
        self.out.extend(s);
    }

    fn line_break(&mut self, c: char) {
        self.out.push(c);
        (self.whitespace, self.indention, self.column) = (true, true, 0);
    }

    /// Starts a line at this depth, unless the current one is still empty that far.
    fn new_line_at(&mut self, indent: usize) {
        if !self.indention || self.column > indent || (self.column == indent && !self.whitespace) {
            self.line_break('\n');
        }
        if self.column < indent {
            self.whitespace = true;
            self.put(&" ".repeat(indent - self.column));
        }
    }

    fn indicator(&mut self, s: &str, spaced: bool, indention: bool) {
        if spaced && !self.whitespace {
            self.put(" ");
        }
        self.put(s);
        self.whitespace = false;
        self.indention &= indention;
    }

    /// `indent` is the depth of the group or list the value stands in, None at the top. `entry`: it is the value of a key.
    fn node(&mut self, v: &Value, indent: Option<usize>, entry: bool) {
        match self.ties.get(&std::ptr::from_ref(v)) {
            Some(Tie::Alias(n)) => return self.indicator(&format!("*id{n:03}"), true, false),
            Some(Tie::Anchor(n)) => self.indicator(&format!("&id{n:03}"), true, false),
            None => {}
        }
        let deeper = indent.map_or(0, |i| i + 2);
        match v {
            Value::Array(rows) if rows.is_empty() => self.indicator("[]", true, false),
            Value::Object(m) if m.is_empty() => self.indicator("{}", true, false),
            Value::Array(rows) => {
                // A list under a key starts at the depth of the key.
                let depth = if entry && !self.indention { indent.unwrap_or(0) } else { deeper };
                for row in rows {
                    self.new_line_at(depth);
                    self.indicator("-", true, true);
                    self.node(row, Some(depth), false);
                }
            }
            Value::Object(m) => {
                for (key, value) in m {
                    self.new_line_at(deeper);
                    let chars: Vec<char> = key.chars().collect();
                    if chars.is_empty() || chars.len() + 5 >= 128 || chars.iter().any(|c| is_break(*c)) {
                        self.indicator("?", true, true);
                        self.string(&chars, deeper + 2, false);
                        self.new_line_at(deeper);
                        self.indicator(":", true, true);
                    } else {
                        self.string(&chars, deeper + 2, true);
                        self.indicator(":", false, false);
                    }
                    self.node(value, Some(deeper), true);
                }
            }
            Value::String(s) => self.string(&s.chars().collect::<Vec<_>>(), indent.map_or(2, |i| i + 2), false),
            Value::Null => self.indicator("null", true, false),
            Value::Bool(b) => self.indicator(if *b { "true" } else { "false" }, true, false),
            Value::Number(n) if n.is_f64() => self.indicator(&yaml_float(n.as_f64().unwrap_or(f64::NAN)), true, false),
            Value::Number(n) => self.indicator(&n.to_string(), true, false),
        }
    }

    /// Plain where that reads back as the same text, else in single quotes, else in double quotes.
    fn string(&mut self, s: &[char], indent: usize, key: bool) {
        let look = looks(s);
        if look.plain && word(&s.iter().collect::<String>()) == Word::Text {
            self.plain(s, indent, !key);
        } else if look.single_quotes && !(key && look.several_lines) {
            self.single_quoted(s, indent, !key);
        } else {
            self.double_quoted(s, indent, !key);
        }
    }

    fn plain(&mut self, s: &[char], indent: usize, fold: bool) {
        if !self.whitespace {
            self.put(" ");
        }
        (self.whitespace, self.indention) = (false, false);
        let mut start = 0;
        while start < s.len() {
            let spaces = s[start] == ' ';
            let end = s[start..].iter().position(|c| (*c == ' ') != spaces).map_or(s.len(), |n| start + n);
            if spaces && end == start + 1 && self.column > WIDTH && fold {
                self.new_line_at(indent);
                (self.whitespace, self.indention) = (false, false);
            } else {
                self.put_chars(&s[start..end]);
            }
            start = end;
        }
    }

    fn single_quoted(&mut self, s: &[char], indent: usize, fold: bool) {
        self.indicator("'", true, false);
        let mut start = 0;
        while start < s.len() {
            let class = |c: char| if c == ' ' { 0 } else if is_break(c) { 1 } else { 2 };
            let kind = class(s[start]);
            let end = s[start..].iter().position(|c| class(*c) != kind).map_or(s.len(), |n| start + n);
            let run = &s[start..end];
            match kind {
                0 if run.len() == 1 && self.column > WIDTH && fold && start != 0 && end != s.len() => self.new_line_at(indent),
                0 => self.put_chars(run),
                1 => {
                    // A single line end would read back as a space, so the first is doubled.
                    if run[0] == '\n' {
                        self.line_break('\n');
                    }
                    for c in run {
                        self.line_break(*c);
                    }
                    self.new_line_at(indent);
                }
                _ => self.put(&run.iter().collect::<String>().replace('\'', "''")),
            }
            start = end;
        }
        self.indicator("'", false, false);
    }

    fn double_quoted(&mut self, s: &[char], indent: usize, fold: bool) {
        self.indicator("\"", true, false);
        let mut start = 0; // first character not written yet
        for end in 0..=s.len() {
            let c = s.get(end).copied();
            if c.is_none_or(|c| matches!(c, '"' | '\\' | '\u{feff}') || !matches!(c, ' '..='~' | '\u{a0}'..='\u{2027}' | '\u{202a}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}')) {
                if start < end {
                    self.put_chars(&s[start..end]);
                    start = end;
                }
                if let Some(c) = c {
                    self.put(&escaped(c));
                    start = end + 1;
                }
            }
            if 0 < end && end + 1 < s.len() && (c == Some(' ') || start >= end) && self.column + end - start.min(end) - usize::from(start > end) > WIDTH && fold {
                let rest = s.get(start..end).unwrap_or(&[]).to_vec();
                self.put_chars(&rest);
                self.put("\\");
                start = start.max(end);
                self.new_line_at(indent);
                (self.whitespace, self.indention) = (false, false);
                if s[start] == ' ' {
                    self.put("\\");
                }
            }
        }
        self.indicator("\"", false, false);
    }
}

fn escaped(c: char) -> String {
    let short = match c {
        '\0' => '0',
        '\u{7}' => 'a',
        '\u{8}' => 'b',
        '\t' => 't',
        '\n' => 'n',
        '\u{b}' => 'v',
        '\u{c}' => 'f',
        '\r' => 'r',
        '\u{1b}' => 'e',
        '"' | '\\' => c,
        '\u{85}' => 'N',
        '\u{2028}' => 'L',
        '\u{2029}' => 'P',
        _ => {
            return match c as u32 {
                n @ 0..=0xff => format!("\\x{n:02X}"),
                n @ 0x100..=0xffff => format!("\\u{n:04X}"),
                n => format!("\\U{n:08X}"),
            };
        }
    };
    format!("\\{short}")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn value(text: &str) -> Value {
        read(text).unwrap().0
    }

    #[test]
    fn plain_words_mean_what_they_mean_to_pyyaml() {
        let got = value("[yes, On, ~, 010, 0x1F, 1:30, 1_000, 1e5, 1.0e+5, 123e4567, .5, 2026-12-12, '5', y, -.inf]");
        assert_eq!(got, json!([true, true, null, 8, 31, 90, 1000, "1e5", 100000.0, "123e4567", 0.5, "2026-12-12", "5", "y", "-.inf"]));
    }

    #[test]
    fn text_that_reads_as_something_else_is_quoted() {
        let v = json!({"on": "yes", "a": "1.5", "b": "- x", "c": "it's: so", "d": "", "e": "x\ny", "f": "tab\t", "g": "⌀5 ", "h": 1e17});
        let text = write(&v, &Shared::default());
        assert_eq!(text, "'on': 'yes'\na: '1.5'\nb: '- x'\nc: 'it''s: so'\nd: ''\ne: 'x\n\n  y'\nf: \"tab\\t\"\ng: '⌀5 '\nh: 1.0e+17\n");
        assert_eq!(value(&text), v);
    }

    #[test]
    fn lists_and_groups_are_laid_out_as_by_pyyaml() {
        let v = json!({"a": [1, [2, [3]], {"b": [], "c": {}}], "d": {"e": null}});
        assert_eq!(write(&v, &Shared::default()), "a:\n- 1\n- - 2\n  - - 3\n- b: []\n  c: {}\nd:\n  e: null\n");
    }

    #[test]
    fn entries_written_once_stay_so_until_one_changes() {
        let source = "items:\n- id: d1\n  sig: &id001\n    r: 1.0\n- id: d2\n  sig: *id001\n";
        let (mut v, shared) = read(source).unwrap();
        assert_eq!(v["items"][1]["sig"], json!({"r": 1.0}));
        assert_eq!(write(&v, &shared), source);
        v["items"].as_array_mut().unwrap().insert(0, json!({"id": "d0"}));
        assert!(write(&v, &shared).ends_with("sig: *id001\n"), "the tie holds when an item is put before");
        v["items"][2]["sig"]["r"] = json!(2.0);
        assert!(!write(&v, &shared).contains("id001"));
    }

    #[test]
    fn pasted_line_separators_survive() {
        for text in ["a\u{2028}b", "a\n\u{2028}", "a\u{2028}\u{2029}b", "a \u{2028} b"] {
            let v = json!({"list": [{"note": text, "after": 1}]});
            assert_eq!(value(&write(&v, &Shared::default())), v, "{text:?}");
        }
        assert_eq!(value("a: 1\u{2028}b: 2\n"), json!({"a": 1, "b": 2}));
    }

    #[test]
    fn damaged_text_is_refused() {
        for bad in ["a: [1, 2", "a: b: c", "a: \u{1}", "a: *nowhere", "a: !!python/object:os.x {}", "--- 1\n--- 2\n"] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }
}
