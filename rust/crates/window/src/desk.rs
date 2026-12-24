//! The open drawing, on a thread of its own.
//!
//! Reading a model or working out its lines can take minutes, and the window must go on being drawn meanwhile. So
//! everything that asks something of the drawing or changes it is a job for one thread, the [`Desk`], which does them in
//! the order they were given. The window itself holds only a [`State`]: the drawing as the last finished job left it.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use dimension_document::marks::Mark;
use dimension_document::{DraftError, Kit, Result};
use dimension_geom::progress;
use dimension_sheet::value::text;
use dimension_tools::{Map, Session, Told};
use eframe::egui;
use serde_json::{Value, json};

use crate::app::App;
use crate::document::{Check, Sheet, TitleField, read};

/// The drawing as the window shows it.
#[derive(Default)]
pub struct State {
    pub sheet_ids: Vec<String>,
    /// The sheet on show. The same `Arc` comes back until something on it changes: the canvas keeps what it prepared for
    /// the graphics card for as long.
    pub sheet: Option<Arc<Sheet>>,
    /// The file the drawing was opened from or saved to.
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub has_model: bool,
    /// A view or an item is on some sheet.
    pub drawn: bool,
    /// How far the first dimension line stands off a view, in millimetres.
    pub first_offset: f64,
    pub marks: Vec<Mark>,
    /// Why the sheet cannot be shown.
    pub trouble: Option<String>,
    /// What the person should know and has not been told, such as bodies that are missing in a section.
    pub news: Vec<String>,
}

/// Where the jobs are done.
pub struct Desk {
    pub session: Session,
    /// The sheet the window shows; the first when there is none of this name.
    pub sheet: Option<String>,
    /// Sheets as they were drawn, each with the count of changes it was drawn at.
    drawn: HashMap<String, (u64, Arc<Sheet>)>,
    told: Told,
}

impl Desk {
    pub fn new(kit: Arc<Kit>) -> Desk {
        let mut session = Session::new(kit, [""; 0]);
        // The person at the keyboard chooses where files go.
        session.open_everywhere = true;
        Desk { session, sheet: None, drawn: HashMap::new(), told: Told::default() }
    }

    /// Carries out a tool: one undo step, or refused with nothing changed.
    pub fn run(&mut self, tool: &str, arguments: Value) -> Result<Map> {
        let arguments = if let Value::Object(map) = arguments { map } else { Map::new() };
        Ok(self.session.call(tool, arguments)?.values)
    }

    pub fn open(&mut self, path: &str) -> Result<Map> {
        let found = self.run("open_drawing", json!({"path": path}))?;
        self.sheet = None;
        Ok(found)
    }

    /// Loads a model, on a new drawing when there is none, and puts the usual views on a drawing without any.
    pub fn import(&mut self, path: &str) -> Result<Map> {
        if self.session.doc.drawing.sheets.is_empty() {
            self.run("new_drawing", json!({}))?;
        }
        let found = self.run("import_model", json!({"path": path}))?;
        if self.session.doc.drawing.sheets.iter().all(|s| s.views.is_empty()) {
            self.run("add_standard_views", json!({"views": ["front", "top", "right", "iso"]}))?;
        }
        Ok(found)
    }

    /// The next sheet, after the last the first.
    pub fn turn_page(&mut self) {
        let sheets = &self.session.doc.drawing.sheets;
        let at = sheets.iter().position(|s| Some(&s.id) == self.sheet.as_ref());
        self.sheet = sheets.get(at.map_or(0, |i| (i + 1) % sheets.len())).map(|s| s.id.clone());
    }

    /// The rule check and the coverage check together.
    pub fn check(&mut self) -> Result<Check> {
        serde_json::from_value(self.session.check_all()?).map_err(|e| DraftError(e.to_string()))
    }

    /// The fields of the title block, the picture beside it last.
    pub fn title_fields(&self) -> Result<Vec<TitleField>> {
        let mut fields: Vec<TitleField> = read(self.session.title_fields())?;
        let logo = self.session.doc.drawing.title.get("logo").and_then(Value::as_str).unwrap_or_default();
        fields.push(TitleField { id: "logo".into(), label: String::new(), value: logo.into() });
        Ok(fields)
    }

    /// Fills in the title block. A field that would fill itself in does so again once it is emptied, unless the template has
    /// something of its own for it: then it stays empty.
    pub fn set_title(&mut self, changes: Vec<(String, String)>, automatic: &[&str]) -> Result<Map> {
        let own = &self.session.doc.drawing.template.defaults;
        let value = |(id, text): (String, String)| {
            let again = text.is_empty() && automatic.contains(&id.as_str()) && !own.contains_key(&id);
            (id, if again { Value::Null } else { text.into() })
        };
        let mut fields: Map = changes.into_iter().map(value).collect();
        let keep = fields.shift_remove("keep").is_some();
        self.run("set_title_block", json!({"fields": fields, "keep": keep}))
    }

