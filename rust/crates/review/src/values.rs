//! Reading the entries of an item the way the Python version does.

use dimension_document::Map;
use dimension_sheet::value::{text, truthy};
use serde_json::Value;

/// The text of an entry; empty when there is none, or it is no text.
pub fn word<'a>(item: &'a Map, key: &str) -> &'a str {
    item.get(key).and_then(Value::as_str).unwrap_or("")
}

pub fn kind(item: &Map) -> &str {
    word(item, "type")
}

pub fn is_set(item: &Map, key: &str) -> bool {
    item.get(key).is_some_and(truthy)
}

/// An entry as text, whatever it is; empty when it is not there.
pub fn said(item: &Map, key: &str) -> String {
    item.get(key).map(text).unwrap_or_default()
}

pub fn group<'a>(item: &'a Map, key: &str) -> Option<&'a Map> {
    item.get(key).and_then(Value::as_object)
}

/// The entries of a list as text. A text by itself counts as a list of its letters.
pub fn words(item: &Map, key: &str) -> Vec<String> {
    match item.get(key) {
        Some(Value::Array(list)) => list.iter().map(text).collect(),
        Some(Value::String(letters)) => letters.chars().map(String::from).collect(),
        _ => vec![],
    }
}

/// A feature control frame with the frames below it.
pub fn frame_rows(frame: &Map) -> Vec<&Map> {
    let mut rows = vec![frame];
    match frame.get("lower") {
        Some(Value::Object(lower)) => rows.push(lower),
        Some(Value::Array(lower)) => rows.extend(lower.iter().filter_map(Value::as_object)),
        _ => {}
    }
    rows
}

/// The view a live hole table lists the holes of, when the item is one.
pub fn hole_table_view(item: &Map) -> Option<&str> {
    group(item, "live").filter(|live| kind_of_live(live) == "holes").map(|live| word(live, "view"))
}

fn kind_of_live(live: &Map) -> &str {
    word(live, "kind")
}

/// Does the item carry a tolerance of this type?
pub fn tolerance_is(item: &Map, kind: &str) -> bool {
    group(item, "tolerance").is_some_and(|t| word(t, "type") == kind)
}
