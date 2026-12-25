//! Whole operations on a drawing, from those of the Python version's tests that need no more than the document:
//! test_core.py, test_assembly.py and test_markup.py. Every operation is also compared call by call with recordings of
//! the Python version: see examples/replay.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use dimension_document::marks::{Kind, Mark, Rule, Shape, Status, Who, layout_extents};
use dimension_document::{Document, HoleCallout, ImportOptions, Kit, Map, MarkEdit, Move, Paper, Run, Section, ViewLook, Wording, paths};
use dimension_geom::geom2d::{self as g, Box2};
use dimension_geom::project::{Ent2, EntKind};
use dimension_sheet::DataFolder;
use serde_json::{Value, json};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn kit() -> Arc<Kit> {
    static KIT: OnceLock<Arc<Kit>> = OnceLock::new();
    KIT.get_or_init(|| Kit::load(DataFolder::at(root().join("data")).unwrap(), None).unwrap()).clone()
}

fn model(name: &str) -> PathBuf {
    root().join(format!("examples/models/{name}.step"))
}

fn started(name: &str, size: &str, standard: &str, views: &[&str]) -> Document {
    let mut doc = Document::new(kit());
    doc.start(standard, "mm", &Paper::new(size), None).unwrap();
    doc.import_model(&model(name), &ImportOptions::default()).unwrap();
    doc.add_standard_views(None, views, None, true, None).unwrap();
    doc
}

/// An empty folder of one test.
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("dimension-document-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn across(doc: &mut Document, view: &str) -> String {
    id(&doc.add_linear(view, &json!("left"), &json!("right"), &Run::default(), &Wording::default()).unwrap())
}

fn id(made: &Map) -> String {
    made["id"].as_str().unwrap().to_owned()
}

fn drawn(doc: &mut Document) -> Vec<(String, String, Option<Box2>)> {
    doc.layout(None).unwrap().placed.iter().map(|p| (p.id.clone(), p.text().to_string(), p.bounds())).collect()
}