    /// What the annotations of one type have in one entry, on any sheet.
    fn entries<'a>(&'a self, of: &'a str, key: &'a str) -> impl Iterator<Item = &'a Value> {
        let items = self.session.doc.drawing.sheets.iter().flat_map(|s| &s.items);
        items.filter(move |i| i.get("type").and_then(Value::as_str) == Some(of)).filter_map(move |i| i.get(key))
    }

    /// The letters taken by datums, sections and details.
    pub fn letters(&self) -> Vec<String> {
        let views = self.session.doc.drawing.sheets.iter().flat_map(|s| &s.views).map(|v| v.label.clone());
        self.entries("datum", "letter").map(text).chain(views).collect()
    }

    /// The highest number on a balloon.
    pub fn last_balloon(&self) -> u64 {
        self.entries("balloon", "number").filter_map(|n| text(n).parse().ok()).max().unwrap_or(0)
    }

    /// What is known of the drawing without drawing it.
    fn outline(&self) -> State {
        let doc = &self.session.doc;
        State {
            path: doc.path.clone(),
            dirty: doc.dirty,
            has_model: doc.model.is_some(),
            drawn: doc.drawing.sheets.iter().any(|s| !s.views.is_empty() || !s.items.is_empty()),
            first_offset: doc.drawing.style.first_offset,
            sheet_ids: doc.drawing.sheets.iter().map(|s| s.id.clone()).collect(),
            ..State::default()
        }
    }

    pub fn state(&mut self) -> State {
        let mut state = self.outline();
        if !self.sheet.as_ref().is_some_and(|id| state.sheet_ids.contains(id)) {
            self.sheet = state.sheet_ids.first().cloned();
        }
        match self.session.doc.marks() {
            Ok(marks) => state.marks = marks,
            Err(why) => state.trouble = Some(why.to_string()),
        }
        match self.sheet.clone().map(|id| self.draw(id)).transpose() {
            Ok(sheet) => state.sheet = sheet,
            Err(why) => state.trouble = Some(why.to_string()),
        }
        // Only now, for a section is cut when its sheet is drawn.
        state.news = self.told.news(&self.session.doc);
        state
    }

    fn draw(&mut self, id: String) -> Result<Arc<Sheet>> {
        let now = self.session.doc.changes();
        self.drawn.retain(|_, (when, _)| *when == now);
        if let Some((_, sheet)) = self.drawn.get(&id) {
            return Ok(sheet.clone());
        }
        let boxes = self.session.doc.boxes(Some(&id))?.shown;
        let sheet = Arc::new(Sheet::new(self.session.sheet_on_show(&id)?, boxes)?);
        self.drawn.insert(id, (now, sheet.clone()));
        Ok(sheet)
    }
}

/// What the window does with what a job found.
pub type Then = Box<dyn FnOnce(&mut App) + Send>;
type Job = Box<dyn FnOnce(&mut Desk) -> Then + Send>;

/// A finished job.
pub struct Reply {
    pub state: State,
    pub then: Then,
}

/// The window's end of the line to the [`Desk`].
pub struct Line {
    /// None once the window is closing.
    jobs: Option<Sender<Job>>,
    replies: Receiver<Reply>,
    /// Jobs given and not yet answered.
    waiting: usize,
    /// What the job at hand is doing, in the words of the program's progress messages.
    doing: Arc<Mutex<String>>,
    thread: Option<JoinHandle<()>>,
}

const BROKEN: &str = "Dimension hit an internal error. If the drawing looks wrong afterwards, press Undo.";

fn say(text: String) -> Then {
    Box::new(move |app| app.message(text))
}

impl Line {
    /// Starts the thread. The program's data is read there too, so that the window need not wait for it.
    pub fn open(ctx: &egui::Context, kit: impl FnOnce() -> Result<Arc<Kit>> + Send + 'static) -> Line {
        let (jobs, given) = channel::<Job>();
        let (answer, replies) = channel();
        let doing = Arc::new(Mutex::new(String::new()));
        let (words, window) = (doing.clone(), ctx.clone());
        progress::set_listener(Some(Arc::new(move |_, text| {
            text.clone_into(&mut words.lock().unwrap_or_else(PoisonError::into_inner));
            window.request_repaint();
        })));
        let window = ctx.clone();
        let thread = std::thread::spawn(move || {
            let mut desk = match kit() {
                Ok(kit) => Desk::new(kit),
                Err(why) => {
                    // Nothing can be done without the data: every job is answered with the reason.
                    while given.recv().is_ok() {
                        let _ = answer.send(Reply { state: State::default(), then: say(why.to_string()) });
                        window.request_repaint();
                    }
                    return;
                }
            };
            for job in given {
                // A fault of the program must not take the window down with it.
                let then = catch_unwind(AssertUnwindSafe(|| job(&mut desk))).unwrap_or_else(|_| say(BROKEN.into()));
                let state = catch_unwind(AssertUnwindSafe(|| desk.state())).unwrap_or_else(|_| State { trouble: Some(BROKEN.into()), ..desk.outline() });
                if answer.send(Reply { state, then }).is_err() {
                    return; // the window is gone
                }
                window.request_repaint();
            }
        });
        Line { jobs: Some(jobs), replies, waiting: 0, doing, thread: Some(thread) }
    }

    pub fn give<T: Send + 'static>(&mut self, job: impl FnOnce(&mut Desk) -> T + Send + 'static, then: impl FnOnce(&mut App, T) + Send + 'static) {
        if self.waiting == 0 {
            self.doing.lock().unwrap_or_else(PoisonError::into_inner).clear();
        }
        let job = Box::new(move |desk: &mut Desk| -> Then {
            let found = job(desk);
            Box::new(move |app| then(app, found))
        });
        if self.jobs.as_ref().is_some_and(|jobs| jobs.send(job).is_ok()) {
            self.waiting += 1;
        }
    }

    /// The next finished job, waiting for it no longer than this.
    pub fn answer(&mut self, patience: Duration) -> Option<Reply> {
        let reply = (self.waiting > 0).then(|| self.replies.recv_timeout(patience).ok())??;
        self.waiting -= 1;
        Some(reply)
    }

    pub fn busy(&self) -> bool {
        self.waiting > 0
    }

    pub fn doing(&self) -> String {
        self.doing.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.jobs = None;
        // Closing in the middle of a long job was the person's wish: it ends with the program.
        if !self.busy()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}
