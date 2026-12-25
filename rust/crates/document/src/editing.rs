//! Changing, moving and deleting what is on a sheet.

use std::collections::BTreeSet;

use dimension_geom::geom2d as g;
use dimension_geom::num::modulo;
use dimension_place::{GDT_SYMBOLS, WELDS};
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::style::check_tolerance;
use dimension_sheet::value::{float, g as short, quoted, repr, text, truthy};
use serde_json::{Value, json};

use crate::frames::characteristics;
use crate::items::side;
use crate::tables::{live, owned};
use crate::values::{kind, map, number, plain_number, word};
use crate::{DraftError, Document, Map, Result, refuse};

/// What of an item can be changed, whatever its kind.
const CHANGEABLE: [&str; 76] = [
    "above", "all_around", "all_over", "anchor", "angle", "axes", "band", "between", "box", "characteristic", "contour", "count", "datum", "datums",
    "decimals", "diameter_zone", "dual", "evaluation", "field", "finish", "finish_method", "flip_a", "flip_b", "foreshortened", "form", "from_to",
    "full_radius", "groove_angle", "height", "indicators", "label", "lay", "leader", "length", "letter", "lines", "lower", "machining", "method",
    "modifiers", "more_lines", "movable", "not_to_scale", "note", "number", "offset", "operations", "origin", "prefix", "process", "ra", "radius",
    "requirements", "root_opening", "show_drill", "side", "size", "spaces", "spherical", "spotface", "suffix", "supplementary", "symbol", "symbol_over",
    "tail", "text", "text_height", "text_shift", "thread", "thread_depth", "tolerance", "variant", "weld", "weld_length", "x", "y"
];
const WITH_TOLERANCE: [&str; 8] = ["linear", "ordinate", "diameter", "radius", "angular", "hole_callout", "thread", "envelope"];
const ON_LEADER: [&str; 12] = ["envelope", "diameter", "radius", "hole_callout", "thread", "leader_note", "chamfer", "gdt", "finish", "weld", "balloon", "datum_target"];

/// Where an item is to go. What is left out stays as it is.
#[derive(Debug, Clone, Default)]
pub struct Move<'a> {
    pub side: Option<&'a str>,
    /// From the outline of the view.
    pub offset: Option<f64>,
    /// Of the text, along the dimension line.
    pub text_shift: Option<f64>,
    /// Of a leader, or of where the text stands.
    pub angle: Option<f64>,
    pub length: Option<f64>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    /// Back to where the program puts it.
    pub auto: bool,
    /// A radius leader from the open side of the arc through its centre.
    pub through: bool,
}

/// A tolerance as an edit gives it; anything that is not a group of values is a type nobody knows.
fn tolerance_group(value: &Value) -> Option<Map> {
    match value {
        Value::Object(tolerance) => Some(tolerance.clone()),
        other => truthy(other).then(|| map! {"type": ""}),
    }
}

impl Document {
    /// The sheet of the item with this id. The general notes and the parts list carry the same id on every sheet:
    /// `sheet` says which sheet's is meant (without it, the first sheet that has one).
    fn sheet_of(&self, item: &str, sheet: Option<&str>) -> Result<String> {
        let Some(sheet) = sheet.filter(|s| !s.is_empty()) else { return Ok(self.drawing.find_item(item)?.0.id.clone()) };
        let sheet = self.drawing.sheet(Some(sheet))?;
        if sheet.item(item).is_none() {
            refuse!("No item {} on sheet {}. Call list_items(sheet='{}') to see the ids there.", quoted(item), sheet.id, sheet.id);
        }
        Ok(sheet.id.clone())
    }

    fn item(&self, sheet: &str, id: &str) -> Result<&Map> {
        self.drawing.sheet(Some(sheet))?.item(id).ok_or_else(|| DraftError(format!("No item {}", quoted(id))))
    }

