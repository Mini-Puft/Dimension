//! Two small windows of the Help menu: what Dimension is, and which AI assistant may start it.

use std::path::{Path, PathBuf};

use dimension_connect::{Assistant, BY_HAND, GROK_BOT, Place, by_hand, choices, choose, connected, of_bits, offered, told};
use eframe::egui::{self, Key, RichText, vec2};

use crate::books::{docs_folder, icon};
use crate::look::{FAINT_TEXT, bold};
use crate::review::main_button;

pub const SITE: &str = "https://github.com/Mini-Puft/Dimension";

/// Which assistant may start Dimension: one at a time.
pub struct Connect {
    place: Place,
    program: PathBuf,
    /// What can be chosen, as bits.
    offered: u32,
    /// Those connected now, as bits: from before there can be several.
    now: u32,
    /// The bit of the one chosen, or 0 for none.
    chosen: u32,
    /// What came of the last change.
    said: String,
}

impl Connect {
    /// `program` is the part of Dimension an assistant starts. `chosen`: the bit to begin with; with 0 it is the one
    /// that is connected.
    pub fn new(place: Place, program: &Path, chosen: u32) -> Connect {
        let mut connect = Connect { offered: offered(&place), place, program: program.into(), now: 0, chosen: 0, said: String::new() };
        connect.look();
        if chosen & connect.offered != 0 {
            connect.chosen = chosen;
        }
        connect
    }

    /// For the person at this computer; Err when the program beside this one is missing.
    pub fn own(chosen: u32) -> Result<Connect, String> {
        let program = std::env::current_exe().ok().map(|own| own.with_file_name("Dimension-mcp.exe")).filter(|file| file.is_file());
        let program = program.ok_or("Dimension-mcp.exe, the part an AI assistant talks to, was not found beside the program.")?;
        Ok(Connect::new(Place::own().ok_or("Your own folder is not known.")?, &program, chosen))
    }

    fn look(&mut self) {
        self.now = connected(&self.place, &self.program);
        self.chosen = of_bits(self.now).next().map_or(0, Assistant::bit);
    }

    fn changed(&self) -> bool {
        self.now != if self.chosen & BY_HAND != 0 { 0 } else { self.chosen }
    }

    /// Connects the one that was chosen and no other.
    fn apply(&mut self) {
        let (chosen, by_hand) = (of_bits(self.chosen).next(), self.chosen & BY_HAND);
        let failed = choose(&self.place, &self.program, chosen);
        let not = failed.iter().map(|(one, why)| format!("{} was not changed: {why}.", one.name()));
        self.said = not.collect::<Vec<_>>().join("\n");
        if failed.is_empty() {
            self.said = match chosen {
                Some(one) => format!("{} is connected. Restart it to use Dimension.", one.name()),
                None => "The assistant from before is disconnected. Restart it for the change to take effect.".into(),
            };
        }
        self.look();
        if by_hand != 0 {
            self.chosen = by_hand;
        }
    }
}

pub enum Help {
    About,
    Connect(Box<Connect>),
}

impl Help {
    /// Shows it over the window; false once it is closed.
    pub fn show(&mut self, ctx: &egui::Context) -> bool {
        let room = ctx.content_rect().size();
        let frame = egui::Frame::popup(&ctx.style_of(egui::Theme::Light)).inner_margin(16);
        let mut open = true;
        let modal = egui::Modal::new(egui::Id::unique("help")).frame(frame).show(ctx, |ui| {
            ui.set_width(f32::min(400.0, room.x - 60.0));
            match self {
                Help::About => about(ui),
                Help::Connect(connect) => connect.ui(ui),
            }
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let changed = matches!(self, Help::Connect(connect) if connect.changed());
                let close = if changed { "Cancel" } else { "Close" };
                let button = if changed { egui::Button::new(close).min_size(vec2(64.0, 0.0)) } else { main_button(close) };
                open = !ui.add(button).clicked();
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                if let Help::Connect(connect) = self
                    && changed
                    && (ui.add(main_button("Apply")).clicked() || enter)
                {
                    connect.apply();
                } else if enter {
                    open = false;
                }
            });
        });
        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        open && !(escape && modal.is_top_modal)
    }
}

fn small(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(FAINT_TEXT)).wrap());
}

