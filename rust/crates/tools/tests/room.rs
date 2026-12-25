//! Room on the drawing: what stands too close, says something twice or crowds a view is found by the rules, and
//! tidy_drawing puts it right without a person moving anything.

use std::path::Path;

use dimension_document::Kit;
use dimension_sheet::DataFolder;
use dimension_tools::{Map, Session};
use serde_json::{Value, json};

fn pedestal() -> Session {
    let mut s = Session::new(Kit::load(DataFolder::find().unwrap(), None).unwrap(), &[] as &[&Path]);
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../review/tests/data/pedestal_faults.dsd");
    call(&mut s, "open_drawing", json!({"path": file}));
    s
}

fn call(s: &mut Session, tool: &str, arguments: Value) -> Map {
    let Value::Object(arguments) = arguments else { panic!("arguments are a group") };
    s.call(tool, arguments).unwrap_or_else(|e| panic!("{tool}: {}", e.0)).values
}

/// The codes found for an item, or for the whole drawing.
fn said(s: &mut Session, item: Option<&str>) -> Vec<String> {
    let found = call(s, "check_drawing", json!({}))["findings"].as_array().unwrap().clone();
    let about = |f: &&Value| item.is_none_or(|id| f["item"] == id || f["other_item"] == id);
    found.iter().filter(about).map(|f| f["code"].as_str().unwrap().to_owned()).collect()
}

fn id(answer: &Map) -> String {
    answer["id"].as_str().unwrap().to_owned()
}

fn has(said: &[String], code: &str) -> bool {
    said.iter().any(|c| c == code)
}

fn view(s: &Session, id: &str) -> dimension_sheet::drawing::View {
    s.doc.drawing.sheets.iter().flat_map(|sheet| &sheet.views).find(|v| v.id == id).unwrap().clone()
}

#[test]
fn a_note_beside_another_is_too_close_and_moves_away() {
    let mut s = pedestal();
    let [a, b] = [[330.0, 230.0], [330.0, 224.0]].map(|[x, y]| id(&call(&mut s, "add_note", json!({"text": "KEEP DRY", "x": x, "y": y}))));
    let before = [&a, &b].map(|id| said(&mut s, Some(id)));
    assert!(before.iter().any(|codes| has(codes, "TOO_CLOSE")), "{before:?}");
    call(&mut s, "tidy_drawing", json!({}));
    let after = [&a, &b].map(|id| said(&mut s, Some(id)));
    assert!(after.iter().all(Vec::is_empty), "{after:?}");
}

#[test]
fn a_square_angle_is_not_dimensioned() {
    let mut s = pedestal();
    let d = id(&call(&mut s, "add_angular_dimension", json!({"view": "V1", "line_a": "E89", "line_b": "E33"})));
    assert!(has(&said(&mut s, Some(&d)), "ANGLE_NOT_NEEDED"));
    let answer = call(&mut s, "tidy_drawing", json!({}));
    assert!(s.doc.drawing.sheets.iter().all(|sheet| sheet.item(&d).is_none()), "{answer:?}");
}

#[test]
fn a_repeated_view_keeps_the_scale_of_the_first() {
    let mut s = pedestal();
    call(&mut s, "add_sheet", json!({}));
    let copy = id(&call(&mut s, "repeat_view", json!({"view": "V1", "items": ["d3", "d4"], "what": "WIDTHS", "sheet": "S2"})));
    assert_eq!(view(&s, &copy).scale, view(&s, "V1").scale);
    let on_copy = |s: &Session| s.doc.drawing.sheets[1].items.iter().filter(|i| i.get("view").is_some_and(|v| *v == copy.as_str())).count();
    assert!(on_copy(&s) >= 2);
    call(&mut s, "set_view", json!({"view": "V1", "scale": 0.5}));
    assert_eq!((view(&s, "V1").scale, view(&s, &copy).scale), (0.5, 0.5));
    assert!(!has(&said(&mut s, None), "REPEATED_VIEW_SCALE"));
    s.doc.drawing.sheets[1].views[0].scale = 1.0;
    s.doc.changed();
    assert!(has(&said(&mut s, None), "REPEATED_VIEW_SCALE"));
}

#[test]
fn tidying_leaves_the_sheet_size_alone_and_nothing_to_find_but_decisions() {
    let mut s = pedestal();
    call(&mut s, "set_general_notes", json!({"lines": ["ALL DIMENSIONS IN MILLIMETERS", "DIMENSIONING AND TOLERANCING PER ASME Y14.5-2018", "UNLESS OTHERWISE SPECIFIED: LINEAR ±0.2, ANGLES ±0.5°"]}));
    call(&mut s, "add_gdt_frame", json!({"on": "c3", "characteristic": "position", "tolerance": 0.05, "diameter_zone": true, "datums": ["A"]}));
    let size = |s: &Session| s.doc.drawing.sheets.iter().map(|sheet| (sheet.spec.size.clone(), sheet.spec.orientation.clone())).collect::<Vec<_>>();
    let before = size(&s);
    call(&mut s, "tidy_drawing", json!({}));
    assert_eq!(size(&s), before);
    let left = said(&mut s, None);
    let decisions = ["LOCATION_NOT_TOLERANCED", "NOT_FULLY_DIMENSIONED", "TITLE_FIELD_EMPTY"];
    assert!(left.iter().all(|code| decisions.contains(&code.as_str())), "{left:?}");
}
