//! Toolbar icons, drawn in code.
//!
//! Every button on the toolbars has its own picture of what the tool does. Each picture is a small function that draws on a
//! 32 x 32 pad; it is rendered at exactly the size in pixels it takes on the screen, so it is crisp at every display
//! scale. A name with no picture is an error, never a blank or shared button.

mod drawings;
mod pad;

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui;
pub use pad::SIZE;
use tiny_skia::Pixmap;

pub use drawings::{ICONS, SAME_AS};

/// The name in [`ICONS`] whose picture a tool shows.
pub fn key_for(tool: &str) -> &str {
    SAME_AS.iter().find(|(name, _)| *name == tool).map_or(tool, |(_, key)| key)
}

/// The icon name of a tool group's menu button: 'Notes and symbols' is 'menu_notes_and_symbols'.
pub fn menu_key(group: &str) -> String {
    format!("menu_{}", group.trim().to_lowercase().replace(' ', "_"))
}

/// The picture of a tool, `side` pixels square; None when nobody has drawn one.
pub fn picture(tool: &str, side: u32) -> Option<Pixmap> {
    let key = key_for(tool);
    let (_, draw) = ICONS.iter().find(|(name, _)| *name == key)?;
    let mut pad = pad::Pad::new(side);
    draw(&mut pad);
    Some(pad.finish())
}

type Drawn = HashMap<(&'static str, u32), egui::TextureHandle>;

/// The icon of a tool, ready to be painted `points` large.
pub fn texture(ctx: &egui::Context, tool: &str, points: f32) -> egui::TextureId {
    let key = key_for(tool);
    let Some(&(key, _)) = ICONS.iter().find(|(name, _)| *name == key) else {
        panic!("no icon is drawn for '{tool}': add a drawing function to icons/drawings.rs");
    };
    let side = (points * ctx.pixels_per_point()).round().max(1.0) as u32;
    let drawn = ctx.data_mut(|d| Arc::clone(d.get_temp_mut_or_default::<Arc<egui::mutex::Mutex<Drawn>>>(egui::Id::unique("icons"))));
    // Made outside the lock on the context's memory: loading a texture asks the context again.
    let mut drawn = drawn.lock();
    let made = drawn.entry((key, side)).or_insert_with(|| {
        let pixels = picture(key, side).expect("found above");
        let image = egui::ColorImage::from_rgba_premultiplied([side as usize; 2], pixels.data());
        ctx.load_texture(format!("icon {key}"), image, egui::TextureOptions::NEAREST)
    });
    made.id()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_drawn_and_no_two_are_alike() {
        let mut seen: HashMap<Vec<u8>, &str> = HashMap::new();
        for (name, _) in ICONS {
            let pixels = picture(name, 64).unwrap();
            let inked = pixels.pixels().iter().filter(|p| p.alpha() > 0).count();
            assert!(inked > 150, "{name} is (nearly) blank");
            if let Some(other) = seen.insert(pixels.data().to_vec(), name) {
                panic!("{name} and {other} look the same");
            }
        }
    }

    #[test]
    fn a_tool_that_is_a_button_too_shows_its_picture() {
        for (tool, key) in SAME_AS {
            assert!(ICONS.iter().any(|(name, _)| name == key), "{tool} points at {key}, which is not drawn");
            assert_eq!(key_for(tool), *key);
        }
        assert_eq!(menu_key("Notes and symbols"), "menu_notes_and_symbols");
        assert!(picture("no_such_tool", 32).is_none());
    }
}
