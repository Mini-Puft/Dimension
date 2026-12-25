//! Reviewing a drawing: the marking tools, the note that hangs on a mark, and the Review notes panel.
//! What a mark is, and its geometry, are in [`crate::markup`].

use eframe::egui::{self, Color32, Key, KeyboardShortcut, Modifiers, RichText, Sense, vec2};

use crate::canvas::paint::tag;
use crate::look::{self, BLUE, FAINT_TEXT, bold, card};
use dimension_document::marks::{self, Kind, Mark, Status, Who, plural};

/// The marking tools, in the order they stand on the toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkTool {
    Box,
    Circle,
    /// Clicks only.
    Item,
}

impl MarkTool {
    pub const ALL: [Self; 3] = [Self::Box, Self::Circle, Self::Item];

    pub fn icon(self) -> &'static str {
        match self {
            Self::Box => "mark_box",
            Self::Circle => "mark_circle",
            Self::Item => "mark_item",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Box => "Mark box",
            Self::Circle => "Mark circle",
            Self::Item => "Mark item",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Self::Box => "Drag a red box over what should change and type a note for the AI assistant. Dragged left to right it takes only what lies entirely inside; right to left, everything it touches; Alt swaps the two. A click marks one item.",
            Self::Circle => "Press at the centre and drag out a red circle over what should change, then type a note for the AI assistant. It takes only what lies entirely inside; with Alt held, everything it touches. A click marks one item.",
            Self::Item => "Click a dimension, callout, note, table or view and type a note for the AI assistant. Shift-click adds further items to the same note.",
        }
    }

    /// What the line across the top of the drawing says, longest first; the first that fits is shown.
    pub fn banners(self) -> &'static [&'static str] {
        match self {
            Self::Box => &[
                "Mark box: drag over what should change.  Left to right: inside only.  Right to left: everything touched.  Alt swaps.     (Esc to finish)",
                "Mark box: drag left to right for inside only, right to left for everything touched     (Esc)",
                "Mark box: drag a box, or click an item     (Esc)",
                "Mark box     (Esc)",
            ],
            Self::Circle => &[
                "Mark circle: drag out from the centre over what should change.  Inside only; with Alt, everything touched.     (Esc to finish)",
                "Mark circle: drag out from the centre.  Alt: everything touched     (Esc)",
                "Mark circle: drag, or click an item     (Esc)",
                "Mark circle     (Esc)",
            ],
            Self::Item => &[
                "Mark item: click a dimension, note, table or view.  Shift-click adds more to the same note.     (Esc to finish)",
                "Mark item: click an item.  Shift-click adds more     (Esc)",
                "Mark item: click     (Esc)",
            ],
        }
    }

    /// What the status bar says when the tool is taken up.
    pub fn status(self) -> &'static str {
        match self {
            Self::Box => "Mark box: drag over what should change (left to right: inside only; right to left: everything touched; Alt swaps), or click an item. Then type the note.  Esc ends.",
            Self::Circle => "Mark circle: drag out from the centre (inside only; with Alt: everything touched), or click an item. Then type the note.  Esc ends.",
            Self::Item => "Mark item: click a dimension, note, table or view (Shift-click adds more), then type the note.  Ctrl+Enter keeps it.  Esc ends.",
        }
    }
}

fn listed(items: &[String]) -> String {
    let more = if items.len() > 6 { " ..." } else { "" };
    format!("{}{more}", items[..items.len().min(6)].join(", "))
}

fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or_else(String::new, |c| c.to_uppercase().chain(letters).collect())
}

/// What a box or circle took, for the status bar.
pub fn taken_words(mark: &Mark) -> String {
    let on = match (&mark.items[..], &mark.view) {
        ([], Some(view)) => format!("nothing taken: a place on view {view}"),
        ([], None) => "nothing taken: a place on the sheet".into(),
        (items, _) => format!("on {}", listed(items)),
    };
    let (word, rule) = mark.shape.map_or(("mark", ""), |(shape, rule)| (shape.word(), rule.words()));
    format!("{}, {rule}: {on}.", capitalized(word))
}

/// What a row of the panel says: the note's first line, and under it the agent's question or reply.
pub fn row_text(mark: &Mark) -> String {
    let first = mark.first_line(70);
    let text = format!("{}:  {}", mark.status.word(), if first.is_empty() { "(no note)" } else { &first });
    let said = mark.last_from(Who::Ai);
    match (mark.status, mark.thread.last()) {
        (Status::Question, _) if !said.is_empty() => format!("{text}\nAI asks:  {said}"),
        (Status::Done, _) if !said.is_empty() => format!("{text}\nAI:  {said}"),
        (Status::Open, Some(last)) => format!("{text}\n{}:  {}", if last.who == Who::User { "You" } else { "AI" }, last.text),
        _ => text,
    }
}

