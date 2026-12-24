//! What a CAD program knows about a part that a STEP file does not carry, handed over beside the model.
//!
//! A STEP file brings the shape. It does not bring the thread in a tapped hole, the intended fit of a bore, the
//! material's proper name, the part number, or which faces the designer means as datums. The exporting side writes those
//! next to the model as `<model name>.dimension.json`: threads, fits, finishes, datums, notes and parameters, lengths in
//! millimetres and points in the model's own coordinates. Every entry but `schema` is optional. Unknown entries are kept
//! and shown, never refused.

mod json;

use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use crate::python::{float, quoted, repr, round2, text, three_digits, truthy};
use crate::{Result, plain_ends, said};

pub const SCHEMA: &str = "dimension-handoff/1";
pub const SUFFIX: &str = ".dimension.json";
/// How far a handed-over axis may lie from the axis of the feature, in millimetres.
const OFF_AXIS: f64 = 0.05;

type Vec3 = [f64; 3];

/// A thread or a fit, with the place it was handed over for.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub entries: Map<String, Value>,
    pub point: Vec3,
    pub direction: Vec3,
}

/// A hand-over file that was read and checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Handoff {
    /// The file as it is, with an empty list for each kind of row it does not have.
    pub entries: Map<String, Value>,
    pub threads: Vec<Row>,
    pub fits: Vec<Row>,
}

/// A hole or a diameter of the recognised model.
#[derive(Debug, Clone, PartialEq)]
pub struct Round<'a> {
    pub id: &'a str,
    /// A point of the axis: where a hole opens, where a diameter starts.
    pub point: Vec3,
    pub direction: Vec3,
    pub diameter: f64,
    /// The diameters at which the steps of a hole start.
    pub steps: Vec<f64>,
}

/// Which feature each thread and fit belongs to.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Tied {
    pub threads: IndexMap<String, Row>,
    pub fits: IndexMap<String, Row>,
    pub unmatched: Vec<String>,
    /// The thread to letter at each hole. Everything that reads a hole's thread hint has to get it from here.
    pub hints: IndexMap<String, String>,
}

/// Where the hand-over file of a model lies: beside it, with the model's name.
pub fn companion(model: &Path) -> PathBuf {
    let mut name = model.file_stem().unwrap_or_default().to_os_string();
    name.push(SUFFIX);
    model.with_file_name(name)
}

/// Reads and checks a hand-over file; the message says plainly why one cannot be used.
pub fn load(path: &Path) -> Result<Handoff> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(e) => return said(format!("The hand-over file {name} could not be read: {}", failure(&e, path))),
    };
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data);
    let content = match std::str::from_utf8(data) {
        Ok(content) => plain_ends(content.to_owned()),
        Err(e) => return said(format!("The hand-over file {name} could not be read: {}", not_utf8(data, e))),
    };
    let value = match serde_json::from_str(&content) {
        Ok(value) => value,
        Err(e) => {
            let (line, message) = json::complaint(&content).unwrap_or_else(|| (e.line(), e.to_string()));
            return said(format!("The hand-over file {name} is not valid JSON (line {line}): {message}."));
        }
    };
    check(value, &name)
}

