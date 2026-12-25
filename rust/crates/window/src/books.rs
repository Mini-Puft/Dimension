//! The windows to read in beside the drawing: the library of standards and the guides. Each is an ordinary Windows window with
//! its own entry on the taskbar, so that it can stand next to the drawing in a snap layout.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};

use dimension_library::add::{self, About, Added};
use dimension_library::guides;
use dimension_library::standards::{Standards, Summary, Waiting, added_folder};
use eframe::egui::{self, RichText, vec2};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};

use crate::look::{BAR, FAINT_TEXT, INK, ROW, bold, card, rows};

/// The data folder of the program: beside the executable, or in the sources when it runs from there.
pub fn data_folder() -> Option<PathBuf> {
    beside("data", "data")
}

/// The docs folder, in the same two places.
pub fn docs_folder() -> Option<PathBuf> {
    beside("docs", "docs")
}

fn beside(own: &str, in_sources: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let installed = exe.parent()?.join(own);
    if installed.is_dir() {
        return Some(installed);
    }
    // In the sources the folder of the project is the one the Rust sources lie in.
    exe.ancestors().find(|a| a.join("rust/Cargo.toml").is_file()).map(|a| a.join(in_sources)).filter(|p| p.is_dir())
}

/// A window of its own that Windows treats like any other: taskbar entry, minimise, maximise, snap layouts.
pub fn own_window(title: &str, size: [f32; 2]) -> egui::ViewportBuilder {
    let builder = egui::ViewportBuilder::default().with_title(title).with_inner_size(size).with_min_inner_size([320.0, 240.0]);
    match icon() {
        Some(icon) => builder.with_icon(icon),
        None => builder,
    }
}

/// The program's icon for title bars and the taskbar.
pub fn icon() -> Option<std::sync::Arc<egui::IconData>> {
    static ICON: std::sync::LazyLock<Option<std::sync::Arc<egui::IconData>>> = std::sync::LazyLock::new(|| {
        let bytes = std::fs::read(data_folder()?.join("icon.png")).ok()?;
        eframe::icon_data::from_png_bytes(&bytes).ok().map(std::sync::Arc::new)
    });
    ICON.clone()
}

// ---- the library ----

type Place = (String, usize);

/// What the person wants of the library window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Open,
    /// A file window for a document to add.
    ChooseFile,
    Closed,
}

/// A document being read in by a thread of its own.
struct Reading {
    file: String,
    /// Pages done and pages in all.
    pages: Arc<Mutex<(usize, usize)>>,
    done: Receiver<Result<Added, String>>,
}

/// Search the documents and read them page by page; and the place where a person adds their own.
pub struct Library {
    data: PathBuf,
    own: Option<PathBuf>,
    standards: Standards,
    documents: Vec<Summary>,
    which: usize,
    sections: Vec<(String, usize)>,
    query: String,
    /// What the search found, and where; None for a sentence that says there is nothing.
    results: Vec<(String, Option<Place>)>,
    page: usize,
    picture: Option<egui::TextureHandle>,
    /// The text of the page in Markdown, with its figures.
    text: String,
    /// Show the text of a page that has a picture as well.
    as_text: bool,
    cache: CommonMarkCache,
    /// Shown in place of a page that cannot be.
    trouble: String,
    /// The page for adding documents is on show.
    pub adding: bool,
    reading: Option<Reading>,
    /// What came of the last one that was added.
    said: String,
    waiting: Vec<Waiting>,
}

impl Library {
    pub fn open(ctx: &egui::Context, data: &Path) -> Self {
        Self::with_folder(ctx, data, added_folder())
    }

    /// `own` is the folder of the person's documents.
    pub fn with_folder(ctx: &egui::Context, data: &Path, own: Option<PathBuf>) -> Self {
        egui_extras::install_image_loaders(ctx);
        let standards = Standards::new(data).with_added(own.clone());
        let mut out = Self {
            data: data.into(), own, standards, documents: Vec::new(), which: 0, sections: Vec::new(), query: String::new(), results: Vec::new(), page: 1, picture: None, text: String::new(),
            as_text: true, cache: CommonMarkCache::default(), trouble: String::new(), adding: false, reading: None, said: String::new(), waiting: Vec::new(),
        };
        out.refresh();
        // The manual is where to begin.
        out.which = out.documents.iter().position(|d| d.family == "Dimension").unwrap_or(0);
        out.open_document(ctx, 1);
        out
    }

