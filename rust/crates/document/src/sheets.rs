//! Sheets, revisions, and the drawing's standard and units.

use dimension_sheet::drawing::Sheet;
use dimension_sheet::sheets::{ANSI_PORTRAIT, ISO_PORTRAIT, SheetSpec};
use dimension_sheet::style::{convert_tolerance, make_style};
use dimension_sheet::value::{float, quoted, text, truthy};
use serde_json::{Value, json};

use crate::marks;
use crate::values::{kind, map, word};
use crate::{Document, Map, Result, refuse};

/// A size of paper as it was asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Paper {
    pub size: String,
    pub orientation: String,
    /// Of a custom sheet; null otherwise.
    pub width_mm: Value,
    pub height_mm: Value,
}

impl Default for Paper {
    fn default() -> Self {
        Paper::new("A3")
    }
}

impl Paper {
    /// Lying on its side, as most drawings are.
    pub fn new(size: &str) -> Paper {
        Paper { size: size.into(), orientation: "landscape".into(), width_mm: Value::Null, height_mm: Value::Null }
    }

    pub fn spec(&self) -> Result<SheetSpec> {
        let name = self.size.to_uppercase().replace("ANSI", "").replace("ISO", "");
        let name = name.trim();
        let listed = |sizes: &[(&str, f64, f64)]| sizes.iter().any(|(size, ..)| *size == name);
        let (wide, high) = (truthy(&self.width_mm), truthy(&self.height_mm));
        let spec = if name == "CUSTOM" || wide && high {
            if !wide || !high {
                refuse!("A custom sheet needs width_mm and height_mm.");
            }
            let (Ok(w), Ok(h)) = (float(&self.width_mm), float(&self.height_mm)) else { refuse!("width_mm and height_mm must be numbers.") };
            if ![w, h].iter().all(|side| (50.0..=5000.0).contains(side)) {
                refuse!("A custom sheet is from 50 to 5000 mm on each side.");
            }
            SheetSpec::custom("CUSTOM", &self.orientation, w, h)
        } else if listed(&ISO_PORTRAIT) {
            SheetSpec::new("ISO", name, &self.orientation)
        } else if listed(&ANSI_PORTRAIT) {
            SheetSpec::new("ANSI", name, &self.orientation)
        } else {
            refuse!(
                "Unknown sheet size {}. Use A4, A3, A2, A1, A0 (ISO), A, B, C, D, E (ANSI), or CUSTOM with width_mm and height_mm. Note: plain 'A' is ANSI letter size; ISO sizes are A4 to A0.",
                quoted(&self.size)
            );
        };
        if !["landscape", "portrait"].contains(&self.orientation.as_str()) {
            refuse!("Orientation must be landscape or portrait.");
        }
        Ok(spec)
    }
}

/// A line of the revision table.
#[derive(Debug, Clone, Default)]
pub struct Revision<'a> {
    pub rev: &'a str,
    pub description: &'a str,
    pub date: &'a str,
    pub by: &'a str,
}

fn rev_of(revision: &Map) -> String {
    revision.get("rev").map_or("None".into(), text)
}

impl Document {
    pub fn add_sheet(&mut self, paper: &Paper) -> Result<String> {
        let spec = paper.spec()?;
        self.snapshot();
        let id = self.drawing.next_id("S");
        self.drawing.sheets.push(Sheet::new(&id, spec));
        self.changed();
        Ok(id)
    }

    /// Another paper for a sheet. What is on it stays where it is.
    pub fn set_sheet(&mut self, sheet: Option<&str>, paper: &Paper) -> Result<()> {
        let id = self.drawing.sheet(sheet)?.id.clone();
        let spec = paper.spec()?;
        self.snapshot();
        self.drawing.sheet_mut(Some(&id))?.spec = spec;
        self.changed();
        Ok(())
    }

    pub fn delete_sheet(&mut self, sheet: &str) -> Result<()> {
        let id = self.drawing.sheet(Some(sheet))?.id.clone();
        if self.drawing.sheets.len() == 1 {
            refuse!("A drawing keeps at least one sheet.");
        }
        self.snapshot();
        self.drawing.sheets.retain(|s| s.id != id);
        // The review marks on it go with it.
        let (gone, kept): (Vec<Map>, _) = std::mem::take(&mut self.drawing.markups).into_iter().partition(|m| word(m, "sheet") == id);
        self.drawing.markups = kept;
        self.dropped_marks.extend(gone.iter().map(marks::number));
        self.changed();
        Ok(())
    }