// ---- the note on a mark ----

/// The small window that hangs on a mark. For a mark being made: a box to type what should change. For a mark that exists:
/// the note, everything said about it since, and a box to answer. It does not block the drawing: while it is open,
/// Shift-click adds further items to the mark being made.
pub struct Note {
    /// None for a mark being made.
    pub number: Option<u32>,
    pub mark: Mark,
    pub text: String,
    pub answer: String,
    /// Put the window beside its mark again.
    pub place: bool,
    /// Go on typing here.
    pub focus: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteDid {
    Accept,
    Cancel,
    Reopen,
    Delete,
}

impl Note {
    pub fn new(mark: Mark) -> Self {
        Self { number: None, mark, text: String::new(), answer: String::new(), place: true, focus: true }
    }

    pub fn of(mark: Mark) -> Self {
        Self { number: Some(mark.number), text: mark.note.clone(), mark, answer: String::new(), place: true, focus: true }
    }

    pub fn is_new(&self) -> bool {
        self.number.is_none()
    }

    pub fn title(&self) -> String {
        self.number.map_or_else(|| "Review note".into(), |n| format!("Review note {n} - {}", self.mark.status.word().to_lowercase()))
    }

    /// The line at the top: what the mark is on.
    pub fn about(&self) -> String {
        let mark = &self.mark;
        if let Some(number) = self.number {
            let on = match (&mark.items[..], &mark.view) {
                ([], Some(view)) => format!("view {view}"),
                ([], None) => "the sheet".into(),
                (items, _) => listed(items),
            };
            return format!("Note {number} on {on}.");
        }
        let what = match (&mark.items[..], &mark.view) {
            ([], Some(view)) => format!("On view {view}."),
            ([], None) => "On the sheet.".into(),
            (items, _) => format!("On {}.", listed(items)),
        };
        match mark.shape {
            // A box or circle says by which rule it took its items.
            Some((shape, rule)) => format!("{}, {}.  {what}", capitalized(shape.word()), rule.words()),
            None if mark.kind == Kind::Items => format!("{what}  Shift-click adds more items."),
            None => what,
        }
    }

    pub fn size(&self) -> egui::Vec2 {
        match (self.is_new(), self.mark.thread.is_empty()) {
            (true, _) => vec2(300.0, 200.0),
            (false, true) => vec2(330.0, 220.0),
            (false, false) => vec2(330.0, 360.0),
        }
    }

    /// `at` is where the window goes when it is to be put beside its mark. `escape` is true when Esc was pressed while typing.
    pub fn show(&mut self, ctx: &egui::Context, at: egui::Pos2, escape: bool) -> Option<NoteDid> {
        let mut did = None;
        let mut open = true;
        let mut window = egui::Window::new(RichText::new(self.title()).font(bold(13.0)))
            .id(egui::Id::unique("review note"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(self.size())
            .min_width(260.0);
        if std::mem::take(&mut self.place) {
            window = window.current_pos(at);
        }
        window.show(ctx, |ui| did = self.contents(ui));
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Enter))) {
            did = Some(NoteDid::Accept);
        } else if !open || escape {
            did = did.or(Some(NoteDid::Cancel));
        }
        did
    }

    fn contents(&mut self, ui: &mut egui::Ui) -> Option<NoteDid> {
        let mut did = None;
        ui.add(egui::Label::new(RichText::new(self.about()).color(FAINT_TEXT)).wrap());
        let talk = !self.mark.thread.is_empty() && !self.is_new();
        let wide = f32::INFINITY;
        let hint = "What should change here?";
        let text = ui.add(egui::TextEdit::multiline(&mut self.text).hint_text(hint).desired_rows(if talk { 3 } else { 4 }).desired_width(wide));
        text.widget_info(|| egui::WidgetInfo::text_edit(true, "", &self.text, hint));
        let mut typing = text;
        if talk {
            card().inner_margin(6).show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(110.0).auto_shrink([false, true]).show(ui, |ui| {
                    for entry in &self.mark.thread {
                        let (who, colour) = if entry.who == Who::Ai { ("AI", Color32::from_rgb(11, 92, 173)) } else { ("You", Color32::from_gray(68)) };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(who).font(bold(13.0)).color(colour));
                            ui.label(RichText::new(&entry.time).color(Color32::from_gray(136)));
                        });
                        ui.add(egui::Label::new(&entry.text).wrap());
                    }
                });
            });
            let hint = "Add an answer or a further remark";
            let answer = ui.add(egui::TextEdit::multiline(&mut self.answer).hint_text(hint).desired_rows(2).desired_width(wide));
            answer.widget_info(|| egui::WidgetInfo::text_edit(true, "", &self.answer, hint));
            if self.mark.status == Status::Question {
                typing = answer;
            }
        }
        if self.focus {
            typing.request_focus();
            // Opened by a double click: letting go of the button on the drawing would take the focus away again.
            self.focus = ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
        }
        ui.horizontal(|ui| {
            if !self.is_new() {
                if ui.button("Delete").on_hover_text("Remove this mark and its notes").clicked() {
                    did = Some(NoteDid::Delete);
                }
                if self.mark.status == Status::Done && ui.button("Reopen").on_hover_text("This is not done after all: make the mark open again").clicked() {
                    did = Some(NoteDid::Reopen);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(main_button("OK")).on_hover_text("Keep the note  (Ctrl+Enter)").clicked() {
                    did = Some(NoteDid::Accept);
                }
                if ui.button("Cancel").on_hover_text("Leave without keeping what was typed  (Esc)").clicked() {
                    did = Some(NoteDid::Cancel);
                }
            });
        });
        did
    }
}

