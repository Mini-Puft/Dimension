//! The placement rules on whole drawings, measured on the finished layout.
//!
//! From the Python version's tests: test_placement.py on the example drawings, and those of test_catalogue_round2 to 5
//! that can be set up with items alone, without the tools an agent calls.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::model::{LoadOptions, Model, load_model};
use dimension_place::{Layout, Resources, ViewRT, WELDS, arrange_standard_views, compose, gdt_cells};
use dimension_sheet::DataFolder;
use dimension_sheet::drawing::{Drawing, Sheet, View, load_drawing_text};
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::style::make_style;
use dimension_sheet::titleblock::load_design;
use serde_json::{Map, Value, json};

const PARTS: [&str; 5] = ["flange", "plate", "shaft", "sheet_bracket", "wedge"];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn data() -> DataFolder {
    DataFolder::at(root().join("data")).unwrap()
}

fn example(part: &str) -> (Drawing, Layout) {
    let text = std::fs::read_to_string(root().join(format!("tests/drawings/{part}.dsd"))).unwrap();
    let drawing = load_drawing_text(&text, &data()).unwrap();
    let file = if part == "wedge" { "wedge_block" } else { part };
    let model = Arc::new(load_model(&root().join(format!("examples/models/{file}.step")), LoadOptions::default()).unwrap());
    let layout = Layout::new(&drawing, &drawing.sheets[0], Some(&model), &Resources::load(&data()).unwrap()).unwrap();
    (drawing, layout)
}

fn stands_beside(placed: &Placed) -> Option<&str> {
    placed.info.get("side").and_then(Value::as_str).filter(|s| ["top", "bottom", "left", "right"].contains(s))
}

fn number(info: &Map<String, Value>, key: &str) -> f64 {
    info[key].as_f64().unwrap()
}

/// A drawing of one catalogue part with views and items put in as a file would have them.
struct Desk {
    drawing: Drawing,
    model: Arc<Model>,
}

impl Desk {
    fn new(number: u32, size: &str, portrait: bool) -> Desk {
        let start = format!("{number:02} ");
        let folders = std::fs::read_dir(root().join("examples/catalogue")).unwrap().flatten();
        let folder = folders.map(|f| f.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&start))).unwrap();
        let step = std::fs::read_dir(folder).unwrap().flatten().map(|f| f.path()).find(|p| p.extension().is_some_and(|e| e == "step")).unwrap();
        let mut sheet = Sheet::new("S1", Default::default());
        sheet.spec.size = size.into();
        sheet.spec.standard = if size == "A3" { "ISO" } else { "ANSI" }.into();
        sheet.spec.orientation = if portrait { "portrait" } else { "landscape" }.into();
        let mut drawing = Drawing::new(make_style("ASME", "mm", &Map::new()).unwrap(), load_design("standard", &data()).unwrap());
        drawing.sheets.push(sheet);
        Desk { drawing, model: Arc::new(load_model(&step, LoadOptions::default()).unwrap()) }
    }

    fn view(&mut self, id: &str, direction: &str, center: Pt) {
        let view = View { direction: direction.into(), center, ..View::new(id) };
        self.drawing.sheets[0].views.push(view);
    }

    fn add(&mut self, item: Value) {
        self.drawing.sheets[0].items.push(item.as_object().unwrap().clone());
    }

    fn layout(&self) -> Layout {
        Layout::new(&self.drawing, &self.drawing.sheets[0], Some(&self.model), &Resources::load(&data()).unwrap()).unwrap()
    }
}

/// Nothing of the lettering of an item stands on the part.
fn clear_of_part(rt: &ViewRT, placed: &Placed) -> bool {
    placed.texts.iter().all(|t| !rt.on_material(t.center()) && t.polygon(0.0).iter().all(|&q| !rt.on_material(q)))
}

#[test]
fn a_layout_can_be_kept_and_shared_between_threads() {
    fn keeps<T: Send + Sync + 'static>() {}
    keeps::<Layout>();
    keeps::<ViewRT>();
}

