//! Feature control frames, datums and surface texture symbols.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::max_by;
use dimension_geom::project::{EntKind, Orientation, Seen};
use dimension_place::{GDT_SYMBOLS, NEEDS_DATUM, NO_DATUM};
use dimension_sheet::value::{quoted, text, truthy};
use serde_json::{Value, json};

use crate::anchors::{SIDES, entities};
use crate::values::{given, is_set, kind, map, word};
use crate::{Document, Map, Result, Shown, refuse};

/// Where a frame hangs.
#[derive(Debug, Clone)]
pub enum FramePlace<'a> {
    /// Under a dimension or a callout.
    On(&'a str),
    /// On a leader to a feature of a view.
    Leader { view: Option<&'a str>, target: &'a Value },
    /// Free on a sheet.
    Free { sheet: Option<&'a str>, at: Option<Pt> },
}

/// What a feature control frame says.
#[derive(Debug, Clone, Default)]
pub struct Frame<'a> {
    pub characteristic: &'a str,
    pub tolerance: &'a str,
    pub datums: Vec<String>,
    pub diameter_zone: bool,
    pub modifiers: Vec<String>,
    /// The next segment of a composite frame: tolerance, datums, diameter_zone, modifiers and, under `more`, the one
    /// after it.
    pub lower: Option<&'a Map>,
    pub all_around: bool,
}

/// A surface texture symbol.
#[derive(Debug, Clone)]
pub struct Finish<'a> {
    pub ra: Option<&'a str>,
    pub text: Option<&'a str>,
    /// required, prohibited or any
    pub machining: &'a str,
    pub leader: bool,
    pub all_around: bool,
    pub all_over: bool,
    pub lay: Option<&'a str>,
    pub process: Option<&'a str>,
    pub requirements: Vec<String>,
    pub band: Option<&'a str>,
    pub evaluation: Option<&'a str>,
    pub label: Option<&'a str>,
    /// Several operations that share the leader, each as `finish_spec` takes one.
    pub operations: Vec<Value>,
}

impl Default for Finish<'_> {
    fn default() -> Self {
        Finish {
            ra: None,
            text: None,
            machining: "required",
            leader: false,
            all_around: false,
            all_over: false,
            lay: None,
            process: None,
            requirements: vec![],
            band: None,
            evaluation: None,
            label: None,
            operations: vec![],
        }
    }
}

const LAYS: [(&str, &str); 7] = [("parallel", "="), ("perpendicular", "⟂"), ("crossed", "X"), ("multidirectional", "M"), ("circular", "C"), ("radial", "R"), ("particulate", "P")];
const MACHINING: [&str; 3] = ["required", "prohibited", "any"];

fn lay_symbol(lay: &str) -> &str {
    LAYS.iter().find(|(name, _)| *name == lay).map_or(lay, |(_, symbol)| symbol)
}

pub(crate) fn characteristics() -> String {
    GDT_SYMBOLS.map(|(name, _)| name).join(", ")
}

fn capitals(words: &[String]) -> Vec<String> {
    words.iter().map(|w| w.to_uppercase()).collect()
}

/// The texts under a key, in capitals.
fn capitals_of(segment: &Map, key: &str) -> Vec<String> {
    segment.get(key).and_then(Value::as_array).into_iter().flatten().map(|w| text(w).to_uppercase()).collect()
}

