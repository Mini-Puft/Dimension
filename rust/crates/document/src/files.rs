//! Opening and saving, and what happens when another program writes the same file.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use dimension_sheet::data::for_disk;
use dimension_sheet::drawing::{Drawing, dump_drawing};
use dimension_sheet::value::{int, quoted};
use serde_json::{Value, json};

use crate::models::{Status, not_checked_note};
use crate::marks::{Mark, merge};
use crate::{DraftError, Document, Map, Result, paths, refuse};

/// What tells one state of a file from another.
fn stat(path: Option<&Path>) -> Option<(SystemTime, u64)> {
    let info = std::fs::metadata(path?).ok()?;
    Some((info.modified().ok()?, info.len()))
}

/// Takes the place of a file in one step. A virus scanner or indexer may hold the file for an instant: it is tried a
/// few times before giving up.
fn put_in_place(temp: &Path, target: &Path) -> std::io::Result<()> {
    let mut attempt = 0;
    loop {
        match std::fs::rename(temp, target) {
            Err(e) if e.kind() == ErrorKind::PermissionDenied && attempt < 5 => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(80 * attempt));
            }
            done => return done,
        }
    }
}

/// Puts the paths of the logo and of the models laid over views another way: they are full paths in a drawing that is
/// open, and seen from the drawing's folder in its file, so that the folder can be moved or given to someone else.
fn each_other_file(drawing: &mut Drawing, put: impl Fn(&str) -> String) {
    let overlays = drawing.sheets.iter_mut().flat_map(|s| &mut s.views).filter_map(|v| v.overlays.as_mut()?.as_array_mut()).flatten();
    let paths = overlays.filter_map(|o| o.get_mut("path")).chain(drawing.title.get_mut("logo"));
    for path in paths {
        if let Some(text) = path.as_str().filter(|t| !t.is_empty()) {
            *path = json!(put(text));
        }
    }
}

impl Document {
    /// Opens a drawing file. What comes back are remarks for the person: a model that changed or could not be loaded.
    pub fn open(&mut self, path: &Path) -> Result<Vec<String>> {
        if !path.is_file() {
            refuse!("Drawing file not found: {}", path.display());
        }
        let text = paths::read_text(path).map_err(|e| {
            DraftError(match e.kind() {
                ErrorKind::InvalidData => format!("{} is not saved as UTF-8 text, so it cannot be read as a drawing. Save it again from Dimension.", paths::name(path)),
                _ => paths::unwritten(&e, path),
            })
        })?;
        let drawing = self.read_drawing(&text)?;
        self.path = Some(paths::resolved(path));
        self.take_over(drawing);
        self.model = None;
        let mut notes = vec![];
        if self.drawing.model_path.as_deref().is_some_and(|p| !p.is_empty()) {
            match self.fetch_model() {
                Ok(remarks) => notes.extend(remarks),
                Err(e) => notes.push(format!("The model could not be loaded ({e}). The drawing is open but views are empty until import_model is called.")),
            }
        }
        Ok(notes)
    }

    fn take_over(&mut self, mut drawing: Drawing) {
        each_other_file(&mut drawing, |named| paths::shown(&paths::resolved(&self.beside_the_drawing(named))));
        self.drawing = drawing;
        self.forget_steps();
        self.changed();
        self.dirty = false;
        self.synced();
    }

    /// Loads the drawing's model; when it is not the one the drawing was made from, every dimension is attached afresh.
    fn fetch_model(&mut self) -> Result<Vec<String>> {
        self.load_referenced_model()?;
        let digest = self.need_model()?.digest.clone();
        if self.drawing.model_digest.as_ref().is_none_or(|d| d.is_empty() || *d == digest) {
            return Ok(self.settle());
        }
        let report = self.reattach()?;
        self.drawing.model_digest = Some(digest);
        let lost = report.iter().filter(|r| r.status == Status::Lost).count();
        let told = format!("The model file has changed since this drawing was saved. Dimensions were re-attached: {} kept, {lost} lost their feature.", report.len() - lost);
        Ok(std::iter::once(told).chain(not_checked_note(&self.not_checked())).collect())
    }