    /// Reads again which documents there are, and stays with the one on show.
    fn refresh(&mut self) {
        let id = self.documents.get(self.which).map(|d| d.id.clone());
        self.documents = self.standards.documents().unwrap_or_default();
        // The person's own first, then ours, then the rest.
        self.documents.sort_by_key(|d| (d.from != "added by the person", d.family != "Dimension", d.title.to_lowercase()));
        self.which = self.documents.iter().position(|d| Some(&d.id) == id.as_ref()).unwrap_or(0);
        self.waiting = self.standards.waiting();
    }

    fn open_document(&mut self, ctx: &egui::Context, page: usize) {
        let Some(id) = self.documents.get(self.which).map(|d| d.id.clone()) else { return };
        let document = self.standards.document(&id).ok();
        // A text whose figures stand beside it reads better than the picture of the page; the text of a PDF does not.
        self.as_text = document.as_ref().is_some_and(|d| d.index.figures.iter().any(|f| d.figure_file(f).is_some()) && !id.is_empty()) || document.as_ref().is_some_and(|d| !d.has_page_picture(page));
        self.sections = document.map(|d| d.index.sections.iter().map(|s| (one_line(&format!("{} {} (page {})", s.number, s.title, s.page)), s.page)).collect()).unwrap_or_default();
        self.turn_to(ctx, page);
    }