fn check(value: Value, name: &str) -> Result<Handoff> {
    let mut entries = match value {
        Value::Object(map) if map.get("schema").and_then(Value::as_str) == Some(SCHEMA) => map,
        _ => return said(format!("The hand-over file {name} does not say schema '{SCHEMA}', so it is not read.")),
    };
    for key in ["threads", "fits", "finishes", "datums", "notes", "parameters"] {
        if !truthy(entries.get(key)) {
            entries.insert(key.into(), json!([]));
        } else if !entries[key].is_array() {
            return said(format!("'{key}' in {name} must be a list."));
        }
    }
    let located = |key: &str, kind: &str, must: &str, needs: &str| -> Result<Vec<Row>> {
        let mut out = Vec::new();
        for (n, row) in (1..).zip(entries[key].as_array().into_iter().flatten()) {
            let Some(row) = with_text(row, must) else { return said(format!("{} {n} in {name} needs {needs}", capital(kind))) };
            let point = vector(row.get("point"), &format!("{kind} {n} point"))?;
            let direction = vector(row.get("direction"), &format!("{kind} {n} direction"))?;
            out.push(Row { entries: row.clone(), point, direction });
        }
        Ok(out)
    };
    let threads = located("threads", "thread", "designation", "a designation, for example 'M6x1'.")?;
    let fits = located("fits", "fit", "fit", "a fit class, for example 'H7'.")?;
    for (n, row) in (1..).zip(entries["datums"].as_array().into_iter().flatten()) {
        if with_text(row, "letter").is_none() {
            return said(format!("Datum {n} in {name} needs a letter."));
        }
    }
    Ok(Handoff { entries, threads, fits })
}

/// The row, if it has something written at `key`.
fn with_text<'a>(row: &'a Value, key: &str) -> Option<&'a Map<String, Value>> {
    row.as_object().filter(|row| row.get(key).is_some_and(|v| !text(v).trim().is_empty()))
}

fn capital(word: &str) -> String {
    word[..1].to_uppercase() + &word[1..]
}

fn vector(value: Option<&Value>, name: &str) -> Result<Vec3> {
    let numbers: Option<Vec<f64>> = value.and_then(Value::as_array).and_then(|a| a.iter().map(Value::as_f64).collect());
    match numbers.map(Vec3::try_from) {
        Some(Ok(vector)) => Ok(vector),
        _ => said(format!("{name} must be three numbers [x, y, z]; got {}.", repr(value.unwrap_or(&Value::Null)))),
    }
}

/// What the system says about a file, in the words of the Python version.
fn failure(error: &std::io::Error, path: &Path) -> String {
    let path = quoted(&path.to_string_lossy());
    match error.kind() {
        std::io::ErrorKind::NotFound => format!("[Errno 2] No such file or directory: {path}"),
        std::io::ErrorKind::PermissionDenied => format!("[Errno 13] Permission denied: {path}"),
        _ => format!("{error}: {path}"),
    }
}

