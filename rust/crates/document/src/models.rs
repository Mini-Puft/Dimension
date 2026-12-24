//! The model of a drawing: importing it, finding the features again when it has changed, and what the CAD program
//! handed over beside it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dimension_geom::model::{LoadOptions, Model, load_model, read_shape};
use dimension_geom::num::round_nd;
use dimension_geom::project::standard_camera;
use dimension_library::handoff::{self, Handoff, Round, Row, Tied};
use dimension_sheet::drawing::Sheet;
use dimension_sheet::value::{text, truthy};
use serde_json::{Value, json};

use crate::sheets::Paper;
use crate::signature::{match_signature, signature_of};
use crate::values::{map, word};
use crate::{DraftError, Document, Map, Result, paths};

/// What became of an item, or of a table made from the model, when the model changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Kept,
    /// Its feature lies elsewhere now.
    Moved,
    /// Its value is another one now.
    Changed,
    Lost,
    /// A table made afresh from the model.
    Rebuilt,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Kept => "kept",
            Status::Moved => "moved",
            Status::Changed => "changed",
            Status::Lost => "lost",
            Status::Rebuilt => "rebuilt",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reattached {
    pub id: String,
    pub kind: String,
    pub status: Status,
    /// Why it is lost.
    pub reason: Option<String>,
    pub old_value: Option<f64>,
    pub new_value: Option<f64>,
}

impl Reattached {
    pub(crate) fn new(id: &str, kind: &str, status: Status, reason: Option<String>) -> Self {
        Reattached { id: id.into(), kind: kind.into(), status, reason, old_value: None, new_value: None }
    }

    /// As the tools report it.
    pub fn to_map(&self) -> Map {
        let mut out = map! {"id": self.id, "type": self.kind, "status": self.status.word(), "reason": self.reason};
        if self.kind == "table" {
            // The type comes last, and a table that was built again gives no reason.
            out = map! {"id": self.id, "status": self.status.word()};
            if let Some(reason) = &self.reason {
                out.insert("reason".into(), json!(reason));
            }
            out.insert("type".into(), json!(self.kind));
        }
        for (key, value) in [("old_value", self.old_value), ("new_value", self.new_value)] {
            if let Some(value) = value {
                out.insert(key.into(), json!(value));
            }
        }
        out
    }
}

/// The outcome of importing the model again.
#[derive(Debug, Clone, PartialEq)]
pub struct Reimported {
    pub model: String,
    pub items: Vec<Reattached>,
    /// Items that name a feature by its number alone.
    pub not_checked: Vec<String>,
}

impl Reimported {
    pub fn to_map(&self) -> Map {
        let count = |among: &[Status]| self.items.iter().filter(|r| among.contains(&r.status)).count();
        let mut out = map! {
            "model": self.model,
            "items": self.items.iter().map(Reattached::to_map).collect::<Vec<_>>(),
            "kept": count(&[Status::Kept]),
            "changed": count(&[Status::Changed, Status::Moved]),
            "lost": count(&[Status::Lost]),
        };
        if let Some(note) = not_checked_note(&self.not_checked) {
            out.insert("notes".into(), json!([note]));
        }
        out
    }
}

/// How a model is imported. What is left out is as usual, or as it was.
#[derive(Debug, Clone, Default)]
pub struct ImportOptions<'a> {
    /// The model axis the viewer looks from in the front view, and the one that points up.
    pub front: Option<&'a str>,
    pub up: Option<&'a str>,
    /// auto, exact or fast
    pub projection: Option<&'a str>,
    /// auto, on or off
    pub features: Option<&'a str>,
}

/// Where in an item a feature is named.
pub(crate) enum Place {
    Entry(&'static str),
    /// One of its `features`.
    Listed(usize),
    /// The item itself, of a centre mark and the like.
    Own,
}

/// The corner of an angle comes after its legs.
const ANCHORS: [&str; 6] = ["a", "b", "origin", "target", "pair", "vertex"];

impl Place {
    pub(crate) fn all_in(item: &Map) -> Vec<Place> {
        let entries = ANCHORS.into_iter().filter(|key| item.get(*key).is_some_and(Value::is_object)).map(Place::Entry);
        let listed = item.get("features").and_then(Value::as_array).into_iter().flatten().enumerate();
        let listed = listed.filter(|(_, f)| f.is_object()).map(|(n, _)| Place::Listed(n));
        let own = (item.contains_key("ref") && item.contains_key("sig")).then_some(Place::Own);
        entries.chain(listed).chain(own).collect()
    }

