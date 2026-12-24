//! Drawing templates: a sheet set-up kept under a name, to start the next drawing from.
//!
//! A template is what a drawing is before any part is on it: paper, number of sheets, standard, units, projection and
//! lettering, the title block design, its corner and its standing entries (company, who draws and checks, general
//! tolerances, logo), the general notes and free notes. It holds no model, no views and nothing attached to a view; the
//! entries that belong to one drawing only (title, number, revision, dates, mass, scale) are left out unless asked for.
//!
//! Templates are plain text files, `<name>.dsdt`, in the same form as a drawing file, so they can be copied to another
//! computer or kept under version control.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::data::{DataFolder, for_disk, read_text};
use crate::drawing::{Drawing, dump_drawing, item_id, load_drawing_text};
use crate::value::{filled, quoted, text};
use crate::{Error, Map, Result};

pub const EXT: &str = ".dsdt";
const ONE_DRAWING_ONLY: [&str; 10] = ["title", "drawing_no", "rev", "drawn_date", "checked_date", "approved_date", "mass", "scale", "sheet", "size"];

/// The folder the templates are kept in.
#[derive(Debug, Clone)]
pub struct TemplateFolder {
    path: PathBuf,
    data: DataFolder,
}

fn failed(what: &str, path: &Path, e: &std::io::Error) -> Error {
    Error(format!("{what} {} failed: {e}.", path.display()))
}

/// A path as typed, `~` standing for the person's own folder.
fn expand_home(name: &str) -> PathBuf {
    match (name.strip_prefix('~'), std::env::home_dir()) {
        (Some(""), Some(home)) => home,
        (Some(rest), Some(home)) if rest.starts_with(['/', '\\']) => home.join(&rest[1..]),
        _ => PathBuf::from(name),
    }
}

/// A copy of the drawing with everything that belongs to one part or one drawing taken out.
pub fn strip(drawing: &Drawing, keep_fields: bool) -> Drawing {
    let mut copy = drawing.clone();
    (copy.model_path, copy.model_digest) = (None, None);
    copy.model_options.clear();
    copy.revisions.clear();
    copy.markups.clear(); // review marks belong to the drawing they were made on
    if !keep_fields {
        copy.title = copy.title.into_iter().filter(|(k, _)| !ONE_DRAWING_ONLY.contains(&k.as_str())).collect();
    }
    for sheet in &mut copy.sheets {
        sheet.views.clear();
        // Standing notes and free tables stay; whatever hangs on a view, a feature or the model goes.
        sheet.items.retain(|i| {
            let id = item_id(i);
            matches!(i.get("type").and_then(Value::as_str), Some("note" | "table"))
                && filled(i, "view").is_none()
                && !i.get("live").is_some_and(Value::is_object)
                && !id.starts_with("ht_")
                && !id.starts_with("ot_")
                && id != "parts_list"
        });
        for item in &mut sheet.items {
            item.shift_remove("lost");
        }
    }
    copy.counters = copy.counters.into_iter().filter(|(k, _)| k == "S" || k == "n").collect();
    copy
}

/// What a template holds, in a few words.
pub fn describe(drawing: &Drawing) -> Result<Map> {
    let sheets = drawing.sheets.iter().map(|s| Ok(format!("{} {}", s.spec.label()?, s.spec.orientation))).collect::<Result<Vec<_>>>()?;
    let mut filled_in: Vec<_> = drawing.title.iter().filter(|(_, v)| !text(v).trim().is_empty()).map(|(k, _)| k).collect();
    filled_in.sort();
    let notes = drawing.sheets.iter().flat_map(|s| &s.items).filter(|i| i.get("type") == Some(&json!("note"))).count();
    let mut out = Map::new();
    out.insert("sheets".into(), json!(sheets));
    out.insert("standard".into(), json!(drawing.style.standard.word()));
    out.insert("units".into(), json!(drawing.style.units.word()));
    out.insert("projection".into(), json!(drawing.projection));
    out.insert("lettering".into(), json!(drawing.style.lettering.word()));
    out.insert("title_block".into(), json!({"design": drawing.template.name, "placement": drawing.template.placement.word(), "filled_in": filled_in}));
    out.insert("notes".into(), json!(notes));
    Ok(out)
}

