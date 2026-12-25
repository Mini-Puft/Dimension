//! Draws the picture of the start screen: a light card that a sample part, shaded by Dimension's own views and with its
//! sizes round it, stands out of. Everything outside the card, the part and their shadows is clear. Writes
//! crates/splash/splash.png; the words on it are lettered when it is shown. Also writes packaging/installer-small.png,
//! the icon for the pages of the installer.

use std::path::Path;

use dimension_geom::body::{Body, FaceKind};
use dimension_geom::geom2d::Pt;
use dimension_geom::model::{LoadOptions, load_model};
use dimension_geom::project::{ViewGeom, make_camera, tessellate};
use dimension_geom::vec::{Vec3, add, cross, dot, mul, sub, unit};
use dimension_sheet::DataFolder;
use dimension_sheet::font::{Face, Fonts, Lettering, stroke_width};
use dimension_splash::{CARD, KEPT, SIZE};
use image::imageops::{FilterType, resize};
use image::{Rgba, RgbaImage};
use tiny_skia::{Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, PathBuilder, Pixmap, PixmapPaint, Point, Shader, SpreadMode, Stroke, Transform};

use crate::Done;
use crate::icon::{self, rounded};

const MODEL: &str = "examples/catalogue/01 Bearing pedestal/Bearing pedestal.step";
/// The picture is drawn this many times larger than it is kept, then reduced, so edges come out smooth.
const FINE: u32 = 3;

const INK: [u8; 3] = [24, 34, 56];
const BLUE: [u8; 3] = [0, 95, 184];

fn paint([r, g, b]: [u8; 3]) -> Paint<'static> {
    Paint { shader: Shader::SolidColor(Color::from_rgba8(r, g, b, 255)), anti_alias: true, ..Paint::default() }
}

/// What stands out of the card, and the sizes round it.
struct Subject {
    /// Where the viewer stands.
    eye: Vec3,
    /// Of the middle of the part, in the picture.
    middle: [f64; 2],
    /// Points of the picture for each millimetre.
    scale: f64,
    sizes: Vec<Size>,
}

/// A dimension between two points of the part, in its box: 0 is the low side, 1 the high side.
struct Size {
    from: Vec3,
    to: Vec3,
    /// Which way the dimension line stands off, and how far in mm.
    off: Vec3,
    by: f64,
    text: &'static str,
}

/// Draws on a picture in points of the screen.
struct Board {
    picture: Pixmap,
    k: f32,
}

impl Board {
    fn new() -> Option<Board> {
        let k = KEPT * FINE;
        Some(Board { picture: Pixmap::new(SIZE[0] * k, SIZE[1] * k)?, k: k as f32 })
    }

    fn grown(&self) -> Transform {
        Transform::from_scale(self.k, self.k)
    }

    fn path(points: &[Pt], close: bool) -> PathBuilder {
        let mut path = PathBuilder::new();
        for (n, p) in points.iter().enumerate() {
            if n == 0 { path.move_to(p[0] as f32, p[1] as f32) } else { path.line_to(p[0] as f32, p[1] as f32) }
        }
        if close {
            path.close();
        }
        path
    }

    fn fill(&mut self, path: PathBuilder, paint: &Paint) {
        if let Some(path) = path.finish() {
            self.picture.fill_path(&path, paint, FillRule::Winding, self.grown(), None);
        }
    }

    fn line(&mut self, points: &[Pt], color: [u8; 3], width: f32) {
        if let Some(path) = Self::path(points, false).finish() {
            let stroke = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
            self.picture.stroke_path(&path, &paint(color), &stroke, self.grown(), None);
        }
    }

    /// At the size that is kept.
    fn kept(&self) -> Done<RgbaImage> {
        let large = RgbaImage::from_raw(self.picture.width(), self.picture.height(), self.picture.data().to_vec()).ok_or("the picture has no size")?;
        Ok(resize(&large, large.width() / FINE, large.height() / FINE, FilterType::Triangle))
    }
}

/// The grey of a shaded face as a light, slightly blue metal.
fn metal(tone: f64) -> [u8; 3] {
    let t = ((tone - 110.0) / 135.0).clamp(0.0, 1.0);
    [(66.0, 246.0), (80.0, 249.0), (106.0, 253.0)].map(|(dark, light): (f64, f64)| (dark + (light - dark) * t).round() as u8)
}