/// The button that Enter presses, in the accent colour.
pub fn main_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).color(Color32::WHITE)).fill(BLUE).min_size(vec2(64.0, 0.0))
}

// ---- the panel ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelDid {
    GoTo(u32),
    Open(u32),
    ClearDone,
}

/// The sentence over the list.
pub fn panel_hint(marks: &[Mark]) -> String {
    if marks.is_empty() {
        return "No review notes yet. Press Mark box or Mark circle and drag over what should change, or Mark item and click it, then type the note.".into();
    }
    format!("{}. Click a row to go to the mark; double-click to open it.", capitalized(&marks::summary(marks)))
}

/// The list of marks beside the drawing: number, status, first line of the note, and what the agent asked or answered.
pub fn panel(ui: &mut egui::Ui, marks: &[Mark], chosen: Option<u32>) -> Option<PanelDid> {
    let mut did = None;
    ui.add(egui::Label::new(RichText::new(panel_hint(marks)).color(FAINT_TEXT)).wrap());
    let done = marks::counts(marks).done;
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
        let clear = |ui: &mut egui::Ui| ui.add_sized([ui.available_width(), 26.0], egui::Button::new("Clear done"));
        if ui.add_enabled_ui(done > 0, clear).inner.on_hover_text("Remove the marks that are done (green) from the drawing").clicked() {
            did = Some(PanelDid::ClearDone);
        }
        card().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for mark in marks {
                        did = did.or(row(ui, mark, chosen == Some(mark.number)));
                    }
                });
            });
        });
    });
    did
}

fn row(ui: &mut egui::Ui, mark: &Mark, chosen: bool) -> Option<PanelDid> {
    let text = row_text(mark);
    let ink = match mark.status {
        Status::Done => Color32::from_rgb(70, 110, 80),
        Status::Question => Color32::from_rgb(150, 88, 0),
        Status::Open => ui.visuals().text_color(),
    };
    let width = ui.available_width();
    let words = ui.painter().layout(text.clone(), egui::TextStyle::Body.resolve(ui.style()), ink, width - 44.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, words.size().y.max(24.0) + 12.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, chosen, format!("{} {text}", mark.number)));
    look::row_ground(ui, rect, chosen, &response);
    tag(ui.painter(), rect.left_center() + vec2(20.0, 0.0), 10.0, mark.number, mark.status);
    ui.painter().galley(rect.left_center() + vec2(37.0, -words.size().y / 2.0), words, ink);
    let response = response.on_hover_text("Double-click to open the note");
    if response.double_clicked() {
        Some(PanelDid::Open(mark.number))
    } else {
        response.clicked().then_some(PanelDid::GoTo(mark.number))
    }
}

/// What waits in a drawing that was just opened, and None when nothing does.
pub fn waiting(marks: &[Mark]) -> Option<String> {
    let n = marks::counts(marks);
    let opens = (n.open > 0).then(|| format!("{} review note{} open", n.open, plural(n.open)));
    let asks = (n.question > 0).then(|| format!("{} question{} from the AI assistant", n.question, plural(n.question)));
    let both: Vec<_> = opens.into_iter().chain(asks).collect();
    let more = if n.question > 0 { " Double-click a question to answer it." } else { "" };
    (!both.is_empty()).then(|| format!("This drawing has {}: see the Review notes panel (View menu).{more}", both.join(" and ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_note_is_cut_at_a_whole_letter() {
        let long = Mark { note: format!("\n  {}\nmore", "ä".repeat(90)), ..Mark::default() };
        assert!(long.first_line(80).chars().count() == 80 && long.first_line(80).ends_with('…'));
        assert_eq!(Mark { note: "short\nmore".into(), ..Mark::default() }.first_line(70), "short");
    }
}
