//! The window: open a drawing, dimension it with the toolbar, drag things into place, mark it up, save.

mod files;
mod marks;
mod tools;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Color32, Frame, RichText, Sense, vec2};
use eframe::egui_wgpu::RenderState;
use dimension_document::{Kit, Result};
use dimension_tools::{Map, TOOLS};
use serde_json::{Value, json};

use crate::ask::{Answer, Ask, Question};
use crate::help::{Connect, Help, SITE};
use crate::books::{Shown, Guide, Library, data_folder, line, own_window};
use crate::canvas::{Canvas, Did};
use crate::desk::{Desk, Line, Reply, State};
use crate::document::{Check, Item, Sheet};
use crate::document::readable;
use crate::forms::{Form, window_title};
use crate::look::{self, FAINT_TEXT, INK, ROW, bold, card, rows};
use crate::review::{self, Note, PanelDid};
use crate::toolbar::{self, Active, Chosen, Command, PickTool};
use crate::watch::Watch;

pub use files::{Chooser, FileQuestion, Files, WindowsFiles};

const WELCOME: &str = "Pick a tool on the toolbar, then click the drawing.  Wheel: zoom.  Right-drag: pan.  Drag a dimension to move it.  Double-click one to change its text.";
const NO_SHEET: &str = "Start a drawing first: File > New drawing, or import a model.";
/// How long the window stands still for an answer. Nearly every job is done by then and shows in the same picture; for a
/// longer one the window goes on being drawn and says what is being done.
const PATIENCE: Duration = Duration::from_millis(100);

/// Where a panel is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Place {
    #[default]
    Hidden,
    Docked,
    /// In a window of its own.
    Floating,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dock {
    Items,
    Review,
}

impl Dock {
    fn title(self) -> &'static str {
        match self {
            Self::Items => "Items and rule check",
            Self::Review => "Review notes",
        }
    }
}

/// A line of the rule check.
struct Found {
    text: String,
    item: Option<String>,
    fix: String,
}

impl Found {
    fn said(text: impl Into<String>) -> Self {
        Self { text: text.into(), item: None, fix: String::new() }
    }
}

pub struct App {
    ctx: egui::Context,
    line: Line,
    /// The drawing as the last finished job left it.
    pub state: State,
    pub patience: Duration,
    watch: Watch,
    pub canvas: Canvas,
    /// What the status bar says.
    pub status: String,
    tip: Option<String>,
    title: String,

    // The tool in use and the edges clicked for it, by name and view.
    tool: Option<&'static PickTool>,
    picks: Vec<(String, String)>,

    // Panels.
    tools_panel: bool,
    panel_form: Option<Form>,
    items_dock: Place,
    review_dock: Place,
    front: Dock,
    found: Vec<Found>,
    chosen_finding: Option<usize>,

    // Windows of their own.
    form: Option<Form>,
    library: Option<Library>,
    guide: Option<Guide>,
    help: Option<Help>,

    note: Option<Note>,
    questions: VecDeque<Question>,
    files: Files,
    /// A file dropped on the window while it was at work.
    dropped: Option<PathBuf>,
    /// The drawing's file was written: is it what this window has?
    file_written: bool,
    /// The box being typed in had the keyboard at the end of the last picture.
    typing: bool,
    /// The window may close now: everything is saved or given up.
    leaving: bool,
}

impl App {
    /// `kit` reads the program's data; `chooser` asks for the names of files; tests answer it themselves.
    pub fn new(ctx: &egui::Context, kit: impl FnOnce() -> Result<Arc<Kit>> + Send + 'static, chooser: Box<dyn Chooser>) -> Self {
        crate::look::apply(ctx);
        Self {
            ctx: ctx.clone(),
            line: Line::open(ctx, kit),
            state: State::default(),
            patience: PATIENCE,
            watch: Watch::start(ctx),
            canvas: Canvas::default(),
            status: WELCOME.into(),
            tip: None,
            title: String::new(),
            tool: None,
            picks: Vec::new(),
            tools_panel: false,
            panel_form: None,
            items_dock: Place::Docked,
            review_dock: Place::Hidden,
            front: Dock::Items,
            found: Vec::new(),
            chosen_finding: None,
            form: None,
            library: None,
            guide: None,
            help: None,
            note: None,
            questions: VecDeque::new(),
            files: Files::new(chooser),
            dropped: None,
            file_written: false,
            typing: false,
            leaving: false,
        }
    }

