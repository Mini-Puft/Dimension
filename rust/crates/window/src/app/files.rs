//! Opening, saving, importing and exporting, and noticing that the drawing's file changed.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use dimension_document::marks::{Status, counts, plural};
use dimension_document::paths;
use dimension_tools::presence::call_window;
use eframe::egui;
use serde_json::json;

use super::{App, Dock};
use crate::ask::{Answer, Ask, Question};
use crate::review::waiting;
use crate::watch::Heard;

/// What happens once the drawing is saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum After {
    Nothing,
    New,
    Open(PathBuf),
    Close,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileQuestion {
    Open,
    Import,
    Reimport,
    Save(After),
    Export,
    /// A document for the library.
    Standard,
}

/// Asks the person for a file. The answer comes through the channel, so that the window goes on being drawn meanwhile.
pub trait Chooser {
    fn choose(&mut self, ctx: &egui::Context, question: &FileQuestion) -> Receiver<Option<PathBuf>>;
}

/// The file windows of Windows itself.
pub struct WindowsFiles;

impl Chooser for WindowsFiles {
    fn choose(&mut self, ctx: &egui::Context, question: &FileQuestion) -> Receiver<Option<PathBuf>> {
        const MODEL: &[&str] = &["step", "stp", "iges", "igs"];
        let (title, save, kinds): (_, _, &[(&str, &[&str])]) = match question {
            FileQuestion::Open => ("Open drawing", false, &[("Dimension drawing", &["dsd"])]),
            FileQuestion::Import => ("Import model", false, &[("STEP or IGES", MODEL)]),
            FileQuestion::Reimport => ("Revised model", false, &[("STEP or IGES", MODEL)]),
            FileQuestion::Standard => ("Add your standards", false, &[("Markdown or PDF", &["md", "markdown", "pdf"]), ("Markdown (best)", &["md", "markdown"]), ("PDF", &["pdf"])]),
            FileQuestion::Save(_) => ("Save drawing", true, &[("Dimension drawing", &["dsd"])]),
            FileQuestion::Export => ("Export", true, &[("PDF", &["pdf"]), ("DXF", &["dxf"]), ("SVG", &["svg"]), ("PNG", &["png"])]),
        };
        let mut dialog = rfd::FileDialog::new().set_title(title);
        for (name, endings) in kinds {
            dialog = dialog.add_filter(*name, endings);
        }
        let (sender, receiver) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let path = if save { dialog.save_file() } else { dialog.pick_file() };
            // Nobody listens any more when the window was closed meanwhile.
            let _ = sender.send(path);
            ctx.request_repaint();
        });
        receiver
    }
}

pub struct Files {
    chooser: Box<dyn Chooser>,
    /// The file window that is open.
    open: Option<(FileQuestion, Receiver<Option<PathBuf>>)>,
}

impl Files {
    pub(super) fn new(chooser: Box<dyn Chooser>) -> Self {
        Self { chooser, open: None }
    }

    pub(super) fn ask(&mut self, ctx: &egui::Context, question: FileQuestion) {
        if self.open.is_none() {
            let answer = self.chooser.choose(ctx, &question);
            self.open = Some((question, answer));
        }
    }

    fn answer(&mut self) -> Option<(FileQuestion, Option<PathBuf>)> {
        let (_, receiver) = self.open.as_ref()?;
        let path = match receiver.try_recv() {
            Ok(path) => path,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => None,
        };
        self.open.take().map(|(question, _)| (question, path))
    }
}

impl App {
    /// What came from outside: a file dropped on the window, the answer of a file window, a call from another program, and a
    /// drawing file that was written. What concerns the drawing waits until the drawing is ready for it.
    pub(super) fn news(&mut self, ctx: &egui::Context) {
        while let Some(heard) = self.watch.heard() {
            match heard {
                Heard::Called => self.come_forward(ctx),
                Heard::Written => self.file_written = true,
            }
        }
        if self.line.busy() || !self.questions.is_empty() {
            return;
        }
        if let Some(path) = self.dropped.take() {
            self.take(&path);
        } else if let Some((question, Some(path))) = self.files.answer() {
            self.file_chosen(question, path);
        } else if std::mem::take(&mut self.file_written) {
            // The window's own saving is nothing new to the drawing.
            self.work(|desk| desk.session.doc.disk_changed(), |app, changed| if changed { app.file_changed() });
        }
    }