fn about(ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        if let Some(icon) = icon() {
            let id = egui::Id::unique("the icon of the program");
            let texture = ui.data(|data| data.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
                let picture = egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
                let texture = ui.ctx().load_texture("icon", picture, egui::TextureOptions::LINEAR);
                ui.data_mut(|data| data.insert_temp(id, texture.clone()));
                texture
            });
            ui.add(egui::Image::new(&texture).fit_to_exact_size(vec2(48.0, 48.0)));
            ui.add_space(6.0);
        }
        ui.vertical(|ui| {
            ui.label(RichText::new("Dimension").font(bold(22.0)));
            ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
        });
    });
    ui.add_space(10.0);
    ui.label("Dimensioned drawings from STEP parts, to ASME and ISO practice.");
    ui.add_space(6.0);
    small(ui, "Copyright 2026 Mini-Puft. Free to use under the Apache License 2.0.");
    ui.add_space(6.0);
    ui.hyperlink_to("Project page on GitHub", SITE);
    let docs = docs_folder();
    for (text, name) in [("Licence of Dimension", "LICENSE.txt"), ("Licences of the libraries used", "THIRD_PARTY_NOTICES.md")] {
        if let Some(file) = docs.as_ref().map(|docs| docs.join(name)).filter(|file| file.is_file()) {
            ui.hyperlink_to(text, format!("file:///{}", file.display().to_string().replace('\\', "/")));
        }
    }
}

impl Connect {
    fn ui(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Connect an AI assistant").font(bold(16.0)));
        ui.add_space(4.0);
        ui.label("The assistant you choose can make and check drawings with Dimension. Only one is connected at a time. It starts Dimension when it needs it.");
        ui.add_space(4.0);
        ui.label(RichText::new(told(self.now).map_or_else(|| "No assistant is connected.".into(), |told| told + ".")).font(bold(13.0)));
        ui.add_space(4.0);
        for (bit, name) in choices(self.offered, false) {
            ui.radio_value(&mut self.chosen, bit, name);
        }
        ui.radio_value(&mut self.chosen, 0, "None");
        if self.chosen & BY_HAND != 0 {
            let grok_bot = self.chosen == GROK_BOT;
            ui.add_space(6.0);
            small(ui, if grok_bot {
                "You add Dimension in Grok Bot itself: open Connect apps, choose Add custom connector, and enter this local command."
            } else {
                "For Hermes Agent, or any other assistant that can start a local MCP server. Add this to its settings, then restart it. Most assistants take JSON; Hermes Agent takes YAML."
            });
            ui.add_space(4.0);
            let program = self.program.to_string_lossy().into_owned();
            for (what, text) in [("Command", &*program), ("Argument", "mcp")] {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(FAINT_TEXT, what);
                    ui.label(text);
                });
            }
            ui.add_space(4.0);
            let [json, yaml] = by_hand(&self.program);
            let mut buttons = vec![("Copy command", program)];
            if !grok_bot {
                buttons.extend([("Copy as JSON", json), ("Copy as YAML", yaml)]);
            }
            ui.horizontal(|ui| {
                for (button, text) in buttons {
                    if ui.button(button).clicked() {
                        ui.ctx().copy_text(text);
                        self.said = "Copied.".into();
                    }
                }
            });
        }
        if !self.said.is_empty() {
            ui.add_space(6.0);
            ui.add(egui::Label::new(&self.said).wrap());
        }
    }
}

#[cfg(test)]
mod tests {
    use dimension_connect::{LOCAL_AGENT, bits};

    use super::*;

    #[test]
    fn one_assistant_is_connected_in_place_of_another() {
        let home = std::env::temp_dir().join(format!("dimension-help-{}", std::process::id()));
        for folder in [".gemini", ".copilot", ".codex"] {
            std::fs::create_dir_all(home.join(folder)).unwrap();
        }
        std::fs::write(home.join(".gemini/settings.json"), "{ // mine\n}").unwrap();
        let mut connect = Connect::new(Place::in_home(&home), Path::new(r"C:\Program Files\Dimension\Dimension-mcp.exe"), 0);
        assert_eq!(connect.offered, bits([Assistant::Codex, Assistant::Gemini, Assistant::Copilot]) | LOCAL_AGENT);
        assert!(!connect.changed());
        let mut choose = |bit| {
            connect.chosen = bit;
            connect.apply();
            (connect.now, connect.chosen, connect.said.clone())
        };
        let (codex, copilot) = (Assistant::Codex.bit(), Assistant::Copilot.bit());
        assert_eq!(choose(codex), (codex, codex, "Codex is connected. Restart it to use Dimension.".into()));
        assert_eq!(choose(copilot), (copilot, copilot, "GitHub Copilot is connected. Restart it to use Dimension.".into()));
        assert_eq!(choose(Assistant::Gemini.bit()), (copilot, copilot, "Gemini CLI was not changed: its settings could not be read.".into()));
        let (now, chosen, said) = choose(LOCAL_AGENT);
        assert_eq!((now, chosen), (0, LOCAL_AGENT), "{said}");
        assert!(!connect.changed());
        std::fs::remove_dir_all(&home).unwrap();
    }
}