    /// Changes settings of an item. A setting given as null or an empty text is taken away.
    pub fn edit_item(&mut self, id: &str, changes: &Map, sheet: Option<&str>) -> Result<Map> {
        let sheet = self.sheet_of(id, sheet)?;
        let of = kind(self.item(&sheet, id)?).to_owned();
        let of = of.as_str();
        let mut allowed: Vec<&str> = CHANGEABLE.to_vec();
        let mut changes = changes.clone();
        if of == "table"
            && let Some(title) = changes.get("title")
        {
            allowed.push("title");
            // The heading a person gave stays when the table is made afresh.
            if let Some(Value::Object(live)) = self.item_mut(&sheet, id).and_then(|i| i.get_mut("live")) {
                if truthy(title) {
                    live.insert("title".into(), json!(text(title)));
                } else {
                    live.shift_remove("title");
                }
            }
        }
        if of == "radius"
            && let Some(kind) = changes.shift_remove("kind")
        {
            // The same word add_radius takes: R, CR, SR or TRUE R.
            let kind = text(&kind).to_uppercase();
            if !["R", "CR", "SR", "TRUE R"].contains(&kind.as_str()) {
                refuse!("kind of a radius is 'R', 'CR' (controlled), 'SR' (spherical) or 'TRUE R'.");
            }
            changes.insert("symbol".into(), if kind == "R" { Value::Null } else { json!(kind) });
        }
        let unknown: Vec<&str> = changes.keys().map(String::as_str).filter(|k| !allowed.contains(k)).collect();
        if !unknown.is_empty() {
            allowed.sort_unstable();
            refuse!("Cannot change {}. Changeable settings: {}.", unknown.join(", "), allowed.join(", "));
        }
        let runs = self.item(&sheet, id)?.get("dir").map_or("h".into(), text);
        self.check_changes(of, &runs, &changes)?;
        self.snapshot();
        let fits = self.kit.resources.fits.clone();
        let Some(item) = self.item_mut(&sheet, id) else { refuse!("No item {}", quoted(id)) };
        for (key, value) in changes {
            let value = match key.as_str() {
                "tolerance" if of == "gdt" => json!(text(&value)),
                "tolerance" => json!(check_tolerance(tolerance_group(&value).as_ref(), &fits)?),
                "side" if value.is_null() || matches!(value.as_str(), Some("" | "auto")) => {
                    item.shift_remove("offset");
                    Value::Null
                }
                "side" if of == "linear" || of == "ordinate" => json!(side(Some(&text(&value)), &runs)?),
                "side" => json!(text(&value)),
                _ => value,
            };
            if value.is_null() || value.as_str() == Some("") && !(key == "tolerance" && of == "gdt") {
                item.shift_remove(&key);
            } else {
                item.insert(key, value);
            }
        }
        self.changed();
        let edited = self.drawing.sheet(Some(&sheet))?.item(id);
        if let Some(side) = edited.filter(|i| kind(i) == "weld").and_then(|i| i.get("side")).filter(|s| !["arrow", "other", "both"].iter().any(|known| *s == known)) {
            let why = format!("The change could not be drawn: {}", repr(side));
            return Err(self.undone(why));
        }
        Ok(self.confirm(&sheet, &[id.into()])?.swap_remove(0))
    }

    /// The same sense checks the adding operations make: an edit cannot put in what they would refuse.
    fn check_changes(&self, of: &str, runs: &str, changes: &Map) -> Result<()> {
        let blank = |value: &Value| !truthy(value) || text(value).trim().is_empty();
        let set = |key: &str| changes.get(key).filter(|v| !v.is_null());
        if let Some(tolerance) = changes.get("tolerance") {
            if of == "gdt" {
                // On a feature control frame the tolerance is the value in the frame, as text.
                if text(tolerance).trim().is_empty() || tolerance.is_object() {
                    refuse!("The tolerance of a feature control frame is its value as text, for example '0.05'.");
                }
            } else {
                if truthy(tolerance) && !WITH_TOLERANCE.contains(&of) {
                    refuse!("A {of} carries no tolerance. Tolerances go on dimensions and hole callouts.");
                }
                // A bad one is refused before anything is changed.
                let checked = check_tolerance(tolerance_group(tolerance).as_ref(), &self.kit.resources.fits)?;
                if of == "angular" && checked.is_some_and(|t| word(&t, "type") == "fit") {
                    refuse!("A fit class applies to a size, not to an angle.");
                }
            }
        }
        if let Some(wanted) = set("side").filter(|_| ["linear", "ordinate"].contains(&of)) {
            side(Some(&text(wanted)), runs)?;
        }
        if let Some(name) = changes.get("characteristic").filter(|c| !GDT_SYMBOLS.iter().any(|(name, _)| *name == text(c).to_lowercase())) {
            refuse!("Unknown characteristic {}. Use one of: {}.", dimension_sheet::value::repr(name), characteristics());
        }
        if let Some(weld) = changes.get("weld").filter(|w| !WELDS.contains(&text(w).to_lowercase().as_str())) {
            refuse!("Unknown weld type {}. Use one of: {}.", dimension_sheet::value::repr(weld), WELDS.join(", "));
        }
        if ["note", "leader_note"].contains(&of) && changes.get("text").is_some_and(blank) {
            refuse!("A note cannot be left without text; delete it with delete_item instead.");
        }
        if changes.get("letter").is_some_and(blank) {
            refuse!("A datum needs its letter.");
        }
        if set("count").is_some_and(|c| !plain_number(c).is_some_and(|c| c >= 1.0)) {
            refuse!("count must be 1 or more.");
        }
        if set("decimals").is_some_and(|d| !plain_number(d).is_some_and(|d| (0.0..=6.0).contains(&d))) {
            refuse!("decimals runs from 0 to 6.");
        }
        for key in ["height", "length", "radius", "size"] {
            if set(key).and_then(plain_number).is_some_and(|n| n <= 0.0) {
                refuse!("{key} must be greater than zero.");
            }
        }
        if set("machining").is_some_and(|m| !["any", "required", "prohibited"].contains(&text(m).as_str())) {
            refuse!("machining is 'any', 'required' (material removal required) or 'prohibited'.");
        }
        Ok(())
    }