/// Which way a triangle of the mesh faces: the same everywhere, or on a round face away from its axis.
enum Facing {
    Flat(Vec3),
    Round { origin: Vec3, axis: Vec3, sign: f64 },
}

impl Facing {
    fn of(t: &[Vec3; 3], body: &Body) -> Facing {
        let normal = unit(cross(sub(t[1], t[0]), sub(t[2], t[0])));
        for face in body.faces.values() {
            let (FaceKind::Cylinder, Some(origin), Some(axis), Some(radius)) = (face.kind, face.origin, face.axis, face.radius) else { continue };
            let away = |p: Vec3| sub(sub(p, origin), mul(axis, dot(sub(p, origin), axis)));
            let on_it = t.iter().all(|p| (dot(away(*p), away(*p)).sqrt() - radius).abs() < 1e-3);
            let middle = dot(unit(away(mul(add(add(t[0], t[1]), t[2]), 1.0 / 3.0))), normal);
            if on_it && middle.abs() > 0.9 {
                return Facing::Round { origin, axis, sign: middle.signum() };
            }
        }
        Facing::Flat(normal)
    }

    fn at(&self, p: Vec3) -> Vec3 {
        match *self {
            Facing::Flat(normal) => normal,
            Facing::Round { origin, axis, sign } => {
                let from = sub(p, origin);
                mul(unit(sub(from, mul(axis, dot(from, axis)))), sign)
            }
        }
    }
}

/// Every pixel gets the grey of the very point of the part it shows. A shaded view of a drawing goes by strips of one grey,
/// which would be seen here.
fn draw_part(board: &mut Board, body: &Body, view: &ViewGeom, at: &impl Fn(Pt) -> Pt) {
    let camera = &view.camera;
    let light = unit(add(add(mul(camera.right, -0.35), mul(camera.up, 0.75)), mul(camera.eye, 0.55)));
    let (wide, high) = (board.picture.width() as usize, board.picture.height() as usize);
    let mut near = vec![f64::NEG_INFINITY; wide * high];
    for t in tessellate(body) {
        let facing = Facing::of(t, body);
        let [a, b, c] = t.map(|p| at(view.project(p)).map(|v| v * f64::from(board.k)));
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-9 {
            continue;
        }
        let span = |k: usize, limit: usize| {
            let (low, top) = (a[k].min(b[k]).min(c[k]), a[k].max(b[k]).max(c[k]));
            low.floor().max(0.0) as usize..(top.ceil().max(0.0) as usize).min(limit)
        };
        for y in span(1, high) {
            for x in span(0, wide) {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let v = ((px - a[0]) * (c[1] - a[1]) - (py - a[1]) * (c[0] - a[0])) / area;
                let w = ((b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0])) / area;
                if v < -1e-6 || w < -1e-6 || v + w > 1.0 + 1e-6 {
                    continue;
                }
                let point = add(mul(t[0], 1.0 - v - w), add(mul(t[1], v), mul(t[2], w)));
                let depth = dot(point, camera.eye);
                if depth <= near[y * wide + x] {
                    continue;
                }
                near[y * wide + x] = depth;
                // The light reaches a little round the part, so it fades into the shadow without an edge.
                let lit = ((dot(facing.at(point), light) + 0.4) / 1.4).max(0.0).powf(1.7);
                let [r, g, b] = metal(114.0 + 131.0 * lit);
                board.picture.data_mut()[(y * wide + x) * 4..][..4].copy_from_slice(&[r, g, b, 255]);
            }
        }
    }
    for line in &view.visible {
        board.line(&line.iter().map(|p| at(*p)).collect::<Vec<_>>(), INK, 1.1);
    }
}

