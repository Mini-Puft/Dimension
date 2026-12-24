//! Reading the entries of an item as the drawing file holds them: Python's truth, text and number rules.

use dimension_sheet::value::{filled, float, text};
use dimension_sheet::{Map, Result, Value};

/// Is the entry there and does it hold something?
pub(crate) fn on(item: &Map, key: &str) -> bool {
    filled(item, key).is_some()
}

/// The entry as text, or `default` when there is none.
pub(crate) fn word(item: &Map, key: &str, default: &str) -> String {
    item.get(key).map_or_else(|| default.into(), text)
}

/// The entry as text when it holds something.
pub(crate) fn said(item: &Map, key: &str) -> Option<String> {
    filled(item, key).map(text)
}

/// The entry as a number when it holds something: zero, null and an empty text count as not given.
pub(crate) fn number(item: &Map, key: &str) -> Result<Option<f64>> {
    Ok(filled(item, key).map(float).transpose()?)
}

/// The entry when it is there and is not null.
pub(crate) fn given<'a>(item: &'a Map, key: &str) -> Option<&'a Value> {
    item.get(key).filter(|v| !v.is_null())
}

/// The members of a list; none when the entry is missing or empty.
pub(crate) fn list<'a>(item: &'a Map, key: &str) -> &'a [Value] {
    item.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// The members of a list that are groups of values themselves.
pub(crate) fn groups<'a>(item: &'a Map, key: &str) -> impl Iterator<Item = &'a Map> {
    list(item, key).iter().filter_map(Value::as_object)
}

pub(crate) fn group<'a>(item: &'a Map, key: &str) -> Option<&'a Map> {
    item.get(key).and_then(Value::as_object)
}

pub(crate) fn kind(item: &Map) -> &str {
    item.get("type").and_then(Value::as_str).unwrap_or("")
}