/// A drawing that shows a second model and a logo can be given to someone else with its folder.
#[test]
fn a_moved_folder_keeps_the_overlay_and_the_logo() {
    let folder = folder("moved");
    let (here, there) = (folder.join("here"), folder.join("there"));
    std::fs::create_dir_all(here.join("parts")).unwrap();
    for (from, to) in [("examples/models/shaft.step", "parts/shaft.step"), ("examples/models/flange.step", "parts/flange.step"), ("data/icon.png", "logo.png")] {
        std::fs::copy(root().join(from), here.join(to)).unwrap();
    }
    let mut doc = Document::new(kit());
    doc.start("ASME", "mm", &Paper::new("A3"), None).unwrap();
    doc.import_model(&here.join("parts/shaft.step"), &ImportOptions::default()).unwrap();
    doc.add_standard_views(None, &["front"], None, true, None).unwrap();
    doc.add_overlay("V1", &here.join("parts/flange.step"), &Default::default()).unwrap();
    doc.set_title(json!({"logo": here.join("logo.png")}).as_object().unwrap()).unwrap();
    doc.save(Some(&here.join("part.dsd"))).unwrap();
    let held = |doc: &Document| (doc.drawing.sheets[0].views[0].overlays.as_ref().unwrap()[0]["path"].as_str().unwrap().to_owned(), doc.drawing.title["logo"].as_str().unwrap().to_owned());
    assert!(Path::new(&held(&doc).0).is_absolute(), "an open drawing keeps full paths");
    let text = std::fs::read_to_string(here.join("part.dsd")).unwrap();
    assert!(text.contains("path: parts/flange.step") && text.contains("logo: logo.png") && !text.contains("moved"), "{text}");

    std::fs::rename(&here, &there).unwrap();
    let mut again = Document::new(kit());
    assert!(again.open(&there.join("part.dsd")).unwrap().is_empty());
    let (overlay, logo) = held(&again);
    assert!(Path::new(&overlay) == paths::resolved(&there.join("parts/flange.step")) && Path::new(&logo) == paths::resolved(&there.join("logo.png")), "{overlay} {logo}");
    assert_eq!(again.layout(None).unwrap().views["V1"].overlay_lines().len(), 1);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn save_and_reopen_gives_the_same_drawing() {
    let folder = folder("reopen");
    let mut doc = started("shaft", "A3", "ASME", &["front", "right"]);
    across(&mut doc, "V1");
    doc.add_diameter("V1", "D1", None, "auto", &Wording { tolerance: Some(json!({"type": "fit", "fit": "k6"}).as_object().unwrap().clone()), ..Wording::default() }).unwrap();
    let before = drawn(&mut doc);
    let file = doc.save(Some(&folder.join("shaft_test.dsd"))).unwrap();
    assert!(!doc.dirty);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.starts_with("dimension: 2") && text.contains("shaft.step"));
    let mut again = Document::new(kit());
    again.open(&file).unwrap();
    assert_eq!(drawn(&mut again), before);
    assert!(!again.disk_changed());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_diameter_turned_to_the_other_side_leaves_the_part_alone() {
    let mut doc = started("shaft", "A3", "ASME", &["front"]);
    let made = id(&doc.add_diameter("V1", "D1", None, "leader", &Wording::default()).unwrap());
    for (angle, up) in [(60.0, true), (-60.0, false)] {
        doc.move_item(&made, &Move { angle: Some(angle), length: Some(20.0), ..Move::default() }, None).unwrap();
        let layout = doc.layout(None).unwrap();
        let line = &layout.placed.iter().find(|p| p.id == made).unwrap().lines[0].0;
        let middle = layout.views["V1"].center[1];
        assert_eq!((line[0][1] > middle, line[1][1] > line[0][1]), (up, up), "{line:?} about {middle}");
    }
}

#[test]
fn undo_and_redo() {
    let mut doc = started("plate", "A3", "ASME", &["front", "top"]);
    across(&mut doc, "V2");
    let items = |doc: &Document| doc.drawing.sheets[0].items.len();
    assert_eq!(items(&doc), 1);
    assert!(doc.undo().unwrap() && items(&doc) == 0);
    assert!(doc.redo().unwrap() && items(&doc) == 1);
    assert!(!doc.redo().unwrap());
}

#[test]
fn a_refused_operation_leaves_no_trace() {
    let mut doc = started("plate", "A3", "ASME", &["front", "top"]);
    let (steps, before) = (doc.steps(), doc.drawing.to_value());
    let why = doc.add_radius("V2", "H99", &Wording::default()).unwrap_err();
    assert_eq!(why.0, "There is no feature 'H99' in view V2. Call list_features(view='V2') to see the ids.");
    assert_eq!((doc.steps(), doc.drawing.to_value()), (steps, before.clone()));
    // Several operations as one: taken back together.
    let start = doc.checkpoint();
    across(&mut doc, "V2");
    across(&mut doc, "V1");
    doc.roll_back(start).unwrap();
    assert_eq!((doc.steps(), doc.drawing.to_value()), (steps, before));
}

#[test]
fn reimport_keeps_what_is_still_there_and_flags_what_is_not() {
    let mut doc = started("plate", "A3", "ASME", &["front", "top"]);
    let overall = across(&mut doc, "V2");
    let hole = id(&doc.add_hole_callout("V2", "H4", &HoleCallout::default(), &Wording::default()).unwrap());
    let same = doc.reimport(None).unwrap().to_map();
    assert_eq!((&same["kept"], &same["lost"]), (&json!(2), &json!(0)));
    let other = doc.reimport(Some(&model("wedge_block"))).unwrap();
    let status = |of: &str| other.items.iter().find(|r| r.id == of).unwrap().status.word();
    assert_eq!((status(&overall), status(&hole)), ("changed", "lost"));
    let items = Value::Object(doc.list_items(None, None).unwrap());
    let rows = items["items"].as_array().unwrap();
    assert!(rows.iter().any(|i| i["id"] == json!(hole) && i.get("lost").is_some()));
}

/// Saves the drawing after `change` was made to the anchor `a` of its first item, and opens it again.
fn reopened(name: &str, doc: &mut Document, change: impl FnOnce(&mut Map)) -> (Document, Vec<String>) {
    change(doc.drawing.sheets[0].items[0].get_mut("a").and_then(Value::as_object_mut).unwrap());
    let folder = folder(name);
    let file = doc.save(Some(&folder.join("a.dsd"))).unwrap();
    let mut again = Document::new(kit());
    let notes = again.open(&file).unwrap();
    std::fs::remove_dir_all(folder).unwrap();
    (again, notes)
}

/// A drawing whose first item measures from the edge that is drawn as the left side of the plate.
fn from_the_left_side() -> (Document, String) {
    let mut doc = started("plate", "A3", "ISO", &["front", "top"]);
    let view = doc.view("V2").unwrap();
    let left = view.geom.entities().by_id.values().map(|e| e.p0[0].min(e.p1[0])).fold(f64::INFINITY, f64::min);
    let on_left = |e: &&Ent2| e.kind == EntKind::Line && e.p0[0].max(e.p1[0]) < left + 1e-6;
    let edge = view.geom.entities().by_id.values().find(on_left).unwrap().id.clone();
    doc.add_linear("V2", &json!(edge), &json!("right"), &Run::default(), &Wording::default()).unwrap();
    (doc, edge)
}

#[test]
fn an_id_that_names_another_edge_gives_way_to_its_signature() {
    let (mut doc, edge) = from_the_left_side();
    let before = drawn(&mut doc);
    let other = doc.model.as_ref().unwrap().body.edges.keys().find(|k| **k != edge).unwrap().clone();
    let (mut again, notes) = reopened("settle", &mut doc, |a| drop(a.insert("ref".into(), json!(other))));
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(again.drawing.sheets[0].items[0]["a"]["ref"], json!(edge));
    assert_eq!(drawn(&mut again), before);
}

/// The plate with the angle between two holes about a third.
fn angle_about_a_hole() -> (Document, Vec<String>) {
    let mut doc = started("plate", "A3", "ISO", &["front", "top"]);
    let holes: Vec<String> = doc.model.as_ref().unwrap().features.holes.iter().map(|h| h.id.clone()).take(3).collect();
    doc.add_angular_points("V2", &json!(holes[0]), &json!(holes[1]), &json!(holes[2]), None, &Wording::default()).unwrap();
    (doc, holes)
}

#[test]
fn the_corner_of_an_angle_is_found_again_too() {
    let (mut doc, holes) = angle_about_a_hole();
    let before = drawn(&mut doc);
    let corner = |doc: &Document| doc.drawing.sheets[0].items[0]["vertex"]["ref"].clone();
    let spoil = |doc: &mut Document| drop(doc.drawing.sheets[0].items[0]["vertex"].as_object_mut().unwrap().insert("ref".into(), json!(holes[1])));
    // When the drawing is opened, and when the model is read again.
    spoil(&mut doc);
    let (mut again, notes) = reopened("settle-corner", &mut doc, |_| {});
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!((corner(&again), drawn(&mut again)), (json!(holes[0]), before.clone()));
    spoil(&mut again);
    again.reimport(None).unwrap();
    assert_eq!((corner(&again), drawn(&mut again)), (json!(holes[0]), before));
}

#[test]
fn items_that_cannot_be_checked_are_named_when_the_numbering_changed() {
    let (mut doc, holes) = angle_about_a_hole();
    let mark = id(&doc.add_center_marks("V2", &holes[..1]).unwrap()[0]);
    let item = doc.drawing.sheets[0].items.iter_mut().find(|i| i["id"] == json!(mark)).unwrap();
    item.shift_remove("sig");
    // Nothing is said as long as every number is where its signature says.
    let (_, notes) = reopened("unsigned-same", &mut doc, |_| {});
    assert!(notes.is_empty(), "{notes:?}");
    let (_, notes) = reopened("unsigned", &mut doc, |a| drop(a.insert("ref".into(), json!(holes[2]))));
    assert!(notes.len() == 1 && notes[0].contains(&format!("could not be checked: {mark}.")), "{notes:?}");
    let told = doc.reimport(None).unwrap();
    assert_eq!(told.not_checked, std::slice::from_ref(&mark));
    assert!(told.to_map()["notes"][0].as_str().unwrap().contains(&mark));
}

#[test]
fn an_id_whose_feature_is_nowhere_is_reported() {
    let (mut doc, _) = from_the_left_side();
    let (again, notes) = reopened("settle-lost", &mut doc, |a| {
        for key in ["p0", "p1", "mid"] {
            a["sig"][key] = json!([5000.0, 5000.0, 5000.0]);
        }
    });
    assert!(notes.len() == 1 && notes[0].contains("d1"), "{notes:?}");
    assert_eq!(again.drawing.sheets[0].items[0]["lost"], json!(true));
}

#[test]
fn an_old_format_is_refused_with_a_reason() {
    let folder = folder("old");
    let file = folder.join("old.dsd");
    std::fs::write(&file, "dimension: 1\nunits: mm\n").unwrap();
    assert!(Document::new(kit()).open(&file).unwrap_err().0.contains("first version"));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn sections_details_and_several_sheets() {
    let folder = folder("sheets");
    let mut doc = started("flange", "A2", "ASME", &["front", "top"]);
    let section = Section { cut: "vertical", look: Some("right"), kind: "full", label: None, at: None, scale: None, half: None, aligned_through: None, angle: None };
    let section = id(&doc.add_section_view("V2", &json!("H7"), &section).unwrap());
    assert!(!doc.view(&section).unwrap().loops().is_empty(), "the section has no hatched region");
    let detail = id(&doc.add_detail_view("V2", &json!("H1"), 8.0, 3.0, None, None).unwrap());
    assert!(doc.view(&detail).unwrap().clip.is_some());
    let second = doc.add_sheet(&Paper { orientation: "portrait".into(), ..Paper::new("A4") }).unwrap();
    doc.add_view(Some(&second), "iso", [105.0, 180.0], &ViewLook { shaded: true, ..ViewLook::default() }).unwrap();
    let file = folder.join("flange.pdf");
    doc.export(&file, None, None, 150.0, false).unwrap();
    let data = std::fs::read(&file).unwrap();
    assert!(data.starts_with(b"%PDF-1.4") && data.windows(8).any(|w| w == b"/Count 2"));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn first_and_third_angle_layouts() {
    let centres = |standard| started("plate", "A3", standard, &["front", "top", "right"]).drawing.sheets[0].views.iter().map(|v| v.center).collect::<Vec<_>>();
    let third = centres("ASME");
    assert!(third[1][1] > third[0][1] && third[2][0] > third[0][0]);
    let first = centres("ISO");
    assert!(first[1][1] < first[0][1] && first[2][0] < first[0][0]);
    assert!((first[1][0] - first[0][0]).abs() < 1e-6);
}

// ---- review marks -----------------------------------------------------------------------------

/// A plate with one dimension on its top view, and that dimension's id.
fn plate() -> (Document, String) {
    let mut doc = started("plate", "A3", "ASME", &["front", "top"]);
    let dimension = across(&mut doc, "V2");
    (doc, dimension)
}

/// A small box on the number of an item, by the crossing rule.
fn on_number(doc: &mut Document, item: &str) -> Mark {
    let [x, y] = g::box_center(doc.boxes(None).unwrap().shown[item]);
    doc.mark_for_shape(None, Rule::Crossing, Shape::boxed([x + 0.4, y + 0.4], [x - 0.4, y - 0.4])).unwrap()
}

fn around([x0, y0, x1, y1]: Box2) -> Shape {
    Shape::boxed([x0, y0], [x1, y1])
}

#[test]
fn a_shape_finds_its_items_and_its_view() {
    let (mut doc, dimension) = plate();
    let mark = on_number(&mut doc, &dimension);
    assert_eq!((mark.items.as_slice(), mark.kind, mark.view.as_deref()), ([dimension.clone()].as_slice(), Kind::Box, Some("V2")));
    // The real extent decides: a window round the number alone does not take a dimension whose lines run on outside it.
    let number = g::box_grow(doc.boxes(None).unwrap().shown[&dimension], 0.6);
    let whole = g::box_grow(layout_extents(&doc.layout(None).unwrap())[&dimension].bounds().unwrap(), 0.6);
    let takes = |doc: &mut Document, area, rule| doc.mark_for_shape(None, rule, around(area)).unwrap().items.contains(&dimension);
    assert!(!takes(&mut doc, number, Rule::Window) && takes(&mut doc, number, Rule::Crossing) && takes(&mut doc, whole, Rule::Window));
    // Nothing under it: a place, on a view or on the paper.
    let blank = doc.mark_for_shape(None, Rule::Window, Shape::boxed([405.0, 282.0], [410.0, 287.0])).unwrap();
    assert!(blank.kind == Kind::Area && blank.view.is_none() && blank.shape.is_some());
    let top = doc.boxes(None).unwrap().views["V2"];
    assert!(doc.mark_for_shape(None, Rule::Crossing, around(g::box_grow(top, 4.0))).unwrap().items.contains(&"V2".to_owned()));
    let two = doc.mark_for_items(None, &[dimension.clone(), "V2".into(), dimension.clone()], None).unwrap();
    assert_eq!((two.kind, two.items.len()), (Kind::Items, 2));
    assert!(doc.mark_for_items(None, &["nothing".into()], None).is_err());
    assert!(doc.add_mark(two, "   ").is_err());
}

#[test]
fn resizing_a_mark_finds_its_items_again_in_one_undo_step() {
    let (mut doc, dimension) = plate();
    let number = g::box_grow(doc.boxes(None).unwrap().shown[&dimension], 0.6);
    let whole = g::box_grow(doc.boxes(None).unwrap().whole[&dimension], 2.0);
    let mark = doc.mark_for_shape(None, Rule::Window, around(number)).unwrap();
    let before = doc.add_mark(mark, "This one").unwrap();
    assert!(!before.items.contains(&dimension));
    let steps = doc.steps().0;
    let after = doc.reshape_mark(1, around(whole)).unwrap();
    assert!(after.items.contains(&dimension) && after.note == "This one" && doc.steps().0 == steps + 1);
    let away = doc.reshape_mark(1, Shape::boxed([405.0, 282.0], [410.0, 287.0])).unwrap();
    assert!(away.items.is_empty() && away.kind == Kind::Area);
    assert!(doc.undo().unwrap() && doc.mark(1).unwrap() == after);
    assert!(doc.undo().unwrap() && doc.mark(1).unwrap() == before);
    let clicked = doc.mark_for_items(None, std::slice::from_ref(&dimension), None).unwrap();
    doc.add_mark(clicked, "clicked").unwrap();
    let steps = doc.steps();
    assert!(doc.reshape_mark(2, around(whole)).is_err() && doc.reshape_mark(1, Shape::circle([5.0, 5.0], 3.0)).is_err() && doc.reshape_mark(9, around(whole)).is_err());
    assert_eq!(doc.steps(), steps);
}

#[test]
fn marks_are_saved_in_the_drawing_file() {
    let folder = folder("marks");
    let (mut doc, dimension) = plate();
    let mark = on_number(&mut doc, &dimension);
    doc.add_mark(mark.clone(), "Tolerance here: ±0.05\nsecond line").unwrap();
    doc.edit_mark(1, &MarkEdit { status: Some("question"), say: Some((Who::Ai, "On both, or the left one?")), ..MarkEdit::default() }).unwrap();
    doc.add_mark(mark, "And this").unwrap();
    let file = doc.save(Some(&folder.join("plate.dsd"))).unwrap();
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "nothing is written beside the drawing");
    let open = |file: &Path| {
        let mut doc = Document::new(kit());
        doc.open(file).unwrap();
        doc
    };
    let mut other = open(&file);
    assert_eq!(other.marks().unwrap(), doc.marks().unwrap());
    // Numbers are never used twice, also after the last mark is deleted and the file read again.
    other.delete_mark(2).unwrap();
    other.save(None).unwrap();
    let mut third = open(&file);
    let mark = on_number(&mut third, &dimension);
    assert_eq!(third.add_mark(mark, "x").unwrap().number, 3);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn undo_and_redo_cover_marks() {
    let (mut doc, dimension) = plate();
    let mark = on_number(&mut doc, &dimension);
    doc.add_mark(mark, "first").unwrap();
    doc.edit_mark(1, &MarkEdit { note: Some("first, changed"), ..MarkEdit::default() }).unwrap();
    doc.edit_mark(1, &MarkEdit { status: Some("done"), say: Some((Who::Ai, "Done.")), ..MarkEdit::default() }).unwrap();
    doc.delete_mark(1).unwrap();
    assert!(doc.undo().unwrap() && doc.mark(1).unwrap().thread[0].text == "Done.");
    assert!(doc.undo().unwrap() && doc.mark(1).unwrap().status == Status::Open);
    assert!(doc.undo().unwrap() && doc.mark(1).unwrap().note == "first");
    assert!(doc.undo().unwrap() && doc.marks().unwrap().is_empty());
    assert!(doc.redo().unwrap() && doc.redo().unwrap() && doc.redo().unwrap());
    assert_eq!(doc.clear_marks("done").unwrap(), [1]);
    assert!(doc.clear_marks("done").unwrap().is_empty() && doc.undo().unwrap());
    assert!(doc.edit_mark(1, &MarkEdit { status: Some("finished"), ..MarkEdit::default() }).is_err());
    assert!(doc.edit_mark(1, &MarkEdit { say: Some((Who::Ai, "  ")), ..MarkEdit::default() }).is_err());
}

#[test]
fn output_shows_no_marks_unless_asked() {
    let folder = folder("proof");
    let (mut doc, dimension) = plate();
    let picture = |doc: &mut Document, marks| doc.preview(None, 60.0, None, &HashSet::new(), marks).unwrap();
    let clean = picture(&mut doc, false);
    let mark = on_number(&mut doc, &dimension);
    doc.add_mark(mark, "Move this").unwrap();
    assert!(picture(&mut doc, false) == clean && picture(&mut doc, true) != clean);
    for (name, marks) in [("out", false), ("proof", true)] {
        for format in ["svg", "dxf"] {
            let file = folder.join(format!("{name}.{format}"));
            doc.export(&file, None, None, 150.0, marks).unwrap();
            assert_eq!(String::from_utf8_lossy(&std::fs::read(&file).unwrap()).contains("MARKUP"), marks, "{name}.{format}");
        }
    }
    std::fs::remove_dir_all(folder).unwrap();
}

/// What is said of a round face may point at either side of it. A weld is at its joint and stays there.
#[test]
fn a_weld_is_not_pointed_at_the_other_side() {
    let mut doc = started("shaft", "A3", "ASME", &["front"]);
    let layout = doc.layout(None).unwrap();
    let side = layout.views["V1"].geom.entities().by_id.values().find(|e| e.id.ends_with(".s1") && e.p0 != e.p1).unwrap();
    let (middle, corner) = ([(side.p0[0] + side.p1[0]) / 2.0, (side.p0[1] + side.p1[1]) / 2.0], side.p0);
    let note = |doc: &mut Document, at: [f64; 2]| id(&doc.add_leader_note("V1", &json!({"xy": at}), "GROUND", "arrow", false, false).unwrap());
    let (on_side, at_corner) = (note(&mut doc, middle), note(&mut doc, corner));
    let weld = id(&doc.add_weld_symbol("V1", &json!({"xy": middle}), &dimension_document::Weld { weld: "fillet", side: "arrow", ..Default::default() }).unwrap());
    assert!(doc.other_flank(&on_side, None).unwrap().is_some());
    assert!(doc.other_flank(&at_corner, None).unwrap().is_none());
    assert!(doc.other_flank(&weld, None).unwrap().is_none());
}
