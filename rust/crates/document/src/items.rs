//! What every item goes through: the options all of them take, being put on the sheet, and being described.

use dimension_sheet::style::{Units, check_tolerance};
use dimension_sheet::value::{float, float_repr, g, text, truthy};
use dimension_geom::num::round_nd;
use serde_json::{Value, json};

use crate::values::{corners, is_set, kind, map, number, word};
use crate::{DraftError, Document, Map, Result, refuse};

/// The text and tolerance options of a dimension or callout. What is left out is as the model and the style say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wording {
    /// As `check_tolerance` takes it: a type with its values.
    pub tolerance: Option<Map>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    /// Takes the place of the value; `<>` stands for it.
    pub text: Option<String>,
    pub decimals: Option<i64>,
    /// How many times the feature occurs.
    pub count: Option<i64>,
    /// Entries of one kind of item only. What is empty, zero or false is left out.
    pub extra: Map,
}

impl Wording {
    pub(crate) fn has(&self, key: &str) -> bool {
        is_set(&self.extra, key)
    }

    pub(crate) fn symbol(&self) -> String {
        self.extra.get("symbol").filter(|s| truthy(s)).map(text).unwrap_or_default()
    }
}

/// The entries of a placed item's record that are of use to whoever asks about it.
const TOLD: [&str; 8] = ["side", "offset", "level", "angle", "length", "text_inside", "arrows_flipped", "values"];

impl Document {
    /// Writes the common options into an item.
    pub(crate) fn word_item(&self, item: &mut Map, wording: &Wording) -> Result<()> {
        for (key, value) in &wording.extra {
            let empty = value.is_null() || *value == json!("") || matches!(value, Value::Bool(_) | Value::Number(_)) && !truthy(value);
            if !empty {
                item.insert(key.clone(), value.clone());
            }
        }
        let tolerance = check_tolerance(wording.tolerance.as_ref(), &self.kit.resources.fits)?;
        if let Some(tolerance) = tolerance {
            if word(&tolerance, "type") == "fit" && ["angular", "arc_length", "chamfer"].contains(&kind(item)) {
                refuse!("A fit class (H7, g6) belongs to a diameter or a width, not to an angle or an arc: give the tolerance as symmetric, deviation or limits.");
            }
            item.insert("tolerance".into(), Value::Object(tolerance));
        }
        for (key, value) in [("prefix", &wording.prefix), ("suffix", &wording.suffix), ("text", &wording.text)] {
            if let Some(value) = value.as_ref().filter(|v| !v.is_empty()) {
                item.insert(key.into(), json!(value));
            }
        }
        if let Some(decimals) = wording.decimals {
            if !(0..=6).contains(&decimals) {
                refuse!("decimals must be between 0 and 6.");
            }
            item.insert("decimals".into(), json!(decimals));
        }
        if let Some(count) = wording.count.filter(|c| *c != 0) {
            item.insert("count".into(), json!(count));
        }
        Ok(())
    }

    /// Puts an item on a sheet, as one undo step, and says how it came out.
    pub(crate) fn add_item(&mut self, sheet: &str, prefix: &str, item: Map) -> Result<Map> {
        self.snapshot();
        let id = self.put(sheet, prefix, item)?;
        self.changed();
        Ok(self.confirm(sheet, &[id])?.swap_remove(0))
    }

    /// Gives an item an id and adds it to the sheet.
    pub(crate) fn put(&mut self, sheet: &str, prefix: &str, mut item: Map) -> Result<String> {
        let id = self.drawing.next_id(prefix);
        item.insert("id".into(), json!(id));
        self.drawing.sheet_mut(Some(sheet))?.items.push(item);
        Ok(id)
    }

    /// Makes sure new or edited items can be drawn; undoes the change if not.
    pub(crate) fn confirm(&mut self, sheet: &str, ids: &[String]) -> Result<Vec<Map>> {
        let layout = match self.layout(Some(sheet)) {
            Ok(layout) => layout,
            Err(e) => return Err(self.undone(format!("The change could not be drawn: {e}"))),
        };
        if let Some(bad) = layout.problems.iter().find(|p| ids.contains(&p.id)) {
            return Err(self.undone(bad.message.replace(" is not drawn:", " cannot be made:")));
        }
        ids.iter().map(|id| self.describe_item(sheet, id)).collect()
    }

