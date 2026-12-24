//! One open drawing plus the folders this session may write to, and how a tool is carried out on it.

use std::cell::OnceCell;
use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use dimension_document::{Document, DraftError, Kit, Map, Result, paths};
use dimension_geom::model::Model;
use dimension_library::{RuleBook, Standards};
use dimension_library::standards::added_folder;
use dimension_review::Severity;
use dimension_sheet::templates::TemplateFolder;
use dimension_sheet::value::quoted;
use serde_json::{Value, json};

use crate::args::Args;
use crate::presence::{self, Opened};
use crate::tool::{Answer, Tool, find, map, refuse};

/// Shows a drawing file to the person.
pub type ShowWindow = Box<dyn FnMut(&Path) -> Result<Opened>>;

pub struct Session {
    pub doc: Document,
    /// Folders given at the start, or allowed since.
    pub allowed: Vec<PathBuf>,
    /// The person's own window asks where to save and may write anywhere.
    pub open_everywhere: bool,
    /// How `open_for_review` shows the drawing: by starting the window, unless a test puts its own here.
    pub show_window: ShowWindow,
    /// Another folder for the templates than the person's own.
    pub template_folder: Option<PathBuf>,
    pub standards: Standards,
    rules: OnceCell<RuleBook>,
    told: Told,
}

/// Notes about a model that were passed on already. Each is said once, and again when the model is read afresh.
#[derive(Default)]
pub struct Told {
    model: Weak<Model>,
    notes: HashSet<String>,
}

impl Told {
    /// The notes that are new since the last time.
    pub fn news(&mut self, doc: &Document) -> Vec<String> {
        let model = doc.model.as_ref().map(Arc::downgrade).unwrap_or_default();
        if !self.model.ptr_eq(&model) {
            *self = Told { model, notes: HashSet::new() };
        }
        let now = doc.notes();
        // One that is gone may come back.
        self.notes.retain(|note| now.contains(note));
        now.into_iter().filter(|note| self.notes.insert(note.clone())).collect()
    }
}

/// Tools that replace the drawing or walk through its steps: there is nothing of theirs to take off the sheet.
const NOT_TAKEN_BACK: [&str; 4] = ["undo", "redo", "new_drawing", "open_drawing"];

impl Session {
    pub fn new(kit: Arc<Kit>, allowed: impl IntoIterator<Item = impl AsRef<Path>>) -> Session {
        Session {
            standards: Standards::new(kit.data.path()).with_added(added_folder()),
            doc: Document::new(kit),
            allowed: allowed.into_iter().map(|p| paths::resolved(p.as_ref())).collect(),
            open_everywhere: false,
            show_window: Box::new(presence::show_window),
            template_folder: None,
            rules: OnceCell::new(),
            told: Told::default(),
        }
    }

    /// Adds a folder this session may always write to (what --allow does at the start).
    pub fn allow(&mut self, folder: &Path) {
        add(&mut self.allowed, paths::resolved(folder));
    }

    /// Folders this session may write to now: those given at the start, plus where the open drawing and its model are.
    pub fn roots(&self) -> Vec<PathBuf> {
        let mut out = self.allowed.clone();
        for folder in [self.folder(), self.model_folder()].into_iter().flatten() {
            add(&mut out, paths::resolved(&folder));
        }
        out
    }

    /// Where the open drawing is.
    fn folder(&self) -> Option<PathBuf> {
        Some(parent(self.doc.path.as_ref()?))
    }

    fn model_folder(&self) -> Option<PathBuf> {
        Some(parent(self.doc.model.as_ref()?.path.as_ref()?))
    }

    /// The full path of a file that is to be written, when this session may write it and it has one of the endings.
    pub fn writable(&self, path: &str, endings: &[&str]) -> Result<PathBuf> {
        if path.trim().is_empty() {
            refuse!("Give the file to write, for example 'D:/drawings/shaft.pdf'.");
        }
        let mut target = paths::from_home(path);
        if !target.is_absolute() {
            // A bare file name goes beside the open drawing, or beside its model, before any other allowed folder.
            let base = self.folder().or_else(|| self.model_folder()).or_else(|| self.roots().into_iter().next());
            target = base.or_else(|| std::env::current_dir().ok()).unwrap_or_default().join(target);
        }
        let target = paths::resolved(&target);
        let name = paths::name(&target);
        if name.contains(':') {
            refuse!("A file name cannot contain a colon."); // 'x.bat:y.pdf' would hide the file in a stream of x.bat
        }
        if !endings.contains(&&*paths::ending(&target)) {
            let mut endings: Vec<_> = endings.iter().map(|e| format!(".{e}")).collect();
            endings.sort_unstable();
            refuse!("Dimension only writes {} files; {name} is not one of those.", endings.join(", "));
        }
        let roots = self.roots();
        if !self.open_everywhere && !roots.iter().any(|root| target.ancestors().any(|folder| paths::same_file(folder, root))) {
            let roots = if roots.is_empty() { "none yet".into() } else { roots.iter().map(|r| paths::shown(r)).collect::<Vec<_>>().join(", ") };
            refuse!("{} is outside the folders this session may write to ({roots}). Files can be written next to the model or drawing that is open, or in a folder given with --allow when the server was started.", target.display());
        }
        Ok(target)
    }