impl TemplateFolder {
    /// `Documents\Dimension\Templates` of the person using the program, or wherever DIMENSION_TEMPLATES points.
    pub fn standard(data: &DataFolder) -> Result<Self> {
        let given = std::env::var_os("DIMENSION_TEMPLATES").filter(|v| !v.is_empty()).map(PathBuf::from);
        let path = given.or_else(|| Some(std::env::home_dir()?.join("Documents").join("Dimension").join("Templates")));
        let path = path.ok_or_else(|| Error::new("The folder for templates is not known: this person has no home folder. Set DIMENSION_TEMPLATES to a folder."))?;
        Ok(Self::at(path, data))
    }

    pub fn at(path: impl Into<PathBuf>, data: &DataFolder) -> Self {
        TemplateFolder { path: path.into(), data: data.clone() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The bare name of a template and its file.
    fn file(&self, name: &str) -> Result<(String, PathBuf)> {
        let mut stem = name.trim();
        if let Some((cut, _)) = stem.char_indices().rev().nth(EXT.len() - 1).map(|(at, _)| stem.split_at(at)).filter(|(_, end)| end.eq_ignore_ascii_case(EXT)) {
            stem = cut;
        }
        let bad = |c: char| "<>:\"/\\|?*".contains(c) || c < ' ';
        if stem.is_empty() || stem.chars().count() > 80 || stem.contains(bad) || stem.trim_matches(['.', ' ']) != stem {
            return Err(Error::new("A template name is plain words, for example 'A3 ISO company sheet' (no \\ / : * ? \" < > |)."));
        }
        Ok((stem.to_string(), self.path.join(format!("{stem}{EXT}"))))
    }

    /// Keeps the set-up of a drawing under a name. The logo travels with it: a copy beside the template, so that it
    /// works on another computer.
    pub fn save(&self, drawing: &Drawing, name: &str, keep_fields: bool, overwrite: bool) -> Result<Map> {
        let (stem, target) = self.file(name)?;
        if target.exists() && !overwrite {
            return Err(Error(format!("There is already a template named {}. Give overwrite=true to replace it, or another name.", quoted(&stem))));
        }
        let mut kept = strip(drawing, keep_fields);
        if kept.sheets.is_empty() {
            return Err(Error::new("There is no sheet to keep: start a drawing first."));
        }
        std::fs::create_dir_all(&self.path).map_err(|e| failed("Making the folder", &self.path, &e))?;
        if let Some(logo) = filled(&kept.title, "logo").map(|v| PathBuf::from(text(v))).filter(|p| p.is_file()) {
            let ending = logo.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
            let beside = format!("{stem}.logo{ending}");
            let copy = self.path.join(&beside);
            let same = matches!((logo.canonicalize(), copy.canonicalize()), (Ok(a), Ok(b)) if a == b);
            if !same {
                std::fs::copy(&logo, &copy).map_err(|e| failed("Copying the logo", &logo, &e))?;
            }
            kept.title.insert("logo".into(), json!(beside));
        }
        // Written aside and then moved into place, so a failure half way leaves the old template whole.
        let temp = self.path.join(format!("{stem}{EXT}.tmp"));
        std::fs::write(&temp, for_disk(&dump_drawing(&kept))).map_err(|e| failed("Writing", &temp, &e))?;
        std::fs::rename(&temp, &target).map_err(|e| failed("Writing", &target, &e))?;
        let mut out = Map::new();
        out.insert("template".into(), json!(stem));
        out.insert("file".into(), json!(target.to_string_lossy()));
        out.extend(describe(&kept)?);
        Ok(out)
    }

    /// Every template with what it holds. One that cannot be read is listed with its `problem`, not left out.
    pub fn names(&self) -> Vec<Map> {
        let mut found: Vec<(String, PathBuf)> = std::fs::read_dir(&self.path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(&EXT[1..])))
            .map(|p| (p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), p))
            .collect();
        found.sort_by_key(|(stem, _)| stem.to_lowercase());
        let row = |(stem, path): (String, PathBuf)| {
            let mut out = Map::new();
            out.insert("template".into(), json!(stem));
            match read_text(&path).and_then(|t| load_drawing_text(&t, &self.data)).and_then(|d| describe(&d)) {
                Ok(described) => out.extend(described),
                Err(e) => {
                    out.insert("problem".into(), json!(e.0.chars().take(160).collect::<String>()));
                }
            }
            out
        };
        found.into_iter().map(row).collect()
    }