    fn file_chosen(&mut self, question: FileQuestion, path: PathBuf) {
        match question {
            FileQuestion::Open => self.may_discard("opening another drawing", After::Open(path)),
            FileQuestion::Import => self.import(&path),
            FileQuestion::Reimport => self.run("reimport_model", json!({"path": path}), |app, _| app.check()),
            FileQuestion::Save(after) => {
                let path = if paths::ending(&path) == "dsd" { path } else { PathBuf::from(format!("{}.dsd", path.display())) };
                self.save_to(Some(path), after);
            }
            FileQuestion::Standard => if let Some(library) = &mut self.library {
                library.add(&self.ctx, path);
            },
            FileQuestion::Export => self.run("export_drawing", json!({"path": path}), |_, _| {}),
        }
    }

    /// The agent asked for this drawing to be shown, and this window has it.
    fn come_forward(&mut self, ctx: &egui::Context) {
        use egui::{UserAttentionType, ViewportCommand};
        for command in [ViewportCommand::Minimized(false), ViewportCommand::Focus, ViewportCommand::RequestUserAttention(UserAttentionType::Informational)] {
            ctx.send_viewport_cmd(command);
        }
        self.invite_review();
    }

    /// The program was started, perhaps with a file named on its command line. The window is up before the file is read.
    pub fn started_with(&mut self, file: Option<&Path>, review: bool) {
        let patience = std::mem::replace(&mut self.patience, Duration::ZERO);
        match file {
            Some(file) => self.take(file),
            // Without a drawing the program's data is read all the same: should it be missing, that is said at once.
            None => self.work(|_| (), |_, ()| {}),
        }
        self.patience = patience;
        if review {
            self.when_done(|app| if app.state.path.is_some() { app.invite_review() });
        }
    }

    /// A file named on the command line or dropped on the window.
    pub fn take(&mut self, path: &Path) {
        match &*paths::ending(path) {
            "step" | "stp" | "iges" | "igs" => self.import(path),
            "dsd" => self.may_discard("opening another drawing", After::Open(path.to_owned())),
            _ => self.message(format!("{} is neither a Dimension drawing (.dsd) nor a STEP or IGES model.", paths::name(path))),
        }
    }

    pub(super) fn new_drawing(&mut self) {
        self.may_discard("starting a new drawing", After::New);
    }

    /// Ask about unsaved changes, then go on (saved, or the person chose to discard them).
    fn may_discard(&mut self, what: &str, after: After) {
        if !self.state.dirty || !self.state.drawn {
            return self.go_on(after);
        }
        let ask = Ask::Message { text: format!("Save changes before {what}?"), buttons: &["Save", "Discard", "Cancel"] };
        self.ask(Question::new("Dimension", ask, move |app, answer| match answer {
            Answer::Button("Save") => app.save(after),
            Answer::Button("Discard") => app.go_on(after),
            _ => {}
        }));
    }

    fn go_on(&mut self, after: After) {
        match after {
            After::Nothing => {}
            After::New => {
                self.note_cancelled();
                self.run("new_drawing", json!({}), |app, _| app.canvas.fit_soon());
            }
            After::Open(path) => self.open_path(&path),
            After::Close => self.leaving = true,
        }
    }

    pub fn open_path(&mut self, path: &Path) {
        // One window for one drawing: another that has it is brought to the front.
        if !self.state.path.as_ref().is_some_and(|own| paths::same_file(own, path)) && call_window(path) {
            self.status = format!("{} is open in another window, which was asked to come to the front.", paths::name(path));
            return;
        }
        self.note_cancelled();
        let path = paths::shown(path);
        self.work(move |desk| desk.open(&path), |app, done| app.if_done(done, |app, found| {
            app.canvas.focus = None;
            app.canvas.selection = None;
            app.found.clear();
            app.canvas.fit_soon();
            // Say what review notes wait in it, and show the panel when the agent asked something.
            if counts(&app.state.marks).question > 0 {
                app.show_dock(Dock::Review);
            }
            if let Some(words) = waiting(&app.state.marks) {
                app.status = words;
            }
            // A model that changed or is missing.
            let notes: Vec<_> = found.get("notes").and_then(|n| n.as_array()).into_iter().flatten().filter_map(|n| n.as_str()).collect();
            if !notes.is_empty() {
                app.message(notes.join("\n\n"));
            }
        }));
    }