impl Document {
    pub fn add_gdt(&mut self, frame: &Frame, place: &FramePlace) -> Result<Map> {
        let characteristic = frame.characteristic.to_lowercase().replace(' ', "_");
        let characteristic = match characteristic.as_str() {
            "true_position" => "position",
            "runout" => "circular_runout",
            "profile_of_a_line" => "profile_line",
            "profile_of_a_surface" => "profile_surface",
            "roundness" => "circularity",
            "perpendicular" => "perpendicularity",
            "parallel" => "parallelism",
            other => other,
        };
        if !GDT_SYMBOLS.iter().any(|(name, _)| *name == characteristic) {
            refuse!("Unknown characteristic {}. Use one of: {}.", quoted(characteristic), characteristics());
        }
        let datums = capitals(&frame.datums);
        if NEEDS_DATUM.contains(&characteristic) && datums.is_empty() {
            refuse!("{characteristic} needs at least one datum reference, for example datums=['A'].");
        }
        if NO_DATUM.contains(&characteristic) && !datums.is_empty() {
            refuse!("{characteristic} is a form control and takes no datum reference.");
        }
        if datums.len() > 3 {
            refuse!("A feature control frame takes at most three datum references.");
        }
        let mut item = map! {"type": "gdt", "characteristic": characteristic, "tolerance": frame.tolerance, "datums": datums};
        if frame.diameter_zone {
            item.insert("diameter_zone".into(), json!(true));
        }
        if !frame.modifiers.is_empty() {
            item.insert("modifiers".into(), json!(capitals(&frame.modifiers)));
        }
        if let Some(lower) = frame.lower.filter(|l| !l.is_empty()) {
            if !["position", "profile_line", "profile_surface", "straightness", "flatness"].contains(&characteristic) {
                refuse!("A second row sharing the symbol is used with position or profile (a composite frame), or with straightness or flatness (a refinement per unit length, such as 0.005/50).");
            }
            let mut tiers = lower_segments(lower, frame.diameter_zone)?;
            item.insert("lower".into(), if tiers.len() == 1 { tiers.swap_remove(0) } else { Value::Array(tiers) });
        }
        if frame.all_around {
            item.insert("all_around".into(), json!(true));
        }
        let sheet = match place {
            FramePlace::On(on) => {
                let (sheet, host) = self.drawing.find_item(on)?;
                if !["linear", "diameter", "envelope", "radius", "angular", "hole_callout", "thread"].contains(&kind(host)) {
                    refuse!("{on} is a {}; a frame attaches to a dimension or hole callout.", kind(host));
                }
                item.insert("on".into(), json!(on));
                item.insert("view".into(), json!(host.get("view")));
                sheet.id.clone()
            }
            FramePlace::Leader { view, target } => {
                let Some(id) = view.filter(|v| !v.is_empty()) else { refuse!("Give the view that the target feature is in.") };
                let sheet = self.drawing.find_view(id)?.0.id.clone();
                let view = self.view(id)?;
                item.insert("view".into(), json!(id));
                item.insert("target".into(), json!(self.parse_anchor(&view, target)?));
                item.insert("leader".into(), json!(true));
                sheet
            }
            FramePlace::Free { at: None, .. } => refuse!("Give 'on' (a dimension id), or 'view' with 'target' (a feature), or x and y to place the frame freely."),
            FramePlace::Free { sheet, at: Some([x, y]) } => {
                let sheet = self.drawing.sheet(*sheet)?.id.clone();
                item.insert("x".into(), json!(x));
                item.insert("y".into(), json!(y));
                sheet
            }
        };
        self.add_item(&sheet, "g", item)
    }

    /// Marks a datum on a callout or a dimension.
    pub fn add_datum_on(&mut self, letter: &str, on: &str) -> Result<Map> {
        let letter = self.new_datum(letter)?;
        let (sheet, host) = self.drawing.find_item(on)?;
        let sheet = sheet.id.clone();
        let mut item = map! {"type": "datum", "letter": letter};
        let pair = host.get("pair");
        match (kind(host), pair) {
            ("diameter", Some(Value::Object(pair))) => {
                // A cylinder called out by a leader: the datum stands on the cylinder's outline, apart from the size,
                // which makes the axis the datum just the same (ASME Y14.5, 6.3.2.1). One outline line only, the
                // other taken by a keyseat or a cut: the datum stands on the line that is there.
                let target = if pair.contains_key("ref") { pair } else { host.get("target").and_then(Value::as_object).unwrap_or(pair) };
                item.insert("view".into(), json!(host.get("view")));
                item.insert("target".into(), json!(target));
            }
            // The axis of a called-out hole or thread: the datum hangs under its callout, as a frame does.
            ("hole_callout" | "thread" | "diameter", None) | ("linear", _) => {
                item.insert("on".into(), json!(on));
                item.insert("view".into(), json!(host.get("view")));
            }
            _ => refuse!("A datum attaches to a linear dimension (for a width or diameter), to a diameter, hole or thread callout, or to an edge."),
        }
        self.add_item(&sheet, "g", item)
    }

    /// Marks a datum on an edge of a view, or on the longest edge along one of its sides.
    pub fn add_datum(&mut self, letter: &str, view: Option<&str>, target: Option<&Value>, leader: bool) -> Result<Map> {
        let letter = self.new_datum(letter)?;
        let (Some(view_id), Some(target)) = (view.filter(|v| !v.is_empty()), target) else {
            refuse!("Give view and target (an edge id), or on (a linear dimension id).");
        };
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let side = target.as_str().map(|t| t.trim().to_lowercase()).filter(|t| SIDES.contains(&t.as_str()));
        let target = match side {
            Some(side) => json!(outermost_edge(&view, &side)?),
            None => target.clone(),
        };
        let mut item = map! {"type": "datum", "letter": letter, "view": view_id, "target": self.parse_anchor(&view, &target)?};
        if leader {
            item.insert("leader".into(), json!(true));
        }
        self.add_item(&sheet, "g", item)
    }

