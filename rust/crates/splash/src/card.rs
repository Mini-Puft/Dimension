//! The picture of the start screen. The card and the part come from splash.png, which the chore `splash` of the workshop
//! draws; the words, the progress and the buttons are drawn on it here, at the size of the screen.

use std::path::PathBuf;

use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};
use tiny_skia::{Color, FillRule, FilterQuality, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Shader, Stroke, Transform};

use dimension_connect::{Assistant, choices, of_bits, told};

use crate::own::Own;

/// The picture in points of a screen that enlarges nothing.
pub const SIZE: [u32; 2] = [980, 500];
/// The left, top, right and bottom of the card in it.
pub const CARD: [f32; 4] = [40.0, 60.0, 720.0, 420.0];
/// splash.png is this many times larger, for screens that enlarge everything.
pub const KEPT: u32 = 2;

const PICTURE: &[u8] = include_bytes!("../splash.png");
/// Where the words begin and the progress ends.
const LEFT: f32 = CARD[0] + 40.0;
const RIGHT: f32 = LEFT + 280.0;

const INK: [u8; 3] = [24, 34, 56];
const SOFT: [u8; 3] = [84, 94, 114];
const BLUE: [u8; 3] = [0, 95, 184];
const TRACK: [u8; 3] = [224, 227, 232];
const WHITE: [u8; 3] = [255, 255, 255];

/// What the card is for at the moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    /// A line about what is going on, and the bar.
    Progress,
    /// May Dimension be installed in this folder? `open`: it is running and will be closed for that.
    Install { folder: String, open: bool },
    /// It cannot be removed while it is running.
    Open,
    /// May Dimension be removed, and what of the person's own is kept?
    Remove { own: Own, standards: bool, projects: bool },
    /// It is gone; `standards` and `projects` are still there.
    Removed { standards: bool, projects: bool, link_stays: bool, files_stay: bool },
    /// Which of these AI assistants, given as bits, may start Dimension? One at most is chosen; `now`: those
    /// that may already.
    Connect { found: u32, chosen: u32, now: u32 },
    /// These could not be connected.
    NotConnected { these: u32 },
}

/// What can be pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Yes,
    No,
    Change,
    Standards,
    Projects,
    /// The assistant with this bit.
    Choice(u32),
}

/// All there is to see on the card.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub page: Page,
    pub status: String,
    pub share: f32,
    /// Under the pointer.
    pub hot: Option<Part>,
    pub pressed: bool,
    /// Where the keyboard is, once it was used.
    pub focus: Option<Part>,
}

impl View {
    pub fn new(page: Page, status: &str) -> View {
        View { page, status: status.into(), share: 0.0, hot: None, pressed: false, focus: None }
    }
}

const HALF: f32 = (RIGHT - LEFT - 12.0) / 2.0;
const YES: [f32; 4] = [LEFT, 316.0, LEFT + HALF, 350.0];
const NO: [f32; 4] = [RIGHT - HALF, 316.0, RIGHT, 350.0];
/// The boxes to tick, one above the other; a single one stands in the middle.
const UPPER: [f32; 4] = [LEFT, 225.0, RIGHT, 263.0];
const LOWER: [f32; 4] = [LEFT, 264.0, RIGHT, 302.0];
const SINGLE: [f32; 4] = [LEFT, 246.0, RIGHT, 284.0];
/// Assistants in one column.
const ROWS: usize = 3;

