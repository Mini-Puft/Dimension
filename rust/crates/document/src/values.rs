//! Small helpers for the groups of values that items are kept as.

use dimension_geom::geom2d::{Box2, Pt};
use dimension_geom::num::round_nd;
use dimension_sheet::value::{Fault, float, truthy};
use serde_json::{Value, json};

use crate::{Map, Result};

/// The entries of a value that is a group; none of any other.
pub(crate) fn group(value: Value) -> Map {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// A group of values, written as `json!` writes one.
macro_rules! map {
    ($($entries:tt)*) => {
        $crate::values::group(serde_json::json!({$($entries)*}))
    };
}
pub(crate) use map;

pub(crate) fn rounded<const N: usize>(numbers: [f64; N], digits: i32) -> Value {
    json!(numbers.map(|c| round_nd(c, digits)).to_vec())
}

pub(crate) fn point(p: Pt, digits: i32) -> Value {
    rounded(p, digits)
}

pub(crate) fn corners(b: Box2, digits: i32) -> Value {
    rounded(b, digits)
}

/// What was given, when it holds something: Python's `if value`.
pub(crate) fn given(value: &Value) -> Option<&Value> {
    Some(value).filter(|v| truthy(v))
}

/// The text of an entry; empty when there is none.
pub(crate) fn word<'a>(item: &'a Map, key: &str) -> &'a str {
    item.get(key).and_then(Value::as_str).unwrap_or("")
}

pub(crate) fn kind(item: &Map) -> &str {
    word(item, "type")
}

pub(crate) fn number(item: &Map, key: &str) -> Result<f64> {
    Ok(float(item.get(key).ok_or_else(|| Fault::Missing(key.into()))?)?)
}

/// A number, and neither a truth value nor a text that reads as one.
pub(crate) fn plain_number(value: &Value) -> Option<f64> {
    value.as_f64().filter(|n| n.is_finite())
}

/// `"lost": true` and the like.
pub(crate) fn is_set(item: &Map, key: &str) -> bool {
    item.get(key).is_some_and(truthy)
}

/// The parts that hold something, joined by spaces.
pub(crate) fn words<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
}
