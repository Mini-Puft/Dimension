//! The arguments of a call: checked against the schema of the tool, then read by it.

use std::path::PathBuf;

use dimension_document::{Map, Paper, Result, Wording, paths};
use dimension_geom::geom2d::Pt;
use dimension_sheet::value::{float, float_repr, g, quoted, repr, text, truthy};
use serde_json::Value;

use crate::tool::{Tool, map, refuse};

/// Longer than any drawing: such a number is a slip.
const FAR: f64 = 1e7;

/// JSON as Python reads it knows NaN and the infinities, which a [`Value`] cannot hold. Whoever reads arguments from
/// outside puts this in their place, and the call is refused with the words for such a number.
pub fn no_number(value: f64) -> Value {
    Value::String(format!("\0{}", float_repr(value)))
}

/// The other way: what [`no_number`] made, as text.
pub fn is_no_number(value: &Value) -> Option<&str> {
    value.as_str()?.strip_prefix('\0')
}

/// Arguments that fit the schema of the tool: a parameter that must be there is, and each has the type it should have.
#[derive(Debug, Clone, PartialEq)]
pub struct Args(Map);

impl Args {
    /// Checks the arguments, and puts right what can only be meant one way: a number given as text, or a text given as a
    /// number, or a choice in other capitals. A null argument means "not given".
    pub(crate) fn check(tool: &Tool, given: Map) -> Result<Args> {
        let mut args: Map = given.into_iter().filter(|(_, v)| !v.is_null()).collect();
        let unknown: Vec<_> = args.keys().filter(|k| !tool.properties.contains_key(*k)).map(|k| quoted(k)).collect();
        if !unknown.is_empty() {
            let known: Vec<_> = tool.properties.keys().map(String::as_str).collect();
            refuse!("{} has no parameter {}. Its parameters are: {}.", tool.name, unknown.join(", "), if known.is_empty() { "none".into() } else { known.join(", ") });
        }
        let missing: Vec<_> = tool.required.iter().copied().filter(|k| !args.contains_key(*k)).collect();
        if !missing.is_empty() {
            refuse!("{} needs {}. Example: {}", tool.name, missing.join(", "), tool.example);
        }
        for (key, value) in &mut args {
            sensible_numbers(value, key)?;
            if let Some(better) = fitted(key, value, &tool.properties[key])? {
                *value = better;
            }
        }
        Ok(Args(args))
    }

    pub(crate) fn entries(&self) -> &Map {
        &self.0
    }