impl Page {
    /// What can be pressed on it, in the order of the Tab key: left, top, right and bottom, and what is written there.
    pub fn parts(&self) -> Vec<(Part, [f32; 4], &'static str)> {
        match self {
            Page::Progress => vec![],
            Page::Install { .. } => vec![(Part::Yes, YES, "Install"), (Part::No, NO, "Cancel"), (Part::Change, [RIGHT - 48.0, 240.0, RIGHT, 260.0], "Change")],
            Page::Open => vec![(Part::Yes, YES, "Try again"), (Part::No, NO, "Cancel")],
            Page::Remove { own, .. } => {
                let mut parts = vec![(Part::Yes, YES, "Remove"), (Part::No, NO, "Cancel")];
                let both = own.standards > 0 && own.projects > 0;
                if own.standards > 0 {
                    parts.push((Part::Standards, if both { UPPER } else { SINGLE }, "Keep my standards"));
                }
                if own.projects > 0 {
                    parts.push((Part::Projects, if both { LOWER } else { SINGLE }, "Keep my project files"));
                }
                parts
            }
            Page::Removed { .. } => vec![(Part::Yes, YES, "Close")],
            Page::Connect { found, chosen, now } => {
                let mut parts = vec![(Part::Yes, YES, "Connect"), (Part::No, NO, "Skip")];
                if *chosen == 0 {
                    parts.remove(0);
                } else if chosen == now {
                    // Nothing changes.
                    parts = vec![(Part::Yes, YES, "Continue")];
                }
                let count = found.count_ones() as usize;
                // One column, or two when there are more than it holds; with many the line above them makes room.
                let wide = if count > ROWS { HALF + 6.0 } else { RIGHT - LEFT };
                let (rows, first) = if count > 2 * ROWS { (ROWS + 1, 219.0) } else { (ROWS, 238.0) };
                parts.extend(choices(*found, count > ROWS).into_iter().enumerate().map(|(n, (bit, name))| {
                    let (left, top) = (LEFT + (n / rows) as f32 * wide, first + (n % rows) as f32 * 22.0);
                    (Part::Choice(bit), [left, top, left + wide, top + 22.0], name)
                }));
                parts
            }
            Page::NotConnected { .. } => vec![(Part::Yes, YES, "Continue")],
        }
    }

    /// The part at this point of the card.
    pub fn at(&self, x: f32, y: f32) -> Option<Part> {
        self.parts().into_iter().find(|(_, [l, t, r, b], _)| (*l..*r).contains(&x) && (*t..*b).contains(&y)).map(|(part, ..)| part)
    }
}

/// A rectangle with round corners, by its left, top, right and bottom.
fn rounded([l, t, r, b]: [f32; 4], radius: f32) -> PathBuilder {
    let k = radius * (1.0 - 0.552_284_8);
    let mut path = PathBuilder::new();
    path.move_to(l + radius, t);
    path.line_to(r - radius, t);
    path.cubic_to(r - k, t, r, t + k, r, t + radius);
    path.line_to(r, b - radius);
    path.cubic_to(r, b - k, r - k, b, r - radius, b);
    path.line_to(l + radius, b);
    path.cubic_to(l + k, b, l, b - k, l, b - radius);
    path.line_to(l, t + radius);
    path.cubic_to(l, t + k, l + k, t, l + radius, t);
    path.close();
    path
}

fn several(count: usize, what: &str) -> String {
    format!("{count} {what}{}", if count == 1 { "" } else { "s" })
}

fn paint([r, g, b]: [u8; 3]) -> Paint<'static> {
    Paint { shader: Shader::SolidColor(Color::from_rgba8(r, g, b, 255)), anti_alias: true, ..Paint::default() }
}

/// A font of Windows. Without it there are no words, but the picture is still there.
struct Font(Option<Vec<u8>>);

struct Pen<'a> {
    path: &'a mut PathBuilder,
    at: [f32; 2],
}

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.at[0] + x, self.at[1] - y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.at[0] + x, self.at[1] - y);
    }

    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.path.quad_to(self.at[0] + a, self.at[1] - b, self.at[0] + x, self.at[1] - y);
    }

    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.path.cubic_to(self.at[0] + a, self.at[1] - b, self.at[0] + c, self.at[1] - d, self.at[0] + x, self.at[1] - y);
    }

    fn close(&mut self) {
        self.path.close();
    }
}

impl Font {
    fn of_windows(file: &str) -> Font {
        let folder = std::env::var_os("WINDIR").map(PathBuf::from);
        Font(folder.and_then(|w| std::fs::read(w.join("Fonts").join(file)).ok()))
    }

    fn width(&self, text: &str, size: f32) -> f32 {
        let Some(font) = self.0.as_deref().and_then(|bytes| FontRef::new(bytes).ok()) else { return 0.0 };
        let (letters, widths) = (font.charmap(), font.glyph_metrics(Size::new(size), LocationRef::default()));
        text.chars().filter_map(|ch| widths.advance_width(letters.map(ch)?)).sum()
    }

