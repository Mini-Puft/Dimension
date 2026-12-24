//! Questions that wait for an answer: a line of text, a choice, a number, a form of fields, or a message with buttons.

use eframe::egui::{self, Key, RichText, vec2};

use crate::app::App;
use crate::look::{bold, caption};
use crate::review::main_button;

pub enum Ask {
    Text { label: String, text: String, lines: bool },
    Choice { label: String, options: Vec<String>, chosen: usize },
    /// A number between two limits, with one decimal.
    Number { label: String, text: String, least: f64, most: f64 },
    Fields(Vec<AskField>),
    /// Enter presses the first button; Esc none.
    Message { text: String, buttons: &'static [&'static str] },
}

pub struct AskField {
    pub id: String,
    pub label: String,
    pub text: String,
    pub lines: bool,
    pub hint: &'static str,
    /// A box to tick beside the hint; the text is "yes" when it is ticked.
    pub tick: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Text(String),
    Number(f64),
    Fields(Vec<(String, String)>),
    /// The button that was pressed.
    Button(&'static str),
    /// Closed without an answer.
    None,
}

/// What to do with the answer.
type Then = Box<dyn FnOnce(&mut App, Answer)>;

pub struct Question {
    pub title: String,
    pub ask: Ask,
    pub then: Then,
    fresh: bool,
}

impl Question {
    pub fn new(title: impl Into<String>, ask: Ask, then: impl FnOnce(&mut App, Answer) + 'static) -> Self {
        Self { title: title.into(), ask, then: Box::new(then), fresh: true }
    }

    /// Show it over the window. Some once it is answered.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<Answer> {
        let mut answer = None;
        let fresh = self.fresh;
        // Asked by a click on the drawing: letting go of the button there would take the focus away again.
        self.fresh &= ctx.input(|i| i.pointer.any_down() || i.pointer.any_released());
        let room = ctx.content_rect().size();
        let frame = egui::Frame::popup(&ctx.style_of(egui::Theme::Light)).inner_margin(14);
        let modal = egui::Modal::new(egui::Id::unique("question")).frame(frame).show(ctx, |ui| {
            let width = if matches!(self.ask, Ask::Fields(_)) { 500.0 } else { 380.0 };
            ui.set_width(f32::min(width, room.x - 60.0));
            ui.label(RichText::new(&self.title).font(bold(14.0)));
            ui.add_space(4.0);
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            let control = ui.input(|i| i.modifiers.command);
            let mut accept = false;
            match &mut self.ask {
                Ask::Text { label, text, lines } => {
                    ui.add(egui::Label::new(label.as_str()).wrap());
                    let edit = if *lines { egui::TextEdit::multiline(text).desired_rows(6) } else { egui::TextEdit::singleline(text) };
                    let mut shown = edit.desired_width(f32::INFINITY).margin(vec2(6.0, 4.0)).show(ui);
                    let response = shown.response.response.clone();
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label.as_str()));
                    if fresh {
                        response.request_focus();
                        let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
                        shown.state.cursor.set_char_range(Some(all));
                        shown.state.store(ctx, response.id);
                    }
                    accept = enter && (control || !*lines);
                }
                Ask::Choice { label, options, chosen } => {
                    ui.add(egui::Label::new(label.as_str()).wrap());
                    egui::ScrollArea::vertical().max_height((room.y - 200.0).clamp(80.0, 260.0)).show(ui, |ui| {
                        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                            for (i, option) in options.iter().enumerate() {
                                let response = ui.selectable_label(*chosen == i, option);
                                if response.clicked() || response.double_clicked() {
                                    *chosen = i;
                                }
                                accept |= response.double_clicked();
                            }
                        });
                    });
                    ui.input(|i| {
                        if i.key_pressed(Key::ArrowDown) {
                            *chosen = (*chosen + 1).min(options.len().saturating_sub(1));
                        }
                        if i.key_pressed(Key::ArrowUp) {
                            *chosen = chosen.saturating_sub(1);
                        }
                    });
                    accept |= enter;
                }
                Ask::Number { label, text, .. } => {
                    ui.add(egui::Label::new(label.as_str()).wrap());
                    let response = ui.add(egui::TextEdit::singleline(text).desired_width(120.0).margin(vec2(6.0, 4.0)));
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label.as_str()));
                    if fresh {
                        response.request_focus();
                    }
                    accept = enter;
                }
                Ask::Fields(fields) => {
                    egui::ScrollArea::vertical().max_height((room.y - 150.0).max(120.0)).show(ui, |ui| {
                        for field in fields {
                            if field.tick {
                                let mut on = !field.text.is_empty();
                                ui.add_space(6.0);
                                if ui.checkbox(&mut on, field.hint).changed() {
                                    field.text = if on { "yes".into() } else { String::new() };
                                }
                                continue;
                            }
                            ui.horizontal_top(|ui| {
                                caption(ui, &field.label, 150.0);
                                let edit = if field.lines { egui::TextEdit::multiline(&mut field.text).desired_rows(3) } else { egui::TextEdit::singleline(&mut field.text) };
                                let response = ui.add(edit.hint_text(field.hint).desired_width(f32::INFINITY).margin(vec2(6.0, 4.0)));
                                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &field.label));
                            });
                        }
                    });
                }
                Ask::Message { text, .. } => {
                    ui.add(egui::Label::new(text.as_str()).wrap());
                    accept = enter;
                }
            }
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let buttons = if let Ask::Message { buttons, .. } = self.ask { buttons } else { &["OK", "Cancel"] };
                // The first button is the one Enter presses; it stands at the left of the row.
                for (i, &text) in buttons.iter().enumerate().rev() {
                    let button = if i == 0 { main_button(text) } else { egui::Button::new(text).min_size(vec2(64.0, 0.0)) };
                    if ui.add(button).clicked() || (i == 0 && accept) {
                        answer = Some(self.answer(text));
                    }
                }
            });
        });
        if answer.is_none() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) && modal.is_top_modal {
            answer = Some(Answer::None);
        }
        answer
    }

    fn answer(&self, button: &'static str) -> Answer {
        match &self.ask {
            Ask::Message { .. } => Answer::Button(button),
            _ if button == "Cancel" => Answer::None,
            Ask::Text { text, .. } => Answer::Text(text.clone()),
            Ask::Choice { options, chosen, .. } => options.get(*chosen).map_or(Answer::None, |o| Answer::Text(o.clone())),
            // A number out of its limits is brought back to them, as a box with arrows would.
            Ask::Number { text, least, most, .. } => text.trim().replace(',', ".").parse::<f64>().map_or(Answer::None, |v| Answer::Number(v.clamp(*least, *most))),
            Ask::Fields(fields) => Answer::Fields(fields.iter().map(|f| (f.id.clone(), f.text.clone())).collect()),
        }
    }
}
