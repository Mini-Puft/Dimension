//! Symbols that stand on a view without a value: symmetry, axes, levels, chain lines, datum targets.

use dimension_geom::num::round_nd;
use dimension_geom::vec::{cross, mul, norm};
use serde_json::{Value, json};

use crate::signature::{rounded3, vector};
use crate::values::map;
use crate::{DraftError, Document, Map, Result, refuse};

/// The parts of an axis symbol that need not be given.
#[derive(Debug, Clone, Default)]
pub struct AxisSymbol<'a> {
    /// Names of the three axes in model X, Y, Z order.
    pub labels: Vec<String>,
    pub length: Option<f64>,
    /// Model directions, for a datum reference frame that is not lined up with the model's own axes.
    pub x_axis: Option<&'a Value>,
    pub y_axis: Option<&'a Value>,
}

/// How a datum target is marked.
#[derive(Debug, Clone, Copy)]
pub struct DatumTarget<'a> {
    /// The datum letter and a number: `A1`.
    pub label: &'a str,
    /// point, line or area
    pub form: &'a str,
    /// Of an area, as it is written: `⌀6`.
    pub size: Option<&'a str>,
    /// The other end of a line.
    pub to: Option<&'a Value>,
    pub movable: bool,
}

impl Document {
    /// The marks of a line of symmetry: through the middle of the view, or through a feature.
    pub fn add_symmetry_marks(&mut self, view_id: &str, axis: &str, through: Option<&Value>) -> Result<Map> {
        if !["vertical", "horizontal"].contains(&axis) {
            refuse!("axis is 'vertical' or 'horizontal': the direction of the line of symmetry in the view.");
        }
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let mut item = map! {"type": "symmetry", "view": view_id, "axis": axis};
        if let Some(through) = through {
            let view = self.view(view_id)?;
            item.insert("through".into(), json!(self.parse_anchor(&view, through)?));
        }
        self.add_item(&sheet, "y", item)
    }

    /// The three axes of the model, or of a datum reference frame, drawn at a place on the view.
    pub fn add_axis_symbol(&mut self, view_id: &str, at: &Value, symbol: &AxisSymbol) -> Result<Map> {
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let mut item = map! {"type": "drf", "view": view_id, "at": self.parse_anchor(&view, at)?};
        if symbol.x_axis.is_some() || symbol.y_axis.is_some() {
            let three = |axis: Option<&Value>| axis.filter(|a| a.as_array().is_some_and(|a| a.len() == 3)).cloned();
            let (Some(x), Some(y)) = (three(symbol.x_axis), three(symbol.y_axis)) else {
                refuse!("Give both x_axis and y_axis as model directions [x, y, z]; Z follows from them.");
            };
            let (x, y) = (vector(&x)?, vector(&y)?);
            if norm(x) < 1e-9 || norm(cross(x, y)) < 1e-9 {
                refuse!("x_axis and y_axis must be two different directions.");
            }
            let x = mul(x, 1.0 / norm(x));
            let z = cross(x, y);
            let z = mul(z, 1.0 / norm(z));
            item.insert("axes".into(), json!([x, cross(z, x), z].map(|axis| rounded3(axis, 6))));
        }
        if !symbol.labels.is_empty() {
            if symbol.labels.len() != 3 {
                refuse!("labels are the three axis names in model X, Y, Z order, for example ['X', 'Y', 'Z'].");
            }
            item.insert("labels".into(), json!(symbol.labels));
        }
        if let Some(length) = symbol.length.filter(|l| *l != 0.0) {
            item.insert("length".into(), json!(length));
        }
        self.add_item(&sheet, "y", item)
    }

    /// A level: the height above a zero, on a side view, or as text on a view from above.
    pub fn add_level(&mut self, view_id: &str, target: &Value, words: Option<&str>, zero: Option<&Value>, form: &str) -> Result<Map> {
        if !["elevation", "plan"].contains(&form) {
            refuse!("form is 'elevation' (on a side view or section) or 'plan' (on a view from above; give the level as text).");
        }
        let words = words.filter(|w| !w.is_empty());
        if form == "plan" && words.is_none() {
            refuse!("On a plan view the height cannot be read from the view: give the level as text.");
        }
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let mut item = map! {"type": "level", "view": view_id, "target": self.parse_anchor(&view, target)?};
        if let Some(words) = words {
            item.insert("text".into(), json!(words));
        }
        if let Some(zero) = zero {
            item.insert("zero".into(), json!(self.parse_anchor(&view, zero)?));
        }
        if form == "plan" {
            item.insert("form".into(), json!("plan"));
        }
        self.add_item(&sheet, "y", item)
    }

