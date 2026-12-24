//! The drags recorded in the Python window (`rust/tools/window_drags.py`), made again in this one.

use dimension_sheet::value::text;
use serde::Deserialize;

use super::*;

#[derive(Deserialize)]
struct Recorded {
    file: String,
    zoom: f64,
    origin: Pt,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
enum Step {
    /// A mark being made, and dropped again.
    Mark { tool: String, alt: bool, a: Pt, b: Pt, pending: Option<Map> },
    Keep { a: Pt, b: Pt, note: String, marks: Vec<Map> },
    Reshape { number: u32, a: Pt, b: Pt, marks: Vec<Map> },
    /// An item or a view dragged, and put back.
    Move { a: Pt, b: Pt, selection: Option<String>, items: Vec<Map>, views: std::collections::HashMap<String, Pt> },
}

/// The same but for the last digit: the mouse of this window counts in single precision, so what lies halfway may be rounded
/// the other way.
fn same(ours: &Value, theirs: &Value, digit: f64) -> bool {
    match (ours, theirs) {
        (Value::Number(a), Value::Number(b)) => (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < digit,
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b, digit)),
        (Value::Object(a), Value::Object(b)) => a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|other| same(v, other, digit))),
        _ => ours == theirs,
    }
}

fn plain(mark: &Mark) -> Value {
    let mut out = mark.to_map();
    out.shift_remove("thread");
    Value::Object(out)
}

#[test]
#[ignore = "needs the drags recorded by rust/tools/window_drags.py"]
fn the_same_drags_do_the_same_as_in_the_python_window() {
    let folder = PathBuf::from(std::env::var("DIMENSION_DRAGS").expect("DIMENSION_DRAGS names the folder"));
    let mut wrong = 0;
    let files = std::fs::read_dir(&folder).unwrap().map(|f| f.unwrap().path()).filter(|f| f.to_string_lossy().ends_with(".drags.json"));
    for file in files {
        let recorded: Recorded = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let mut w = empty([1500.0, 950.0]);
        w.app().open_path(&folder.join(&recorded.file));
        w.settle();
        w.app().questions.clear();
        w.app().canvas.fit();
        w.settle();
        (w.app().canvas.zoom, w.app().canvas.origin) = (recorded.zoom, recorded.origin);
        let mut counts = [0; 4];
        for (n, step) in recorded.steps.iter().enumerate() {
            // Marks keep hundredths, and the outline of a circle adds two of them; a dragged item keeps tenths.
            let digit = if matches!(step, Step::Move { .. }) { 0.101 } else { 0.021 };
            let mut differs = |what: &str, ours: Value, theirs: Value| if !same(&ours, &theirs, digit) {
                wrong += 1;
                println!("{} step {n}: {what}\n    here    {ours}\n    Python  {theirs}", file.file_name().unwrap().to_string_lossy());
            };
            match step {
                Step::Mark { tool, alt, a, b, pending } => {
                    counts[0] += 1;
                    let tool = match tool.as_str() {
                        "box" => MarkTool::Box,
                        "circle" => MarkTool::Circle,
                        _ => MarkTool::Item,
                    };
                    if w.app().canvas.marking() != Some(tool) {
                        w.app().mark_with(Some(tool));
                    }
                    w.settle();
                    w.drag_with(*a, *b, if *alt { ALT } else { Modifiers::NONE });
                    let mut ours = w.app().canvas.pending.as_ref().map(plain);
                    if let Some(mark) = ours.as_mut().and_then(Value::as_object_mut) {
                        mark.retain(|key, _| !["number", "note", "status"].contains(&key.as_str())); // it has none yet
                    }
                    differs("the mark", json!(ours), json!(pending));
                    w.app().note_cancelled();
                    w.app().canvas.focus = None;
                }
                Step::Keep { a, b, note, marks } => {
                    counts[1] += 1;
                    w.app().mark_with(Some(MarkTool::Box));
                    w.settle();
                    w.app().canvas.focus = None;
                    w.drag(*a, *b);
                    w.accept(note);
                    let ours: Vec<_> = w.app().state.marks.iter().map(plain).collect();
                    differs("the marks", json!(ours), json!(marks));
                }
                Step::Reshape { number, a, b, marks } => {
                    counts[2] += 1;
                    w.app().go_to_mark(*number, false);
                    w.drag(*a, *b);
                    w.app().note_cancelled();
                    let ours: Vec<_> = w.app().state.marks.iter().map(plain).collect();
                    differs("the marks", json!(ours), json!(marks));
                }
                Step::Move { a, b, selection, items, views } => {
                    counts[3] += 1;
                    if w.app().canvas.marking().is_some() {
                        w.app().mark_with(None);
                        w.settle();
                    }
                    let before = w.desk(|d| d.session.doc.drawing.sheets[0].clone());
                    w.app().canvas.selection = None;
                    w.drag(*a, *b);
                    let after = w.desk(|d| d.session.doc.drawing.sheets[0].clone());
                    let changed: Vec<_> = after.items.iter().filter(|i| !before.items.contains(i)).cloned().collect();
                    let moved: Map = after.views.iter().zip(&before.views).filter(|(a, b)| a.center != b.center).map(|(v, _)| (v.id.clone(), json!(v.center))).collect();
                    let was_moved = !changed.is_empty() || !moved.is_empty();
                    differs("the selection", json!(w.app().canvas.selection), json!(selection));
                    let ids = |items: &[Map]| items.iter().map(|i| text(&i["id"])).collect::<Vec<_>>();
                    differs(&format!("the items {:?}", ids(items)), json!(changed), json!(items));
                    differs("the views", Value::Object(moved), json!(views));
                    if was_moved {
                        w.key(CTRL, Key::Z);
                    }
                }
            }
            if !w.question().is_empty() {
                println!("step {n}: {}", w.question());
                w.app().questions.clear();
            }
        }
        println!("{}: {} marks made, {} kept, {} resized or moved, {} drags on the drawing", recorded.file, counts[0], counts[1], counts[2], counts[3]);
    }
    assert_eq!(wrong, 0);
}
