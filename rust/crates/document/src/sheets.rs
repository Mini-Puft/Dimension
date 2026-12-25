//! Sheets, revisions, and the drawing's standard and units.

use dimension_place::SCALES;
use dimension_geom::geom2d as g;
use dimension_geom::num::round_nd;
use dimension_sheet::drawing::{Sheet, View};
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

    /// One more sheet on the same paper as this one.
    pub fn add_sheet_like(&mut self, sheet: &str) -> Result<String> {
        let spec = self.drawing.sheet(Some(sheet))?.spec.clone();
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

    /// Draws the views of a sheet at the next smaller standard scale; details keep theirs. Gives the new scale, or none when
    /// there is no smaller one. The paper is the person's choice and stays.
    pub fn smaller_scale(&mut self, sheet: &str) -> Result<Option<f64>> {
        let views = &self.drawing.sheet(Some(sheet))?.views;
        let main = views.iter().filter(|v| v.kind == "standard").map(|v| v.scale).fold(0.0, f64::max);
        // Views drawn larger than the main one come down to its scale first.
        let first = views.iter().find(|v| v.kind == "standard" || v.kind == "section").map_or(main, |v| v.scale);
        if views.iter().any(|v| v.kind != "detail" && v.scale > first + 1e-9) {
            self.snapshot();
            for linked in self.linked(sheet)? {
                self.scale_views(&linked, first)?;
            }
            self.changed();
            self.seat_again(sheet)?;
            self.refresh_tables()?;
            self.settle_notes()?;
            return Ok(Some(first));
        }
        let main = if main > 0.0 { main } else { views.iter().filter(|v| v.kind != "detail").map(|v| v.scale).fold(0.0, f64::max) };
        let Some(next) = SCALES.into_iter().find(|s| *s < main - 1e-9) else { return Ok(None) };
        self.snapshot();
        // Views drawn smaller than the main one already keep their scale until it has come down to them.
        for linked in self.linked(sheet)? {
            self.scale_views(&linked, next)?;
        }
        self.changed();
        self.seat_again(sheet)?;
        self.refresh_tables()?;
        self.settle_notes()?;
        Ok(Some(next))
    }

    /// A repeated view that found no room at the larger scale and stands on another view: at the smaller one it is put
    /// where it belongs.
    fn seat_again(&mut self, sheet: &str) -> Result<()> {
        let layout = self.layout(Some(sheet))?;
        let box_of = |id: &str| layout.views.get(id).map(dimension_place::ViewRT::bbox);
        let stands_on = |id: &str| layout.views.values().filter(|o| o.id != id).any(|o| box_of(id).is_some_and(|b| g::box_overlap(b, o.bbox(), 4.0) || !g::box_inside(b, layout.border, 8.0)));
        let badly: Vec<String> = self.drawing.sheet(Some(sheet))?.views.iter().filter(|v| v.repeats.is_some() && stands_on(&v.id)).map(|v| v.id.clone()).collect();
        for id in badly {
            self.seat_repeated(&id)?;
            self.changed();
        }
        Ok(())
    }

    /// This sheet, and those that share a view with it: one of them repeats a view of the other. They are scaled together.
    pub fn linked(&self, sheet: &str) -> Result<Vec<String>> {
        let mut found = vec![self.drawing.sheet(Some(sheet))?.id.clone()];
        let mut at = 0;
        while at < found.len() {
            for view in &self.drawing.sheet(Some(&found[at]))?.views {
                for twin in self.twins(&view.id) {
                    let on = &self.drawing.find_view(&twin)?.0.id;
                    if !found.contains(on) {
                        found.push(on.clone());
                    }
                }
            }
            at += 1;
        }
        Ok(found)
    }

    /// The other views that show the same as this one: what it repeats, and what repeats it.
    fn twins(&self, id: &str) -> Vec<String> {
        let views = || self.drawing.sheets.iter().flat_map(|s| &s.views);
        fn first(v: &View) -> &str {
            v.repeated().map_or(&v.id, |(of, _)| of)
        }
        let Some(own) = views().find(|v| v.id == id).map(first) else { return vec![] };
        views().filter(|v| v.id != id && first(v) == own).map(|v| v.id.clone()).collect()
    }

    /// Every view of the sheet that is drawn larger, at this scale.
    fn scale_views(&mut self, sheet: &str, scale: f64) -> Result<()> {
        let larger: Vec<String> = self.drawing.sheet(Some(sheet))?.views.iter().filter(|v| v.kind != "detail" && v.scale > scale + 1e-9).map(|v| v.id.clone()).collect();
        let named = self.named_places(sheet)?;
        for id in larger {
            self.scale_with(&id, scale, &named)?;
        }
        Ok(())
    }

    /// The loose notes that stand on a view: each with its view and the place on the part nearest to it.
    fn named_places(&mut self, sheet: &str) -> Result<Vec<(String, String, g::Pt)>> {
        if !self.drawing.sheet(Some(sheet))?.items.iter().any(|i| kind(i) == "note") {
            return Ok(vec![]);
        }
        let riders = self.riders(sheet)?;
        let layout = self.layout(Some(sheet))?;
        let place = |(note, view): (String, String)| {
            let [x0, y0, x1, y1] = layout.find(&note)?.bounds()?;
            let middle = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
            let lines = layout.views.get(&view)?.lines();
            let on = |w: &[g::Pt]| g::lerp(w[0], w[1], g::seg_param(middle, w[0], w[1]).clamp(0.0, 1.0));
            let near = lines.visible.iter().flat_map(|line| line.windows(2)).map(on).min_by(|a, b| g::dist(*a, middle).total_cmp(&g::dist(*b, middle)))?;
            Some((note, view, near))
        };
        Ok(riders.into_iter().filter_map(place).collect())
    }

    /// Another scale for a view.
    pub(crate) fn scale_view(&mut self, id: &str, scale: f64) -> Result<()> {
        let sheet = self.drawing.find_view(id)?.0.id.clone();
        let named = self.named_places(&sheet)?;
        self.scale_with(id, scale, &named)
    }

    /// A repeated view is the same view: both always have the same scale, on whichever sheet they stand.
    fn scale_with(&mut self, id: &str, scale: f64, named: &[(String, String, g::Pt)]) -> Result<()> {
        let home = self.drawing.find_view(id)?.0.id.clone();
        for twin in self.twins(id) {
            let (on, now) = self.drawing.find_view(&twin).map(|(s, v)| (s.id.clone(), v.scale))?;
            if (now - scale).abs() > 1e-9 {
                let other = if on == home { named.to_vec() } else { self.named_places(&on)? };
                self.scale_one(&twin, scale, &other)?;
            }
        }
        self.scale_one(id, scale, named)
    }

    /// A section revolved in place stays on the spot of its view that it was cut at, and a letter set beside a corner stays
    /// beside that corner.
    fn scale_one(&mut self, id: &str, scale: f64, named: &[(String, String, g::Pt)]) -> Result<()> {
        let view = self.view_mut(id)?;
        let (center, was) = (view.center, std::mem::replace(&mut view.scale, scale));
        let sheet = self.drawing.find_view(id)?.0.id.clone();
        let revolved = |v: &View| v.parent.as_deref() == Some(id) && v.cut.as_ref().and_then(|c| c.get("revolved")).is_some_and(truthy);
        for child in self.drawing.sheet_mut(Some(&sheet))?.views.iter_mut().filter(|v| revolved(v)) {
            child.center = g::add(center, g::mul(g::sub(child.center, center), scale / was));
            child.scale *= scale / was;
        }
        for (note, _, near) in named.iter().filter(|(_, view, _)| view == id) {
            let by = g::mul(g::sub(*near, center), scale / was - 1.0);
            let Some(item) = self.drawing.sheet_mut(Some(&sheet))?.items.iter_mut().find(|i| word(i, "id") == *note) else { continue };
            for (key, by) in ["x", "y"].into_iter().zip(by) {
                if let Some(at) = item.get(key).and_then(Value::as_f64) {
                    item.insert(key.into(), json!(round_nd(at + by, 4)));
                }
            }
        }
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