    /// The projected tolerance zone of a hole, shown beside the view: a chain line of its height and the height itself.
    pub fn add_projected_zone(&mut self, view_id: &str, start: &Value, height: f64, direction: &str) -> Result<Vec<Map>> {
        let way = match direction {
            "up" => [0.0, 1.0],
            "down" => [0.0, -1.0],
            "left" => [-1.0, 0.0],
            "right" => [1.0, 0.0],
            _ => refuse!("direction is 'up', 'down', 'left' or 'right': the way the zone projects from the surface in this view."),
        };
        if height <= 0.0 {
            refuse!("height is the projected height in model mm.");
        }
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let a = self.parse_anchor(&view, start)?;
        let p = view.from_sheet(view.layout().anchor(&view, &a, None)?);
        let end = map! {"xy": [round_nd(p[0] + way[0] * height, 4), round_nd(p[1] + way[1] * height, 4)]};
        self.snapshot();
        let ids = [self.drawing.next_id("k"), self.drawing.next_id("d")];
        self.drawing.sheet_mut(Some(&sheet))?.items.extend([
            map! {"id": ids[0], "type": "chain_line", "view": view_id, "a": a, "b": end, "offset": 0.0},
            map! {"id": ids[1], "type": "linear", "view": view_id, "a": a, "b": end, "dir": if way[0] == 0.0 { "v" } else { "h" }, "prefix": "Ⓟ "},
        ]);
        self.changed();
        self.confirm(&sheet, &ids)
    }

    /// A thick chain line beside an edge: a surface that is treated, or the reach of a requirement.
    pub fn add_chain_line(&mut self, view_id: &str, a: &Value, b: &Value, offset: f64) -> Result<Map> {
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let item = map! {"type": "chain_line", "view": view_id, "a": self.parse_anchor(&view, a)?, "b": self.parse_anchor(&view, b)?, "offset": offset};
        self.add_item(&sheet, "k", item)
    }

    /// A datum target: a point, a line or an area of a surface that a datum is taken from.
    pub fn add_datum_target(&mut self, view_id: &str, target: &Value, mark: &DatumTarget) -> Result<Map> {
        let DatumTarget { form, size, to, movable, .. } = *mark;
        let label = mark.label.to_uppercase();
        let label = label.trim();
        let digits = label.trim_start_matches(|c: char| c.is_ascii_uppercase() && !"IOQ".contains(c));
        let starts_well = label.chars().next().is_some_and(char::is_alphabetic) && label.chars().count() >= 2;
        if !starts_well || digits.is_empty() || !digits.chars().all(char::is_numeric) {
            return Err(DraftError::new("A datum target label is the datum letter and a number, such as A1, A2, B1."));
        }
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let mut item = map! {"type": "datum_target", "view": view_id, "target": self.parse_anchor(&view, target)?, "label": label, "end": "dot"};
        let size = size.filter(|s| !s.is_empty());
        if let Some(size) = size {
            item.insert("size".into(), json!(size));
        }
        match form {
            "point" => {}
            "line" => {
                let Some(to) = to else { refuse!("A datum target line needs 'to': the other end of the line.") };
                item.insert("to".into(), json!(self.parse_anchor(&view, to)?));
            }
            "area" if size.is_none() => refuse!("A datum target area needs its size, for example size='⌀6'."),
            "area" => {}
            _ => refuse!("form is 'point', 'line' (give 'to' for its other end) or 'area' (give its size, for example '⌀6')."),
        }
        if form != "point" {
            item.insert("form".into(), json!(form));
        }
        if movable {
            item.insert("movable".into(), json!(true));
        }
        self.add_item(&sheet, "g", item)
    }
}
