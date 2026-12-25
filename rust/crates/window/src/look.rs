//! How the window looks: the light colours and the lettering of Windows 11.

use std::sync::{Arc, LazyLock};

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, vec2};

use dimension_document::marks::Status;

/// Bars and panels.
pub const BAR: Color32 = Color32::from_rgb(250, 250, 251);
pub const EDGE: Color32 = Color32::from_rgb(226, 228, 232);
pub const BLUE: Color32 = Color32::from_rgb(0, 95, 184);
pub const INK: Color32 = Color32::from_rgb(32, 34, 38);
pub const FAINT_TEXT: Color32 = Color32::from_rgb(98, 102, 110);
/// Behind a button under the mouse, one pressed or with its menu open, and one that is switched on.
pub const HOVERED: Color32 = Color32::from_rgb(235, 238, 242);
pub const PRESSED: Color32 = Color32::from_rgb(217, 222, 229);
pub const CHOSEN: Color32 = Color32::from_rgb(222, 236, 250);
pub const CHOSEN_HOVERED: Color32 = Color32::from_rgb(204, 225, 246);
pub const CHOSEN_PRESSED: Color32 = Color32::from_rgb(186, 214, 241);

/// What a button stands on. The mouse and the switch each show by themselves, and no state hides the picture on it.
pub fn ground(on: bool, pressed: bool, hovered: bool) -> Color32 {
    match (on, pressed, hovered) {
        (false, true, _) => PRESSED,
        (false, false, true) => HOVERED,
        (false, false, false) => Color32::TRANSPARENT,
        (true, true, _) => CHOSEN_PRESSED,
        (true, false, true) => CHOSEN_HOVERED,
        (true, false, false) => CHOSEN,
    }
}

/// Titles and the bar over the drawing.
pub static BOLD: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("bold".into()));

pub fn status_colour(status: Status) -> Color32 {
    let [r, g, b] = status.colour();
    Color32::from_rgb(r, g, b)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, BOLD.clone())
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Light);
    // Ctrl with + or - is no key of this program; the screen's own setting decides how large everything is.
    ctx.options_mut(|options| options.zoom_with_keyboard = false);
    ctx.style_mut_of(egui::Theme::Light, |style| {
        for (which, font) in &mut style.text_styles {
            font.size = match which {
                TextStyle::Heading => 22.0,
                TextStyle::Small => 11.0,
                _ => 13.0,
            };
        }
        style.spacing.item_spacing = vec2(6.0, 6.0);
        style.spacing.button_padding = vec2(10.0, 4.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.menu_margin = egui::Margin::same(4);
        style.interaction.tooltip_delay = 0.5;
        // Slim bars with room of their own, so that they cover nothing.
        style.spacing.scroll = egui::style::ScrollStyle::solid();
        style.animation_time = 0.06;

        let round = CornerRadius::same(4);
        let v = &mut style.visuals;
        v.panel_fill = BAR;
        v.window_fill = Color32::WHITE;
        v.window_stroke = Stroke::new(1.0, Color32::from_rgb(212, 215, 220));
        v.window_corner_radius = CornerRadius::same(8);
        let shadow = egui::Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(36) };
        (v.window_shadow, v.popup_shadow) = (shadow, shadow);
        v.menu_corner_radius = CornerRadius::same(8);
        v.extreme_bg_color = Color32::WHITE;
        v.selection.bg_fill = CHOSEN_HOVERED;
        v.selection.stroke = Stroke::new(1.0, BLUE);
        v.hyperlink_color = BLUE;
        let ink = Stroke::new(1.0, INK);
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = round;
            w.fg_stroke = ink;
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, EDGE);
        for (w, fill, edge) in [(&mut v.widgets.inactive, Color32::WHITE, 212), (&mut v.widgets.hovered, HOVERED, 196), (&mut v.widgets.active, PRESSED, 188), (&mut v.widgets.open, HOVERED, 196)] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, Color32::from_gray(edge));
        }
    });
}

/// The name before a box, at the left of its column and cut short when it is too long.
pub fn caption(ui: &mut egui::Ui, text: &str, width: f32) {
    let size = vec2(width, ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_size(size);
        ui.add(egui::Label::new(text).truncate());
    });
}

/// The ground of a row of a list; the chosen one has a bar at its left.
pub fn row_ground(ui: &egui::Ui, rect: egui::Rect, chosen: bool, response: &egui::Response) {
    ui.painter().rect_filled(rect, 4.0, ground(chosen, response.is_pointer_button_down_on(), response.hovered()));
    if chosen {
        let bar = egui::Rect::from_center_size(rect.left_center() + vec2(1.5, 0.0), vec2(3.0, 16.0));
        ui.painter().rect_filled(bar, 1.5, BLUE);
    }
}

/// The white ground of a list.
pub fn card() -> egui::Frame {
    egui::Frame::new().fill(Color32::WHITE).stroke(Stroke::new(1.0, EDGE)).corner_radius(6).inner_margin(4)
}

/// The height of a row of a list.
pub const ROW: f32 = 24.0;

/// The inside of a white list: rows close together.
pub fn rows(ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 1.0;
    ui.spacing_mut().interact_size.y = ROW;
    ui.spacing_mut().button_padding = vec2(6.0, 2.0);
}

/// Segoe UI from the Windows folder, with the toolkit's own letters behind it for signs it does not have.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let folder = std::env::var_os("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts"));
    let mut read = |name: &str, file: &str| {
        let bytes = folder.as_ref().and_then(|f| std::fs::read(f.join(file)).ok());
        bytes.is_some_and(|b| fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(b))).is_none())
    };
    let own = [("segoe", "segoeui.ttf"), ("segoe bold", "segoeuib.ttf"), ("segoe symbol", "seguisym.ttf")].map(|(name, file)| (name, read(name, file)));
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let family = |first: &str| {
        let own = own.iter().filter(|(name, found)| *found && (*name == first || *name == "segoe symbol")).map(|(name, _)| (*name).to_owned());
        own.chain(fallback.iter().cloned()).collect::<Vec<_>>()
    };
    let (plain, heavy) = (family("segoe"), family("segoe bold"));
    fonts.families.insert(FontFamily::Proportional, plain);
    fonts.families.insert(BOLD.clone(), heavy);
    // The letters of one width have none of the signs of a drawing, and examples of callouts are written in them.
    if let Some(even) = fonts.families.get_mut(&FontFamily::Monospace) {
        even.extend(own.iter().filter(|(name, found)| *found && *name != "segoe bold").map(|(name, _)| (*name).to_owned()));
    }
    fonts
}