    fn turn_to(&mut self, ctx: &egui::Context, page: usize) {
        let Some(document) = self.documents.get(self.which) else { return };
        self.page = page.clamp(1, document.pages.max(1));
        self.trouble.clear();
        self.picture = None;
        let Ok(read) = self.standards.document(&document.id) else {
            self.trouble = "This document cannot be read any more.".into();
            return;
        };
        self.text = read.page_to_show(self.page).unwrap_or_default();
        if !read.has_page_picture(self.page) {
            return;
        }
        match self.standards.page_image(&document.id, self.page as i64).map_err(|e| e.to_string()).and_then(|b| image::load_from_memory(&b).map_err(|e| e.to_string())) {
            Ok(picture) => {
                let picture = picture.into_rgba8();
                let size = [picture.width() as usize, picture.height() as usize];
                let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &picture);
                self.picture = Some(ctx.load_texture("page", pixels, egui::TextureOptions::LINEAR));
            }
            Err(why) => self.trouble = why,
        }
    }

    /// Reads a document in and adds it. The window stays alive meanwhile.
    pub fn add(&mut self, ctx: &egui::Context, file: PathBuf) {
        if self.reading.is_some() {
            return;
        }
        let pages = Arc::new(Mutex::new((0, 0)));
        let (sender, done) = channel();
        self.adding = true;
        self.said.clear();
        self.reading = Some(Reading { file: file.file_name().unwrap_or_default().to_string_lossy().into_owned(), pages: pages.clone(), done });
        let (data, own, ctx) = (self.data.clone(), self.own.clone(), ctx.clone());
        std::thread::spawn(move || {
            let standards = Standards::new(&data).with_added(own);
            let made = add::add(&standards, &file, &About::default(), &mut |done, all| {
                *pages.lock().unwrap_or_else(PoisonError::into_inner) = (done, all);
                ctx.request_repaint();
            });
            // Nobody listens any more when the window was closed meanwhile.
            let _ = sender.send(made.map_err(|e| e.to_string()));
            ctx.request_repaint();
        });
    }

    /// Takes in what the thread has made.
    fn take_in(&mut self) {
        let Some(made) = self.reading.as_ref().and_then(|r| match r.done.try_recv() {
            Ok(made) => Some(made),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err("The document could not be read in.".into())),
        }) else {
            return;
        };
        self.reading = None;
        self.said = match made {
            Ok(added) => format!("Added: {} ({}, {}). {}", added.title, count(added.pages, "page"), count(added.sections, "section"), added.note),
            Err(why) => why,
        };
        self.refresh();
    }

    pub(crate) fn go(&mut self, ctx: &egui::Context, (document, page): Place) {
        if let Some(which) = self.documents.iter().position(|d| d.id == document)
            && which != self.which
        {
            self.which = which;
            self.open_document(ctx, page);
        }
        self.adding = false;
        self.turn_to(ctx, page);
    }

    pub fn search(&mut self) {
        self.results.clear();
        if self.query.trim().is_empty() {
            return;
        }
        match self.standards.search(&self.query, None, 12) {
            Err(why) => self.results.push((why.to_string(), None)),
            Ok(found) if found.results.is_empty() => self.results.push(("Nothing found.".into(), None)),
            Ok(found) => {
                self.results = found.results.into_iter().map(|hit| {
                    let first: String = one_line(&hit.text).chars().take(170).collect();
                    (format!("{}  p.{}  {}\n{first}", hit.document, hit.page, hit.section), Some((hit.document, hit.page)))
                }).collect();
            }
        }
    }

    /// Draws the window.
    pub fn show(&mut self, ctx: &egui::Context) -> Shown {
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("standards library"), own_window("Dimension - Standards library", [1250.0, 900.0]), |ui, _| {
            let wanted = self.ui(ui);
            if ui.input(|i| i.viewport().close_requested()) { Shown::Closed } else { wanted }
        })
    }

    /// The page on which a person adds documents of their own.
    fn adding_ui(&mut self, ui: &mut egui::Ui) -> Shown {
        let mut wanted = Shown::Open;
        ui.set_max_width(640.0);
        ui.add_space(24.0);
        ui.label(RichText::new("Add your standards").font(bold(20.0)).color(INK));
        ui.add_space(6.0);
        ui.label("Put your own standards, company rules or manuals here and your AI uses them together with Dimension's manual. Where the two differ, yours comes first. They stay on this computer, and updating Dimension leaves them alone.");
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let free = self.reading.is_none();
            if ui.add_enabled(free, egui::Button::new(RichText::new("Choose a file...").strong()).min_size(vec2(130.0, 32.0))).clicked() {
                wanted = Shown::ChooseFile;
            }
            if ui.add(egui::Button::new("Open the folder").min_size(vec2(130.0, 32.0))).clicked() {
                match add::prepare_folder(&self.standards) {
                    Ok(folder) => ui.ctx().open_url(egui::OpenUrl::new_tab(format!("file:///{}", folder.display().to_string().replace('\\', "/")))),
                    Err(why) => self.said = why.to_string(),
                }
            }
        });
        if let Some(reading) = &self.reading {
            let (done, all) = *reading.pages.lock().unwrap_or_else(PoisonError::into_inner);
            ui.add_space(8.0);
            let share = if all == 0 { 0.0 } else { done as f32 / all as f32 };
            let words = if all == 0 { format!("Reading {}", reading.file) } else { format!("Reading {}: page {done} of {all}", reading.file) };
            ui.add(egui::ProgressBar::new(share).text(words));
        }
        if !self.said.is_empty() {
            ui.add_space(8.0);
            card().show(ui, |ui| ui.label(&self.said));
        }
        ui.add_space(16.0);
        ui.label(RichText::new("Markdown works best").font(bold(14.0)).color(INK));
        ui.label("A Markdown file (.md) keeps headings, tables and pictures in order, so the right rule is found at once. Most AIs will turn a PDF into Markdown for you; check the numbers afterwards. A PDF can be added as it is: its text is taken out page by page, and each page is kept as a picture.");
        let mut read_in = None;
        if !self.waiting.is_empty() {
            ui.add_space(16.0);
            ui.label(RichText::new("In your folder, but not readable yet").font(bold(14.0)).color(INK));
            for waiting in &self.waiting {
                let path = Path::new(&waiting.file);
                ui.horizontal_wrapped(|ui| {
                    ui.label(path.file_name().unwrap_or_default().to_string_lossy());
                    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
                        if ui.add_enabled(self.reading.is_none(), egui::Button::new("Read it in")).clicked() {
                            read_in = Some(path.to_path_buf());
                        }
                    } else {
                        ui.label(RichText::new(&waiting.why).color(FAINT_TEXT));
                    }
                });
            }
        }
        if let Some(file) = read_in {
            self.add(ui.ctx(), file);
        }
        ui.add_space(16.0);
        let yours: Vec<_> = self.documents.iter().filter(|d| d.from == "added by the person").collect();
        ui.label(RichText::new(format!("Yours ({})", yours.len())).font(bold(14.0)).color(INK));
        if yours.is_empty() {
            ui.label(RichText::new("None yet. Until then your AI works from Dimension's manual and the free documents.").color(FAINT_TEXT));
        }
        for document in yours {
            ui.label(format!("{}  ({})", document.title, count(document.pages, "page")));
        }
        ui.add_space(12.0);
        ui.label(RichText::new("Only add documents you have the right to use. To remove one, delete it from the folder.").color(FAINT_TEXT));
        wanted
    }

    pub(crate) fn ui(&mut self, ui: &mut egui::Ui) -> Shown {
        self.take_in();
        let mut wanted = Shown::Open;
        let ctx = ui.ctx().clone();
        let mut go = None;
        let side = (ui.available_width() * 0.34).clamp(170.0, 420.0);
        egui::Panel::left("library side").default_size(side).size_range(150.0..=430.0).show(ui, |ui| {
            let hint = "Search all documents, for example: radius centre, datum target, equally spaced";
            let query = ui.add(egui::TextEdit::singleline(&mut self.query).hint_text(hint).desired_width(f32::INFINITY).margin(vec2(6.0, 4.0)));
            query.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Search"));
            if query.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.search();
            }
            let room = ui.available_height();
            list(ui, "results", room * 0.36, |ui| {
                for (text, place) in &self.results {
                    if line(ui, text, false) {
                        go.clone_from(place);
                    }
                }
            });
            let before = self.which;
            let title = self.documents.get(self.which).map_or("No documents", |d| d.title.as_str());
            let choice = egui::ComboBox::from_id_salt("document").width(ui.available_width()).truncate().selected_text(title).show_ui(ui, |ui| {
                for (i, document) in self.documents.iter().enumerate() {
                    ui.selectable_value(&mut self.which, i, &document.title);
                }
            });
            choice.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Document"));
            if self.which != before {
                self.adding = false;
                self.open_document(&ctx, 1);
            }
            let (id, last) = self.documents.get(self.which).map_or((String::new(), 1), |d| (d.id.clone(), d.pages.max(1)));
            list(ui, "sections", ui.available_height() - 76.0, |ui| {
                let here = self.sections.iter().rposition(|s| s.1 <= self.page);
                for (i, (text, page)) in self.sections.iter().enumerate() {
                    if line(ui, text, here == Some(i)) {
                        go = Some((id.clone(), *page));
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Page");
                let mut page = self.page;
                if ui.add_enabled(page > 1, egui::Button::new("◀")).on_hover_text("The page before").clicked() {
                    page -= 1;
                }
                ui.add(egui::DragValue::new(&mut page).range(1..=last).speed(0.1)).widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, "Page number"));
                if ui.add_enabled(page < last, egui::Button::new("▶")).on_hover_text("The next page").clicked() {
                    page += 1;
                }
                ui.label(RichText::new(format!("of {last}")).color(FAINT_TEXT));
                if page != self.page {
                    go = Some((id.clone(), page));
                }
                if self.picture.is_some() {
                    ui.separator();
                    ui.selectable_value(&mut self.as_text, true, "Text").on_hover_text("The text of this page with its figures");
                    ui.selectable_value(&mut self.as_text, false, "Page").on_hover_text("The page as it was printed");
                }
            });
            let add = egui::Button::selectable(self.adding, "Add your standards...").min_size(vec2(ui.available_width(), 30.0)).stroke(egui::Stroke::new(1.0, crate::look::EDGE));
            if ui.add(add).on_hover_text("Your own standards, company rules or manuals, for your AI to follow").clicked() {
                self.adding = !self.adding;
                self.refresh();
            }
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BAR).inner_margin(6)).show(ui, |ui| {
            if self.adding {
                egui::ScrollArea::vertical().id_salt("adding").auto_shrink(false).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.add_space(((ui.available_width() - 640.0) / 2.0).clamp(12.0, 200.0));
                        ui.vertical(|ui| wanted = self.adding_ui(ui));
                    });
                });
                return;
            }
            let page = (self.which, self.page, self.as_text);
            if self.as_text || self.picture.is_none() {
                egui::Frame::new().fill(egui::Color32::WHITE).inner_margin(16).show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt(page).auto_shrink(false).show(ui, |ui| {
                        // Lines no longer than are easy to read.
                        ui.set_max_width(ui.available_width().min(860.0));
                        ui.label(&self.trouble);
                        let width = ui.available_width() as usize;
                        CommonMarkViewer::new().max_image_width(Some(width)).show(ui, &mut self.cache, &self.text);
                    });
                });
                return;
            }
            egui::ScrollArea::both().id_salt(page).auto_shrink(false).show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    if let Some(picture) = &self.picture {
                        // A little smaller when that saves scrolling sideways, but never too small to read.
                        let size = picture.resolution_vec2();
                        let shrink = (ui.available_width() / size.x).clamp(0.6, 1.0);
                        ui.add(egui::Image::new(picture).fit_to_exact_size(size * shrink).alt_text(format!("Page {}", self.page)));
                    }
                });
            });
        });
        if let Some(place) = go {
            self.go(&ctx, place);
        }
        wanted
    }
}