fn draw_size(board: &mut Board, view: &ViewGeom, at: &impl Fn(Pt) -> Pt, lettering: &Lettering, corner: &impl Fn(Vec3) -> Vec3, size: &Size) {
    const HIGH: f64 = 8.0;
    const HEAD: f64 = 7.5;
    let place = |p: Vec3| at(view.project(p));
    let off = unit(size.off);
    let (a, b) = (corner(size.from), corner(size.to));
    let (c, d) = (add(a, mul(off, size.by)), add(b, mul(off, size.by)));
    for (from, to) in [(a, c), (b, d)] {
        board.line(&[place(add(from, mul(off, 2.0))), place(add(to, mul(off, 3.0)))], BLUE, 1.2);
    }
    // The text lies in the plane of the dimension and reads from the left, upright.
    let (camera, mut along) = (&view.camera, unit(sub(b, a)));
    if dot(along, camera.right) < 0.0 {
        along = mul(along, -1.0);
    }
    let normal = cross(along, off);
    let mut up = unit(cross(normal, along));
    if dot(cross(along, up), camera.eye) < 0.0 {
        up = mul(up, -1.0);
    }
    let shapes = lettering.text_shapes(size.text, HIGH);
    let (middle, wide) = (mul(add(c, d), 0.5), shapes.width);
    let on = |p: Pt| place(add(middle, add(mul(along, p[0] - wide / 2.0), mul(up, p[1] - HIGH / 2.0))));
    let way = unit(sub(d, c));
    let gap = wide / 2.0 + 0.45 * HIGH;
    board.line(&[place(c), place(sub(middle, mul(way, gap)))], BLUE, 1.2);
    board.line(&[place(add(middle, mul(way, gap))), place(d)], BLUE, 1.2);
    for (tip, back) in [(c, way), (d, mul(way, -1.0))] {
        let end = add(tip, mul(back, HEAD));
        let side = mul(up, HEAD / 6.0);
        board.fill(Board::path(&[place(tip), place(add(end, side)), place(sub(end, side))], true), &paint(BLUE));
    }
    for glyph in shapes.fills {
        let mut path = PathBuilder::new();
        for contour in glyph {
            if let Some(one) = Board::path(&contour.iter().map(|p| on(*p)).collect::<Vec<_>>(), true).finish() {
                path.push_path(&one);
            }
        }
        board.fill(path, &paint(BLUE));
    }
    let width = stroke_width(HIGH) as f32;
    for line in shapes.strokes {
        board.line(&line.iter().map(|p| on(*p)).collect::<Vec<_>>(), BLUE, width);
    }
}

fn tint() -> Vec<GradientStop> {
    vec![GradientStop::new(0.0, Color::from_rgba8(233, 241, 251, 255)), GradientStop::new(1.0, Color::from_rgba8(206, 223, 243, 255))]
}

/// The icon by its left top corner, and a line as wide as the icon under it in its second colour.
fn draw_mark(board: &mut Board, [x, y]: [f32; 2], size: f32) -> Option<()> {
    let icon = icon::draw()?;
    // The icon has a clear edge of a twenty-fifth of its size.
    let edge = size / 25.0;
    let small = Transform::from_scale(size / icon.width() as f32, size / icon.height() as f32).post_translate(x - edge, y - edge).post_concat(board.grown());
    board.picture.draw_pixmap(0, 0, icon.as_ref(), &PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..PixmapPaint::default() }, small, None);
    let (left, top, right) = (f64::from(x), f64::from(y + 1.4 * size), f64::from(x + size - 2.0 * edge));
    board.fill(Board::path(&[[left, top], [right, top], [right, top + 3.0], [left, top + 3.0]], true), &paint([255, 190, 40]));
    Some(())
}

fn draw_card(board: &mut Board) -> Option<()> {
    let [left, top, right, bottom] = CARD;
    board.fill(rounded(CARD, 10.0), &paint([251, 251, 249]));
    // The side the part stands on is tinted with the blue of the icon.
    let split = left + 0.53 * (right - left);
    let shader = LinearGradient::new(Point::from_xy(split, top), Point::from_xy(right, bottom), tint(), SpreadMode::Pad, Transform::identity())?;
    let mut mask = tiny_skia::Mask::new(board.picture.width(), board.picture.height())?;
    mask.fill_path(&rounded(CARD, 10.0).finish()?, FillRule::Winding, true, board.grown());
    let half = PathBuilder::from_rect(tiny_skia::Rect::from_ltrb(split, top, right, bottom)?);
    board.picture.fill_path(&half, &Paint { shader, anti_alias: true, ..Paint::default() }, FillRule::Winding, board.grown(), Some(&mask));
    draw_mark(board, [left + 40.0, top + 40.0], 52.0)?;
    let edge = Stroke { width: 0.8, ..Stroke::default() };
    board.picture.stroke_path(&rounded(CARD, 10.0).finish()?, &paint([205, 211, 220]), &edge, board.grown(), None);
    Some(())
}