fn not_utf8(data: &[u8], error: std::str::Utf8Error) -> String {
    let start = error.valid_up_to();
    let end = error.error_len().map_or(data.len(), |length| start + length);
    let reason = match (error.error_len(), data[start]) {
        (None, _) => "unexpected end of data",
        (_, 0x80..=0xc1 | 0xf5..) => "invalid start byte",
        _ => "invalid continuation byte",
    };
    if end - start == 1 {
        format!("'utf-8' codec can't decode byte 0x{:02x} in position {start}: {reason}", data[start])
    } else {
        format!("'utf-8' codec can't decode bytes in position {start}-{}: {reason}", end - 1)
    }
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(v: Vec3) -> Vec3 {
    let size = dot(v, v).sqrt();
    if size == 0.0 { v } else { v.map(|c| c / size) }
}

fn minus(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn distance(a: Vec3, b: Vec3) -> f64 {
    let d = minus(a, b);
    dot(d, d).sqrt()
}

/// The feature stands on the axis the row was handed over for, whichever way either of them points.
fn same_axis(feature: &Round, row: &Row) -> bool {
    let axis = unit(row.direction);
    let from = minus(feature.point, row.point);
    let along = dot(from, axis);
    let off = (dot(from, from) - along * along).max(0.0).sqrt();
    (dot(unit(feature.direction), axis).abs() - 1.0).abs() < 1e-4 && off <= OFF_AXIS
}

fn nearest<'a, 'b>(among: &[&'a Round<'b>], point: Vec3) -> Option<&'a Round<'b>> {
    among.iter().copied().min_by(|a, b| distance(a.point, point).total_cmp(&distance(b.point, point)))
}

/// The diameter of a row, when it states one.
fn diameter(row: &Row) -> Result<Option<f64>> {
    let Some(value) = row.entries.get("diameter").filter(|v| truthy(Some(v))) else { return Ok(None) };
    let number = value.as_f64().or_else(|| value.as_bool().map(|_| 1.0)).or_else(|| value.as_str()?.trim().parse().ok());
    match number {
        Some(number) => Ok(Some(number)),
        None => said(format!("could not convert string to float: {}", repr(value))),
    }
}

fn is_external(row: &Row) -> bool {
    row.entries.get("internal") == Some(&Value::Bool(false))
}

/// The designation as it is lettered: `M6x1 - 6H`, `1/4-20 UNC - 2B`.
pub fn thread_text(row: &Map<String, Value>) -> String {
    let designation = row.get("designation").map(text).unwrap_or_default();
    let designation = designation.trim();
    let grade = row.get("class").filter(|v| truthy(Some(v))).map(text).unwrap_or_default();
    let grade = grade.trim();
    if grade.is_empty() || designation.contains(grade) { designation.into() } else { format!("{designation} - {grade}") }
}

/// Ties each thread and fit to the hole or diameter of the recognised model it belongs to.
pub fn attach(details: &Handoff, holes: &[Round], diameters: &[Round]) -> Result<Tied> {
    let mut tied = Tied::default();
    for row in &details.threads {
        let on_axis = |rounds: &'_ [Round<'_>]| -> Vec<usize> { (0..rounds.len()).filter(|&n| same_axis(&rounds[n], row)).collect() };
        let found: Vec<_> = on_axis(holes).into_iter().map(|n| &holes[n]).collect();
        if let Some(hole) = nearest(&found, row.point) {
            tied.threads.insert(hole.id.into(), row.clone());
            tied.hints.insert(hole.id.into(), thread_text(&row.entries));
            continue;
        }
        if is_external(row) {
            let mut outside: Vec<_> = on_axis(diameters).into_iter().map(|n| &diameters[n]).collect();
            if let Some(size) = diameter(row)? {
                let fitting: Vec<_> = outside.iter().copied().filter(|d| (d.diameter - size).abs() < 0.6).collect();
                if !fitting.is_empty() {
                    outside = fitting;
                }
            }
            if let Some(shank) = nearest(&outside, row.point) {
                tied.threads.insert(shank.id.into(), row.clone());
                continue;
            }
        }
        let at = row.point.map(|c| float(round2(c))).join(", ");
        tied.unmatched.push(format!("thread {} at [{at}]", thread_text(&row.entries)));
    }
    for row in &details.fits {
        let on_axis: Vec<_> = holes.iter().chain(diameters).filter(|f| same_axis(f, row)).collect();
        let size = diameter(row)?;
        let is_size = |d: f64| size.is_none_or(|size| (d - size).abs() < 0.02);
        // The fit may belong to a step of a hole rather than to the hole's own diameter.
        let found = on_axis.iter().find(|f| is_size(f.diameter)).or_else(|| on_axis.iter().find(|f| f.steps.iter().any(|&d| is_size(d))));
        match found {
            Some(feature) => {
                tied.fits.insert(feature.id.into(), row.clone());
            }
            None => tied.unmatched.push(format!("fit {} on ⌀{}", text(&row.entries["fit"]), row.entries.get("diameter").map_or("?".into(), text))),
        }
    }
    Ok(tied)
}

/// The fields of the title block that the hand-over can fill.
pub fn title_fields(details: &Handoff) -> IndexMap<&'static str, String> {
    let written = |key| Some(text(details.entries.get(key).filter(|v| truthy(Some(v)))?).trim().to_owned()).filter(|t: &String| !t.is_empty());
    let mass = details.entries.get("mass_kg").and_then(|m| m.as_f64().or_else(|| (m == true).then_some(1.0))).filter(|m| *m > 0.0);
    let fields = [
        ("title", written("name").map(|t| t.to_uppercase())),
        ("drawing_no", written("part_number")),
        ("material", written("material").map(|t| t.to_uppercase())),
        ("mass", mass.map(|m| format!("{} kg", three_digits(m)))),
    ];
    fields.into_iter().filter_map(|(key, value)| Some((key, value?))).collect()
}

