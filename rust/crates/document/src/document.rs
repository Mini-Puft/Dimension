//! The open drawing with its model, its undo steps and what is worked out from it.

use std::collections::{BTreeSet, HashMap};
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use dimension_geom::geom2d as g;
use dimension_geom::model::Model;
use dimension_geom::project::{Ent2, EntKind};
use dimension_library::handoff::{Handoff, Tied};
use dimension_sheet::drawing::{Drawing, Sheet, dump_drawing, load_drawing_text};
use dimension_sheet::style::{Style, make_style};

use dimension_place::{Layout, ViewRT};
use crate::anchors::anchor_at;
use crate::kit::Kit;
use crate::sheets::Paper;
use crate::{DraftError, Map, Result, marks, paths, refuse};

/// How many steps can be taken back.
const STEPS: usize = 200;

/// One undo step: the drawing as it was, with the file it belonged to.
#[derive(Clone)]
struct Step {
    drawing: Drawing,
    path: Option<PathBuf>,
}

/// The open drawing and every operation on it. The tools and the window both call this.
pub struct Document {
    /// Changed only by the operations here, or between [`Document::snapshot`] and [`Document::changed`].
    pub drawing: Drawing,
    pub model: Option<Arc<Model>>,
    pub path: Option<PathBuf>,
    /// There is something to save.
    pub dirty: bool,
    /// Review marks the last save took over from the file on disk.
    pub merged_marks: Vec<u32>,
    /// Title block entries kept with the drawing that its design has no box for, as the last `set_title` found them.
    pub not_shown: Vec<String>,
    /// What the CAD program handed over beside the model, and which features it belongs to.
    pub handoff: Option<Handoff>,
    pub handoff_tied: Option<Tied>,
    pub handoff_problem: Option<String>,
    pub(crate) kit: Arc<Kit>,
    /// What the drawing file looked like when it was last read or written here.
    pub(crate) stamp: Option<(SystemTime, u64)>,
    /// What the drawing file held then, but for the review marks.
    pub(crate) held: Option<serde_json::Value>,
    /// Review marks deleted here since then, and those resized or moved here.
    pub(crate) dropped_marks: BTreeSet<u32>,
    pub(crate) reshaped_marks: BTreeSet<u32>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// While tables are rebuilt as part of another change, that change is the one undo step.
    pub(crate) one_step: bool,
    layouts: HashMap<String, Arc<Layout>>,
    changes: u64,
}

/// The state to come back to when a call is refused half way.
pub struct Checkpoint {
    depth: usize,
    redo: Vec<Step>,
    dirty: bool,
}

/// A view as it is drawn. Keeps the layout it belongs to.
#[derive(Clone)]
pub struct Shown {
    layout: Arc<Layout>,
    at: usize,
}

impl Shown {
    pub(crate) fn find(layout: &Arc<Layout>, view: &str) -> Option<Shown> {
        layout.views.get_index_of(view).map(|at| Shown { layout: layout.clone(), at })
    }

    pub fn layout(&self) -> &Arc<Layout> {
        &self.layout
    }
}

impl Deref for Shown {
    type Target = ViewRT;

    fn deref(&self) -> &ViewRT {
        &self.layout.views[self.at]
    }
}

impl Document {
    /// No drawing yet: the first thing to do is [`Document::start`] or [`Document::open`].
    pub fn new(kit: Arc<Kit>) -> Document {
        Document {
            drawing: Drawing::new(Style::default(), kit.standard_block()),
            model: None,
            path: None,
            dirty: false,
            merged_marks: vec![],
            not_shown: vec![],
            handoff: None,
            handoff_tied: None,
            handoff_problem: None,
            kit,
            stamp: None,
            held: None,
            dropped_marks: BTreeSet::new(),
            reshaped_marks: BTreeSet::new(),
            undo: vec![],
            redo: vec![],
            one_step: false,
            layouts: HashMap::new(),
            changes: 0,
        }
    }