    /// A datum letter that can still be given out.
    fn new_datum(&self, letter: &str) -> Result<String> {
        let letter = letter.to_uppercase();
        if letter.is_empty() || !letter.chars().all(char::is_alphabetic) || letter.chars().count() > 2 || ["I", "O", "Q"].contains(&letter.as_str()) {
            refuse!("A datum letter is one or two capital letters, not I, O or Q.");
        }
        if self.drawing.sheets.iter().flat_map(|s| &s.items).any(|i| kind(i) == "datum" && word(i, "letter") == letter) {
            refuse!("Datum {letter} already exists. Each datum letter is used once.");
        }
        Ok(letter)
    }

    /// A surface texture requirement given as a word (`GRIND`), a roughness (`1.6`) or a group of values.
    pub(crate) fn finish_spec(&self, spec: &Value) -> Result<Map> {
        const ALLOWED: [&str; 8] = ["band", "evaluation", "lay", "machining", "process", "ra", "requirements", "text"];
        let spec = match spec {
            Value::Number(_) | Value::Bool(_) => map! {"ra": text(spec)},
            Value::String(said) => {
                let digits = said.replacen('.', "", 1).replacen(',', "", 1);
                let roughness = !digits.is_empty() && digits.chars().all(char::is_numeric);
                map! {(if roughness { "ra" } else { "process" }): said}
            }
            Value::Object(spec) => spec.clone(),
            _ => refuse!("A surface texture requirement is a roughness such as '1.6', a process such as 'GRIND', or {{ra, requirements, process, lay, machining}}."),
        };
        if spec.keys().any(|key| !ALLOWED.contains(&key.as_str())) {
            refuse!("A surface texture requirement takes: {}.", ALLOWED.join(", "));
        }
        let mut out = Map::new();
        for (key, value) in spec.iter().filter(|(_, v)| !v.is_null() && v.as_str() != Some("")) {
            let value = match value {
                Value::Array(lines) if key == "requirements" => json!(lines.iter().map(text).collect::<Vec<_>>()),
                other => json!(text(other)),
            };
            out.insert(key.clone(), value);
        }
        if !out.contains_key("machining") {
            out.insert("machining".into(), json!("any"));
        }
        if !MACHINING.contains(&word(&out, "machining")) {
            refuse!("machining must be 'required', 'prohibited' or 'any'.");
        }
        if out.contains_key("lay") {
            let lay = json!(lay_symbol(word(&out, "lay")));
            out.insert("lay".into(), lay);
        }
        if out.contains_key("ra") {
            let ra = json!(self.lettered(word(&out, "ra")));
            out.insert("ra".into(), ra);
        }
        Ok(out)
    }

    /// A number as it is typed, with the drawing's decimal marker: Ra 6,3 where the comma is lettered.
    fn lettered(&self, number: &str) -> String {
        number.replace('.', self.drawing.style.decimal_marker.word())
    }

    /// A surface texture symbol on an edge of a view.
    pub fn add_finish(&mut self, view_id: &str, target: &Value, finish: &Finish) -> Result<Map> {
        let requirements = finish.checked()?;
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let anchor = self.parse_anchor(&view, target)?;
        if !anchor.contains_key("ref") {
            refuse!("A surface texture symbol stands on the edge that shows the surface: give an edge id such as E14 (list_features lists them). For a symbol standing free beside a note, give x and y and no target.");
        }
        self.put_finish(&sheet, map! {"type": "finish", "view": view_id, "target": anchor, "machining": finish.machining}, finish, requirements)
    }

    /// A surface texture symbol standing free on a sheet, beside a note.
    pub fn add_free_finish(&mut self, sheet: Option<&str>, at: Option<Pt>, finish: &Finish) -> Result<Map> {
        let requirements = finish.checked()?;
        let Some([x, y]) = at else { refuse!("Give 'view' and 'target' (the edge of the surface), or x and y to stand the symbol free on the sheet beside a note.") };
        let sheet = self.drawing.sheet(sheet)?.id.clone();
        let item = map! {"type": "finish", "x": x, "y": y, "machining": finish.machining};
        if !finish.operations.is_empty() {
            refuse!("operations share a leader, so the symbol needs a view and a target edge.");
        }
        self.put_finish(&sheet, item, finish, requirements)
    }