/// Id, kind, value and box.
type Record = (String, String, Option<f64>, Option<[f64; 4]>);

/// Kind, value and box of every item of the example drawings, recorded so that a change of the placing is noticed. When a change is
/// meant, look at the drawings and take over the new boxes.
#[test]
fn example_drawings_are_placed_as_recorded() {
    let recorded: HashMap<String, Vec<Record>> = serde_json::from_str(include_str!("data/examples.json")).unwrap();
    let mut moved = vec![];
    for part in PARTS {
        let (_, layout) = example(part);
        // The Python version drew no threads.
        let placed: Vec<&Placed> = layout.placed.iter().filter(|p| p.kind != "thread_mark").collect();
        assert_eq!(placed.len(), recorded[part].len(), "{part}");
        for (id, kind, value, bounds) in &recorded[part] {
            let placed = placed.iter().find(|p| p.id == *id).unwrap_or_else(|| panic!("{part}: {id} is missing"));
            assert_eq!(placed.kind, *kind, "{part} {id}");
            let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
            assert!(placed.value.is_none() == value.is_none() && near(placed.value.unwrap_or(0.0), value.unwrap_or(0.0)), "{part} {id}: {:?} {value:?}", placed.value);
            let (ours, theirs) = (placed.bounds().unwrap_or_default(), bounds.unwrap_or_default());
            if !ours.iter().zip(theirs).all(|(a, b)| near(*a, b)) {
                moved.push(format!("{part} {id} {ours:?} {theirs:?}"));
            }
        }
    }
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

#[test]
fn dimensions_sit_outside_the_outline() {
    for part in PARTS {
        let (_, layout) = example(part);
        assert!(layout.problems.is_empty(), "{part}: {:?}", layout.problems);
        for placed in layout.placed.iter().filter(|p| p.kind == "linear") {
            let id = &placed.id;
            let rt = &layout.views[placed.view.as_ref().unwrap()];
            for (a, b, _) in placed.segments(Some(&[Role::Dim])) {
                let mid = g::lerp(a, b, 0.5);
                assert!(!rt.on_material(mid), "{part} {id}: the dimension line is on the part");
                assert!(stands_beside(placed).is_none() || !g::box_contains(rt.bbox(), mid, -0.5), "{part} {id}: the dimension line is inside the view outline");
            }
            assert!(placed.texts.iter().all(|t| !rt.on_material(t.center())), "{part} {id}: the text is on the part");
            if stands_beside(placed).is_some() && placed.info.contains_key("offset") {
                assert!(number(&placed.info, "offset") >= 10.0 - 1e-6, "{part} {id} is closer than 10 mm to the outline");
            }
        }
        for placed in &layout.placed {
            for (a, b, _) in placed.segments(Some(&[Role::Dim])) {
                assert!(layout.part.crossings(a, b, 0.25).is_empty(), "{part}: the dimension line of {} crosses a part line", placed.id);
            }
        }
    }
}

#[test]
fn leaders_have_shoulders_and_sane_angles() {
    for part in PARTS {
        let (_, layout) = example(part);
        let mut seen = 0;
        for placed in layout.placed.iter().filter(|p| p.info.contains_key("tip")) {
            let Some((line, _)) = placed.lines.iter().find(|(line, role)| *role == Role::Leader && line.len() == 3) else { continue };
            seen += 1;
            let id = &placed.id;
            let (tip, elbow, end) = (line[0], line[1], line[2]);
            assert!((end[1] - elbow[1]).abs() < 1e-6 && (end[0] - elbow[0]).abs() >= 2.0, "{part} {id} has no horizontal shoulder");
            let run = g::sub(elbow, tip);
            let incline = run[1].abs().atan2(run[0].abs()).to_degrees();
            assert!(incline >= 15.0, "{part} {id}: the leader is nearly flat ({incline:.0} degrees)");
            // The shoulder continues away from the arrow: the angle at the elbow is not acute.
            assert!(g::dot(g::unit(g::sub(tip, elbow)), g::unit(g::sub(end, elbow))) <= 0.02, "{part} {id}: the leader doubles back");
            if let Some(c) = placed.info.get("center") {
                let c = [c[0].as_f64().unwrap(), c[1].as_f64().unwrap()];
                assert!(g::cross(g::sub(c, tip), g::unit(run)).abs() < 0.05, "{part} {id}: the leader misses the arc centre");
                assert!((g::dist(tip, c) - number(&placed.info, "radius")).abs() < 0.05, "{part} {id}: the arrow is not on the arc");
            }
        }
        assert!(seen >= 1 || part == "wedge", "{part} has no leader");
    }
}

#[test]
fn stacks_are_ordered_and_spaced() {
    for part in PARTS {
        let (_, layout) = example(part);
        let beside: Vec<&Placed> = layout.placed.iter().filter(|p| p.kind == "linear" && stands_beside(p).is_some()).collect();
        for (n, a) in beside.iter().enumerate() {
            for b in beside[n + 1..].iter().filter(|b| b.view == a.view && stands_beside(a) == stands_beside(b)) {
                let axis = usize::from(matches!(stands_beside(a), Some("left" | "right")));
                let span = |p: &Placed| {
                    let end = |key: &str| p.dxf.as_ref().unwrap()[key][axis].as_f64().unwrap();
                    (end("p1").min(end("p2")), end("p1").max(end("p2")))
                };
                let (sa, sb) = (span(a), span(b));
                if sa.0 >= sb.1 - 0.05 || sb.0 >= sa.1 - 0.05 {
                    continue;
                }
                let (oa, ob) = (number(&a.info, "offset"), number(&b.info, "offset"));
                assert!((oa - ob).abs() >= 6.0 - 1e-6, "{part}: {} and {} are {:.1} mm apart", a.id, b.id, (oa - ob).abs());
                let longer_by = (sa.1 - sa.0) - (sb.1 - sb.0);
                assert!(longer_by.abs() <= 0.05 || (longer_by > 0.0) == (oa > ob), "{part}: the longer of {} and {} should be the outer one", a.id, b.id);
            }
        }
    }
}

#[test]
fn first_and_third_angle_put_the_top_view_on_opposite_sides() {
    let mut desk = Desk::new(11, "A3", false);
    let place = |desk: &Desk| {
        let made = arrange_standard_views(&desk.drawing, &desk.drawing.sheets[0], &desk.model, &["front", "top"], None, 45.0).unwrap();
        made.views[1].center[1] - made.views[0].center[1]
    };
    assert!(place(&desk) > 0.0);
    desk.drawing.projection = "first_angle".into();
    assert!(place(&desk) < 0.0);
    let refused = arrange_standard_views(&desk.drawing, &desk.drawing.sheets[0], &desk.model, &["sideways"], None, 45.0).unwrap_err();
    assert!(refused.0.starts_with("Unknown view 'sideways'. Choose from: front, "), "{refused}");
}

/// 11 Cam plate: the angle between the two arm holes about the hub, with no radius given.
#[test]
fn an_angle_at_a_centre_is_placed_clear_of_the_part() {
    let mut desk = Desk::new(11, "A3", true);
    desk.view("V1", "front", [162.0, 178.0]);
    let layout = desk.layout();
    let holes = &layout.views["V1"].features().holes;
    let of = |diameter: f64| holes.iter().filter(move |h| (h.diameter - diameter).abs() < 0.02);
    let hub = of(20.0).next().unwrap().id.clone();
    let mut arms: Vec<_> = of(10.0).collect();
    arms.sort_by(|a, b| a.entry[0].total_cmp(&b.entry[0]));
    let ends = [arms[0].id.clone(), arms[1].id.clone()];
    desk.add(json!({"type": "linear", "id": "d1", "view": "V1", "a": {"ref": hub}, "b": {"ref": ends[1]}, "dir": "h", "side": "top"}));
    desk.add(json!({"type": "angular", "id": "a1", "view": "V1", "vertex": {"ref": hub}, "a": {"ref": ends[1]}, "b": {"ref": ends[0]}}));
    let layout = desk.layout();
    assert!(layout.problems.is_empty(), "{:?}", layout.problems);
    let angle = layout.find("a1").unwrap();
    assert!(clear_of_part(&layout.views["V1"], angle), "the value is on the part");
    let value = angle.texts[0].polygon(0.0);
    assert!(layout.find("d1").unwrap().segments(Some(&[Role::Dim])).all(|(a, b, _)| !g::seg_poly_hit(a, b, &value)), "the value stands on the other dimension");
}

/// 06 Splined hub: the envelope of the spline that stands on its flange, seen along the axis.
#[test]
fn an_envelope_within_a_limit_reads_the_spline_on_its_flange() {
    let mut desk = Desk::new(6, "A3", false);
    desk.view("V1", "top", [150.0, 150.0]);
    desk.add(json!({"type": "envelope", "id": "e1", "view": "V1", "center": [0.0, 0.0], "which": "tip", "within": 52}));
    let layout = desk.layout();
    let value = layout.find("e1").and_then(|p| p.value).unwrap();
    assert!((value - 48.0).abs() < 0.05, "{value}");
}

/// Everything lettered on a weld symbol lies in the room that is kept clear for it.
#[test]
fn a_weld_symbol_keeps_room_for_everything_lettered_on_it() {
    let mut desk = Desk::new(5, "D", false);
    desk.view("V1", "front", [204.0, 135.0]);
    for (n, weld) in WELDS.iter().enumerate() {
        let side = ["arrow", "other"][n % 2];
        desk.drawing.sheets[0].items.clear();
        desk.add(json!({"type": "weld", "id": "w1", "view": "V1", "target": {"xy": [-110, -89]}, "weld": weld, "side": side, "size": "4", "groove_angle": "45°", "root_opening": "2",
            "contour": "flush", "finish_method": "G", "supplementary": ["backing_bar"], "count": 2}));
        let layout = desk.layout();
        let texts = &layout.find("w1").unwrap().texts;
        let room = texts[0].bounds(0.0);
        for text in &texts[1..] {
            let b = text.bounds(0.0);
            assert!(b[1] >= room[1] - 0.6 && b[3] <= room[3] + 0.6, "{weld}: {:?} is lettered outside the room the symbol keeps clear", text.block.text());
        }
    }
}

#[test]
fn a_feature_control_frame_reads_symbol_tolerance_datums() {
    let item = json!({"characteristic": "position", "tolerance": "0.2", "diameter_zone": true, "modifiers": ["m"], "datums": ["A", "B(M)", "C"]});
    assert_eq!(gdt_cells(item.as_object().unwrap()), ["⌖", "⌀0.2 Ⓜ", "A", "B Ⓜ", "C"]);
}

/// One item that cannot be placed is reported by name; the others and the sheet are drawn all the same.
#[test]
fn an_item_without_its_feature_is_a_problem_and_not_a_failure() {
    let mut desk = Desk::new(11, "A3", false);
    desk.view("V1", "front", [160.0, 150.0]);
    desk.add(json!({"type": "hole_callout", "id": "c1", "view": "V1", "ref": "H99"}));
    desk.add(json!({"type": "note", "id": "n1", "text": "DEBUR ALL EDGES", "x": 40, "y": 60}));
    let layout = desk.layout();
    assert_eq!(layout.problems.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["c1"]);
    assert!(layout.problems[0].message.contains("hole H99 is no longer in the model"), "{:?}", layout.problems[0]);
    let scene = compose(&desk.drawing, &desk.drawing.sheets[0], &layout).unwrap();
    assert!(scene.texts.iter().any(|t| t.text.contains("DEBUR ALL EDGES")));
}