/// `1 page`, `12 pages`.
fn count(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

/// Text without its line breaks and columns.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn list(ui: &mut egui::Ui, id: &str, height: f32, contents: impl FnOnce(&mut egui::Ui)) {
    card().show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt(id).min_scrolled_height(60.0).max_height((height - 8.0).max(60.0)).auto_shrink(false).show(ui, |ui| {
            rows(ui);
            contents(ui);
        });
    });
}

/// One entry of a list, wrapped; true when it was clicked.
pub fn line(ui: &mut egui::Ui, text: &str, chosen: bool) -> bool {
    let width = ui.available_width();
    ui.add(egui::Button::selectable(chosen, text).wrap().min_size(vec2(width, ROW))).clicked()
}

// ---- the guides ----

pub struct Guide {
    pub title: &'static str,
    /// The heading and the text of each chapter.
    chapters: Vec<(String, String)>,
    which: usize,
    cache: CommonMarkCache,
}

/// A text cut at its headings of the second kind; what stands before the first of them is a chapter too.
fn chapters(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![(String::new(), String::new())];
    let mut in_example = false;
    for line in text.lines() {
        in_example ^= line.trim_start().starts_with("```");
        if let Some(heading) = line.strip_prefix("## ").filter(|_| !in_example) {
            out.push((heading.trim().replace(['*', '`'], ""), String::new()));
        } else if let Some(heading) = line.strip_prefix("# ").filter(|_| !in_example && out.len() == 1 && out[0].0.is_empty()) {
            out[0].0 = heading.trim().into();
        }
        if let Some((_, text)) = out.last_mut() {
            text.push_str(line);
            text.push('\n');
        }
    }
    out.retain(|(heading, text)| !heading.is_empty() || !text.trim().is_empty());
    if let Some((heading, _)) = out.first_mut() {
        *heading = "Introduction".into();
    }
    out
}