    /// Where an item names a feature without saying how it looks: when the features are numbered otherwise, nobody can
    /// tell whether it is still the same one.
    pub(crate) fn unsigned_in(item: &Map) -> bool {
        let names = |a: &Map| a.get("ref").and_then(Value::as_str).is_some_and(|id| !id.is_empty() && id != "axis");
        let signed = |a: &Map| a.get("sig").and_then(Value::as_object).is_some_and(|s| s.contains_key("kind"));
        let own = item.contains_key("ref").then_some(Place::Own);
        Place::all_in(item).into_iter().chain(own).filter_map(|p| p.look(item)).any(|a| names(a) && !signed(a))
    }

    pub(crate) fn look<'a>(&self, item: &'a Map) -> Option<&'a Map> {
        match self {
            Place::Entry(key) => item.get(*key)?.as_object(),
            Place::Listed(n) => item.get("features")?.get(n)?.as_object(),
            Place::Own => Some(item),
        }
    }

    pub(crate) fn anchor<'a>(&self, item: &'a mut Map) -> Option<&'a mut Map> {
        match self {
            Place::Entry(key) => item.get_mut(*key)?.as_object_mut(),
            Place::Listed(n) => item.get_mut("features")?.get_mut(n)?.as_object_mut(),
            Place::Own => Some(item),
        }
    }
}

impl Document {
    /// The file the drawing names as its model, seen from the drawing's own folder.
    pub(crate) fn model_file(&self) -> Option<PathBuf> {
        let named = self.drawing.model_path.as_ref().filter(|p| !p.is_empty())?;
        Some(paths::normal(&self.beside_the_drawing(named)))
    }

    pub(crate) fn beside_the_drawing(&self, named: &str) -> PathBuf {
        match self.path.as_ref().and_then(|p| p.parent()) {
            Some(folder) if !Path::new(named).is_absolute() => folder.join(named),
            _ => named.into(),
        }
    }

    fn load(&self, path: &Path, options: &Map) -> Result<Model> {
        let asked = |key: &str| options.get(key).map_or("auto".into(), text);
        match (asked("projection").parse(), asked("features").parse()) {
            (Ok(projection), Ok(features)) => Ok(load_model(path, LoadOptions { projection, features, helper: self.kit.helper.clone() })?),
            (Err(e), _) | (_, Err(e)) => {
                read_shape(path)?; // a file that cannot be read is the first thing to put right
                Err(e.into())
            }
        }
    }

    pub(crate) fn load_referenced_model(&mut self) -> Result<()> {
        let Some(file) = self.model_file() else { return Ok(()) };
        let mut model = self.load(&file, &self.drawing.model_options)?;
        self.attach_handoff(&mut model);
        self.model = Some(Arc::new(model));
        self.drawing.sheets.iter().map(|s| s.id.clone()).collect::<Vec<_>>().iter().for_each(|id| self.forget_layout(id));
        Ok(())
    }

    /// Reads the hand-over file beside the model, if there is one, and ties its threads and fits to features. What is
    /// wrong with it is kept in `handoff_problem`. Returns the file that was used.
    fn attach_handoff(&mut self, model: &mut Model) -> Option<PathBuf> {
        (self.handoff, self.handoff_tied, self.handoff_problem) = (None, None, None);
        let file = handoff::companion(model.path.as_ref()?);
        if !file.is_file() {
            return None;
        }
        match tie(&file, model) {
            Ok((details, tied)) => {
                for hole in &mut model.features.holes {
                    if let Some(thread) = tied.hints.get(&hole.id) {
                        hole.thread_hint = Some(thread.clone());
                    }
                }
                (self.handoff, self.handoff_tied) = (Some(details), Some(tied));
                Some(file)
            }
            Err(e) => {
                self.handoff_problem = Some(e.to_string());
                None
            }
        }
    }

    /// The thread the CAD program handed over for this hole (or a hole of this pattern), if any.
    pub fn handoff_thread(&self, hole: &str) -> Option<&Row> {
        let threads = &self.handoff_tied.as_ref()?.threads;
        threads.get(hole).or_else(|| {
            let pattern = self.model.as_ref()?.features.pattern(hole)?;
            pattern.holes.iter().find_map(|member| threads.get(member))
        })
    }