    /// The rule book, read when it is first asked for.
    pub fn rules(&self) -> Result<&RuleBook> {
        if self.rules.get().is_none() {
            let book = RuleBook::open(self.doc.kit().data.path())?;
            return Ok(self.rules.get_or_init(|| book));
        }
        self.rules.get().ok_or_else(|| DraftError::new("The rule book cannot be read."))
    }

    pub fn templates(&self) -> Result<TemplateFolder> {
        let data = &self.doc.kit().data;
        Ok(match &self.template_folder {
            Some(folder) => TemplateFolder::at(folder, data),
            None => TemplateFolder::standard(data)?,
        })
    }

    /// There is something on the sheets that no file has.
    pub(crate) fn unsaved_work(&self) -> bool {
        self.doc.dirty && self.anything_drawn()
    }

    pub(crate) fn anything_drawn(&self) -> bool {
        self.doc.drawing.sheets.iter().any(|sheet| !sheet.views.is_empty() || !sheet.items.is_empty())
    }

    /// Carries out a tool. A refused call changes nothing: whatever it had already put on the sheet is taken off again.
    pub fn call(&mut self, name: &str, arguments: Map) -> Result<Answer> {
        let Some(tool) = find(name) else { refuse!("There is no tool named {}.", quoted(name)) };
        let mut args = Args::check(tool, arguments)?;
        crate::sense::check(self, tool, &mut args)?;
        let start = self.doc.checkpoint();
        let done = self.run(tool, &args);
        if done.is_err() && !NOT_TAKEN_BACK.contains(&name) {
            self.doc.roll_back(start)?;
        }
        done.map(|answer| self.with_news(answer))
    }

    /// Adds what came up meanwhile: bodies that are missing in a section, a view that took too long.
    fn with_news(&mut self, mut answer: Answer) -> Answer {
        let news = self.told.news(&self.doc);
        if !news.is_empty() {
            let mut notes = answer.values.get("notes").and_then(Value::as_array).cloned().unwrap_or_default();
            notes.extend(news.into_iter().map(Value::from).filter(|n| !notes.contains(n)).collect::<Vec<_>>());
            answer.values.insert("notes".into(), notes.into());
        }
        answer
    }

    /// A fault of the program must not take the server or the window down with it.
    fn run(&mut self, tool: &Tool, args: &Args) -> Result<Answer> {
        let done = catch_unwind(AssertUnwindSafe(|| (tool.run)(self, args)));
        done.unwrap_or_else(|why| {
            let why = why.downcast_ref::<String>().cloned().or_else(|| why.downcast_ref::<&str>().map(|s| (*s).into())).unwrap_or_default();
            refuse!("Dimension hit an internal error in {}: {why}. If the drawing looks wrong afterwards, call undo.", tool.name)
        })
    }

    /// The answer about something added or changed, with the rules it breaks.
    pub(crate) fn done(&mut self, item: Map) -> Result<Answer> {
        let ids = id_of(&item).into_iter().collect::<Vec<_>>();
        Ok(self.with_violations(item, &ids))
    }

    pub(crate) fn done_all(&mut self, items: Vec<Map>) -> Result<Answer> {
        let ids: Vec<_> = items.iter().filter_map(id_of).collect();
        Ok(self.with_violations(map! {"added": items}, &ids))
    }

    fn with_violations(&mut self, mut out: Map, ids: &[String]) -> Answer {
        let named = |id: &Option<String>| id.as_ref().is_some_and(|id| ids.contains(id));
        // A drawing that cannot be checked says so when check_drawing is called, not here.
        let mut found = dimension_review::check(&mut self.doc, None).unwrap_or_default();
        found.retain(|f| f.severity == Severity::Error && (named(&f.item) || named(&f.other_item)));
        let broken = !found.is_empty();
        out.insert("rule_violations".into(), json!(found));
        if broken {
            out.insert("next".into(), "Fix the violations above (each has a suggested fix), or call check_drawing for the full list.".into());
        }
        out.into()
    }

    /// Says at once when a view was put off the sheet, on another view or off its projection line.
    pub(crate) fn with_view_warnings(&mut self, mut out: Map, views: &[String]) -> Answer {
        let mut found = dimension_review::check(&mut self.doc, None).unwrap_or_default();
        found.retain(|f| f.item.is_none() && f.view.as_ref().is_some_and(|v| views.contains(v)) && ["OFF_SHEET", "VIEW_MISALIGNED", "VIEW_OVERLAP", "TITLE_OVERLAP"].contains(&f.code));
        let warnings: Vec<_> = (found.into_iter())
            .map(|f| {
                let mut row = map! {"code": f.code, "message": f.message};
                row.extend(f.fix.map(|fix| ("fix".into(), fix.into())));
                row
            })
            .collect();
        if !warnings.is_empty() {
            out.insert("warnings".into(), json!(warnings));
        }
        out.into()
    }
}

fn id_of(item: &Map) -> Option<String> {
    item.get("id")?.as_str().map(Into::into)
}

fn add(folders: &mut Vec<PathBuf>, folder: PathBuf) {
    if !folders.iter().any(|have| paths::same_file(have, &folder)) {
        folders.push(folder);
    }
}

fn parent(file: &Path) -> PathBuf {
    file.parent().unwrap_or(file).to_owned()
}
