//! The parameters of the tools as JSON schemas. The words are read by the agent: they are part of what the tools do.

use serde_json::{Map, Value, json};

/// A parameter: its name and its schema.
pub type Property = (&'static str, Value);

pub const FEATURE: &str = "A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.";
pub const SIDE: &str = "Side of the view for the dimension line: 'top' or 'bottom' for horizontal, 'left' or 'right' for vertical. Leave out to let the program choose.";

/// Of one JSON type, with a description unless that is empty.
fn kind(name: &str, description: &str) -> Value {
    let mut out = Map::new();
    out.insert("type".into(), name.into());
    describe(out, description)
}

fn describe(mut schema: Map<String, Value>, description: &str) -> Value {
    if !description.is_empty() {
        schema.insert("description".into(), description.into());
    }
    Value::Object(schema)
}

pub fn text(description: &str) -> Value {
    kind("string", description)
}

pub fn number(description: &str) -> Value {
    kind("number", description)
}

pub fn whole(description: &str) -> Value {
    kind("integer", description)
}

pub fn flag(description: &str) -> Value {
    kind("boolean", description)
}

pub fn group(description: &str) -> Value {
    kind("object", description)
}

pub fn list(entries: Value, description: &str) -> Value {
    let mut out = Map::new();
    out.insert("type".into(), "array".into());
    out.insert("items".into(), entries);
    describe(out, description)
}

pub fn texts(description: &str) -> Value {
    list(text(""), description)
}

pub fn numbers(description: &str) -> Value {
    list(number(""), description)
}

pub fn one_of(words: &[&str], description: &str) -> Value {
    let mut out = Map::new();
    out.insert("type".into(), "string".into());
    out.insert("enum".into(), json!(words));
    describe(out, description)
}

/// A place on the part, after what it is for.
pub fn feature(purpose: &str) -> Value {
    text(&format!("{purpose}{FEATURE}"))
}

pub fn view() -> Value {
    text("View id, for example V1 (list_items shows the views).")
}

pub fn sheet() -> Value {
    text("Sheet id, for example S1. Leave out for the first sheet.")
}

/// The sheet of an item, for the few ids that every sheet has.
pub fn item_sheet() -> Value {
    text("The sheet the item is on, for the ids every sheet has of its own ('notes', 'parts_list'): move_item(item='notes', sheet='S2', x=.., y=..). Leave out for any other item.")
}

pub fn library_document() -> Value {
    text("Document id from list_standards, for example 'iso-129-1'.")
}

pub fn mark() -> Value {
    whole("The number of the mark, from list_markups.")
}

pub fn tolerance() -> Value {
    json!({
        "type": "object",
        "description": "Tolerance, in drawing units. Examples: {type:'symmetric', value:0.05} gives ±0.05; {type:'deviation', upper:0.1, lower:0} gives +0.1/0; {type:'limits', high:25.05, low:24.95}; {type:'fit', fit:'H7'} (add show:'symbol'|'deviation'|'limits'; an ANSI B4.1 inch class is written 'RC4 hole' or 'RC4 shaft'); {type:'basic'} boxed; {type:'reference'} in brackets; {type:'min'} or {type:'max'}.",
        "properties": {
            "type": one_of(&["symmetric", "deviation", "limits", "fit", "basic", "reference", "min", "max", "none"], ""),
            "value": number(""),
            "upper": number(""),
            "lower": number(""),
            "high": number(""),
            "low": number(""),
            "fit": text(""),
            "show": one_of(&["symbol", "deviation", "limits"], ""),
        },
        "required": ["type"],
    })
}

/// How a dimension is lettered: the same on every dimension tool.
pub fn lettering() -> [Property; 7] {
    [
        ("tolerance", tolerance()),
        ("dual", flag("Dual dimension: add the value in the other unit (inch or mm) in square brackets. Set the whole drawing with set_standard(settings={dual: true}).")),
        ("not_to_scale", flag("Underline the value: this dimension is not drawn to scale.")),
        ("prefix", text("Text before the value, for example '2X ' or '⌀'.")),
        ("suffix", text("Text after the value, for example ' TYP'.")),
        ("text", text("Replace the whole text. '<>' stands for the measured value.")),
        ("decimals", whole("Decimal places. Leave out to show the model value exactly.")),
    ]
}

pub fn paper() -> [Property; 4] {
    [
        ("size", text("A4, A3, A2, A1, A0, A, B, C, D, E or CUSTOM.")),
        ("orientation", one_of(&["landscape", "portrait"], "")),
        ("width_mm", number("")),
        ("height_mm", number("")),
    ]
}

/// Several features dimensioned in one go.
pub fn dimension_set() -> [Property; 5] {
    [
        ("view", view()),
        ("features", list(text(""), &format!("The datum feature first, then the features to locate from it. Each: {FEATURE}"))),
        ("direction", one_of(&["horizontal", "vertical"], "")),
        ("side", text(SIDE)),
        ("decimals", whole("")),
    ]
}
