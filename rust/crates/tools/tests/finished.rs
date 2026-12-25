//! A drawing that looked finished but was not: every fault a person found on it by eye is found by the rules, and the
//! calls the rules give as fixes can be made as they stand and remove it.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

use dimension_document::Kit;
use dimension_sheet::DataFolder;
use dimension_tools::{Map, Session, TOOLS};
use regex::Regex;
use serde_json::{Value, json};

static CALL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\w+)\((.*?)\)").unwrap());
static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|, )(\w+)=").unwrap());
static NAMED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\w+)=(\[[^\]]*\]|'[^']*')").unwrap());

fn faulty() -> Session {
    let mut s = Session::new(Kit::load(DataFolder::find().unwrap(), None).unwrap(), &[] as &[&Path]);
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../review/tests/data/pedestal_faults.dsd");
    call(&mut s, "open_drawing", json!({"path": file}));
    s
}

fn call(s: &mut Session, tool: &str, arguments: Value) -> Map {
    let Value::Object(arguments) = arguments else { panic!("arguments are a group") };
    s.call(tool, arguments).unwrap_or_else(|e| panic!("{tool}: {}", e.0)).values
}

fn findings(s: &mut Session) -> Vec<Value> {
    call(s, "check_drawing", json!({}))["findings"].as_array().unwrap().clone()
}

fn codes(found: &[Value]) -> BTreeSet<&str> {
    found.iter().map(|f| f["code"].as_str().unwrap()).collect()
}

/// The call at the start of a fix, with its arguments, when nothing in it has to be filled in.
fn ready(fix: &str) -> Option<(String, Map)> {
    let call = CALL.captures(fix).filter(|c| !c[2].contains(['<', '.']))?;
    let mut arguments: Map = NAMED.captures_iter(&call[2]).map(|a| (a[1].to_owned(), serde_json::from_str(&a[2].replace('\'', "\"")).unwrap())).collect();
    if arguments.is_empty() {
        let first = TOOLS.iter().find(|t| t.name == &call[1])?.required.first()?.to_string();
        arguments.insert(first, call[2].trim_matches('\'').into());
    }
    Some((call[1].to_owned(), arguments))
}

#[test]
fn the_rules_find_what_a_person_found() {
    let mut s = faulty();
    let answer = call(&mut s, "check_drawing", json!({}));
    assert_eq!(answer["clean"], json!(false));
    let found = findings(&mut s);
    let codes = codes(&found);
    let wanted = ["UNITS_NOT_STATED", "STANDARD_NOT_STATED", "GENERAL_TOLERANCE_MISSING", "LOCATION_NOT_TOLERANCED", "CROWDED", "LAYOUT_UNEVEN", "CENTER_LINE_ON_NOTHING", "CENTER_LINE_MISSING", "NOT_FULLY_DIMENSIONED"];
    for code in wanted {
        assert!(codes.contains(code), "{code} is not found: {codes:?}");
    }
}

#[test]
fn a_fix_names_tools_and_parameters_that_exist() {
    for finding in findings(&mut faulty()) {
        let fix = finding["fix"].as_str().unwrap();
        let call = CALL.captures(fix).unwrap_or_else(|| panic!("no call in {fix}"));
        let tool = TOOLS.iter().find(|t| t.name == &call[1]).unwrap_or_else(|| panic!("no such tool: {fix}"));
        for named in NAME.captures_iter(&call[2]) {
            assert!(tool.properties.contains_key(&named[1]), "{fix}");
        }
    }
}

#[test]
fn the_fixes_can_be_made_as_they_stand() {
    let mut s = faulty();
    let lines = ["ALL DIMENSIONS IN MILLIMETERS", "DIMENSIONING AND TOLERANCING PER ASME Y14.5-2018", "UNLESS OTHERWISE SPECIFIED: LINEAR ±0.2, ANGLES ±0.5°"];
    call(&mut s, "set_general_notes", json!({"lines": lines}));
    call(&mut s, "add_gdt_frame", json!({"on": "c3", "characteristic": "position", "tolerance": 0.05, "diameter_zone": true, "datums": ["A"]}));
    const LEFT_OUT: [&str; 2] = ["CENTER_LINE_ON_NOTHING", "CENTER_LINE_MISSING"];
    for turn in 0..4 {
        let found = findings(&mut s);
        let lines = found.iter().any(|f| LEFT_OUT.contains(&f["code"].as_str().unwrap()));
        let now: Vec<&str> = if lines { LEFT_OUT.to_vec() } else { vec!["LAYOUT_UNEVEN"] };
        let calls: BTreeSet<String> = found.iter().filter(|f| now.contains(&f["code"].as_str().unwrap())).map(|f| f["fix"].as_str().unwrap().to_owned()).collect();
        if calls.is_empty() {
            assert!(turn > 0);
            break;
        }
        for fix in calls {
            let (tool, arguments) = ready(&fix).unwrap_or_else(|| panic!("not ready: {fix}"));
            call(&mut s, &tool, Value::Object(arguments));
        }
    }
    let found = findings(&mut s);
    let codes = codes(&found);
    for gone in ["CENTER_LINE_ON_NOTHING", "CENTER_LINE_MISSING", "LAYOUT_UNEVEN", "UNITS_NOT_STATED", "STANDARD_NOT_STATED", "GENERAL_TOLERANCE_MISSING", "LOCATION_NOT_TOLERANCED"] {
        assert!(!codes.contains(gone), "{gone} is still there: {found:?}");
    }
}
