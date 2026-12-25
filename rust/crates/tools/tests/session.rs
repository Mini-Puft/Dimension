//! A drawing made through the tools, as an agent makes it. That every result is the one of the Python version is shown
//! by the example `replay` on recorded calls.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use dimension_document::Kit;
use dimension_geom::project::kernel;
use dimension_sheet::DataFolder;
use dimension_tools::{Map, Session, TOOLS, no_number};
use serde_json::{Value, json};

fn session(allowed: &[&Path]) -> Session {
    Session::new(Kit::load(DataFolder::find().unwrap(), None).unwrap(), allowed)
}

fn part() -> PathBuf {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/models");
    let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    files.swap_remove(0)
}

fn call(s: &mut Session, tool: &str, arguments: Value) -> Result<Map, String> {
    let Value::Object(arguments) = arguments else { panic!("arguments are a group") };
    s.call(tool, arguments).map(|answer| answer.values).map_err(|e| e.0)
}

#[test]
fn every_tool_is_described() {
    for tool in TOOLS.iter() {
        assert!(!tool.description.is_empty() && tool.example.starts_with(tool.name), "{}", tool.name);
        assert!(tool.required.iter().all(|r| tool.properties.contains_key(*r)), "{}", tool.name);
    }
}

#[test]
fn a_refused_call_changes_nothing() {
    let mut s = session(&[]);
    call(&mut s, "new_drawing", json!({"sheet_size": "A3"})).unwrap();
    call(&mut s, "import_model", json!({"path": part()})).unwrap();
    call(&mut s, "add_standard_views", json!({"views": ["front", "top"]})).unwrap();
    let made = call(&mut s, "add_linear_dimension", json!({"view": "V1", "from": "left", "to": "right"})).unwrap();
    let (before, steps) = (s.doc.drawing.to_value(), s.doc.steps());
    for (tool, arguments) in [
        ("add_linear_dimension", json!({"view": "V1", "from": "left", "to": "H99"})),
        ("add_linear_dimension", json!({"view": "V9", "from": "left", "to": "right"})),
        ("edit_item", json!({"item": made["id"], "changes": {"prefix": "2X ", "tolerance": {"type": "odd"}}})),
        ("add_note", json!({"text": "X", "x": no_number(f64::NAN), "y": 10})),
        ("add_note", json!({"text": "X", "x": 10})),
        ("add_not", json!({})),
    ] {
        assert!(call(&mut s, tool, arguments).is_err());
        assert_eq!((s.doc.drawing.to_value(), s.doc.steps()), (before.clone(), steps));
    }
    assert_eq!(call(&mut s, "undo", json!({})).unwrap()["undone"], json!(true));
    assert!(s.doc.drawing.sheets[0].items.is_empty());
}