/// The shadow something throws: its shape, softened, moved down and coloured.
fn shadow(of: &RgbaImage, down: u32, soft: i64, strength: f32) -> RgbaImage {
    let (w, h) = (i64::from(of.width()), i64::from(of.height()));
    let mut solid: Vec<f32> = of.pixels().map(|p| f32::from(p[3]) / 255.0).collect();
    // Three times an even mean is as good as a bell curve.
    for _ in 0..3 {
        for (count, length, step, next) in [(h, w, 1, w), (w, h, w, 1)] {
            for row in 0..count {
                let at = |i: i64| (row * next + i * step) as usize;
                let line: Vec<f32> = (0..length).map(|i| solid[at(i)]).collect();
                let get = |i: i64| if (0..length).contains(&i) { line[i as usize] } else { 0.0 };
                let mut sum: f32 = (-soft..=soft).map(get).sum();
                for i in 0..length {
                    solid[at(i)] = sum / (2 * soft + 1) as f32;
                    sum += get(i + soft + 1) - get(i - soft);
                }
            }
        }
    }
    RgbaImage::from_fn(of.width(), of.height(), |x, y| {
        let a = if y >= down { solid[((y - down) * of.width() + x) as usize] * strength } else { 0.0 };
        // (colours are kept multiplied by how solid they are)
        Rgba([20.0, 35.0, 63.0, 255.0].map(|c: f32| (c * a).round() as u8))
    })
}

fn put(on: &mut Pixmap, layer: &RgbaImage) -> Option<()> {
    let layer = tiny_skia::PixmapRef::from_bytes(layer.as_raw(), layer.width(), layer.height())?;
    on.draw_pixmap(0, 0, layer, &PixmapPaint::default(), Transform::identity(), None);
    Some(())
}

/// The bearing pedestal of the examples.
fn pedestal() -> Subject {
    Subject {
        eye: [0.85, -1.0, 0.72],
        middle: [678.0, 232.0],
        scale: 2.55,
        sizes: vec![
            Size { from: [0.0, 0.0, 0.0], to: [1.0, 0.0, 0.0], off: [0.0, -1.0, 0.0], by: 22.0, text: "160" },
            Size { from: [1.0, 0.0, 0.0], to: [1.0, 1.0, 0.0], off: [1.0, 0.0, 0.0], by: 20.0, text: "60" },
        ],
    }
}

pub fn write(root: &Path) -> Done {
    let subject = pedestal();
    let model = load_model(&root.join(MODEL), LoadOptions::default()).map_err(|e| e.to_string())?;
    let view = model.view(make_camera(subject.eye, [0.0, 0.0, 1.0]), false, None, &[]).map_err(|e| e.to_string())?;
    let bounds = model.bbox();
    let corner = |p: Vec3| -> Vec3 { [0, 1, 2].map(|k| bounds[k] + p[k] * (bounds[k + 3] - bounds[k])) };
    let origin = view.project(corner([0.5; 3]));
    let at = |p: Pt| [subject.middle[0] + (p[0] - origin[0]) * subject.scale, subject.middle[1] - (p[1] - origin[1]) * subject.scale];

    let mut part = Board::new().ok_or("no room for the picture")?;
    draw_part(&mut part, &model.body, &view, &at);
    let mut sizes = Board::new().ok_or("no room for the picture")?;
    let data = DataFolder::at(root.join("data")).map_err(|e| e.to_string())?;
    let lettering = Fonts::load(&data).map_err(|e| e.to_string())?.lettering(Face::Gothic);
    subject.sizes.iter().for_each(|size| draw_size(&mut sizes, &view, &at, &lettering, &corner, size));
    let mut card = Board::new().ok_or("no room for the picture")?;
    draw_card(&mut card).ok_or("the card cannot be drawn")?;

    let (card, part, sizes) = (card.kept()?, part.kept()?, sizes.kept()?);
    let mut whole = Pixmap::new(SIZE[0] * KEPT, SIZE[1] * KEPT).ok_or("the picture has no size")?;
    for layer in [&shadow(&card, 20, 16, 0.30), &shadow(&card, 3, 3, 0.16), &card, &shadow(&part, 26, 15, 0.38), &part, &sizes] {
        put(&mut whole, layer).ok_or("a layer has no size")?;
    }
    let out = root.join("rust/crates/splash/splash.png");
    std::fs::write(&out, whole.encode_png()?)?;
    println!("wrote {}", out.display());

    // The icon in the corner of the installer.
    let icon = icon::draw().ok_or("the icon has no size")?;
    let icon = RgbaImage::from_raw(icon.width(), icon.height(), icon.data().to_vec()).ok_or("the icon has no size")?;
    std::fs::write(root.join("packaging/installer-small.png"), icon::png(&icon, 110)?)?;
    Ok(())
}