    // ---- the drawing ----

    pub fn sheet(&self) -> Option<Arc<Sheet>> {
        self.canvas.sheet.clone()
    }

    /// Give the drawing something to do, then go on with what came of it. Short jobs are done when this returns.
    pub fn work<T: Send + 'static>(&mut self, job: impl FnOnce(&mut Desk) -> T + Send + 'static, then: impl FnOnce(&mut Self, T) + Send + 'static) {
        let idle = !self.line.busy();
        self.line.give(job, then);
        if idle {
            if let Some(reply) = self.line.answer(self.patience) {
                self.take_reply(reply);
            }
            self.ctx.request_repaint();
        }
    }

    /// Go on once everything given to the drawing so far is done.
    fn when_done(&mut self, then: impl FnOnce(&mut Self) + Send + 'static) {
        if self.line.busy() { self.line.give(|_| (), |app, ()| then(app)) } else { then(self) }
    }

    fn take_reply(&mut self, reply: Reply) {
        self.show(reply.state);
        (reply.then)(self);
        self.ctx.request_repaint();
    }

    /// Show the drawing as it is now.
    fn show(&mut self, state: State) {
        if state.path != self.state.path {
            self.watch.look_at(state.path.clone());
        }
        if let Some(why) = state.trouble.clone().filter(|_| state.trouble != self.state.trouble) {
            self.message(why);
        }
        if !state.news.is_empty() {
            self.message(state.news.join("\n\n"));
        }
        self.state = state;
        self.show_marks();
    }

    /// Run a tool, then go on with what it gave; what cannot be done is said in a message.
    fn run(&mut self, tool: &'static str, arguments: Value, then: impl FnOnce(&mut Self, Map) + Send + 'static) {
        self.work(move |desk| desk.run(tool, arguments), move |app, done| app.if_done(done, then));
    }

    /// Go on when it went well; otherwise say why not.
    fn if_done<T>(&mut self, done: Result<T>, then: impl FnOnce(&mut Self, T)) {
        match done {
            Ok(found) => then(self, found),
            Err(why) => self.message(why.to_string()),
        }
    }

    pub fn message(&mut self, text: impl Into<String>) {
        self.ask(Question::new("Dimension", Ask::Message { text: text.into(), buttons: &["OK"] }, |_, _| {}));
    }

    fn ask(&mut self, question: Question) {
        self.questions.push_back(question);
    }

    /// Ask for a line of text; nothing happens when the box is left empty.
    fn ask_text(&mut self, title: &str, label: impl Into<String>, text: impl Into<String>, lines: bool, then: impl FnOnce(&mut Self, String) + 'static) {
        let ask = Ask::Text { label: label.into(), text: text.into(), lines };
        self.ask(Question::new(title, ask, move |app, answer| {
            if let Answer::Text(text) = answer
                && !text.trim().is_empty()
            {
                then(app, text.trim().to_owned());
            }
        }));
    }

    fn ask_choice(&mut self, title: &str, label: impl Into<String>, options: Vec<String>, then: impl FnOnce(&mut Self, String) + 'static) {
        let ask = Ask::Choice { label: label.into(), options, chosen: 0 };
        self.ask(Question::new(title, ask, move |app, answer| {
            if let Answer::Text(text) = answer {
                then(app, text);
            }
        }));
    }

    // ---- commands ----

    pub fn command(&mut self, ctx: &egui::Context, command: Command) {
        match command {
            Command::New => self.new_drawing(),
            Command::Open => self.files.ask(ctx, FileQuestion::Open),
            Command::Import => self.files.ask(ctx, FileQuestion::Import),
            Command::Reimport => self.files.ask(ctx, FileQuestion::Reimport),
            Command::Save => self.save(files::After::Nothing),
            Command::SaveAs => self.files.ask(ctx, FileQuestion::Save(files::After::Nothing)),
            Command::Export => self.files.ask(ctx, FileQuestion::Export),
            // With nothing left to take back nothing happens.
            Command::Undo => self.work(|desk| desk.session.doc.undo(), |app, done| app.if_done(done, |_, _| {})),
            Command::Redo => self.work(|desk| desk.session.doc.redo(), |app, done| app.if_done(done, |_, _| {})),
            Command::Delete => {
                if let Some(item) = self.canvas.selection.clone() {
                    self.run("delete_item", json!({"item": item}), |app, _| app.canvas.selection = None);
                }
            }
            Command::Auto => {
                if let Some(item) = self.canvas.selection.clone() {
                    self.run("move_item", json!({"item": item, "auto": true}), |_, _| {});
                }
            }
            Command::Tolerance => self.tolerance(),
            Command::Check => self.check(),
            Command::LayOut => self.lay_out(),
            Command::Fit => self.canvas.fit(),
            Command::NextSheet => self.work(Desk::turn_page, |app, ()| app.canvas.fit_soon()),
            Command::ToolsPanel => self.tools_panel = !self.tools_panel,
            Command::ItemsPanel => self.toggle(Dock::Items),
            Command::Mark(tool) => self.mark_with((self.canvas.marking() != Some(tool)).then_some(tool)),
            Command::ReviewNotes => self.toggle(Dock::Review),
            Command::ShowMarks => self.canvas.show_marks(!self.canvas.marks_shown()),
            Command::Guide(topic) => match data_folder().ok_or_else(|| "The program's data folder was not found.".to_owned()).and_then(|data| Guide::open(topic, &data)) {
                Ok(guide) => self.guide = Some(guide),
                Err(why) => self.message(why),
            },
            Command::Standards | Command::AddStandards => match data_folder() {
                Some(data) => {
                    let mut library = self.library.take().unwrap_or_else(|| Library::open(ctx, &data));
                    library.adding = command == Command::AddStandards;
                    self.library = Some(library);
                }
                None => self.message("The program's data folder was not found."),
            },
            Command::LookupFit => self.look_up_fit(),
            Command::Connect => self.connect(0),
            Command::Site(page) => ctx.open_url(egui::OpenUrl::new_tab(format!("{SITE}{page}"))),
            Command::About => self.help = Some(Help::About),
            Command::Tool(name) => self.open_tool(ctx, name),
            Command::Pick(key) => self.choose_tool(key),
        }
    }

    /// Asks which AI assistant may start Dimension; `chosen`: the bit of the one to begin with, or 0.
    pub fn connect(&mut self, chosen: u32) {
        match Connect::own(chosen) {
            Ok(connect) => self.help = Some(Help::Connect(Box::new(connect))),
            Err(why) => self.message(why),
        }
    }

    fn active(&self) -> Active {
        Active {
            marking: self.canvas.marking(),
            review_notes: self.shown(Dock::Review),
            tool: self.tool.map(|t| t.key),
            tools_panel: self.tools_panel,
            items_panel: self.items_dock != Place::Hidden,
            marks_shown: self.canvas.marks_shown(),
        }
    }

    fn check(&mut self) {
        self.work(|desk| desk.check(), Self::show_check);
    }

    /// New places for everything, then what the check says about them.
    fn lay_out(&mut self) {
        if self.state.sheet_ids.is_empty() {
            self.status = NO_SHEET.into();
            return;
        }
        self.run("lay_out_drawing", json!({}), |app, _| {
            app.status = "The drawing has a new layout. Undo brings the old places back.".into();
            app.check();
        });
    }

    fn show_check(&mut self, check: Result<Check>) {
        self.found.clear();
        self.chosen_finding = None;
        let check = match check {
            Ok(check) => check,
            Err(why) => return self.found.push(Found::said(format!("Check failed: {why}"))),
        };
        if check.findings.is_empty() {
            self.found.push(Found::said("No rule violations."));
        }
        self.found.extend(check.findings.into_iter().map(|f| Found { text: format!("{}: {}", f.severity.to_uppercase(), f.message), item: f.item, fix: f.fix.unwrap_or_default() }));
        if check.gaps.is_empty() && self.state.has_model {
            self.found.push(Found::said("Every recognised feature has a size and a position."));
        }
        self.found.extend(check.gaps.into_iter().map(|g| Found { text: format!("NOT DIMENSIONED: {}: {}", g.feature, g.missing), item: None, fix: g.fix }));
    }

    // ---- panels ----

    fn place(&mut self, dock: Dock) -> &mut Place {
        match dock {
            Dock::Items => &mut self.items_dock,
            Dock::Review => &mut self.review_dock,
        }
    }

    /// True when a panel can be seen: floating, or docked and in front.
    fn shown(&self, dock: Dock) -> bool {
        let (place, other) = match dock {
            Dock::Items => (self.items_dock, self.review_dock),
            Dock::Review => (self.review_dock, self.items_dock),
        };
        place == Place::Floating || (place == Place::Docked && (self.front == dock || other != Place::Docked))
    }

    fn show_dock(&mut self, dock: Dock) {
        if *self.place(dock) == Place::Hidden {
            *self.place(dock) = Place::Docked;
        }
        self.front = dock;
    }

    /// Hide a panel that is on show, otherwise bring it up.
    fn toggle(&mut self, dock: Dock) {
        if self.shown(dock) { *self.place(dock) = Place::Hidden } else { self.show_dock(dock) }
    }

    fn docks(&mut self, ui: &mut egui::Ui) {
        let docked: Vec<_> = [Dock::Items, Dock::Review].into_iter().filter(|d| *self.place(*d) == Place::Docked).collect();
        if let Some(&first) = docked.first() {
            let front = if docked.contains(&self.front) { self.front } else { first };
            let widest = (ui.available_width() - 160.0).clamp(180.0, 380.0);
            let frame = Frame::new().fill(crate::look::BAR).inner_margin(egui::Margin { left: 6, right: 6, top: 2, bottom: 2 });
            egui::Panel::right("docks").frame(frame).default_size(276_f32.min(widest)).size_range(180.0..=widest).show(ui, |ui| {
                self.dock_title(ui, front, true);
                if docked.len() > 1 {
                    egui::Panel::bottom("tabs").frame(Frame::new().inner_margin(2)).show_separator_line(false).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for dock in docked {
                                if ui.selectable_label(dock == front, dock.title()).clicked() {
                                    self.front = dock;
                                }
                            }
                        });
                    });
                }
                self.dock_contents(ui, front);
            });
        }
        for dock in [Dock::Items, Dock::Review] {
            if *self.place(dock) == Place::Floating {
                let ctx = ui.ctx().clone();
                let title = format!("Dimension - {}", dock.title());
                ctx.show_viewport_immediate(egui::ViewportId::from_hash_of(dock.title()), own_window(&title, [320.0, 600.0]), |ui, _| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        self.dock_title(ui, dock, false);
                        self.dock_contents(ui, dock);
                    });
                    if ui.input(|i| i.viewport().close_requested()) {
                        *self.place(dock) = Place::Hidden;
                    }
                });
            }
        }
    }

    fn dock_title(&mut self, ui: &mut egui::Ui, dock: Dock, docked: bool) {
        ui.horizontal(|ui| {
            heading(ui, dock.title(), ui.available_width() - 56.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if docked && glyph_button(ui, Glyph::Close, &format!("Close {}", dock.title())).clicked() {
                    *self.place(dock) = Place::Hidden;
                }
                let (glyph, words) = if docked { (Glyph::Float, "Show in a window of its own") } else { (Glyph::Float, "Put back into the main window") };
                if glyph_button(ui, glyph, words).clicked() {
                    *self.place(dock) = if docked { Place::Floating } else { Place::Docked };
                    self.front = dock;
                }
            });
        });
    }

    fn dock_contents(&mut self, ui: &mut egui::Ui, dock: Dock) {
        match dock {
            Dock::Items => self.items_ui(ui),
            Dock::Review => match review::panel(ui, &self.state.marks, self.canvas.focus) {
                Some(PanelDid::GoTo(number)) => self.go_to_mark(number, true),
                Some(PanelDid::Open(number)) => self.open_mark(number),
                Some(PanelDid::ClearDone) => self.clear_done(),
                None => {}
            },
        }
    }

    fn items_ui(&mut self, ui: &mut egui::Ui) {
        ui.add(egui::Label::new(RichText::new("Items on this sheet. Drag them in the drawing to move them.").color(FAINT_TEXT)).wrap());
        let list = card();
        let room = ui.available_height() - 84.0;
        list.show(ui, |ui| {
            rows(ui);
            let sheet = self.sheet();
            let items = sheet.as_ref().map_or(&[][..], |s| &s.items);
            egui::ScrollArea::vertical().id_salt("items").max_height((room * 0.6).max(60.0)).auto_shrink(false).show_rows(ui, ROW, items.len(), |ui, seen| {
                for item in &items[seen] {
                    if item_row(ui, item, self.canvas.selection.as_ref() == Some(&item.id)).clicked() {
                        self.canvas.selection = Some(item.id.clone());
                    }
                }
            });
        });
        if ui.add_sized([ui.available_width(), 26.0], egui::Button::new("Check drawing")).clicked() {
            self.check();
        }
        ui.label(RichText::new("Result of the check").font(bold(13.0)));
        list.show(ui, |ui| {
            rows(ui);
            egui::ScrollArea::vertical().id_salt("findings").auto_shrink(false).show(ui, |ui| {
                if self.found.is_empty() {
                    ui.add(egui::Label::new(RichText::new("Not checked yet. Press Check drawing: every rule that is broken is listed here.").color(FAINT_TEXT)).wrap());
                }
                for (i, found) in self.found.iter().enumerate() {
                    let mut response = found_row(ui, &found.text, self.chosen_finding == Some(i));
                    if !found.fix.is_empty() {
                        response = response.on_hover_text(&found.fix);
                    }
                    if response.clicked() {
                        self.chosen_finding = Some(i);
                        if found.item.is_some() {
                            self.canvas.selection.clone_from(&found.item);
                        }
                    }
                }
            });
        });
    }

    /// The list of every tool on the left, with the form of the one chosen.
    fn tools_ui(&mut self, ui: &mut egui::Ui) {
        let mut run = false;
        egui::Panel::left("tools").default_size(300.0).size_range(200.0..=400.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                heading(ui, "All tools", ui.available_width() - 28.0);
                if glyph_button(ui, Glyph::Close, "Close All tools").clicked() {
                    self.tools_panel = false;
                }
            });
            ui.add(egui::Label::new(RichText::new("Every tool with all of its options. Click one, click features in the drawing to fill its boxes, then Run.").color(FAINT_TEXT)).wrap());
            let height = ui.available_height() * 0.42;
            card().show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("tools").max_height(height).auto_shrink(false).show(ui, |ui| {
                    rows(ui);
                    let mut chosen = None;
                    for group in toolbar::groups(&TOOLS) {
                        egui::CollapsingHeader::new(group).default_open(matches!(group, "Dimensions" | "Notes and symbols")).show(ui, |ui| {
                            for tool in toolbar::in_group(&TOOLS, group) {
                                if line(ui, &readable(tool.name), self.panel_form.as_ref().is_some_and(|f| f.tool.name == tool.name)) {
                                    chosen = Some(Form::new(tool));
                                }
                            }
                        });
                    }
                    if chosen.is_some() {
                        self.panel_form = chosen;
                    }
                });
            });
            egui::ScrollArea::vertical().id_salt("form").auto_shrink(false).show(ui, |ui| match &mut self.panel_form {
                Some(form) => run = form.ui(ui),
                None => {
                    ui.label(RichText::new("Pick a tool above").font(bold(13.0)));
                }
            });
        });
        if run {
            self.run_form(true);
        }
    }

    /// The form in the panel of all tools, or the one in a window of its own.
    fn form_in(&mut self, panel: bool) -> Option<&mut Form> {
        if panel { self.panel_form.as_mut() } else { self.form.as_mut() }
    }

    fn run_form(&mut self, panel: bool) {
        let Some(form) = self.form_in(panel) else { return };
        let name = form.tool.name;
        let arguments = match form.arguments() {
            Ok(arguments) => arguments,
            Err(why) => return form.show_result(&Err(why)),
        };
        self.work(move |desk| desk.run(name, Value::Object(arguments)), move |app, done| {
            // Another form may have been opened meanwhile.
            if let Some(form) = app.form_in(panel).filter(|f| f.tool.name == name) {
                form.show_result(&done);
            }
        });
    }

    /// A tool's full form in its own window. Clicks on the drawing fill its boxes.
    fn form_window(&mut self, ctx: &egui::Context) {
        let Some(form) = &mut self.form else { return };
        let title = window_title(form.tool);
        let (run, open) = ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("tool form"), own_window(&title, [520.0, 640.0]), |ui, _| {
            let mut run = false;
            egui::CentralPanel::default().show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    let hint = "Fill in what you need and press Run. Click a view or an edge in the drawing to put its id into the form.";
                    ui.add(egui::Label::new(hint).wrap());
                    run = form.ui(ui);
                });
            });
            (run, !ui.input(|i| i.viewport().close_requested()))
        });
        if run {
            self.run_form(false);
        }
        if !open {
            self.form = None;
        }
    }

    // ---- what happened on the canvas ----

    fn did(&mut self, did: Did) {
        match did {
            Did::Hint(text) => self.status = text,
            Did::Selected(id) => self.status = format!("Selected {id}. Drag to move, Delete to remove."),
            Did::Picked { feature, view } => {
                if let Some(form) = self.form.as_mut().or(self.panel_form.as_mut()) {
                    form.fill(feature.as_deref(), &view);
                }
                self.status = feature.map_or_else(|| format!("View {view}. Drag to move it."), |f| format!("Picked {f} in view {view}"));
            }
            Did::Dropped(id, mut change) => {
                change.insert("item".into(), id.into());
                self.run("move_item", Value::Object(change), |_, _| {});
            }
            Did::ViewDropped { view, dx, dy } => self.view_dropped(&view, dx, dy),
            Did::Clicked(p, feature) => self.tool_click(p, feature),
            Did::Cancelled => self.choose_tool(None),
            Did::EditRequested(id) => self.edit_text(&id),
            Did::ShapeDrawn(shape, rule) => self.shape_drawn(shape, rule),
            Did::MarkReshaped(number, shape) => self.mark_reshaped(number, shape),
            Did::MarkClicked(p, shift) => self.mark_clicked(p, shift),
            Did::MarkSelected(number) => self.go_to_mark(number, false),
            Did::MarkOpened(number) => self.open_mark(number),
        }
    }

    fn view_dropped(&mut self, view: &str, mut dx: f64, mut dy: f64) {
        let Some(sheet) = self.sheet() else { return };
        let Some(known) = sheet.view(view) else { return };
        // A projected view slides only along its line of projection, so it stays lined up.
        match (known.kind.as_str(), known.direction.as_str()) {
            ("standard", "top" | "bottom") => dx = 0.0,
            ("standard", "left" | "right" | "back") => dy = 0.0,
            _ => {}
        }
        if dx != 0.0 || dy != 0.0 {
            let words = format!("Moved view {view}. Views projected from it moved with it.");
            self.run("move_view", json!({"view": view, "dx": dx, "dy": dy}), |app, _| app.status = words);
        }
    }

    // ---- one picture ----

    fn frame(&mut self, ui: &mut egui::Ui, state: Option<&RenderState>) {
        let ctx = ui.ctx().clone();
        if let Some(path) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned())) {
            self.dropped = Some(path);
            ctx.request_repaint();
        }
        let asking = !self.questions.is_empty() || self.help.is_some();
        let mut wanted: Vec<Command> = Vec::new();
        if !asking {
            wanted.extend(toolbar::pressed(&ctx, self.typing));
        }

        let active = self.active();
        let mut take = |chosen: Chosen, tip: &mut Option<String>| {
            wanted.extend(chosen.command);
            if chosen.tip.is_some() {
                *tip = chosen.tip;
            }
        };
        let mut tip = None;
        let bar = Frame::new().fill(crate::look::BAR).inner_margin(egui::Margin::symmetric(3, 2));
        egui::Panel::top("menus").frame(bar).show_separator_line(false).show(ui, |ui| take(toolbar::menu_bar(ui, &active), &mut tip));
        let (first, second) = (toolbar::first_row(&TOOLS), toolbar::second_row());
        egui::Panel::top("first row").frame(bar).show(ui, |ui| take(toolbar::bar(ui, "tools", &first, &active), &mut tip));
        egui::Panel::top("second row").frame(bar).show(ui, |ui| take(toolbar::bar(ui, "drawing tools", &second, &active), &mut tip));
        self.tip = tip;
        let bar = Frame::new().fill(crate::look::BAR).inner_margin(egui::Margin::symmetric(6, 2));
        egui::Panel::bottom("status").frame(bar).show(ui, |ui| {
            // A message such as "Projecting the front view" stands for as long as that takes.
            let doing = self.line.busy().then(|| match self.line.doing() {
                words if words.is_empty() => "Working ...".to_owned(),
                words => format!("{words} ..."),
            });
            let words = doing.as_ref().or(self.tip.as_ref()).unwrap_or(&self.status);
            let response = ui.add(egui::Label::new(words).truncate().sense(Sense::hover()));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Status, true, words));
        });
        if self.tools_panel {
            self.tools_ui(ui);
        }
        self.docks(ui);
        let canvas = egui::CentralPanel::no_frame().show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            let did = self.canvas.ui(ui, state, self.typing || asking);
            if self.canvas.sheet.is_none() {
                wanted.extend(nothing_open(ui, rect));
            }
            (rect, did)
        });
        let (rect, did) = canvas.inner;
        if self.line.busy() {
            ctx.set_cursor_icon(egui::CursorIcon::Progress);
        }
        for did in did {
            self.did(did);
        }
        self.note_window(&ctx, rect);
        self.form_window(&ctx);
        let shown = self.library.as_mut().map(|w| w.show(&ctx));
        if shown == Some(Shown::ChooseFile) {
            self.files.ask(&ctx, FileQuestion::Standard);
        }
        if shown == Some(Shown::Closed) {
            self.library = None;
        }
        if self.guide.as_mut().is_some_and(|w| !w.show(&ctx)) {
            self.guide = None;
        }
        if self.help.as_mut().is_some_and(|w| !w.show(&ctx)) {
            self.help = None;
        }
        if let Some(question) = self.questions.front_mut()
            && let Some(answer) = question.show(&ctx)
            && let Some(question) = self.questions.pop_front()
        {
            // What it leads to may be another question, which comes before those that were waiting.
            let waiting = std::mem::take(&mut self.questions);
            (question.then)(self, answer);
            self.questions.extend(waiting);
            ctx.request_repaint();
        }
        for command in wanted {
            self.command(&ctx, command);
        }
        self.typing = ctx.text_edit_focused();
        self.show_title(&ctx);
    }

    fn show_title(&mut self, ctx: &egui::Context) {
        let name = self.state.path.as_ref().and_then(|p| p.file_name()).map_or_else(|| "untitled".into(), |n| n.to_string_lossy());
        let title = format!("Dimension - {name}{}", if self.state.dirty { " *" } else { "" });
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

/// What stands in the middle while there is no drawing.
fn nothing_open(ui: &mut egui::Ui, rect: egui::Rect) -> Option<Command> {
    let mut wanted = None;
    let middle = egui::Rect::from_center_size(rect.center(), vec2(rect.width().min(320.0), 172.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(middle).layout(egui::Layout::top_down(egui::Align::Center)), |ui| {
        ui.label(RichText::new("No drawing open").font(bold(18.0)).color(INK));
        ui.label(RichText::new("Open a saved drawing, or start one from a 3D model.").color(FAINT_TEXT));
        ui.add_space(8.0);
        for (words, command, main) in [("Open a drawing", Command::Open, true), ("Import a model", Command::Import, false), ("Add your standards", Command::AddStandards, false)] {
            let button = if main { review::main_button(words) } else { egui::Button::new(words) };
            if ui.add(button.min_size(vec2(170.0, 30.0))).clicked() {
                wanted = Some(command);
            }
        }
    });
    wanted
}

/// The title of a panel.
fn heading(ui: &mut egui::Ui, text: &str, width: f32) {
    let size = vec2(width, ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_size(size);
        ui.add(egui::Label::new(RichText::new(text).font(bold(13.0))).truncate());
    });
}

/// An item of the sheet: what it is and what it reads, and at the right its name, by which the AI assistant knows it.
fn item_row(ui: &mut egui::Ui, item: &Item, chosen: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let (kind, text) = (item.kind(), item.text.replace('\n', " / "));
    // Centre lines and marks have no text of their own: the feature and the view tell them apart.
    let reads = [text.as_str(), item.whereabouts.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ");
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, chosen, format!("{kind} {reads} {}", item.id)));
    look::row_ground(ui, rect, chosen, &response);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let one_line = |text: String, ink, width| {
        let mut job = egui::text::LayoutJob::simple_singleline(text, font.clone(), ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        ui.painter().layout_job(job)
    };
    let place = |words: Arc<egui::Galley>, x: f32| ui.painter().galley(egui::pos2(x, rect.center().y - words.size().y / 2.0), words, INK);
    let id = one_line(item.id.clone(), FAINT_TEXT, 80.0);
    let end = rect.right() - 8.0 - id.size().x;
    place(id, end);
    let start = rect.left() + 10.0;
    let kind = one_line(kind, if reads.is_empty() { INK } else { FAINT_TEXT }, end - start - 8.0);
    let next = start + kind.size().x + 8.0;
    place(kind, start);
    if end - next > 24.0 {
        place(one_line(reads, INK, end - next - 8.0), next);
    }
    response
}

/// A line of the rule check: a dot tells how serious it is.
fn found_row(ui: &mut egui::Ui, text: &str, chosen: bool) -> egui::Response {
    let (colour, words) = match text.split_once(": ") {
        Some(("ERROR", rest)) => (Color32::from_rgb(200, 36, 36), rest.to_owned()),
        Some(("WARNING", rest)) => (Color32::from_rgb(214, 132, 0), rest.to_owned()),
        Some(("INFO", rest)) => (look::BLUE, rest.to_owned()),
        Some(("NOT DIMENSIONED", rest)) => (Color32::from_rgb(214, 132, 0), format!("Not dimensioned: {rest}")),
        _ if text.starts_with("Check failed") => (Color32::from_rgb(200, 36, 36), text.to_owned()),
        _ => (Color32::from_rgb(20, 140, 60), text.to_owned()),
    };
    let width = ui.available_width();
    let words = ui.painter().layout(words, egui::TextStyle::Body.resolve(ui.style()), INK, width - 30.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, words.size().y.max(ROW - 6.0) + 6.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, chosen, text));
    look::row_ground(ui, rect, chosen, &response);
    ui.painter().circle_filled(rect.left_top() + vec2(13.0, 12.0), 3.5, colour);
    ui.painter().galley(rect.left_top() + vec2(24.0, 3.0), words, INK);
    response
}