#[test]
fn files_are_written_only_where_that_was_allowed() {
    let folder = std::env::temp_dir().join(format!("dimension-tools-{}", std::process::id()));
    let (inside, outside) = (folder.join("in"), folder.join("out"));
    std::fs::create_dir_all(&inside).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let mut s = session(&[&inside]);
    call(&mut s, "new_drawing", json!({})).unwrap();
    assert!(call(&mut s, "save_drawing", json!({"path": outside.join("a.dsd")})).is_err());
    call(&mut s, "save_drawing", json!({"path": inside.join("a.dsd")})).unwrap();
    assert!(inside.join("a.dsd").exists() && !outside.join("a.dsd").exists());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn one_session_does_not_undo_what_another_saved() {
    let folder = std::env::temp_dir().join(format!("dimension-tools-two-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("a.dsd");
    let note = |s: &mut Session, text: &str| call(s, "add_note", json!({"text": text, "x": 50, "y": 50})).unwrap();
    let mut one = session(&[&folder]);
    call(&mut one, "new_drawing", json!({})).unwrap();
    call(&mut one, "save_drawing", json!({"path": file})).unwrap();
    let mut two = session(&[&folder]);
    call(&mut two, "open_drawing", json!({"path": file})).unwrap();
    note(&mut two, "FROM THE SECOND");
    call(&mut two, "save_drawing", json!({})).unwrap();
    note(&mut one, "FROM THE FIRST");
    for arguments in [json!({}), json!({"path": file})] {
        assert!(call(&mut one, "save_drawing", arguments).unwrap_err().contains("changed by someone else"));
    }
    assert!(std::fs::read_to_string(&file).unwrap().contains("FROM THE SECOND"));
    call(&mut one, "save_drawing", json!({"path": folder.join("b.dsd")})).unwrap();
    call(&mut one, "open_drawing", json!({"path": file})).unwrap();
    note(&mut one, "FROM THE FIRST");
    call(&mut one, "save_drawing", json!({})).unwrap();
    let both = std::fs::read_to_string(&file).unwrap();
    assert!(both.contains("FROM THE FIRST") && both.contains("FROM THE SECOND"));
    std::fs::remove_dir_all(folder).unwrap();
}

/// A clamp of several bodies of which the kernel cannot cut the largest.
fn with_a_difficult_body() -> (Session, usize) {
    let mut s = session(&[]);
    call(&mut s, "new_drawing", json!({"sheet_size": "A2"})).unwrap();
    call(&mut s, "import_model", json!({"path": part().with_file_name("TM08_clamp_assembly.step")})).unwrap();
    let mut model = Arc::into_inner(s.doc.model.take().unwrap()).unwrap();
    let most = (0..model.body.solids).map(|n| model.body.shape.solid(n).unwrap().volume()).fold(0.0, f64::max);
    model.knife = Some(Box::new(move |leaves, shape, tool| if shape.volume() > most * 0.999 { None } else { kernel(leaves, shape, tool) }));
    let solids = model.body.solids;
    s.doc.model = Some(Arc::new(model));
    call(&mut s, "add_standard_views", json!({"views": ["front", "top"], "scale": 0.5})).unwrap();
    (s, solids)
}

#[test]
fn a_section_says_which_bodies_are_missing() {
    let sections = [
        ("add_section_view", json!({"view": "V1", "through": "@0,0", "cut": "vertical"}), "section A"),
        ("add_section_view", json!({"view": "V1", "through": "@0,0", "cut": "vertical", "half": "bottom"}), "section A"),
        ("add_section_view", json!({"view": "V1", "through": "@-3,-3,@3,3", "cut": "horizontal"}), "section A"),
        ("add_section_view", json!({"view": "V1", "through": "@0,0", "cut": "vertical", "aligned_through": "@5,5"}), "section A"),
        ("add_broken_out_section", json!({"view": "V1", "center": "@0,0", "width": 40, "height": 40, "depth": 30}), "the broken-out section of view V1"),
    ];
    for (tool, arguments, place) in sections {
        let (mut s, solids) = with_a_difficult_body();
        assert!(solids > 1);
        let made = call(&mut s, tool, arguments.clone()).unwrap_or_else(|why| panic!("{arguments}: {why}"));
        let notes = |out: &Map| out.get("notes").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).filter(|n| n.contains("could not be cut")).map(str::to_owned).collect::<Vec<_>>();
        assert!(notes(&made).len() == 1 && notes(&made)[0].contains(&format!("missing in {place}.")), "{arguments}: {made:?}");
        // Said once with a tool's answer, and as long as it is so by the description of the model and the check.
        assert!(notes(&call(&mut s, "list_items", json!({})).unwrap()).is_empty());
        assert_eq!(notes(&call(&mut s, "describe_model", json!({})).unwrap()), notes(&made));
        let incomplete = |s: &mut Session| call(s, "check_drawing", json!({})).unwrap()["findings"].as_array().unwrap().iter().any(|f| f["code"] == "SECTION_INCOMPLETE");
        assert!(incomplete(&mut s));
        call(&mut s, "undo", json!({})).unwrap();
        assert!(!incomplete(&mut s) && notes(&call(&mut s, "describe_model", json!({})).unwrap()).is_empty());
        // Drawn again, it is said again.
        assert_eq!(notes(&call(&mut s, tool, arguments).unwrap()).len(), 1);
    }
}