    /// Letters `text` with its baseline beginning at `at`, `size` high, all in pixels. A text wider than `room` ends in "…".
    fn write(&self, on: &mut Pixmap, text: &str, at: [f32; 2], size: f32, room: f32, color: [u8; 3]) {
        let Some(font) = self.0.as_deref().and_then(|bytes| FontRef::new(bytes).ok()) else { return };
        let (letters, outlines) = (font.charmap(), font.outline_glyphs());
        let (size, place) = (Size::new(size), LocationRef::default());
        let widths = font.glyph_metrics(size, place);
        let wide = |ch: char| letters.map(ch).and_then(|id| widths.advance_width(id)).unwrap_or(0.0);
        let mut text: Vec<char> = text.chars().collect();
        if text.iter().map(|ch| wide(*ch)).sum::<f32>() > room {
            while text.pop().is_some() && text.iter().map(|ch| wide(*ch)).sum::<f32>() + wide('…') > room {}
            text.push('…');
        }
        let mut path = PathBuilder::new();
        // The first letter itself begins at the place, not the narrow room a font leaves before it.
        let before = text.first().and_then(|ch| widths.bounds(letters.map(*ch)?)).map_or(0.0, |ink| ink.x_min);
        let mut x = at[0] - before;
        for ch in text {
            if let Some(glyph) = letters.map(ch).and_then(|id| outlines.get(id)) {
                // (a letter that cannot be drawn leaves its room empty)
                let _ = glyph.draw(DrawSettings::unhinted(size, place), &mut Pen { path: &mut path, at: [x, at[1].round()] });
            }
            x += wide(ch);
        }
        if let Some(path) = path.finish() {
            on.fill_path(&path, &paint(color), FillRule::Winding, Transform::identity(), None);
        }
    }
}

/// The start screen at the size it has on this screen, ready to be drawn again and again with other words.
pub struct Card {
    /// The picture with the words that stay.
    ground: Pixmap,
    plain: Font,
    bold: Font,
    /// Pixels for each point.
    scale: f32,
}

