//! Leaders and arcs: where the program puts them, and what the checker says of those a person puts elsewhere.

use std::path::Path;

use dimension_document::{Document, Finish, ImportOptions, Kit, Map, Paper, Run, Wording};
use dimension_geom::geom2d as g;
use dimension_geom::project::{Ent2, EntKind};
use dimension_review::check;
use dimension_sheet::DataFolder;
use dimension_sheet::placed::Role;
use serde_json::{Value, json};

fn started(model: &str, views: &[&str], scale: f64) -> Document {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut doc = Document::new(Kit::load(DataFolder::at(root.join("data")).unwrap(), None).unwrap());
    doc.start("ISO", "mm", &Paper::new("A2"), None).unwrap();
    doc.import_model(&root.join(model), &ImportOptions::default()).unwrap();
    doc.add_standard_views(None, views, Some(scale), true, None).unwrap();
    doc
}

fn id(made: &Map) -> String {
    made["id"].as_str().unwrap().to_owned()
}

fn change(doc: &mut Document, item: &str, to: Value) {
    doc.edit_item(item, to.as_object().unwrap(), None).unwrap();
}

/// The codes of what the checker says of one item, alone or with another.
fn said(doc: &mut Document, item: &str) -> Vec<&'static str> {
    let of = |f: &dimension_review::Finding| f.item.as_deref() == Some(item) || f.other_item.as_deref() == Some(item);
    check(doc, None).unwrap().iter().filter(|f| of(f)).map(|f| f.code).collect()
}

/// The lower face of a plate on a thin gasket: a leader from above crosses one line, the top of the plate, and one from
/// below also crosses one, the bottom of the gasket. It has to come from below, past the gasket and not through the plate.
#[test]
fn a_leader_comes_past_a_gasket_and_not_through_the_plate() {
    let mut doc = started("rust/crates/review/tests/data/plate_on_gasket.step", &["front"], 1.0);
    let seam = {
        let rt = &doc.layout(None).unwrap().views["V1"];
        let height = |e: &Ent2| rt.to_sheet(e.mid())[1] - rt.bbox()[1];
        rt.geom.entities().by_id.values().find(|e| (height(e) - 1.0).abs() < 0.01 && g::dist(e.p0, e.p1) > 100.0).unwrap().id.clone()
    };
    // What stands below the middle leaves the short way from there taken.
    doc.add_leader_note("V1", &json!("@0,-8"), "FLAT, NO BURRS, NO SCRATCHES", "arrow", false, false).unwrap();
    let finish = id(&doc.add_finish("V1", &json!(seam), &Finish { ra: Some("3,2"), leader: true, ..Finish::default() }).unwrap());
    let layout = doc.layout(None).unwrap();
    let placed = layout.find(&finish).unwrap();
    let (line, _) = placed.lines.iter().find(|(_, role)| *role == Role::Leader).unwrap();
    assert!(layout.views["V1"].length_over(line[0], line[1]) < 4.0, "{line:?}");
    assert!(!said(&mut doc, &finish).contains(&"LEADER_CROSSES_PART"));
    // Put there by hand it stays, and is reported.
    change(&mut doc, &finish, json!({"angle": 60, "length": 25}));
    assert!(said(&mut doc, &finish).contains(&"LEADER_CROSSES_PART"));
}

/// A way that stays off the part is no gain where its text would stand on the part: from the middle of a slot, with the short
/// ways out of it taken, the leader runs across the plate to a free place outside.
#[test]
fn a_leader_does_not_stay_in_a_slot_with_its_text_on_the_part() {
    let plate = || started("examples/models/plate.step", &["top"], 2.0);
    let ends: Vec<Value> = {
        let mut doc = plate();
        let layout = doc.layout(None).unwrap();
        let entities = layout.views["V1"].geom.entities();
        entities.by_id.values().filter(|e| e.kind == EntKind::Arc).map(|e| json!(format!("{}.center", e.id))).collect()
    };
    assert!(!ends.is_empty());
    for end in &ends {
        let mut doc = plate();
        for text in ["5", "1.5", &"x".repeat(200), "A"] {
            let note = id(&doc.add_chamfer_callout("V1", end, None, None, Some(text)).unwrap());
            assert!(!said(&mut doc, &note).contains(&"TEXT_INSIDE_OUTLINE"), "{end} {text}");
        }
    }
}

/// An arc is drawn as short chords, and where it crosses the line of another dimension close to the joint of two chords
/// the search has to see that as well: wherever the other dimension stands, the program puts no arc across it.
#[test]
fn no_arc_is_put_across_a_dimension_line() {
    let mut doc = started("examples/models/plate.step", &["top"], 1.0);
    let holes: Vec<String> = doc.layout(None).unwrap().views["V1"].features().holes.iter().map(|h| h.id.clone()).collect();
    let run = Run { direction: "horizontal".into(), side: "top".into(), ..Run::default() };
    let [left, below, right] = [0, 2, 6].map(|k| json!(holes[k]));
    let length = id(&doc.add_linear("V1", &left, &right, &run, &Wording::default()).unwrap());
    let angle = id(&doc.add_angular_points("V1", &below, &right, &left, None, &Wording::default()).unwrap());
    for step in 0..60 {
        let offset = 25.0 + 0.25 * f64::from(step);
        change(&mut doc, &length, json!({"offset": offset}));
        assert!(!said(&mut doc, &angle).contains(&"DIMLINES_CROSS"), "offset {offset}");
    }
}