    /// The template as a fresh drawing. `name` is a template's name, or the full path of a .dsdt file.
    pub fn load(&self, name: &str) -> Result<Drawing> {
        let given = expand_home(name);
        let direct = given.is_absolute() && given.extension().is_some_and(|e| e.eq_ignore_ascii_case(&EXT[1..]));
        let (stem, file) = if direct { (given.file_stem().unwrap_or_default().to_string_lossy().into_owned(), given) } else { self.file(name)? };
        if !file.is_file() {
            let have: Vec<_> = self.names().iter().map(|n| text(&n["template"])).collect();
            let have = if have.is_empty() { "none saved yet".into() } else { have.join(", ") };
            return Err(Error(format!("There is no template {}. Templates: {have}. save_template keeps the sheet set-up of the open drawing under a name.", quoted(&stem))));
        }
        let bytes = std::fs::read(&file).map_err(|e| failed("Reading", &file, &e))?;
        let text_of_file = String::from_utf8(bytes).map_err(|_| Error(format!("The template file {} is not saved as UTF-8 text.", file.file_name().unwrap_or_default().to_string_lossy())))?;
        let mut drawing = strip(&load_drawing_text(&text_of_file, &self.data)?, true);
        if let Some(logo) = filled(&drawing.title, "logo").map(|v| PathBuf::from(text(v)))
            && !(logo.is_absolute() && logo.is_file())
        {
            // Kept beside the template under its own name; a logo that cannot be found is dropped, not left dangling.
            let here = logo.file_name().and_then(|n| Some(file.parent()?.join(n))).filter(|p| p.is_file());
            match here {
                Some(path) => drawing.title.insert("logo".into(), json!(path.to_string_lossy())),
                None => drawing.title.shift_remove("logo"),
            };
        }
        Ok(drawing)
    }

    /// Deletes a template and the logo kept with it. Returns its name.
    pub fn delete(&self, name: &str) -> Result<String> {
        let (stem, file) = self.file(name)?;
        if !file.is_file() {
            return Err(Error(format!("There is no template {}.", quoted(&stem))));
        }
        std::fs::remove_file(&file).map_err(|e| failed("Deleting", &file, &e))?;
        let logo = format!("{stem}.logo.").to_lowercase();
        for extra in std::fs::read_dir(&self.path).into_iter().flatten().flatten() {
            if extra.file_name().to_string_lossy().to_lowercase().starts_with(&logo) {
                std::fs::remove_file(extra.path()).map_err(|e| failed("Deleting", &extra.path(), &e))?;
            }
        }
        Ok(stem)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::make_style;
    use crate::titleblock::{Placement, load_design};

    fn data() -> DataFolder {
        DataFolder::find().unwrap()
    }

    /// An empty folder of its own for one test, removed at the end.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("dimension-sheet-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Scratch(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn drawing() -> Drawing {
        let text = "dimension: 2\nstyle: {standard: ISO, units: mm, lettering: plain}\nmodel: {path: plate.step, digest: abc}\ntitle_block:\n  values: {company: ACME CORPORATION, checked_by: QA, title: ONE PART ONLY, drawing_no: X-1}\n  revisions: [{rev: A}]\nsheets:\n- id: S1\n  size: {standard: ISO, size: A2, orientation: landscape}\n  views: [{id: V1}]\n  items: [{id: notes, type: note, text: X, lost: true}, {id: d1, type: linear, view: V1}, {id: ht_V1, type: table, rows: []}, {id: t1, type: note, view: V1}]\n- {id: S2, size: {standard: ISO, size: A4, orientation: portrait}}\ncounters: {S: 2, V: 1, d: 1}\nmarkups: [{number: 1}]\n";
        let mut d = load_drawing_text(text, &data()).unwrap();
        d.template = load_design("iso7200", &data()).unwrap();
        d.template.placement = Placement::TopRight;
        d
    }