    pub(crate) fn set(&mut self, key: &str, value: Value) {
        self.0.insert(key.into(), value);
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    pub fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    /// The value, null when it was not given.
    pub fn value(&self, key: &str) -> &Value {
        self.0.get(key).unwrap_or(&Value::Null)
    }

    pub fn word(&self, key: &str) -> Option<&str> {
        self.0.get(key)?.as_str()
    }

    /// A text that must be there.
    pub fn must(&self, key: &str) -> &str {
        self.word(key).unwrap_or("")
    }

    pub fn word_or<'a>(&'a self, key: &str, usual: &'a str) -> &'a str {
        self.word(key).unwrap_or(usual)
    }

    /// A text that says something.
    pub fn filled(&self, key: &str) -> Option<&str> {
        self.word(key).filter(|w| !w.is_empty())
    }

    pub fn number(&self, key: &str) -> Option<f64> {
        self.0.get(key)?.as_f64()
    }

    /// A number that must be there.
    pub fn size(&self, key: &str) -> f64 {
        self.number(key).unwrap_or(0.0)
    }

    pub fn whole(&self, key: &str) -> Option<i64> {
        self.0.get(key)?.as_i64()
    }

    /// Given, and not false, zero or empty.
    pub fn yes(&self, key: &str) -> bool {
        self.0.get(key).is_some_and(truthy)
    }

    pub fn maybe(&self, key: &str) -> Option<bool> {
        self.0.get(key)?.as_bool()
    }

    pub fn list(&self, key: &str) -> &[Value] {
        self.0.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
    }

    pub fn words(&self, key: &str) -> Vec<String> {
        self.list(key).iter().map(text).collect()
    }

    /// The numbers of a list; an entry that is none is an error.
    pub fn numbers(&self, key: &str) -> Result<Vec<f64>> {
        Ok(self.list(key).iter().map(float).collect::<std::result::Result<_, _>>()?)
    }

    pub fn group(&self, key: &str) -> Option<&Map> {
        self.0.get(key)?.as_object()
    }

    /// A place on the sheet, when both of its numbers were given.
    pub fn at(&self) -> Option<Pt> {
        self.pair("x", "y")
    }

    pub fn pair(&self, a: &str, b: &str) -> Option<[f64; 2]> {
        Some([self.number(a)?, self.number(b)?])
    }

    /// A file as a person names it.
    pub fn file(&self, key: &str) -> PathBuf {
        paths::from_home(self.must(key))
    }

    pub fn paper(&self, size: &str) -> Paper {
        Paper {
            size: self.word_or(size, "A3").into(),
            orientation: self.word_or("orientation", "landscape").into(),
            width_mm: self.value("width_mm").clone(),
            height_mm: self.value("height_mm").clone(),
        }
    }

    /// How a dimension is lettered, with the count of its features and entries of its own kind.
    pub fn wording(&self, extra: Map) -> Wording {
        let word = |key| self.word(key).map(Into::into);
        Wording {
            tolerance: self.group("tolerance").cloned(),
            prefix: word("prefix"),
            suffix: word("suffix"),
            text: word("text"),
            decimals: self.whole("decimals"),
            count: self.whole("count"),
            extra,
        }
    }

    /// The marks every dimension can carry, with those of its own kind.
    pub fn marked(&self, more: Map) -> Wording {
        let mut extra = map! {"not_to_scale": self.yes("not_to_scale"), "dual": self.yes("dual").then_some(true)};
        extra.extend(more);
        self.wording(extra)
    }
}

/// JSON readers accept NaN and Infinity; stored in a drawing they make every later step fail.
fn sensible_numbers(value: &Value, key: &str) -> Result<()> {
    match value {
        Value::Number(n) => match n.as_f64() {
            Some(x) if x.abs() > FAR => refuse!("{key} is far too large ({}); sizes and positions are in millimetres.", g(x)),
            _ => Ok(()),
        },
        Value::Object(group) => group.iter().try_for_each(|(k, v)| sensible_numbers(v, &format!("{key}.{k}"))),
        Value::Array(list) => list.iter().try_for_each(|v| sensible_numbers(v, key)),
        other => match is_no_number(other) {
            Some(shown) => refuse!("{key} must be an ordinary number, not {shown}."),
            None => Ok(()),
        },
    }
}

/// The value as the schema wants it, when it has to change.
fn fitted(key: &str, value: &Value, schema: &Value) -> Result<Option<Value>> {
    let Some(want) = schema.get("type").and_then(Value::as_str) else { return Ok(None) };
    if matches!(want, "number" | "integer") && value.is_boolean() {
        refuse!("{key} must be a number.");
    }
    if let (Value::String(written), "number") = (value, want)
        // `.inf` and `.nan` are numbers in a drawing file only.
        && ![".inf", ".nan"].iter().any(|own| written.to_lowercase().contains(own))
        && let Ok(number) = float(value)
    {
        if !number.is_finite() {
            refuse!("{key} must be an ordinary number, not {}.", float_repr(number));
        }
        let number = Value::from(number);
        sensible_numbers(&number, key)?;
        return Ok(Some(number));
    }
    if want == "string" && value.is_number() {
        return Ok(Some(text(value).into()));
    }
    let fits = match want {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        _ => value.is_object(),
    };
    if !fits {
        refuse!("{key} must be {} {want}; got {}.", if want.starts_with(['a', 'e', 'i', 'o']) { "an" } else { "a" }, repr(value));
    }
    let Some(choices) = schema.get("enum").and_then(Value::as_array).filter(|all| !all.contains(value)) else { return Ok(None) };
    let lowered = text(value).to_lowercase();
    match choices.iter().find(|c| text(c).to_lowercase() == lowered) {
        Some(choice) => Ok(Some(choice.clone())),
        None => refuse!("{key} must be one of: {}; got {}.", choices.iter().map(text).collect::<Vec<_>>().join(", "), repr(value)),
    }
}