    /// Loads a model file into the drawing. What comes back says what was attached afresh and what was filled in.
    pub fn import_model(&mut self, path: &Path, options: &ImportOptions) -> Result<Map> {
        let asked = |given: Option<&str>| given.filter(|g| !g.is_empty()).map(str::to_owned);
        let (projection, features) = (asked(options.projection), asked(options.features));
        let loading = map! {"projection": projection.as_deref().unwrap_or("auto"), "features": features.as_deref().unwrap_or("auto")};
        let mut model = self.load(path, &loading)?;
        let turned = asked(options.front).is_some() || asked(options.up).is_some();
        let front = asked(options.front).unwrap_or_else(|| self.drawing.front.clone()).to_uppercase();
        let up = asked(options.up).unwrap_or_else(|| self.drawing.up.clone()).to_uppercase();
        if turned {
            standard_camera("front", &front, &up)?;
        }
        let replacing = self.model.is_some() && self.drawing.sheets.iter().any(|s| !s.views.is_empty());
        self.snapshot();
        let file = self.attach_handoff(&mut model);
        let model = Arc::new(model);
        self.model = Some(model.clone());
        self.drawing.model_path = model.path.as_deref().map(paths::shown);
        self.drawing.model_options = loading.into_iter().filter(|(_, v)| v != "auto").collect();
        if turned {
            (self.drawing.front, self.drawing.up) = (front, up);
        }
        if self.drawing.sheets.is_empty() {
            self.drawing.sheets.push(Sheet::new("S1", Paper::default().spec()?));
        }
        self.changed();
        let report = if replacing { self.reattach()? } else { vec![] };
        self.drawing.model_digest = Some(model.digest.clone());
        let mut out = map! {"reattached": report.iter().map(Reattached::to_map).collect::<Vec<_>>()};
        if let Some(note) = replacing.then(|| not_checked_note(&self.not_checked())).flatten() {
            out.insert("notes".into(), json!([note]));
        }
        let mut from_file = false;
        if let [only] = &model.materials()[..]
            && !self.has_title("material")
        {
            // The file names one material: carry it to the title block where that is still empty. The mass is reported
            // but not written there: it rests on the density the CAD program attached, which may be a default nobody chose.
            let name = only.name.to_uppercase();
            self.drawing.title.insert("material".into(), json!(name));
            out.insert("title_block_filled_from_file".into(), json!({"material": name}));
            from_file = true;
        }
        if let Some(problem) = &self.handoff_problem {
            out.insert("handoff_problem".into(), json!(problem));
        } else if let Some(details) = &self.handoff {
            let mut written = Map::new();
            for (key, value) in handoff::title_fields(details) {
                // What the designer's file says outranks what the STEP translator guessed; what a person typed stays.
                let free = !self.has_title(key) || from_file && key == "material";
                if free && self.drawing.template.field_ids().any(|id| id == key) {
                    self.drawing.title.insert(key.into(), json!(value));
                    written.insert(key.into(), json!(value));
                }
            }
            let tied = self.handoff_tied.clone().unwrap_or_default();
            let rows = |key: &str| details.entries.get(key).and_then(Value::as_array).map_or(0, Vec::len);
            let mut handed = map! {
                "file": file.as_deref().map(paths::shown),
                "title_block": written,
                "threads": tied.threads.len(),
                "fits": tied.fits.len(),
                "finishes": rows("finishes"),
                "datums": rows("datums"),
                "next": "handoff_details() lists each one with the tool call that uses it.",
            };
            if !tied.unmatched.is_empty() {
                handed.insert("not_found_in_the_model".into(), json!(tied.unmatched));
            }
            out.insert("handed_over".into(), Value::Object(handed));
        }
        Ok(out)
    }

    /// The title block has something written in this field.
    fn has_title(&self, field: &str) -> bool {
        self.drawing.title.get(field).is_some_and(|v| truthy(v) && !text(v).trim().is_empty())
    }

    /// Turns the part: which model axis the front view is seen from, and which points up.
    pub fn set_orientation(&mut self, front: &str, up: &str) -> Result<()> {
        let (front, up) = (front.to_uppercase(), up.to_uppercase());
        standard_camera("front", &front, &up)?;
        self.snapshot();
        (self.drawing.front, self.drawing.up) = (front, up);
        self.changed();
        Ok(())
    }

    /// The value every placed item shows. A sheet that cannot be drawn is passed over.
    fn values(&mut self) -> HashMap<String, f64> {
        let sheets: Vec<String> = self.drawing.sheets.iter().map(|s| s.id.clone()).collect();
        let layouts: Vec<_> = sheets.iter().filter_map(|id| self.layout(Some(id)).ok()).collect();
        layouts.iter().flat_map(|l| &l.placed).filter_map(|p| Some((p.id.clone(), p.value?))).collect()
    }