    #[test]
    fn a_template_is_saved_listed_and_started_from() {
        let scratch = Scratch::new("template");
        let folder = TemplateFolder::at(scratch.0.join("tpl"), &data());
        assert!(folder.names().is_empty());
        let kept = folder.save(&drawing(), "A2 ISO works sheet", false, false).unwrap();
        assert_eq!(kept["sheets"], json!(["ISO A2 landscape", "ISO A4 portrait"]));
        assert_eq!(kept["title_block"], json!({"design": "iso7200", "placement": "top_right", "filled_in": ["checked_by", "company"]}));
        assert!(folder.save(&drawing(), "A2 ISO works sheet", false, false).unwrap_err().0.starts_with("There is already a template named 'A2 ISO works sheet'."));
        folder.save(&drawing(), "A2 ISO works sheet.DSDT", false, true).unwrap();
        for bad in ["", "a/b", "con:1", " .x. "] {
            assert!(folder.save(&drawing(), bad, false, false).unwrap_err().0.starts_with("A template name is plain words"), "{bad}");
        }
        let names = folder.names();
        assert_eq!((names.len(), &names[0]["template"], &names[0]["notes"]), (1, &json!("A2 ISO works sheet"), &json!(1)));

        let d = folder.load("A2 ISO works sheet").unwrap();
        assert_eq!(d.style, make_style("ISO", "mm", json!({"lettering": "plain"}).as_object().unwrap()).unwrap());
        assert_eq!((d.template.name.as_str(), d.template.placement), ("iso7200", Placement::TopRight));
        assert_eq!(Value::Object(d.title.clone()), json!({"company": "ACME CORPORATION", "checked_by": "QA"}));
        assert!(d.revisions.is_empty() && d.markups.is_empty() && d.model_path.is_none() && d.sheets.iter().all(|s| s.views.is_empty()));
        assert_eq!(json!(d.sheets[0].items), json!([{"id": "notes", "type": "note", "text": "X"}]));
        assert_eq!(json!(d.counters), json!({"S": 2}));

        assert_eq!(folder.load("no such").unwrap_err().0, "There is no template 'no such'. Templates: A2 ISO works sheet. save_template keeps the sheet set-up of the open drawing under a name.");
        assert_eq!(folder.delete("A2 ISO works sheet"), Ok("A2 ISO works sheet".into()));
        assert!(folder.names().is_empty() && folder.delete("A2 ISO works sheet").is_err());
    }

    #[test]
    fn a_template_carries_its_logo_with_it() {
        let scratch = Scratch::new("logo");
        let folder = TemplateFolder::at(scratch.0.join("tpl"), &data());
        let logo = scratch.0.join("mark.PNG");
        std::fs::write(&logo, b"picture").unwrap();
        let mut d = drawing();
        d.title.insert("logo".into(), json!(logo.to_string_lossy()));
        folder.save(&d, "with logo", false, false).unwrap();
        std::fs::remove_file(&logo).unwrap(); // the original is gone: the template must still have its own copy
        let kept = text(&folder.load("with logo").unwrap().title["logo"]);
        assert!(kept.ends_with("with logo.logo.png") && Path::new(&kept).is_file());
        std::fs::remove_file(&kept).unwrap();
        assert!(!folder.load("with logo").unwrap().title.contains_key("logo"), "dropped, not left dangling");
        folder.delete("with logo").unwrap();
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }
}