    fn put_finish(&mut self, sheet: &str, mut item: Map, finish: &Finish, requirements: Vec<String>) -> Result<Map> {
        let mut put = |key: &str, value: Value| {
            if truthy(&value) {
                item.insert(key.into(), value);
            }
        };
        put("label", json!(finish.label));
        if !finish.operations.is_empty() {
            put("operations", json!(finish.operations.iter().map(|op| self.finish_spec(op)).collect::<Result<Vec<_>>>()?));
            put("leader", json!(true));
        }
        put("ra", json!(finish.ra.map(|ra| self.lettered(ra))));
        put("text", json!(finish.text));
        put("lay", json!(finish.lay.map(lay_symbol)));
        put("process", json!(finish.process));
        put("requirements", json!(requirements));
        put("band", json!(finish.band));
        put("evaluation", json!(finish.evaluation));
        put("leader", json!(finish.leader));
        put("all_around", json!(finish.all_around));
        put("all_over", json!(finish.all_over));
        self.add_item(sheet, "g", item)
    }
}

impl Finish<'_> {
    /// Refuses what no symbol could say. Returns the requirements that hold something.
    fn checked(&self) -> Result<Vec<String>> {
        let said = |value: Option<&str>| value.is_some_and(|v| !v.is_empty());
        if self.lay.is_some_and(|lay| !lay.is_empty() && !LAYS.iter().any(|(name, symbol)| *name == lay || *symbol == lay)) {
            refuse!("lay is one of: {}.", LAYS.map(|(name, _)| name).join(", "));
        }
        if !MACHINING.contains(&self.machining) {
            refuse!("machining must be 'required', 'prohibited' or 'any'.");
        }
        let requirements: Vec<String> = self.requirements.iter().map(|r| r.trim().to_owned()).filter(|r| !r.is_empty()).collect();
        if !said(self.ra) && !said(self.text) && requirements.is_empty() && self.machining == "any" && !said(self.process) && !said(self.label) {
            refuse!("Give ra (for example 1.6), text, requirements, a process, or a machining mark.");
        }
        Ok(requirements)
    }
}

/// The further segments of a composite frame, in their order.
fn lower_segments(lower: &Map, diameter_zone: bool) -> Result<Vec<Value>> {
    let tolerance = |segment: &Map| segment.get("tolerance").map(text).filter(|t| !t.trim().is_empty());
    if tolerance(lower).is_none() {
        refuse!("lower needs its own tolerance, for example lower={{'tolerance': '0.05', 'datums': ['A']}}.");
    }
    let mut tiers = vec![];
    let mut next = Some(lower);
    while let Some(segment) = next {
        let Some(tolerance) = tolerance(segment) else { refuse!("Every segment of a composite frame needs its own tolerance.") };
        let mut tier = map! {"tolerance": tolerance, "datums": capitals_of(segment, "datums")};
        if segment.get("diameter_zone").map_or(diameter_zone, truthy) {
            tier.insert("diameter_zone".into(), json!(true));
        }
        if is_set(segment, "modifiers") {
            tier.insert("modifiers".into(), json!(capitals_of(segment, "modifiers")));
        }
        tiers.push(Value::Object(tier));
        next = segment.get("more").and_then(given).and_then(Value::as_object);
    }
    Ok(tiers)
}

/// The longest straight outline line along a side of a view.
fn outermost_edge(view: &Shown, side: &str) -> Result<String> {
    let b = view.geom.bbox();
    let (k, limit, lies) = match side {
        "left" => (0, b[0], Orientation::Vertical),
        "right" => (0, b[2], Orientation::Vertical),
        "bottom" => (1, b[1], Orientation::Horizontal),
        _ => (1, b[3], Orientation::Horizontal),
    };
    let edges = entities(view).filter(|e| e.kind == EntKind::Line && e.visible == Seen::Visible && e.orientation() == Some(lies) && (e.p0[k] - limit).abs() < 1e-4);
    match max_by(edges, |e| g::dist(e.p0, e.p1)) {
        Some(edge) => Ok(edge.id.clone()),
        None => refuse!("The {side} of view {} is not a straight edge, so a datum cannot stand on it. Give an edge id (list_features lists them), or put the datum on a dimension with on=.", view.id),
    }
}
