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

/// Two ways of laying out are tried; what comes out is never worse than what went in, and is one step to undo.
#[test]
fn laying_out_both_ways_keeps_the_better() {
    let mut s = pedestal();
    let before = said(&mut s, None).len();
    let old = s.doc.drawing.clone();
    let answer = call(&mut s, "lay_out_drawing", json!({}));
    assert!(answer.contains_key("planned_together"), "{answer:?}");
    assert!(said(&mut s, None).len() < before);
    call(&mut s, "undo", json!({}));
    let places = |d: &dimension_sheet::drawing::Drawing| d.sheets.iter().flat_map(|sheet| sheet.items.clone()).collect::<Vec<_>>();
    assert_eq!(places(&s.doc.drawing), places(&old));
}

/// A letter names the corner it stands beside: it goes where the view goes, and far from every view it is a fault.
#[test]
fn a_letter_beside_a_corner_stays_there() {
    let mut s = pedestal();
    let b = s.doc.layout(None).unwrap().views["V1"].bbox();
    let letter = id(&call(&mut s, "add_note", json!({"text": "E", "x": b[0] - 4.0, "y": b[1] + 2.0, "anchor": "center"})));
    let from_view = |s: &Session| {
        let (center, scale) = (view(s, "V1").center, view(s, "V1").scale);
        let item = s.doc.drawing.sheets[0].item(&letter).unwrap();
        ["x", "y"].iter().zip(center).map(|(key, c)| (item[*key].as_f64().unwrap() - c) / scale).collect::<Vec<_>>()
    };
    let before = from_view(&s);
    assert!(!has(&said(&mut s, Some(&letter)), "LETTER_ALONE"));
    // The view starts far from its even place, so that planning has to move it.
    call(&mut s, "move_view", json!({"view": "V1", "dx": 25.0, "dy": 15.0}));
    assert!(before.iter().zip(from_view(&s)).all(|(a, b)| (a - b).abs() < 0.01), "it was moved with the view");
    let was = view(&s, "V1").center;
    dimension_tools::plan::plan(&mut s.doc, "S1").unwrap();
    assert!(was != view(&s, "V1").center, "the view moved");
    let after = from_view(&s);
    assert!(before.iter().zip(&after).all(|(a, b)| (a - b).abs() < 8.0), "{before:?} {after:?}");
    assert!(!has(&said(&mut s, Some(&letter)), "LETTER_ALONE"));
    let border = s.doc.layout(None).unwrap().border;
    call(&mut s, "move_item", json!({"item": letter, "x": border[0] + 8.0, "y": border[3] - 8.0}));
    assert!(has(&said(&mut s, Some(&letter)), "LETTER_ALONE"));
    let datum = id(&call(&mut s, "add_note", json!({"text": "A", "x": border[0] + 60.0, "y": border[3] - 8.0, "box": true})));
    assert!(!has(&said(&mut s, Some(&datum)), "LETTER_ALONE"));
}

/// A detail is a circle: the empty corner beside it may reach over the title block, the circle may not.
#[test]
fn only_the_circle_of_a_detail_counts() {
    let mut s = pedestal();
    let detail = id(&call(&mut s, "add_detail_view", json!({"view": "V1", "center": "E89.mid", "radius": 10, "scale": 2})));
    let title = s.doc.layout(None).unwrap().title;
    let mut over = |by: f64| {
        let radius = { let b = s.doc.layout(None).unwrap().views[&detail].bbox(); (b[2] - b[0]) / 2.0 };
        // (from the upper left corner of the title block, slantwise)
        let off = (radius + by) / 2f64.sqrt();
        s.doc.drawing.sheets[0].views.iter_mut().find(|v| v.id == detail).unwrap().center = [title[0] - off, title[3] + off];
        s.doc.changed();
        call(&mut s, "check_drawing", json!({}))["findings"].as_array().unwrap().iter().any(|f| f["code"] == "TITLE_OVERLAP" && f["view"] == detail.as_str())
    };
    assert!(!over(1.0));
    assert!(over(-1.0));
}