impl Guide {
    /// `user`, or one of the guides an assistant reads as well: `dimensioning` and `standards`.
    pub fn open(topic: &str, data: &Path) -> Result<Self, String> {
        let text = if topic == "user" {
            let file = docs_folder().ok_or("The program's docs folder was not found.")?.join("USER_GUIDE.md");
            std::fs::read_to_string(&file).map_err(|why| format!("The user guide cannot be read: {why}"))?
        } else {
            guides::guide_text(data, topic).map_err(|e| e.to_string())?
        };
        let title = match topic {
            "user" => "Dimension - User guide",
            "dimensioning" => "Dimension - Dimensioning guide",
            _ => "Dimension - Standards quick reference",
        };
        Ok(Self { title, chapters: chapters(&text), which: 0, cache: CommonMarkCache::default() })
    }

    /// Draws the window; false once it is closed.
    pub fn show(&mut self, ctx: &egui::Context) -> bool {
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("guide"), own_window(self.title, [1040.0, 800.0]), |ui, _| {
            self.ui(ui);
            !ui.input(|i| i.viewport().close_requested())
        })
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        let side = egui::Frame::new().fill(BAR).inner_margin(8);
        egui::Panel::left("chapters").resizable(true).default_size(270.0).frame(side).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                rows(ui);
                for (n, (heading, _)) in self.chapters.iter().enumerate() {
                    if line(ui, heading, n == self.which) {
                        self.which = n;
                    }
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(egui::Color32::WHITE).inner_margin(16)).show(ui, |ui| {
            let Some((_, text)) = self.chapters.get(self.which) else { return };
            // Each chapter begins at its top.
            CommonMarkViewer::new().show_scrollable(egui::Id::unique(("guide text", self.which)), ui, &mut self.cache, &egui_commonmark::CommonMarkScrollOptions::default(), text);
        });
    }
}