    pub fn add_revision(&mut self, revision: &Revision) -> Result<()> {
        if revision.rev.trim().is_empty() {
            refuse!("Give the revision letter or number, for example 'B'.");
        }
        if self.drawing.revisions.iter().any(|r| rev_of(r) == revision.rev) {
            refuse!("Revision {} is already in the table. Use another letter, or remove_revision first.", revision.rev);
        }
        self.snapshot();
        self.drawing.revisions.push(map! {"rev": revision.rev, "description": revision.description, "date": revision.date, "by": revision.by});
        self.changed();
        self.settle_notes()
    }

    pub fn remove_revision(&mut self, rev: &str) -> Result<()> {
        let have: Vec<String> = self.drawing.revisions.iter().map(rev_of).collect();
        if !have.iter().any(|r| r == rev) {
            refuse!("There is no revision {}. Revisions: {}.", quoted(rev), if have.is_empty() { "none".into() } else { have.join(", ") });
        }
        self.snapshot();
        self.drawing.revisions.retain(|r| rev_of(r) != rev);
        self.changed();
        Ok(())
    }

    /// Another standard or unit, and any single setting of the style. Returns the style as it is then.
    pub fn set_style(&mut self, standard: Option<&str>, units: Option<&str>, settings: &Map) -> Result<Map> {
        /// How numbers are written goes with the unit.
        const OF_THE_UNIT: [&str; 6] = ["fallback_decimals", "trailing_zeros", "leading_zero", "decimals", "dual_decimals", "fraction"];
        let now = self.drawing.style.clone();
        let (standard, units) = (standard.filter(|s| !s.is_empty()), units.filter(|u| !u.is_empty()));
        let keep = |but: &[&str]| {
            let mut kept: Map = now.to_map().into_iter().filter(|(k, _)| k != "standard" && k != "units" && !but.contains(&k.as_str())).collect();
            kept.extend(settings.clone());
            kept
        };
        let style = if let Some(standard) = standard.filter(|s| s.to_uppercase() != now.standard.word()) {
            // A different standard starts from that standard's own values.
            make_style(standard, units.unwrap_or(now.units.word()), settings)?
        } else if let Some(units) = units
            && make_style(now.standard.word(), units, &Map::new())?.units != now.units
        {
            // Only the unit changes: every setting the user made is kept, with the new unit's way of writing numbers.
            make_style(now.standard.word(), units, &keep(&OF_THE_UNIT))?
        } else {
            make_style(now.standard.word(), now.units.word(), &keep(&[]))?
        };
        self.snapshot();
        if style.units != now.units {
            // Tolerances are typed in the drawing's unit: they are carried over, so ±.005 in becomes ±0.13 mm and not
            // ±0.005 mm.
            for item in self.drawing.sheets.iter_mut().flat_map(|s| &mut s.items).filter(|i| kind(i) != "angular") {
                if let Some(Value::Object(tolerance)) = item.get("tolerance") {
                    let tolerance = json!(convert_tolerance(tolerance, style.units)?);
                    item.insert("tolerance".into(), tolerance);
                }
            }
        }
        let told = style.to_map();
        self.drawing.style = style;
        self.changed();
        self.refresh_tables()?;
        Ok(told)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paper_sizes() {
        assert_eq!(Paper::new("iso a3").spec().unwrap().size_mm().unwrap(), (420.0, 297.0));
        assert_eq!(Paper::new("ANSI B").spec().unwrap().size_mm().unwrap(), (431.8, 279.4));
        let own = |w: Value, h: Value| Paper { width_mm: w, height_mm: h, ..Paper::new("custom") }.spec().map_err(|e| e.0);
        assert_eq!(own(json!(500), json!("300")).unwrap().size_mm().unwrap(), (500.0, 300.0));
        assert_eq!(own(json!(500), Value::Null).unwrap_err(), "A custom sheet needs width_mm and height_mm.");
        assert_eq!(own(json!("wide"), json!(300)).unwrap_err(), "width_mm and height_mm must be numbers.");
        assert_eq!(own(json!(20), json!(300)).unwrap_err(), "A custom sheet is from 50 to 5000 mm on each side.");
        assert!(Paper::new("A7").spec().unwrap_err().0.starts_with("Unknown sheet size 'A7'."));
        assert_eq!(Paper { orientation: "tilted".into(), ..Paper::new("A4") }.spec().unwrap_err().0, "Orientation must be landscape or portrait.");
    }
}