    /// After the model changed: finds each stored feature again by its geometry.
    pub(crate) fn reattach(&mut self) -> Result<Vec<Reattached>> {
        let mut report = vec![];
        for n in 0..self.drawing.sheets.len() {
            let id = self.drawing.sheets[n].id.clone();
            self.forget_layout(&id);
            let layout = self.layout(Some(&id))?;
            for item in &mut self.drawing.sheets[n].items {
                item.shift_remove("lost");
                item.shift_remove("lost_reason");
                let places = Place::all_in(item);
                let mut status = Status::Kept;
                let mut reason = None;
                if let Some(view) = layout.views.get(word(item, "view")) {
                    for place in &places {
                        let Some(anchor) = place.anchor(item) else { continue };
                        let (Some(named), Some(signature)) = (anchor.get("ref").map(text), anchor.get("sig")) else { continue };
                        let Some(found) = match_signature(view, signature.as_object().unwrap_or(&Map::new()))? else {
                            status = Status::Lost;
                            reason = Some(format!("feature {named} is no longer in the model"));
                            break;
                        };
                        if found.moved {
                            status = Status::Moved;
                        }
                        anchor.insert("sig".into(), Value::Object(signature_of(view, &found.id)));
                        anchor.insert("ref".into(), json!(found.id));
                    }
                }
                if status == Status::Lost {
                    item.insert("lost".into(), json!(true));
                    item.insert("lost_reason".into(), json!(reason));
                }
                if !places.is_empty() {
                    report.push(Reattached::new(word(item, "id"), word(item, "type"), status, reason));
                }
            }
            self.forget_layout(&id);
        }
        Ok(report)
    }

    /// The items that cannot be held against the model, because they name a feature by its number alone. Those that are
    /// known to be lost say so themselves.
    pub(crate) fn not_checked(&self) -> Vec<String> {
        let items = self.drawing.sheets.iter().flat_map(|s| &s.items);
        items.filter(|i| !i.contains_key("lost") && Place::unsigned_in(i)).map(|i| word(i, "id").to_owned()).collect()
    }

    /// Reads the model file again, or another one in its place, and says what became of every dimension.
    pub fn reimport(&mut self, path: Option<&Path>) -> Result<Reimported> {
        self.need_model()?;
        let before = self.values();
        let own = self.need_model()?.path.clone().unwrap_or_default();
        let target = path.filter(|p| !p.as_os_str().is_empty()).unwrap_or(&own);
        let model = Arc::new(self.load(target, &self.drawing.model_options)?);
        self.snapshot();
        self.model = Some(model.clone());
        let file = model.path.as_deref().map(paths::shown);
        self.drawing.model_path = file.clone();
        self.changed();
        let mut items = self.reattach()?;
        items.extend(self.refresh_tables()?);
        self.drawing.model_digest = Some(model.digest.clone());
        let after = self.values();
        for row in &mut items {
            let (old, new) = (before.get(&row.id).copied(), after.get(&row.id).copied());
            row.old_value = old.map(|v| round_nd(v, 4));
            row.new_value = new.map(|v| round_nd(v, 4));
            if row.status != Status::Lost && old.zip(new).is_some_and(|(old, new)| (old - new).abs() > 1e-6) {
                row.status = Status::Changed;
            }
        }
        Ok(Reimported { model: file.unwrap_or_default(), items, not_checked: self.not_checked() })
    }
}

/// What to say of items that could not be checked when the features are, or may be, numbered otherwise than before.
pub(crate) fn not_checked_note(items: &[String]) -> Option<String> {
    let names = items.join(", ");
    (!items.is_empty()).then(|| format!("The features of the model may be numbered differently now. These items name their feature by its number alone, so whether they are still on the right one could not be checked: {names}. Look at them before you use the drawing."))
}

fn tie(file: &Path, model: &Model) -> std::result::Result<(Handoff, Tied), DraftError> {
    let details = handoff::load(file)?;
    let holes = model.features.holes.iter().map(|h| Round { id: &h.id, point: h.entry, direction: h.direction, diameter: h.diameter, steps: h.steps.iter().map(|s| s.d0).collect() });
    let diameters = model.features.diameters.iter().map(|d| Round { id: &d.id, point: d.a0, direction: d.axis, diameter: d.diameter, steps: vec![] });
    let tied = handoff::attach(&details, &holes.collect::<Vec<_>>(), &diameters.collect::<Vec<_>>())?;
    Ok((details, tied))
}