    /// An item as it came out on the sheet: its text, value and box, and a warning where something looks wrong.
    pub fn describe_item(&mut self, sheet: &str, id: &str) -> Result<Map> {
        let layout = self.layout(Some(sheet))?;
        let nothing = Map::new();
        let item = self.drawing.sheet(Some(sheet))?.item(id).unwrap_or(&nothing);
        let mut out = map! {"id": id, "type": item.get("type"), "view": item.get("view")};
        if let Some(placed) = layout.find(id) {
            let mut put = |key: &str, value: Value| out.insert(key.into(), value);
            // The framed modifiers, by name.
            put("text", json!(placed.text().replace('\u{e001}', "ST").replace('\u{e002}', "CF")));
            let angular = kind(item) == "angular";
            if let Some(value) = placed.value.filter(|_| !angular)
                && let Some(Value::Object(limits)) = item.get("tolerance")
                && word(limits, "type") == "limits"
                && let (Ok(a), Ok(b)) = (number(limits, "low"), number(limits, "high"))
            {
                let k = if self.drawing.style.units == Units::Inch { 25.4 } else { 1.0 };
                let (low, high) = if b < a { (b * k, a * k) } else { (a * k, b * k) };
                if !(low - 1e-6..=high + 1e-6).contains(&value) {
                    let (from, to) = (text(&limits["low"]), text(&limits["high"]));
                    put("warning", json!(format!("The model measures {} here, outside the limits {from} to {to}: check the limits or the feature picked.", g(value / k))));
                }
            }
            if let Some(radius) = placed.info.get("radius").filter(|r| angular && !r.is_null()) {
                put("radius", json!(round_nd(float(radius)?, 2)));
            }
            if let Some(value) = placed.value {
                put("value_mm", json!(round_nd(value, 4)));
            }
            if let Some(bounds) = placed.bounds() {
                put("box", corners(bounds, 1));
            }
            for (key, value) in placed.info.iter().filter(|(k, _)| TOLD.contains(&k.as_str())) {
                put(key, value.clone());
            }
        }
        if is_set(item, "lost") {
            out.insert("lost".into(), item.get("lost_reason").cloned().unwrap_or(json!(true)));
        }
        Ok(out)
    }
}

/// How a dimension runs, as it is stored: `h`, `v`, `aligned`, `perp` or an angle in degrees.
pub(crate) fn direction(given: &str) -> Result<String> {
    let key = given.to_lowercase();
    Ok(match key.as_str() {
        "h" | "horizontal" => "h".into(),
        "v" | "vertical" => "v".into(),
        "aligned" | "a" => "aligned".into(),
        "perpendicular" | "perp" => "perp".into(),
        _ => match float(&json!(key)) {
            Ok(angle) => float_repr(angle),
            Err(_) => refuse!("direction must be 'horizontal', 'vertical', 'aligned', or an angle in degrees."),
        },
    })
}

/// The side of the view a dimension was asked to stand on; None leaves it to the program.
pub(crate) fn side(given: Option<&str>, direction: &str) -> Result<Option<String>> {
    let Some(given) = given.filter(|s| !["", "auto"].contains(s)) else { return Ok(None) };
    let side = given.to_lowercase();
    let among = |allowed: [&str; 2]| allowed.contains(&side.as_str());
    match direction {
        "h" if !among(["top", "bottom"]) => refuse!("A horizontal dimension goes on the 'top' or 'bottom' side of the view (or leave side out)."),
        "v" if !among(["left", "right"]) => refuse!("A vertical dimension goes on the 'left' or 'right' side of the view (or leave side out)."),
        "h" | "v" => {}
        _ if !among(["plus", "minus"]) => refuse!("An aligned dimension takes side 'plus' or 'minus' (either side of its own line), or leave side out."),
        _ => {}
    }
    Ok(Some(side))
}

/// Python's `int(text)` refuses in these words.
pub(crate) fn whole(value: &Value) -> Result<i64> {
    use dimension_sheet::value::{Fault, int};
    int(value).map_err(|fault| match fault {
        Fault::NotANumber(bad) => DraftError(format!("invalid literal for int() with base 10: {bad}")),
        other => other.into(),
    })
}