    pub fn import(&mut self, path: &Path) {
        let path = paths::shown(path);
        self.work(move |desk| desk.import(&path), |app, done| {
            app.canvas.fit_soon();
            app.if_done(done, |_, _| {});
        });
    }

    pub(super) fn save(&mut self, after: After) {
        if self.state.path.is_none() {
            let ctx = self.ctx.clone();
            self.files.ask(&ctx, FileQuestion::Save(after));
        } else {
            self.save_to(None, after);
        }
    }

    fn save_to(&mut self, path: Option<PathBuf>, after: After) {
        let save = move |desk: &mut crate::desk::Desk| {
            let doc = &mut desk.session.doc;
            doc.save(path.as_deref()).map(|_| !doc.merged_marks.is_empty())
        };
        self.work(save, |app, saved| app.if_done(saved, |app, answers_kept| {
            if answers_kept {
                app.status = "Saved. The AI assistant's answers to the review notes, saved meanwhile, were kept.".into();
            }
            app.go_on(after);
        }));
    }

    /// The agent saved the drawing while the window had it open (its corrections and its answers to the review notes): show the
    /// new version, in the same place on the screen. With unsaved changes here, ask first.
    fn file_changed(&mut self) {
        if !self.state.dirty {
            return self.read_again();
        }
        let name = self.state.path.as_deref().map(paths::name).unwrap_or_default();
        let text = format!(
            "{name} was saved by another program (the AI assistant, with its corrections) while you have changes here that are not saved.\n\nRead the saved file again and lose your changes?\n\n\
             If you keep yours and save later, your review notes and the AI assistant's answers are both kept, but the AI assistant's other corrections are written over."
        );
        self.ask(Question::new("Dimension", Ask::Message { text, buttons: &["No", "Yes"] }, |app, answer| {
            if answer == Answer::Button("Yes") {
                app.read_again();
            } else {
                app.status = "The drawing changed on disk. Your unsaved changes were kept; the saved file was not read again.".into();
            }
        }));
    }

    fn read_again(&mut self) {
        self.note_cancelled();
        let done_before = self.state.marks.iter().filter(|m| m.status == Status::Done).count();
        self.work(|desk| desk.session.doc.reload(), move |app, read| app.if_done(read, |app, _| {
            let after = counts(&app.state.marks);
            app.status = "The drawing changed on disk and was reloaded.".into();
            if after.question > 0 {
                app.status += &format!(" The AI assistant asks about {} note{}: see Review notes.", after.question, plural(after.question));
                app.show_dock(Dock::Review);
            } else if after.done > done_before {
                let rest = if after.open > 0 { format!(", {} still open.", after.open) } else { ".".into() };
                app.status += &format!(" {} review note{} done{rest}", after.done, plural(after.done));
            }
        }));
    }

    /// The window is asked to close: keep what was typed, and ask about unsaved changes.
    pub(super) fn closing(&mut self, ctx: &egui::Context) {
        if self.leaving {
            return ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if !self.questions.is_empty() {
            // What was asked is to be answered first.
        } else if self.line.busy() {
            let text = format!("Dimension is still at work ({}).\n\nClose without waiting? Changes that are not saved are lost.", self.line.doing());
            self.ask(Question::new("Dimension", Ask::Message { text, buttons: &["Wait", "Close"] }, |app, answer| app.leaving = answer == Answer::Button("Close")));
        } else {
            self.settle_note();
            self.when_done(|app| app.may_discard("closing", After::Close));
        }
        if !self.leaving {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if ctx.input(|i| i.viewport().minimized == Some(true)) {
                // The question is to be seen.
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            }
        }
    }
}