    /// Moves an item by what moves its kind: a side and an offset, a leader's angle and length, or a place on the sheet.
    pub fn move_item(&mut self, id: &str, to: &Move, sheet: Option<&str>) -> Result<Map> {
        let sheet = self.sheet_of(id, sheet)?;
        let layout = self.layout(Some(&sheet))?;
        let placed = layout.find(id);
        let item = self.item(&sheet, id)?;
        let of = kind(item).to_owned();
        let of = of.as_str();
        let mut changes = Map::new();
        let mut put = |key: &str, value: Value| changes.insert(key.into(), value);
        if to.auto {
            for key in ["side", "offset", "text_shift", "angle", "length", "along"].into_iter().filter(|k| item.contains_key(*k)) {
                put(key, Value::Null);
            }
            if changes.is_empty() {
                return self.describe_item(&sheet, id);
            }
        } else if ["linear", "ordinate"].contains(&of) {
            if let Some(side) = to.side {
                put("side", json!(side));
                if to.offset.is_none() {
                    put("offset", Value::Null);
                }
            }
            if let Some(offset) = to.offset {
                if offset < 0.0 {
                    refuse!("offset is the distance from the view outline to the dimension line and cannot be negative.");
                }
                if to.side.is_none() {
                    let current = item.get("side").filter(|s| truthy(s)).or_else(|| placed?.info.get("side")).filter(|s| !s.is_null());
                    let Some(side) = current else { refuse!("Give a side together with the offset.") };
                    put("side", side.clone());
                }
                put("offset", json!(offset));
            }
            if let Some(shift) = to.text_shift {
                put("text_shift", json!(shift));
            }
            if changes.is_empty() {
                refuse!("For a linear dimension give side ('top', 'bottom', 'left', 'right'), offset (mm from the outline) or text_shift (mm along the line).");
            }
        } else if ON_LEADER.contains(&of) && (to.angle.is_some() || to.length.is_some() || to.through && of == "radius") {
            // (through alone: the arrow stays where it touches the arc and the leader keeps its length)
            let nothing = Map::new();
            let info = placed.map_or(&nothing, |p| &p.info);
            let now = |given: Option<f64>, key: &str, usual: f64| match (given, info.get(key)) {
                (Some(given), _) => Ok(given),
                (None, Some(now)) => float(now),
                (None, None) => Ok(usual),
            };
            let through = to.through && of == "radius";
            // The leader comes from the open side of the arc, through its centre, to the arc: the way to letter the
            // radius of an inside corner clear of the part. The angle given is where the text stands.
            let angle = match to.angle {
                Some(angle) if through => modulo(angle + 180.0, 360.0),
                given => now(given, "angle", 45.0)?,
            };
            let length = now(to.length, "length", 12.0)?;
            if length <= 0.0 {
                refuse!("length must be greater than zero.");
            }
            put("angle", json!(angle));
            put("length", json!(length));
            if through {
                put("variant", json!("through"));
            } else if let Some(variant) = info.get("variant") {
                put("variant", variant.clone());
            }
        } else if ["note", "gdt", "table"].contains(&of) && (to.x.is_some() || to.y.is_some()) {
            if of == "gdt" && !item.contains_key("x") {
                let place = match item.get("on").filter(|on| truthy(on)) {
                    Some(on) => format!("sits under {} and moves with it", text(on)),
                    None => "is on a leader: move it with angle (degrees) and length (mm)".into(),
                };
                refuse!("The frame {id} {place}; x and y only move a frame that was placed freely on the sheet.");
            }
            for (key, value) in [("x", to.x), ("y", to.y)] {
                if let Some(value) = value {
                    put(key, json!(value));
                }
            }
            if let Some(item) = self.item_mut(&sheet, id) {
                item.shift_remove("auto"); // a person has put it there
            }
        } else if let Some(length) = to.length.filter(|_| of == "angular") {
            put("radius", json!(length));
        } else {
            let hint = match of {
                "note" => "x and y (sheet mm)",
                "angular" => "length (the arc radius in mm)",
                "datum" => "nothing: delete it and add it on another edge",
                "centermark" | "centerline" => "nothing: it follows its feature",
                _ => "angle (degrees) and length (mm) of its leader",
            };
            refuse!("A {of} is moved with {hint}.");
        }
        let done = self.edit_item(id, &changes, Some(&sheet))?;
        if let Some(angle) = to.angle.filter(|_| ["radius", "diameter"].contains(&of)) {
            self.must_touch_its_arc(&sheet, id, angle)?;
        }
        Ok(done)
    }