impl Card {
    /// None when there is no room for a picture of that size.
    pub fn new(version: &str, scale: f32) -> Option<Card> {
        let large = Pixmap::decode_png(PICTURE).ok()?;
        let [width, height] = SIZE.map(|side| (side as f32 * scale).round() as u32);
        let mut ground = Pixmap::new(width, height)?;
        let reduced = Transform::from_scale(width as f32 / large.width() as f32, height as f32 / large.height() as f32);
        ground.draw_pixmap(0, 0, large.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() }, reduced, None);
        let mut card = Card { ground, plain: Font::of_windows("segoeui.ttf"), bold: Font::of_windows("seguisb.ttf"), scale };
        let mut write = |font: &Font, text: &str, x: f32, y: f32, size: f32, color| font.write(&mut card.ground, text, [x * scale, y * scale], size * scale, f32::MAX, color);
        write(&card.bold, "Dimension", LEFT + 66.0, 139.0, 35.0, INK);
        write(&card.plain, &format!("Version {version}"), LEFT, 389.0, 12.0, SOFT);
        let licence = "Apache 2.0";
        write(&card.plain, licence, RIGHT - card.plain.width(licence, 12.0), 389.0, 12.0, SOFT);
        Some(card)
    }

    pub fn paint(&self, view: &View) -> Pixmap {
        let (mut picture, k) = (self.ground.clone(), self.scale);
        let mut write = |font: &Font, text: &str, x: f32, y: f32, size: f32, color| font.write(&mut picture, text, [x * k, y * k], size * k, (RIGHT - x) * k, color);
        let (plain, bold) = (&self.plain, &self.bold);
        match &view.page {
            Page::Progress | Page::Install { .. } => write(plain, "Dimensioned drawings from STEP parts", LEFT, 211.0, 15.0, SOFT),
            Page::Open => write(bold, "Dimension is still open", LEFT, 213.0, 17.0, INK),
            Page::Remove { .. } => write(bold, "Remove Dimension?", LEFT, 213.0, 17.0, INK),
            Page::Removed { .. } => write(bold, "Dimension has been removed", LEFT, 213.0, 17.0, INK),
            Page::Connect { now, .. } => write(bold, told(*now).as_deref().unwrap_or("Connect an AI assistant?"), LEFT, 205.0, 17.0, INK),
            Page::NotConnected { .. } => write(bold, "Not connected", LEFT, 213.0, 17.0, INK),
        }
        match &view.page {
            Page::Progress => write(plain, &view.status, LEFT, 330.0, 14.0, INK),
            Page::Install { folder, open } => {
                write(plain, "Install in", LEFT, 254.0, 12.0, SOFT);
                write(plain, folder, LEFT, 275.0, 14.0, INK);
                if *open {
                    write(plain, "Save your drawings: Dimension will be closed.", LEFT, 299.0, 12.0, SOFT);
                }
            }
            Page::Open => {
                write(plain, "It may be asking whether to save a drawing.", LEFT, 242.0, 13.0, SOFT);
                write(plain, "Close it, then try again.", LEFT, 260.0, 13.0, SOFT);
            }
            Page::Remove { own, standards, projects } => {
                let parts = view.page.parts();
                if parts.len() == 2 {
                    write(plain, "This removes the program and its settings.", LEFT, 241.0, 13.0, SOFT);
                }
                for (part, [left, top, ..], label) in parts {
                    let (said, keep) = match part {
                        Part::Standards => (several(own.standards, "document"), *standards),
                        Part::Projects => (several(own.projects, "file"), *projects),
                        _ => continue,
                    };
                    write(plain, label, left + 28.0, top + 16.0, 14.0, INK);
                    write(plain, if keep { &said } else { "To the Recycle Bin" }, left + 28.0, top + 33.0, 12.0, SOFT);
                }
            }
            Page::Removed { standards, projects, link_stays, files_stay } => {
                let mut y = 242.0;
                let mut say = |lines: &[&str]| {
                    for line in lines {
                        write(plain, line, LEFT, y, 13.0, SOFT);
                        y += 18.0;
                    }
                    y += 4.0;
                };
                if *files_stay {
                    say(&["Some of your files could not be moved. They", "are still in Documents\\Dimension."]);
                } else if *standards || *projects {
                    let what = if !*projects { "standards" } else if !*standards { "project files" } else { "standards and project files" };
                    say(&[&format!("Your {what} are still in"), "Documents\\Dimension."]);
                }
                if *link_stays {
                    say(&["An AI assistant still has Dimension in its", "settings. Please remove the entry there."]);
                }
            }
            Page::Connect { found, now, .. } => {
                if found.count_ones() as usize <= 2 * ROWS {
                    let line = match now.count_ones() {
                        0 => "It can then make drawings. Restart it afterwards.",
                        1 => "Keep it, or choose another in its place.",
                        _ => "Choose the one to keep: it is one at a time.",
                    };
                    write(plain, line, LEFT, 225.0, 12.0, SOFT);
                }
                for (part, [left, top, ..], label) in view.page.parts() {
                    if let Part::Choice(_) = part {
                        write(plain, label, left + 26.0, top + 16.0, 14.0, INK);
                    }
                }
            }
            Page::NotConnected { these } => {
                let names: Vec<&str> = of_bits(*these).map(Assistant::name).collect();
                for (n, line) in [&names.join(", "), "To try again, open Dimension and choose", "Help > Connect an AI assistant."].into_iter().enumerate() {
                    write(plain, line, LEFT, 242.0 + 18.0 * n as f32, 13.0, SOFT);
                }
            }
        }
        if view.page == Page::Progress {
            self.bar(&mut picture, view.share);
        }
        if let Page::Connect { chosen: 0, .. } = view.page {
            // Nothing to connect yet.
            self.part(&mut picture, view, Part::Yes, YES, "Connect");
        }
        for (part, place, label) in view.page.parts() {
            self.part(&mut picture, view, part, place, label);
        }
        picture
    }

    fn bar(&self, picture: &mut Pixmap, share: f32) {
        let k = self.scale;
        // On whole pixels above and below, so the bar is sharp.
        let (top, high) = ((343.0 * k).round(), (4.0 * k).round().max(2.0));
        for (to, color) in [(RIGHT, TRACK), (LEFT + (RIGHT - LEFT) * share.clamp(0.0, 1.0), BLUE)] {
            if let Some(bar) = Rect::from_xywh(LEFT * k, top, (to - LEFT) * k, high) {
                picture.fill_path(&PathBuilder::from_rect(bar), &paint(color), FillRule::Winding, Transform::identity(), None);
            }
        }
    }

    fn part(&self, picture: &mut Pixmap, view: &View, part: Part, place: [f32; 4], label: &str) {
        let k = self.scale;
        let (hot, down) = (view.hot == Some(part), view.hot == Some(part) && view.pressed);
        let grown = Transform::from_scale(k, k);
        let shape = |picture: &mut Pixmap, place: [f32; 4], radius: f32, inside: Option<[u8; 3]>, edge: Option<([u8; 3], f32)>| {
            let Some(path) = rounded(place, radius).finish() else { return };
            if let Some(color) = inside {
                picture.fill_path(&path, &paint(color), FillRule::Winding, grown, None);
            }
            if let Some((color, width)) = edge {
                picture.stroke_path(&path, &paint(color), &Stroke { width, ..Stroke::default() }, grown, None);
            }
        };
        let [l, t, r, b] = place;
        if view.focus == Some(part) {
            shape(picture, [l - 3.5, t - 3.5, r + 3.5, b + 3.5], 8.0, None, Some((INK, 1.5)));
        }
        let centred = |picture: &mut Pixmap, font: &Font, color| {
            let wide = font.width(label, 14.0);
            font.write(picture, label, [((l + r - wide) / 2.0) * k, (b - 12.0) * k], 14.0 * k, f32::MAX, color);
        };
        match part {
            Part::Yes => {
                let idle = matches!(view.page, Page::Connect { chosen: 0, .. });
                let color = if idle { [160, 182, 208] } else if down { [0, 72, 141] } else if hot { [0, 83, 161] } else { BLUE };
                shape(picture, place, 5.0, Some(color), None);
                centred(picture, &self.bold, WHITE);
            }
            Part::No => {
                let inside = if down { [226, 230, 236] } else if hot { [240, 243, 247] } else { WHITE };
                shape(picture, [l + 0.5, t + 0.5, r - 0.5, b - 0.5], 5.0, Some(inside), Some(([190, 197, 208], 1.0)));
                centred(picture, &self.plain, INK);
            }
            Part::Change => {
                let color = if hot { [0, 72, 141] } else { BLUE };
                self.plain.write(picture, label, [(r - self.plain.width(label, 12.0)) * k, 254.0 * k], 12.0 * k, f32::MAX, color);
            }
            Part::Choice(bit) => {
                let on = matches!(view.page, Page::Connect { chosen, .. } if chosen == bit);
                let (inside, edge) = if on { (BLUE, BLUE) } else { (WHITE, if hot { BLUE } else { [130, 140, 156] }) };
                shape(picture, [l + 0.5, t + 2.5, l + 17.5, t + 19.5], 8.5, Some(inside), Some((edge, 1.0)));
                if on {
                    shape(picture, [l + 5.5, t + 7.5, l + 12.5, t + 14.5], 3.5, Some(WHITE), None);
                }
            }
            Part::Standards | Part::Projects => {
                let ticked = match view.page {
                    Page::Remove { standards, .. } if part == Part::Standards => standards,
                    Page::Remove { projects, .. } => projects,
                    _ => false,
                };
                let (inside, edge) = if ticked { (BLUE, BLUE) } else { (WHITE, if hot { BLUE } else { [130, 140, 156] }) };
                shape(picture, [l + 0.5, t + 2.5, l + 17.5, t + 19.5], 3.5, Some(inside), Some((edge, 1.0)));
                let mut tick = PathBuilder::new();
                tick.move_to(l + 4.8, t + 11.2);
                tick.line_to(l + 7.8, t + 14.2);
                tick.line_to(l + 13.4, t + 7.8);
                if let Some(tick) = tick.finish().filter(|_| ticked) {
                    picture.stroke_path(&tick, &paint(WHITE), &Stroke { width: 1.8, ..Stroke::default() }, grown, None);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use dimension_connect::LOCAL_AGENT;

    use super::*;

    fn pages() -> Vec<Page> {
        let removed = |standards, projects, link_stays, files_stay| Page::Removed { standards, projects, link_stays, files_stay };
        let own = Own { standards: 13, projects: 1204 };
        let remove = |own, keep| Page::Remove { own, standards: keep, projects: keep };
        vec![
            Page::Progress,
            Page::Install { folder: "C:\\Program Files\\Dimension".into(), open: false },
            Page::Install { folder: "D:\\A folder with a name\\that is much too long\\to stand on this card\\Dimension".into(), open: true },
            Page::Open,
            remove(Own::default(), true),
            remove(own, true),
            remove(own, false),
            remove(Own { standards: 1, ..Own::default() }, true),
            remove(Own { projects: 1, ..Own::default() }, true),
            removed(true, true, false, false),
            removed(true, false, false, false),
            removed(false, false, true, true),
            Page::Connect { found: LOCAL_AGENT, chosen: 0, now: 0 },
            Page::Connect { found: 0b111, chosen: 0b100, now: 0 },
            Page::Connect { found: 0b1111 | LOCAL_AGENT, chosen: LOCAL_AGENT, now: 0b10 },
            Page::Connect { found: 0b11 | LOCAL_AGENT, chosen: 0b10, now: 0b10 },
            Page::Connect { found: 0xff, chosen: 1, now: 0b11 },
            Page::NotConnected { these: 0b10 },
        ]
    }

    #[test]
    fn the_picture_has_the_size_it_is_kept_in() {
        let picture = Pixmap::decode_png(PICTURE).unwrap();
        assert_eq!([picture.width(), picture.height()], SIZE.map(|side| side * KEPT));
    }

    #[test]
    fn the_bar_grows_with_the_progress() {
        for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
            let card = Card::new("1.2.3", scale).unwrap();
            let blue = |share| {
                let picture = card.paint(&View { share, ..View::new(Page::Progress, "Starting") });
                (0..(390.0 * scale) as u32).filter(|x| picture.pixel(*x, (345.0 * scale) as u32).is_some_and(|p| [p.red(), p.green(), p.blue()] == BLUE)).count() as f32
            };
            assert_eq!(blue(0.0), 0.0);
            assert!((blue(0.5) - 140.0 * scale).abs() < 3.0 && (blue(1.0) - 280.0 * scale).abs() < 3.0);
        }
    }

    #[test]
    fn all_words_have_room_between_the_left_edge_and_the_end_of_the_bar() {
        let card = Card::new("1.2.3", 1.0).unwrap();
        for page in pages() {
            let picture = card.paint(&View::new(page.clone(), "Opening a drawing with a name that is much too long to stand on this card in one line.dsd"));
            for x in (45..LEFT as u32 - 1).chain(RIGHT as u32 + 1..395) {
                assert!((180..410).all(|y| picture.pixel(x, y) == card.ground.pixel(x, y)), "{page:?} at {x}");
            }
        }
    }

    #[test]
    fn no_line_of_the_pages_is_cut_short() {
        let card = Card::new("1.2.3", 1.0).unwrap();
        let bold = ["Dimension is still open", "Remove Dimension?", "Dimension has been removed"];
        assert!(bold.iter().all(|line| card.bold.width(line, 17.0) <= RIGHT - LEFT));
        let small = [
            "It may be asking whether to save a drawing.",
            "This removes the program and its settings.",
            "Some of your files could not be moved. They",
            "Your standards and project files are still in",
            "An AI assistant still has Dimension in its",
            "settings. Please remove the entry there.",
            "To try again, open Dimension and choose",
            "Help > Connect an AI assistant.",
        ];
        for line in small {
            assert!(card.plain.width(line, 13.0) <= RIGHT - LEFT, "{line}");
        }
        for (_, name) in choices(0xff, true) {
            assert!(card.plain.width(name, 14.0) <= HALF - 20.0, "{name}");
        }
        for title in dimension_connect::ALL.iter().filter_map(|one| told(one.bit())).chain(["Connect an AI assistant?".into(), "2 assistants are connected".into()]) {
            assert!(card.bold.width(&title, 17.0) <= RIGHT - LEFT, "{title}");
        }
        for line in ["It can then make drawings. Restart it afterwards.", "Keep it, or choose another in its place.", "Choose the one to keep: it is one at a time."] {
            assert!(card.plain.width(line, 12.0) <= RIGHT - LEFT, "{line}");
        }
        assert!(card.plain.width("Save your drawings: Dimension will be closed.", 12.0) <= RIGHT - LEFT);
    }

    #[test]
    fn a_press_finds_the_part_under_it() {
        let page = Page::Remove { own: Own { standards: 13, projects: 1 }, standards: true, projects: true };
        assert_eq!(page.at(100.0, 330.0), Some(Part::Yes));
        assert_eq!(page.at(300.0, 330.0), Some(Part::No));
        assert_eq!(page.at(100.0, 240.0), Some(Part::Standards));
        assert_eq!(page.at(100.0, 280.0), Some(Part::Projects));
        assert_eq!(page.at(100.0, 200.0), None);
        let page = Page::Connect { found: 0b11, chosen: 0, now: 0 };
        assert_eq!([page.at(100.0, 330.0), page.at(300.0, 330.0), page.at(90.0, 280.0)], [None, Some(Part::No), Some(Part::Choice(Assistant::ClaudeDesktop.bit()))]);
        for page in pages() {
            for (part, [l, t, r, b], _) in page.parts() {
                assert_eq!(page.at((l + r) / 2.0, (t + b) / 2.0), Some(part));
            }
        }
    }
}