    /// Writes the drawing, to its own file when no other is named.
    pub fn save(&mut self, path: Option<&Path>) -> Result<PathBuf> {
        let Some(target) = path.filter(|p| !p.as_os_str().is_empty()).or(self.path.as_deref()) else {
            refuse!("This drawing has not been saved before. Give a path ending in .dsd.");
        };
        if paths::ending(target) != "dsd" {
            refuse!("A drawing file name must end in .dsd.");
        }
        let target = paths::resolved(target);
        let name = paths::name(&target);
        if name.contains(['<', '>', ':', '"', '|', '?', '*']) {
            refuse!("{} has a character Windows does not allow in a file name (< > : \" | ? *).", quoted(&name));
        }
        let folder = target.parent().unwrap_or(&target).to_owned();
        let stored = self.drawing.model_path.clone();
        if let Some(model) = self.model.as_ref().and_then(|m| m.path.as_ref()) {
            // Beside the drawing wherever it moves; the full path when the model is on a different drive.
            self.drawing.model_path = Some(paths::relative(model, &folder).unwrap_or_else(|| paths::shown(model).replace('\\', "/")));
        }
        std::fs::create_dir_all(&folder).map_err(|e| DraftError(paths::unwritten(&e, &folder)))?;
        self.take_marks_from_disk(&target);
        let temp = target.with_extension("dsd.tmp");
        let mut filed = self.drawing.clone();
        each_other_file(&mut filed, |full| paths::relative(Path::new(full), &folder).unwrap_or_else(|| full.to_owned()));
        let written = std::fs::write(&temp, for_disk(&dump_drawing(&filed))).and_then(|()| put_in_place(&temp, &target));
        if let Err(e) = written {
            // Already gone, or never made: then there is nothing to tidy up.
            let _ = std::fs::remove_file(&temp);
            return Err(DraftError(match e.kind() {
                ErrorKind::PermissionDenied => format!("{} could not be written: it is read-only or open in another program.", target.display()),
                _ => paths::unwritten(&e, &temp),
            }));
        }
        if self.model.is_none() {
            self.drawing.model_path = stored;
        }
        self.path = Some(target.clone());
        self.dirty = false;
        self.synced();
        Ok(target)
    }

    // ---- the file, seen from two places --------------------------------------------

    pub(crate) fn synced(&mut self) {
        self.stamp = stat(self.path.as_deref());
        self.held = self.path.as_deref().and_then(|path| self.held_by(path));
        self.dropped_marks.clear();
        self.reshaped_marks.clear();
    }

    /// True when the drawing file was written by another program (the window, or the agent) since this document last
    /// read or wrote it.
    pub fn disk_changed(&self) -> bool {
        let now = stat(self.path.as_deref());
        now.is_some() && now != self.stamp
    }

    /// What a drawing file holds, but for the review marks.
    fn held_by(&self, path: &Path) -> Option<Value> {
        let mut held = self.read_drawing(&paths::read_text(path).ok()?).ok()?.to_value();
        held.as_object_mut()?.shift_remove("markups");
        if let Some(counters) = held.get_mut("counters").and_then(Value::as_object_mut) {
            counters.shift_remove("markup");
        }
        Some(held)
    }

    /// True when another program changed the drawing in its file since this document last read or wrote it, and not
    /// only the review marks: saving would undo that.
    pub fn would_undo_others(&self) -> bool {
        self.disk_changed() && self.path.as_deref().and_then(|path| self.held_by(path)).is_some_and(|now| Some(&now) != self.held.as_ref())
    }

    /// Reads the drawing file again. The model stays loaded when it is still the same file, so this is quick.
    pub fn reload(&mut self) -> Result<Vec<String>> {
        let Some(path) = self.path.clone() else { refuse!("This drawing has no file to read again.") };
        let text = paths::read_text(&path).map_err(|e| DraftError(format!("{} could not be read again: {}", paths::name(&path), paths::failure(&e, &path))))?;
        let drawing = self.read_drawing(&text)?;
        if !self.same_model(&drawing) {
            return self.open(&path);
        }
        self.take_over(drawing);
        Ok(self.settle())
    }

    fn same_model(&self, drawing: &Drawing) -> bool {
        let Some(model) = &self.model else { return false };
        let (Some(have), Some(named)) = (&model.path, drawing.model_path.as_ref().filter(|p| !p.is_empty())) else { return false };
        paths::same_file(&self.beside_the_drawing(named), have) && drawing.model_digest.as_ref().is_none_or(|d| d.is_empty() || *d == model.digest)
    }

    /// Before writing over a file that someone else has written since it was read: keep the review marks and answers
    /// they added. (Only the marks are brought together; the rest of the file is replaced.)
    fn take_marks_from_disk(&mut self, target: &Path) {
        self.merged_marks.clear();
        if self.path.as_deref() != Some(target) || !self.disk_changed() {
            return;
        }
        let Some(theirs) = paths::read_text(target).ok().and_then(|text| self.read_drawing(&text).ok()) else { return };
        let read = |marks: &[Map]| marks.iter().map(Mark::read).collect::<Result<Vec<_>>>();
        let (Ok(mine), Ok(mut kept)) = (read(&self.drawing.markups), read(&theirs.markups)) else { return };
        kept.retain(|m| !self.dropped_marks.contains(&m.number));
        let (merged, touched) = merge(&mine, &kept, &self.reshaped_marks);
        let highest = merged.iter().map(|m| i64::from(m.number)).max().unwrap_or(0);
        if !touched.is_empty() {
            self.drawing.markups = merged.iter().map(Mark::to_map).collect();
            self.merged_marks = touched;
        }
        let last = |drawing: &Drawing| drawing.counters.get("markup").and_then(|v: &Value| int(v).ok()).unwrap_or(0);
        let last = last(&self.drawing).max(last(&theirs)).max(highest);
        if self.drawing.markups.is_empty() && last == 0 {
            self.drawing.counters.shift_remove("markup");
        } else {
            self.drawing.counters.insert("markup".into(), json!(last));
        }
    }
}
