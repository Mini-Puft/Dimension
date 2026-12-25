//! Draws the icon of the program: a part with a dimension across it. Writes packaging/dimension.ico and the picture the
//! program shows, data/icon.png.

use std::io::Cursor;
use std::path::Path;

use image::imageops::{FilterType, resize};
use image::{ImageFormat, RgbaImage};
use tiny_skia::{Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, Shader, SpreadMode, Stroke, Transform};

use crate::Done;

/// It is drawn large, then reduced, so edges come out smooth.
const SIZE: u32 = 1024;
const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

/// A rectangle with round corners, by its left, top, right and bottom.
pub fn rounded([l, t, r, b]: [f32; 4], radius: f32) -> PathBuilder {
    // How far the handles of a quarter circle reach.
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

pub fn draw() -> Option<Pixmap> {
    let size = SIZE as f32;
    let mut picture = Pixmap::new(SIZE, SIZE)?;
    let fill = |picture: &mut Pixmap, path: PathBuilder, paint: &Paint| {
        picture.fill_path(&path.finish()?, paint, FillRule::Winding, Transform::identity(), None);
        Some(())
    };
    let line = |picture: &mut Pixmap, path: PathBuilder, paint: &Paint, width: f32| {
        picture.stroke_path(&path.finish()?, paint, &Stroke { width, ..Stroke::default() }, Transform::identity(), None);
        Some(())
    };
    let color = |r, g, b| Paint { shader: Shader::SolidColor(Color::from_rgba8(r, g, b, 255)), anti_alias: true, ..Paint::default() };

    // The ground: a rounded square, deep blue shading to a lighter blue at the top.
    let shade = vec![GradientStop::new(0.0, Color::from_rgba8(30, 98, 190, 255)), GradientStop::new(1.0, Color::from_rgba8(16, 48, 110, 255))];
    let shader = LinearGradient::new(Point::from_xy(0.0, 0.0), Point::from_xy(0.0, size), shade, SpreadMode::Pad, Transform::identity())?;
    fill(&mut picture, rounded([40.0, 40.0, size - 40.0, size - 40.0], 200.0), &Paint { shader, anti_alias: true, ..Paint::default() })?;

    // The part: a plate with a hole, drawn as a heavy outline.
    let (white, amber) = (color(255, 255, 255), color(255, 190, 40));
    let (left, right, top, bottom) = (230.0, 794.0, 520.0, 800.0);
    let half = 22.0;
    line(&mut picture, rounded([left + half, top + half, right - half, bottom - half], 14.0), &white, 2.0 * half)?;
    let mut hole = PathBuilder::new();
    hole.push_circle(size / 2.0, (top + bottom) / 2.0, 44.0);
    line(&mut picture, hole, &white, 36.0)?;

    // The dimension: two extension lines, a dimension line and two arrowheads.
    let y = 300.0;
    let (from, to) = (left + half, right - half);
    for x in [from, to] {
        let mut path = PathBuilder::new();
        path.move_to(x, top - 50.0);
        path.line_to(x, y - 70.0);
        line(&mut picture, path, &amber, 26.0)?;
    }
    let mut path = PathBuilder::new();
    path.move_to(from + 88.0, y);
    path.line_to(to - 88.0, y);
    line(&mut picture, path, &amber, 30.0)?;
    for (tip, back) in [(from, from + 150.0), (to, to - 150.0)] {
        let mut head = PathBuilder::new();
        head.move_to(tip, y);
        head.line_to(back, y - 62.0);
        head.line_to(back, y + 62.0);
        head.close();
        fill(&mut picture, head, &amber)?;
    }
    Some(picture)
}

/// The picture at a smaller size, as a PNG file.
pub fn png(large: &RgbaImage, size: u32) -> Done<Vec<u8>> {
    let mut small = resize(large, size, size, FilterType::Lanczos3);
    // The drawing holds its colours already multiplied by how solid they are; a PNG does not.
    for pixel in small.pixels_mut() {
        let solid = u32::from(pixel[3]);
        for i in 0..3 {
            pixel[i] = (u32::from(pixel[i]) * 255 + solid / 2).checked_div(solid).unwrap_or(0).min(255) as u8;
        }
    }
    let mut out = Cursor::new(Vec::new());
    small.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// An icon file of Windows: a list of pictures, each a PNG of its own.
fn ico(pictures: &[(u32, Vec<u8>)]) -> Done<Vec<u8>> {
    let mut out = Vec::new();
    for number in [0, 1, u16::try_from(pictures.len())?] {
        out.extend(number.to_le_bytes());
    }
    let mut at = 6 + 16 * pictures.len();
    for (size, raw) in pictures {
        // 256 is written as 0. After the size: no palette, one plane, 32 bits for each point.
        let side = (size % 256) as u8;
        out.extend([side, side, 0, 0, 1, 0, 32, 0]);
        out.extend(u32::try_from(raw.len())?.to_le_bytes());
        out.extend(u32::try_from(at)?.to_le_bytes());
        at += raw.len();
    }
    for (_, raw) in pictures {
        out.extend(raw);
    }
    Ok(out)
}

fn pictures() -> Done<Vec<(u32, Vec<u8>)>> {
    let large = RgbaImage::from_raw(SIZE, SIZE, draw().ok_or("The icon could not be drawn.")?.take()).ok_or("The icon has the wrong size.")?;
    SIZES.iter().map(|size| Ok((*size, png(&large, *size)?))).collect()
}

pub fn write(root: &Path) -> Done {
    let pictures = pictures()?;
    let (_, largest) = pictures.last().ok_or("The icon has no pictures.")?;
    for (name, raw) in [("data/icon.png", largest), ("packaging/dimension.ico", &ico(&pictures)?)] {
        std::fs::write(root.join(name), raw)?;
        println!("wrote {name}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_holds_every_size() {
        let raw = ico(&pictures().unwrap()).unwrap();
        assert_eq!(raw[..6], [0, 0, 1, 0, 7, 0]);
        for (i, size) in SIZES.iter().enumerate() {
            let entry = &raw[6 + 16 * i..][..16];
            let number = |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().unwrap()) as usize;
            let picture = image::load_from_memory(&raw[number(12)..][..number(8)]).unwrap().to_rgba8();
            assert_eq!((picture.width(), u32::from(entry[0])), (*size, size % 256));
            // Clear in the corner, but for a trace from the reduction; blue below the plate.
            assert!(picture.get_pixel(0, 0)[3] < 8);
            let ground = picture.get_pixel(size / 2, size * 7 / 8);
            assert!(ground[3] > 247 && ground[2] > 90 && ground[0] < 40, "{size}: {ground:?}");
        }
    }
}