    /// Where a size that stands for several equal features ("6X .125") could be measured as well: the anchors on each of the
    /// others that this view shows.
    pub fn equal_places(&mut self, id: &str, sheet: Option<&str>) -> Result<Vec<[Map; 2]>> {
        const MANY: usize = 7;
        let layout = self.layout(sheet)?;
        let Some(item) = self.drawing.sheet(sheet)?.item(id) else { return Ok(vec![]) };
        let word = |of: &Map, key: &str| of.get(key).and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let several = word(item, "prefix").trim_end().strip_suffix(['X', 'x']).is_some_and(|n| n.parse::<u32>().is_ok_and(|n| n > 1));
        let (Some(rt), true) = (layout.views.get(&word(item, "view")), several) else { return Ok(vec![]) };
        let end = |key: &str| Some(word(item.get(key)?.as_object()?, "ref"));
        let line = |id: String| rt.entity(&id).filter(|e| e.kind == EntKind::Line);
        let (Some(a), Some(b)) = (end("a").and_then(line), end("b").and_then(line)) else { return Ok(vec![]) };
        let close = |p: g::Pt, q: g::Pt| g::dist(p, q) < 1e-3;
        // The same two lines, moved by one step.
        let shifted = |of: &Ent2, like: &Ent2, by: g::Pt| {
            let (p, q) = (g::add(like.p0, by), g::add(like.p1, by));
            close(of.p0, p) && close(of.p1, q) || close(of.p0, q) && close(of.p1, p)
        };
        let entities = rt.geom.entities();
        let lines = || entities.by_id.values().filter(|e| e.kind == EntKind::Line && e.visible == a.visible);
        let mut found: Vec<(f64, [Map; 2])> = vec![];
        for one in lines().filter(|e| e.id != a.id && e.id != b.id) {
            let by = g::sub(one.mid(), a.mid());
            if !shifted(one, &a, by) {
                continue;
            }
            if let Some(two) = lines().find(|e| shifted(e, &b, by)) {
                found.push((g::dist(by, [0.0, 0.0]), [anchor_at(rt, &one.id, "auto"), anchor_at(rt, &two.id, "auto")]));
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.truncate(MANY);
        Ok(found.into_iter().map(|f| f.1).collect())
    }

    /// The other outline line of the round face an item points at: what is said of a cylinder or a cone may point at either.
    /// (A weld is at its joint and nowhere else, and so is anything that points at the end of a line: a corner.)
    pub fn other_flank(&mut self, id: &str, sheet: Option<&str>) -> Result<Option<Map>> {
        /// A place given by its coordinates this near to a line stands on it, in mm.
        const ON_LINE: f64 = 0.05;
        let layout = self.layout(sheet)?;
        let Some(item) = self.drawing.sheet(sheet)?.item(id) else { return Ok(None) };
        let word = |of: &Map, key: &str| of.get(key).and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let (Some(rt), Some(target)) = (layout.views.get(&word(item, "view")), item.get("target").and_then(|t| t.as_object())) else { return Ok(None) };
        if ["weld", "datum_target"].contains(&word(item, "type").as_str()) {
            return Ok(None);
        }
        let mut named = word(target, "ref");
        if named.is_empty() {
            let tip = layout.find(id).and_then(|p| p.arrows.first()).map(|(tip, _)| rt.from_sheet(*tip));
            let lines = rt.geom.entities().by_id.values().filter(|e| e.kind == EntKind::Line && e.id.contains(".s"));
            named = tip.and_then(|p| lines.min_by(|a, b| g::point_seg_dist(p, a.p0, a.p1).total_cmp(&g::point_seg_dist(p, b.p0, b.p1))).filter(|e| g::point_seg_dist(p, e.p0, e.p1) < ON_LINE && [e.p0, e.p1].iter().all(|end| g::dist(p, *end) > ON_LINE))).map_or(String::new(), |e| e.id.clone());
        }
        let twin = named.strip_suffix(".s1").map(|f| format!("{f}.s2")).or_else(|| named.strip_suffix(".s2").map(|f| format!("{f}.s1")));
        let shown = |id: &String| rt.entity(id).is_some_and(|e| e.kind == EntKind::Line && e.visible == dimension_geom::project::Seen::Visible);
        Ok(twin.filter(shown).map(|id| anchor_at(rt, &id, "auto")))
    }

    /// Points the leader of an item at another place, from where the program chooses.
    pub fn point_at(&mut self, id: &str, sheet: Option<&str>, target: Map) -> Result<()> {
        self.snapshot();
        if let Some(item) = self.drawing.sheet_mut(sheet)?.items.iter_mut().find(|i| i.get("id").is_some_and(|v| *v == id)) {
            for key in ["angle", "length", "variant", "along"] {
                item.shift_remove(key);
            }
            item.insert("target".into(), target.into());
        }
        self.changed();
        Ok(())
    }

    /// Measures a dimension between other anchors; what else it says stays.
    pub fn measure_between(&mut self, id: &str, sheet: Option<&str>, [a, b]: [Map; 2]) -> Result<()> {
        self.snapshot();
        if let Some(item) = self.drawing.sheet_mut(sheet)?.items.iter_mut().find(|i| i.get("id").is_some_and(|v| *v == id)) {
            item.insert("a".into(), a.into());
            item.insert("b".into(), b.into());
        }
        self.changed();
        Ok(())
    }

    /// A copy to try something on, without the steps back.
    pub fn scratch(&self) -> Document {
        Document {
            drawing: self.drawing.clone(),
            model: self.model.clone(),
            path: self.path.clone(),
            handoff: self.handoff.clone(),
            handoff_tied: self.handoff_tied.clone(),
            layouts: self.layouts.clone(),
            changes: self.changes,
            one_step: true,
            ..Document::new(self.kit.clone())
        }
    }

    pub fn kit(&self) -> &Arc<Kit> {
        &self.kit
    }

    // ---- undo ------------------------------------------------------------------

    /// Begins a change that can be taken back.
    pub fn snapshot(&mut self) {
        if self.one_step {
            return;
        }
        self.undo.push(self.step());
        if self.undo.len() > STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Carries out several changes as one undo step.
    pub fn as_one_step<T>(&mut self, work: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.snapshot();
        let quiet = std::mem::replace(&mut self.one_step, true);
        let done = work(self);
        self.one_step = quiet;
        done
    }

    /// Puts back a drawing that was kept before something was tried.
    pub fn put_back(&mut self, drawing: Drawing) {
        self.drawing = drawing;
        self.changed();
    }

    fn step(&self) -> Step {
        Step { drawing: self.drawing.clone(), path: self.path.clone() }
    }

    /// The drawing as its file would give it back: what is taken back is what would have been saved.
    pub(crate) fn reread(&self, drawing: &Drawing) -> Result<Drawing> {
        self.read_drawing(&dump_drawing(drawing))
    }

    /// A drawing from the text of its file, with its review marks put into shape.
    pub(crate) fn read_drawing(&self, text: &str) -> Result<Drawing> {
        let mut drawing = load_drawing_text(text, &self.kit.data)?;
        for mark in &mut drawing.markups {
            *mark = marks::clean(mark).map_err(|why| DraftError(format!("The drawing file is damaged: {why}")))?;
        }
        Ok(drawing)
    }

    fn restore(&mut self, step: Step) -> Result<()> {
        self.drawing = self.reread(&step.drawing)?;
        self.path = step.path;
        Ok(())
    }

    /// The drawing is not what it was: layouts are worked out again when asked for.
    pub fn changed(&mut self) {
        self.changes += 1;
        self.layouts.clear();
        self.dirty = true;
    }

    /// Goes up with every change, so that what was found out about the drawing can be kept until it is stale.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// Takes the change that is being made off again.
    pub(crate) fn rollback(&mut self) -> Result<()> {
        if let Some(step) = self.undo.pop() {
            self.drawing = self.reread(&step.drawing)?;
        }
        self.layouts.clear();
        Ok(())
    }

    /// Rolls back and gives the error to answer with.
    pub(crate) fn undone(&mut self, why: impl Into<String>) -> DraftError {
        self.rollback().err().unwrap_or_else(|| DraftError(why.into()))
    }

    /// False when there is nothing to take back.
    pub fn undo(&mut self) -> Result<bool> {
        let Some(step) = self.undo.pop() else { return Ok(false) };
        self.redo.push(self.step());
        self.restore(step)?;
        self.after_restore()?;
        Ok(true)
    }

    /// False when there is nothing to do again.
    pub fn redo(&mut self) -> Result<bool> {
        let Some(step) = self.redo.pop() else { return Ok(false) };
        self.undo.push(self.step());
        self.restore(step)?;
        self.after_restore()?;
        Ok(true)
    }

    /// How many steps can be taken back, and how many forward again.
    pub fn steps(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub(crate) fn forget_steps(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    fn after_restore(&mut self) -> Result<()> {
        self.changed();
        if self.drawing.model_path.as_deref().unwrap_or("").is_empty() {
            return Ok(());
        }
        let want = self.model_file().unwrap_or_default();
        if let Some(have) = self.model.as_ref().and_then(|m| m.path.as_ref()) {
            if paths::same_file(have, &want) {
                return Ok(());
            }
            if !want.is_file() && paths::name(&want).to_lowercase() == paths::name(have).to_lowercase() {
                // The stored path is relative to a drawing file this drawing no longer has: it is the model already loaded.
                return Ok(());
            }
        }
        self.load_referenced_model()
    }

    /// Where a call starts, for [`Document::roll_back`].
    pub fn checkpoint(&self) -> Checkpoint {
        Checkpoint { depth: self.undo.len(), redo: self.redo.clone(), dirty: self.dirty }
    }

    /// A refused call changes nothing: whatever it had already put on the sheet is taken off again.
    pub fn roll_back(&mut self, to: Checkpoint) -> Result<()> {
        if self.undo.len() <= to.depth {
            return Ok(());
        }
        let first = self.undo.split_off(to.depth).swap_remove(0);
        self.restore(first)?;
        self.redo = to.redo;
        self.layouts.clear();
        self.dirty = to.dirty;
        Ok(())
    }

    // ---- what is worked out from the drawing -------------------------------------

    pub fn need_model(&self) -> Result<&Arc<Model>> {
        self.model.as_ref().ok_or_else(|| DraftError::new("No model is loaded. Call import_model with the path of a STEP file first."))
    }

    /// Everything on a sheet, placed; the first sheet when none is named.
    pub fn layout(&mut self, sheet: Option<&str>) -> Result<Arc<Layout>> {
        let sheet = self.drawing.sheet(sheet)?;
        if let Some(layout) = self.layouts.get(&sheet.id) {
            return Ok(layout.clone());
        }
        let layout = Arc::new(Layout::new(&self.drawing, sheet, self.model.as_ref(), &self.kit.resources)?);
        self.layouts.insert(sheet.id.clone(), layout.clone());
        Ok(layout)
    }

    pub(crate) fn forget_layout(&mut self, sheet: &str) {
        self.layouts.remove(sheet);
    }

    /// A view as it is drawn.
    pub fn view(&mut self, id: &str) -> Result<Shown> {
        let sheet = self.drawing.find_view(id)?.0.id.clone();
        let layout = self.layout(Some(&sheet))?;
        Shown::find(&layout, id).ok_or_else(|| DraftError(format!("View {id} could not be drawn. Call check_drawing for the reason.")))
    }

    // ---- a new drawing -------------------------------------------------------------

    /// Starts a drawing with one sheet. The loaded model stays.
    pub fn start(&mut self, standard: &str, units: &str, paper: &Paper, projection: Option<&str>) -> Result<()> {
        let style = make_style(standard, units, &Map::new())?;
        let usual = if style.standard.word() == "ASME" { "third_angle" } else { "first_angle" };
        let projection = projection.filter(|p| !p.is_empty()).unwrap_or(usual);
        if !["third_angle", "first_angle"].contains(&projection) {
            refuse!("Projection must be third_angle or first_angle.");
        }
        let spec = paper.spec()?;
        let mut drawing = Drawing::new(style, self.kit.standard_block());
        drawing.projection = projection.into();
        drawing.sheets.push(Sheet::new("S1", spec));
        self.replace(drawing);
        Ok(())
    }

    /// Starts a drawing from a template's sheet set-up. The loaded model stays, as with [`Document::start`].
    pub fn start_from(&mut self, template: Drawing) {
        self.replace(template);
    }

    fn replace(&mut self, mut drawing: Drawing) {
        if !self.drawing.sheets.is_empty() {
            self.snapshot(); // nothing to go back to before the very first drawing
        }
        let old = &mut self.drawing;
        drawing.model_path = old.model_path.take();
        drawing.model_digest = old.model_digest.take();
        drawing.front = std::mem::take(&mut old.front);
        drawing.up = std::mem::take(&mut old.up);
        drawing.model_options = std::mem::take(&mut old.model_options);
        if let Some(path) = self.model.as_ref().and_then(|m| m.path.as_ref()) {
            // The new drawing has no file yet for a relative path to start from.
            drawing.model_path = Some(paths::shown(path));
        }
        self.drawing = drawing;
        self.path = None;
        self.changed();
    }
}
