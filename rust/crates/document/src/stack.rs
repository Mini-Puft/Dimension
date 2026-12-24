//! Adding up a chain of dimensions with their tolerances.

use dimension_geom::num::round_nd;
use dimension_sheet::style::Units;
use serde_json::{Value, json};

use crate::values::{kind, map, number, word};
use crate::{Document, Map, Result, refuse};

impl Document {
    /// Nominal, worst case and statistical (root sum square) size of a chain. A minus sign before a dimension's id: it
    /// runs the other way. `general` is the general tolerance, plus and minus, in drawing units.
    pub fn tolerance_stack(&mut self, dimensions: &[String], general: Option<f64>) -> Result<Map> {
        if dimensions.is_empty() {
            refuse!("Give the dimensions of the chain, for example ['d1', 'd2', '-d3'] (a minus sign for one that runs the other way).");
        }
        let unit = if self.drawing.style.units == Units::Inch { 25.4 } else { 1.0 };
        let (mut rows, mut nominal, mut worst, mut squares) = (vec![], 0.0, 0.0, 0.0);
        for entry in dimensions {
            let entry = entry.trim();
            let sign = if entry.starts_with('-') { -1.0 } else { 1.0 };
            let id = entry.trim_start_matches(['+', '-']);
            let (sheet, item) = self.drawing.find_item(id)?;
            let (sheet, item) = (sheet.id.clone(), item.clone());
            let layout = self.layout(Some(&sheet))?;
            let Some(value) = layout.find(id).and_then(|p| p.value).filter(|_| ["linear", "diameter", "radius"].contains(&kind(&item))) else {
                refuse!("{id} is not a length dimension that is drawn.");
            };
            let nothing = Map::new();
            let tolerance = item.get("tolerance").and_then(Value::as_object).unwrap_or(&nothing);
            let given = |key: &str| number(tolerance, key).map(|n| n * unit);
            let (up, low) = match word(tolerance, "type") {
                "symmetric" => (given("value")?, -given("value")?),
                "deviation" => (given("upper")?, given("lower")?),
                "limits" => (given("high")? - value, given("low")? - value),
                "fit" => self.kit.resources.fits.deviations(value, word(tolerance, "fit"))?,
                "basic" | "reference" => (0.0, 0.0),
                _ => match general {
                    Some(general) => (general.abs() * unit, -general.abs() * unit),
                    None => refuse!("{id} has no tolerance of its own. Give general (the general tolerance, plus and minus, in drawing units) or set_tolerance on it."),
                },
            };
            let (up, low) = if up < low { (low, up) } else { (up, low) };
            let half = (up - low) / 2.0;
            nominal += sign * (value + (up + low) / 2.0);
            worst += half;
            squares += half * half;
            rows.push(map! {"id": id, "direction": if sign > 0.0 { "+" } else { "-" }, "value_mm": round_nd(value, 4), "upper_mm": round_nd(up, 4), "lower_mm": round_nd(low, 4)});
        }
        let spread = |by: f64| json!({"plus_minus_mm": round_nd(by, 4), "max_mm": round_nd(nominal + by, 4), "min_mm": round_nd(nominal - by, 4)});
        Ok(map! {
            "dimensions": rows,
            "mean_mm": round_nd(nominal, 4),
            "worst_case": spread(worst),
            "statistical_rss": spread(f64::powf(squares, 0.5)),
            "note": "Worst case adds every tolerance. Root sum square assumes independent, centred, normally distributed sizes; use it only where the parts are made under statistical process control (ASME Y14.5, 5.18). One dimension measured directly is always tighter than a chain."
        })
    }
}
