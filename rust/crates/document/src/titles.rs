//! The title block: its design, its corner and what its fields say.

use std::collections::BTreeSet;

use dimension_geom::num::round_nd;
use dimension_output::picture;
use dimension_place::drawable_area;
use dimension_sheet::titleblock::{DESIGNS, Placement, TitleTemplate, check_template, keep_own_entries, load_design, own_entries_file};
use dimension_sheet::value::{text, truthy};
use serde_json::{Value, json};

use crate::tables::fit_columns;
use crate::values::map;
use crate::{DraftError, Document, Map, Result, paths, refuse};

impl Document {
    /// Changes the title block's layout: a built-in design, or one of one's own from a .yaml file; and the corner it
    /// sits in.
    pub fn set_title_design(&mut self, design: Option<&str>, file: Option<&str>, placement: Option<&str>) -> Result<Map> {
        let corner = placement.map(|p| Placement::from_word(p).ok_or(p)).transpose();
        let Ok(corner) = corner else {
            refuse!("placement is the corner of the sheet the title block sits in: {}.", Placement::ALL.iter().map(|p| p.word()).collect::<Vec<_>>().join(", "));
        };
        let (design, file) = (design.filter(|d| !d.is_empty()), file.filter(|f| !f.is_empty()));
        let now = &self.drawing.template;
        let mut template = match (design, file) {
            (Some(_), Some(_)) => refuse!("Give either design (a built-in one) or file (a .yaml design of your own), not both."),
            (None, None) if corner.is_none() => refuse!("Give design (a built-in one), file (a .yaml design of your own) or placement (the corner it sits in)."),
            (None, None) => now.clone(),
            (None, Some(file)) => {
                let path = paths::from_home(file);
                if !["yaml", "yml"].contains(&paths::ending(&path).as_str()) || !path.is_file() {
                    refuse!("The design file must be an existing .yaml file: {}", path.display());
                }
                TitleTemplate::from_file(&path).map_err(unusable)?
            }
            (Some(design), None) => load_design(&design.to_lowercase(), &self.kit.data).map_err(unusable)?,
        };
        // A design of one's own says itself which corner it is for when its name does.
        let own_corner = file.is_some_and(|f| f.contains("placement"));
        template.placement = corner.unwrap_or(if own_corner { template.placement } else { now.placement });
        check_template(&template).map_err(unusable)?;
        let fields: Vec<String> = template.field_ids().map(String::from).collect();
        let shown = |key: &&String| fields.contains(key) || *key == "logo";
        let kept: Vec<String> = self.drawing.title.keys().filter(shown).cloned().collect();
        let dropped: BTreeSet<String> = self.drawing.title.keys().filter(|k| !shown(k)).cloned().collect();
        let mut out = map! {"design": template.name, "placement": template.placement.word(), "size_mm": [template.width_mm, template.height_mm], "fields": fields, "kept": kept};
        let on_top = template.placement.word().starts_with("top");
        self.snapshot();
        self.drawing.template = template;
        self.changed();
        self.carry_parts_lists(on_top)?;
        if !dropped.is_empty() {
            // Still stored: they come back with a design that has those fields.
            out.insert("not_shown".into(), json!(dropped));
        }
        Ok(out)
    }

    /// The parts list stands on the title block (or hangs under it): it goes along, as wide as the new block.
    fn carry_parts_lists(&mut self, on_top: bool) -> Result<()> {
        const LIST: &str = "parts_list";
        let sheets: Vec<String> = self.drawing.sheets.iter().filter(|s| s.item(LIST).is_some()).map(|s| s.id.clone()).collect();
        for id in sheets {
            let (_, title) = drawable_area(&self.drawing, self.drawing.sheet(Some(&id))?)?;
            if let Some(list) = self.item_mut(&id, LIST) {
                fit_columns(list, title[2] - title[0])?;
            }
            self.changed();
            let tall = self.layout(Some(&id))?.find(LIST).and_then(|p| p.bounds()).map_or(0.0, |b| b[3] - b[1]);
            if let Some(list) = self.item_mut(&id, LIST) {
                list.insert("x".into(), json!(round_nd(title[0], 3)));
                list.insert("y".into(), json!(round_nd(if on_top { title[1] } else { title[3] + tall }, 3)));
            }
            self.changed();
        }
        Ok(())
    }

    /// Fills in the title block. A null takes an entry off, back to the design's default; an empty text is kept, so it
    /// blanks a field the design fills in. Returns the fields of the design.
    /// Keeps the company, the name and the general tolerances of this drawing for the person's drawings to come.
    pub fn keep_title_entries(&self) -> Result<Map> {
        let Some(file) = own_entries_file() else { refuse!("The folder for your own entries is not known: this person has no home folder.") };
        let mut values = self.drawing.template.defaults.clone();
        values.extend(self.drawing.title.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), v.clone())));
        Ok(keep_own_entries(&file, &values)?)
    }

    pub fn set_title(&mut self, values: &Map) -> Result<Vec<String>> {
        let known: BTreeSet<String> = self.drawing.template.field_ids().map(String::from).collect();
        let mut values = values.clone();
        let logo = match values.shift_remove("logo") {
            Some(logo) if truthy(&logo) => {
                let file = paths::resolved(&paths::from_home(&text(&logo)));
                if !["png", "jpg", "jpeg", "bmp", "gif"].contains(&paths::ending(&file).as_str()) {
                    refuse!("The logo is a picture file: .png, .jpg, .bmp or .gif.");
                }
                let file = paths::shown(&file);
                if picture::load(&file).is_none() {
                    refuse!("The logo picture could not be read: {file}");
                }
                Some(Some(file))
            }
            Some(_) => Some(None),
            None => None,
        };
        let mut every = known.clone();
        for (name, _) in DESIGNS {
            every.extend(load_design(name, &self.kit.data)?.field_ids().map(String::from));
        }
        let unknown: Vec<&str> = values.keys().filter(|k| !every.contains(*k)).map(String::as_str).collect();
        if !unknown.is_empty() {
            refuse!("Unknown title block field(s): {}. Fields are: {}.", unknown.join(", "), every.iter().map(String::as_str).collect::<Vec<_>>().join(", "));
        }
        // Kept with the drawing; this design has no box for them.
        self.not_shown = values.keys().filter(|k| !known.contains(*k)).cloned().collect::<BTreeSet<_>>().into_iter().collect();
        self.snapshot();
        let title = &mut self.drawing.title;
        match logo {
            Some(Some(file)) => {
                title.insert("logo".into(), json!(file));
            }
            Some(None) => {
                title.shift_remove("logo");
            }
            None => {}
        }
        for (key, value) in values {
            if value.is_null() {
                title.shift_remove(&key);
            } else {
                title.insert(key, Value::String(text(&value)));
            }
        }
        self.changed();
        Ok(known.into_iter().collect())
    }
}

fn unusable(why: dimension_sheet::Error) -> DraftError {
    DraftError(format!("That title block design cannot be used: {}", why.0))
}