/// What came across, with the tool call that uses each piece.
pub fn summary(details: Option<&Handoff>, tied: Option<&Tied>) -> Map<String, Value> {
    let mut out = Map::new();
    let Some(details) = details else {
        out.insert("handed_over".into(), false.into());
        let note = format!("No hand-over file was found beside the model (a file named <model>{SUFFIX}). Threads, fits, finishes and datums then have to be stated by hand. get_guide(topic='fusion') explains how one is written from Fusion.");
        out.insert("note".into(), note.into());
        return out;
    };
    let nothing = Tied::default();
    let tied = tied.unwrap_or(&nothing);
    let entries = &details.entries;
    out.insert("handed_over".into(), true.into());
    out.insert("source".into(), entries.get("source").cloned().unwrap_or_else(|| "".into()));
    let part = ["name", "part_number", "description", "material", "mass_kg", "units", "general_tolerance"].into_iter();
    let part = part.filter_map(|key| Some((key.to_owned(), entries.get(key).filter(|v| !v.is_null() && *v != "")?.clone())));
    out.insert("part".into(), Value::Object(part.collect()));

    let thread = |(id, row): (&String, &Row)| {
        let lettered = thread_text(&row.entries);
        let call = if is_external(row) {
            format!("add_leader_note(view=<side view>, target=<outline of {id}>, text='{lettered}')")
        } else {
            format!("add_thread_callout(view=<a view showing {id} as a circle>, hole='{id}')")
        };
        let mut out = Map::from_iter([("feature".to_owned(), json!(id)), ("thread".to_owned(), json!(lettered))]);
        if let Some(depth) = row.entries.get("depth").filter(|d| truthy(Some(d))) {
            out.insert("depth".into(), depth.clone());
        }
        out.insert("use".into(), call.into());
        Value::Object(out)
    };
    let fit = |(id, row): (&String, &Row)| {
        let fit = &row.entries["fit"];
        json!({"feature": id, "fit": fit, "use": format!("add_diameter_dimension(view=..., feature='{id}', tolerance={{'type': 'fit', 'fit': '{}'}})", text(fit))})
    };
    out.insert("threads".into(), tied.threads.iter().map(thread).collect());
    out.insert("fits".into(), tied.fits.iter().map(fit).collect());
    // The rows as they were handed over, each with the call that uses it.
    let with_use = |key: &str, field: &str, call: &dyn Fn(&str) -> String| -> Value {
        let rows = entries.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object);
        let add = |row: &Map<String, Value>| {
            let mut row = row.clone();
            let call = call(&row.get(field).map(text).unwrap_or_default());
            row.insert("use".into(), call.into());
            Value::Object(row)
        };
        rows.map(add).collect()
    };
    out.insert("finishes".into(), with_use("finishes", "ra", &|ra| format!("add_surface_finish(view=..., target=<the edge showing this surface>, ra='{ra}')")));
    out.insert("datums".into(), with_use("datums", "letter", &|letter| format!("add_datum(letter='{letter}', view=..., target=<the edge showing this face>)")));
    if truthy(entries.get("notes")) {
        out.insert("notes".into(), json!({"lines": entries["notes"], "use": "set_general_notes(lines=[...])"}));
    }
    if truthy(entries.get("parameters")) {
        out.insert("parameters".into(), entries["parameters"].clone());
    }
    if !tied.unmatched.is_empty() {
        out.insert("not_found_in_the_model".into(), json!(tied.unmatched));
    }
    out
}