    /// A radius or diameter leader must land on the real arc: an angle that takes the arrow off it is refused.
    fn must_touch_its_arc(&mut self, sheet: &str, id: &str, angle: f64) -> Result<()> {
        let layout = self.layout(Some(sheet))?;
        let Some(placed) = layout.find(id) else { return Ok(()) };
        if !leader_off_arc(placed)? {
            return Ok(());
        }
        let span = match arc_of(placed)? {
            Some((a0, a1, false)) => format!(" The arc runs from {:.0}° to {:.0}° (counter-clockwise from the sheet's +X).", modulo(a0, 360.0), modulo(a1, 360.0)),
            _ => String::new(),
        };
        self.rollback()?;
        self.changed();
        refuse!(
            "At {}° the arrow of {id} would not touch its arc.{span} Give an angle inside the arc; for an inside corner, through=true brings the leader from the open side through the centre to the arc.",
            short(angle)
        );
    }

    /// Takes an item off its sheet, with the frames and datums that hang on it and the tags that belong to a table.
    pub fn delete_item(&mut self, id: &str, sheet: Option<&str>) -> Result<Vec<String>> {
        let sheet = self.sheet_of(id, sheet)?;
        let is_live = live(self.item(&sheet, id)?).is_some();
        self.snapshot();
        let mut gone = BTreeSet::from([id.to_owned()]);
        let items = &mut self.drawing.sheet_mut(Some(&sheet))?.items;
        gone.extend(items.iter().filter(|i| word(i, "on") == id || is_live && owned(i, id)).map(|i| word(i, "id").to_owned()));
        items.retain(|i| !gone.contains(word(i, "id")));
        self.changed();
        Ok(gone.into_iter().collect())
    }
}

/// Where the arc of a radius or diameter runs, and whether it is a whole circle.
fn arc_of(placed: &Placed) -> Result<Option<(f64, f64, bool)>> {
    let Some(Value::Array(sweep)) = placed.info.get("sweep") else { return Ok(None) };
    let [a0, a1, full] = sweep.as_slice() else { return Ok(None) };
    Ok(Some((float(a0)?, float(a1)?, truthy(full))))
}

/// The arrow of a radius or diameter does not touch the arc it dimensions. The drawing check asks the same.
pub fn leader_off_arc(placed: &Placed) -> Result<bool> {
    let leader = placed.lines.iter().find(|(_, role)| *role == Role::Leader).map(|(line, _)| line).filter(|line| line.len() >= 3);
    let center = placed.info.get("center").and_then(Value::as_array);
    let (Some(leader), Some([x, y]), Some((a0, a1, full))) = (leader, center.map(Vec::as_slice), arc_of(placed)?) else { return Ok(false) };
    let (tip, center) = (leader[0], [float(x)?, float(y)?]);
    let off = (g::dist(tip, center) - number(&placed.info, "radius")?).abs() > 0.06;
    Ok(off || !full && !g::angle_in_sweep(g::angle_deg(g::sub(tip, center)), a0, a1, -0.5))
}
