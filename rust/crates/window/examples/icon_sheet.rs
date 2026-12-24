//! Writes one picture with every icon, on white and on the tint of a button that is switched on: `icon_sheet OUT.png [pixels per icon]`.

use dimension_window::icons::{ICONS, picture};
use tiny_skia::{Color, Pixmap, PixmapPaint, Transform};

fn main() {
    let mut words = std::env::args().skip(1);
    let out = words.next().expect("the file to write");
    let side: u32 = words.next().map_or(64, |s| s.parse().expect("a number of pixels"));
    let (columns, cell) = (14, side + side / 4);
    let rows = (ICONS.len() as u32).div_ceil(columns);
    let mut sheet = Pixmap::new(columns * cell, 2 * rows * cell).expect("a size");
    sheet.fill(Color::WHITE);
    let [r, g, b] = [222, 236, 250];
    let half = tiny_skia::Rect::from_xywh(0.0, (rows * cell) as f32, (columns * cell) as f32, (rows * cell) as f32).expect("a size");
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(Color::from_rgba8(r, g, b, 255));
    sheet.fill_rect(half, &paint, Transform::identity(), None);
    for (i, (name, _)) in ICONS.iter().enumerate() {
        let (x, y) = (i as u32 % columns * cell + side / 8, i as u32 / columns * cell + side / 8);
        let icon = picture(name, side).expect("in the list");
        for down in [0, rows * cell] {
            sheet.draw_pixmap(x as i32, (y + down) as i32, icon.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        }
    }
    sheet.save_png(out).expect("written");
}