#[derive(Clone, Copy)]
enum Glyph {
    Close,
    Float,
}

/// A small button of a panel's title.
fn glyph_button(ui: &mut egui::Ui, glyph: Glyph, name: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 20.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    ui.painter().rect_filled(rect, 4.0, look::ground(false, response.is_pointer_button_down_on(), response.hovered()));
    let (c, line) = (rect.center(), egui::Stroke::new(1.1, FAINT_TEXT));
    match glyph {
        Glyph::Close => {
            ui.painter().line_segment([c - vec2(4.0, 4.0), c + vec2(4.0, 4.0)], line);
            ui.painter().line_segment([c - vec2(4.0, -4.0), c + vec2(4.0, -4.0)], line);
        }
        Glyph::Float => {
            ui.painter().rect_stroke(egui::Rect::from_center_size(c + vec2(-1.0, 1.0), vec2(7.0, 7.0)), 1.0, line, egui::StrokeKind::Middle);
            ui.painter().line(vec![c + vec2(-1.0, -4.5), c + vec2(4.5, -4.5), c + vec2(4.5, 1.0)], line);
        }
    }
    response.on_hover_text(name)
}

/// While the drawing is being worked on, a key or a click would act on what was there before. Zooming and panning go on.
fn only_looks(event: &egui::Event) -> bool {
    use egui::{Event as E, PointerButton};
    !matches!(event, E::Key { pressed: true, .. } | E::Text(_) | E::Paste(_) | E::Cut | E::PointerButton { button: PointerButton::Primary, pressed: true, .. })
}

impl eframe::App for App {
    /// Before each picture; also while the window is minimised and nothing is drawn. So a call from another program can bring it
    /// back, and a long job goes on to its end.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        while let Some(reply) = self.line.answer(Duration::ZERO) {
            self.take_reply(reply);
        }
        self.news(ctx);
        self.closing(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.frame(ui, frame.wgpu_render_state());
    }

    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        // A question can always be answered, also the one about closing in the middle of the work.
        if self.line.busy() && self.questions.is_empty() {
            input.events.retain(only_looks);
        }
    }
}
