//! The pad the icons are drawn on: 32 x 32 units, y downward, with a pen and a brush.

use std::f32::consts::FRAC_1_SQRT_2;

use tiny_skia::{Color, FillRule, LineCap, LineJoin, Mask, Paint, Path, Pixmap, Rect, Stroke, StrokeDash, Transform};

pub use tiny_skia::PathBuilder;

/// The canvas every drawing function works on.
pub const SIZE: f32 = 32.0;

type P = (f32, f32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colour {
    /// The part.
    Ink,
    /// The dimension or annotation.
    Blue,
    Red,
    Green,
    Amber,
    /// What lies on top of something else.
    Paper,
    Rgb([u8; 3]),
}

impl Colour {
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::Ink => [40, 44, 52],
            Self::Blue => [0, 102, 204],
            Self::Red => [200, 40, 40],
            Self::Green => [20, 140, 60],
            Self::Amber => [214, 132, 0],
            Self::Paper => [255, 255, 255],
            Self::Rgb(c) => c,
        }
    }
}

#[derive(Clone)]
struct Pen {
    colour: Colour,
    stroke: Stroke,
}

pub enum Template {
    Save,
    List,
    Delete,
}

pub struct Pad {
    pixels: Pixmap,
    scale: f32,
    pen: Option<Pen>,
    /// Colour and opacity.
    brush: Option<(Colour, u8)>,
    clip: Option<Mask>,
}

/// The few letters and figures the pictures need, as strokes in a box 6 high (top at 0, baseline at 6): width and strokes.
/// Drawn as lines so that they look the same on every machine, whatever fonts it has.
fn glyph(c: char) -> (f32, &'static [&'static [P]]) {
    match c {
        'A' => (4.0, &[&[(0.0, 6.0), (2.0, 0.0), (4.0, 6.0)], &[(0.8, 4.0), (3.2, 4.0)]]),
        'R' => (4.0, &[&[(0.0, 6.0), (0.0, 0.0), (2.6, 0.0), (3.8, 0.8), (3.8, 2.2), (2.6, 3.0), (0.0, 3.0)], &[(2.0, 3.0), (4.0, 6.0)]]),
        'X' => (4.0, &[&[(0.0, 0.0), (4.0, 6.0)], &[(4.0, 0.0), (0.0, 6.0)]]),
        'b' => (3.6, &[&[(0.0, 0.0), (0.0, 6.0)], &[(0.0, 3.5), (1.2, 2.5), (2.5, 2.5), (3.6, 3.5), (3.6, 5.0), (2.5, 6.0), (1.2, 6.0), (0.0, 5.0)]]),
        'c' => (3.4, &[&[(3.4, 3.3), (2.4, 2.5), (1.2, 2.5), (0.0, 3.5), (0.0, 5.0), (1.2, 6.0), (2.4, 6.0), (3.4, 5.2)]]),
        '0' => (4.0, &[&[(1.2, 0.0), (2.8, 0.0), (4.0, 1.2), (4.0, 4.8), (2.8, 6.0), (1.2, 6.0), (0.0, 4.8), (0.0, 1.2), (1.2, 0.0)]]),
        '1' => (2.4, &[&[(0.0, 1.6), (1.8, 0.0), (1.8, 6.0)]]),
        '2' => (4.0, &[&[(0.0, 1.3), (1.2, 0.0), (2.8, 0.0), (4.0, 1.2), (4.0, 2.4), (0.0, 6.0), (4.0, 6.0)]]),
        '4' => (4.0, &[&[(3.0, 6.0), (3.0, 0.0), (0.0, 4.2), (4.0, 4.2)]]),
        '5' => (4.0, &[&[(3.8, 0.0), (0.5, 0.0), (0.2, 2.7), (1.4, 2.2), (2.8, 2.2), (4.0, 3.3), (4.0, 4.8), (2.8, 6.0), (1.2, 6.0), (0.0, 5.0)]]),
        '8' => (4.0, &[&[(1.2, 0.0), (2.8, 0.0), (3.7, 0.8), (3.7, 2.0), (2.8, 2.8), (1.2, 2.8), (0.3, 2.0), (0.3, 0.8), (1.2, 0.0)], &[(1.2, 2.8), (0.0, 3.8), (0.0, 5.0), (1.2, 6.0), (2.8, 6.0), (4.0, 5.0), (4.0, 3.8), (2.8, 2.8)]]),
        '3' => (4.0, &[&[(0.0, 0.9), (1.2, 0.0), (2.8, 0.0), (3.8, 0.9), (3.8, 2.0), (2.8, 2.9), (1.6, 2.9)], &[(2.8, 2.9), (4.0, 3.9), (4.0, 5.0), (2.8, 6.0), (1.2, 6.0), (0.0, 5.0)]]),
        '6' => (4.0, &[&[(3.6, 0.6), (2.6, 0.0), (1.4, 0.0), (0.0, 1.4), (0.0, 4.8), (1.2, 6.0), (2.8, 6.0), (4.0, 4.9), (4.0, 3.8), (2.8, 2.8), (1.2, 2.8), (0.0, 3.8)]]),
        '7' => (4.0, &[&[(0.0, 0.0), (4.0, 0.0), (1.5, 6.0)]]),
        'H' => (4.0, &[&[(0.0, 0.0), (0.0, 6.0)], &[(4.0, 0.0), (4.0, 6.0)], &[(0.0, 3.0), (4.0, 3.0)]]),
        'M' => (5.0, &[&[(0.0, 6.0), (0.0, 0.0), (2.5, 3.6), (5.0, 0.0), (5.0, 6.0)]]),
        'P' => (4.0, &[&[(0.0, 6.0), (0.0, 0.0), (2.6, 0.0), (3.8, 0.8), (3.8, 2.4), (2.6, 3.2), (0.0, 3.2)]]),
        'Y' => (4.0, &[&[(0.0, 0.0), (2.0, 3.0), (4.0, 0.0)], &[(2.0, 3.0), (2.0, 6.0)]]),
        ':' => (0.6, &[&[(0.3, 2.2), (0.3, 2.6)], &[(0.3, 5.6), (0.3, 6.0)]]),
        '.' => (0.6, &[&[(0.3, 5.6), (0.3, 6.0)]]),
        '+' => (3.0, &[&[(0.0, 3.0), (3.0, 3.0)], &[(1.5, 1.5), (1.5, 4.5)]]),
        '-' => (3.0, &[&[(0.0, 3.0), (3.0, 3.0)]]),
        '?' => (3.6, &[&[(0.0, 1.2), (1.0, 0.0), (2.6, 0.0), (3.6, 1.0), (3.6, 2.2), (1.8, 3.6), (1.8, 4.4)], &[(1.8, 5.7), (1.8, 6.0)]]),
        '°' => (2.4, &[&[(0.7, 0.0), (1.7, 0.0), (2.4, 0.7), (2.4, 1.7), (1.7, 2.4), (0.7, 2.4), (0.0, 1.7), (0.0, 0.7), (0.7, 0.0)]]),
        _ => panic!("the icons have no letter '{c}'"),
    }
}

/// Sine and cosine of whole degrees.
pub fn turn(degrees: u16) -> (f32, f32) {
    f32::from(degrees).to_radians().sin_cos()
}

/// A rectangle with round corners.
pub fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> PathBuilder {
    // Control points this far from the corner make a quarter circle.
    let k = r * 0.4477;
    let (x1, y1) = (x + w, y + h);
    let mut b = PathBuilder::new();
    b.move_to(x + r, y);
    b.line_to(x1 - r, y);
    b.cubic_to(x1 - k, y, x1, y + k, x1, y + r);
    b.line_to(x1, y1 - r);
    b.cubic_to(x1, y1 - k, x1 - k, y1, x1 - r, y1);
    b.line_to(x + r, y1);
    b.cubic_to(x + k, y1, x, y1 - k, x, y1 - r);
    b.line_to(x, y + r);
    b.cubic_to(x, y + k, x + k, y, x + r, y);
    b.close();
    b
}

fn through(points: &[P], close: bool) -> Option<Path> {
    let mut b = PathBuilder::new();
    for (i, &(x, y)) in points.iter().enumerate() {
        if i == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
    }
    if close {
        b.close();
    }
    b.finish()
}

/// An arc of an ellipse as a fine polyline; degrees counter-clockwise from the right.
fn arc_points([x, y, w, h]: [f32; 4], start: f32, sweep: f32) -> Vec<P> {
    let at = |i: u8| (start + sweep * f32::from(i) / 48.0).to_radians().sin_cos();
    (0..=48).map(at).map(|(s, c)| (x + w / 2.0 * (1.0 + c), y + h / 2.0 * (1.0 - s))).collect()
}

impl Pad {
    /// A clear pad, `side` pixels square.
    pub fn new(side: u32) -> Self {
        let pixels = Pixmap::new(side.max(1), side.max(1)).expect("an icon has a size");
        Self { scale: pixels.width() as f32 / SIZE, pixels, pen: None, brush: None, clip: None }
    }

    pub fn finish(self) -> Pixmap {
        self.pixels
    }

    // ---- pen and brush ----

    fn set_pen(&mut self, colour: Colour, width: f32, line_cap: LineCap, line_join: LineJoin, pattern: &[f32]) {
        let dash = StrokeDash::new(pattern.iter().map(|d| d * width).collect(), 0.0);
        self.pen = Some(Pen { colour, stroke: Stroke { width, line_cap, line_join, dash, ..Stroke::default() } });
    }

    /// Thin dark strokes for the part.
    pub fn part(&mut self, width: f32) {
        self.pen(Colour::Ink, width);
        self.no_brush();
    }

    /// The accent colour, for the dimension or annotation.
    pub fn dim(&mut self, width: f32) {
        self.pen(Colour::Blue, width);
        self.no_brush();
    }

    pub fn pen(&mut self, colour: Colour, width: f32) {
        self.set_pen(colour, width, LineCap::Round, LineJoin::Round, &[]);
    }

    pub fn square_pen(&mut self, colour: Colour, width: f32) {
        self.set_pen(colour, width, LineCap::Square, LineJoin::Miter, &[]);
    }

    pub fn flat_pen(&mut self, colour: Colour, width: f32) {
        self.set_pen(colour, width, LineCap::Butt, LineJoin::Bevel, &[]);
    }

    pub fn dashed(&mut self, colour: Colour, width: f32) {
        self.set_pen(colour, width, LineCap::Square, LineJoin::Bevel, &[4.0, 2.0]);
    }

    pub fn dash_dotted(&mut self, colour: Colour, width: f32) {
        self.set_pen(colour, width, LineCap::Square, LineJoin::Bevel, &[4.0, 2.0, 1.0, 2.0]);
    }

    /// Phantom line: a long dash and two short ones.
    pub fn phantom(&mut self) {
        self.set_pen(Colour::Blue, 1.6, LineCap::Square, LineJoin::Bevel, &[5.0, 1.5, 1.2, 1.5, 1.2, 1.5]);
    }

    /// Thick chain line: long and short dashes.
    pub fn thick_chain(&mut self) {
        self.set_pen(Colour::Blue, 2.8, LineCap::Butt, LineJoin::Bevel, &[2.4, 0.6, 0.6, 0.6]);
    }

    pub fn no_pen(&mut self) {
        self.pen = None;
    }

    pub fn brush(&mut self, colour: Colour) {
        self.brush = Some((colour, 255));
    }

    /// A brush that only tints what is under it.
    pub fn tint(&mut self, colour: Colour) {
        self.brush = Some((colour, 28));
    }

    pub fn no_brush(&mut self) {
        self.brush = None;
    }

    // ---- shapes ----

    fn draw(&mut self, path: Option<Path>, filled: bool) {
        let Some(path) = path else { return };
        let place = Transform::from_scale(self.scale, self.scale);
        let paint = |colour: Colour, alpha: u8| {
            let [r, g, b] = colour.rgb();
            let mut paint = Paint { anti_alias: true, ..Paint::default() };
            paint.set_color(Color::from_rgba8(r, g, b, alpha));
            paint
        };
        if let Some((colour, alpha)) = self.brush.filter(|_| filled) {
            self.pixels.fill_path(&path, &paint(colour, alpha), FillRule::EvenOdd, place, self.clip.as_ref());
        }
        if let Some(pen) = &self.pen {
            self.pixels.stroke_path(&path, &paint(pen.colour, 255), &pen.stroke, place, self.clip.as_ref());
        }
    }

    pub fn path(&mut self, path: PathBuilder) {
        self.draw(path.finish(), true);
    }

    pub fn line<const N: usize>(&mut self, points: [P; N]) {
        self.draw(through(&points, false), false);
    }

    pub fn polyline<const N: usize>(&mut self, points: [P; N]) {
        self.line(points);
    }

    pub fn poly<const N: usize>(&mut self, points: [P; N]) {
        self.draw(through(&points, true), true);
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.draw(Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect), true);
    }

    pub fn circle(&mut self, (cx, cy): P, r: f32) {
        self.draw(PathBuilder::from_circle(cx, cy, r), true);
    }

    pub fn ellipse(&mut self, (cx, cy): P, rx: f32, ry: f32) {
        self.ellipse_in(cx - rx, cy - ry, 2.0 * rx, 2.0 * ry);
    }

    pub fn ellipse_in(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.draw(Rect::from_xywh(x, y, w, h).and_then(PathBuilder::from_oval), true);
    }

    /// Arc about a centre; angles in degrees, counter-clockwise from the right.
    pub fn arc(&mut self, (cx, cy): P, r: f32, start: f32, sweep: f32) {
        self.arc_in([cx - r, cy - r, 2.0 * r, 2.0 * r], start, sweep);
    }

    pub fn arc_in(&mut self, bounds: [f32; 4], start: f32, sweep: f32) {
        self.draw(through(&arc_points(bounds, start, sweep), false), false);
    }

    /// Draw inside a path only, until [`Self::no_clip`].
    pub fn clip(&mut self, path: PathBuilder) {
        let mut mask = Mask::new(self.pixels.width(), self.pixels.height()).expect("an icon has a size");
        if let Some(path) = path.finish() {
            mask.fill_path(&path, FillRule::Winding, true, Transform::from_scale(self.scale, self.scale));
        }
        self.clip = Some(mask);
    }

    pub fn no_clip(&mut self) {
        self.clip = None;
    }

    /// Filled arrowhead with its point at `tip`, pointing along `direction`.
    pub fn arrow(&mut self, tip: P, direction: P, size: f32) {
        self.arrow_in(Colour::Blue, tip, direction, size);
    }

    pub fn arrow_in(&mut self, colour: Colour, tip: P, direction: P, size: f32) {
        let length = direction.0.hypot(direction.1);
        let d = (direction.0 / length * size, direction.1 / length * size);
        let side = |k: f32| (tip.0 - d.0 - d.1 * k, tip.1 - d.1 + d.0 * k);
        let kept = (self.pen.take(), self.brush.replace((colour, 255)));
        self.poly([tip, side(0.38), side(-0.38)]);
        (self.pen, self.brush) = kept;
    }

    /// Lettering centred in a box, capital letters `size` * 0.9 high.
    pub fn text(&mut self, [x, y, w, h]: [f32; 4], text: &str, size: f32, colour: Colour) {
        let height = size * 0.9;
        let k = height / 6.0;
        let gap = 1.5 * k;
        let total: f32 = text.chars().map(|c| glyph(c).0 * k + gap).sum::<f32>() - gap;
        let mut left = x + (w - total) / 2.0;
        let top = y + (h - height) / 2.0;
        let kept = self.pen.clone();
        self.pen(colour, (height * 0.2).max(1.2));
        for c in text.chars() {
            let (width, strokes) = glyph(c);
            for stroke in strokes {
                let points: Vec<P> = stroke.iter().map(|(qx, qy)| (left + qx * k, top + qy * k)).collect();
                self.draw(through(&points, false), false);
            }
            left += width * k + gap;
        }
        self.pen = kept;
    }

    // ---- what several pictures share ----

    /// A sheet of paper with a folded corner (`fold` 0 for a plain page).
    pub fn page(&mut self, x: f32, y: f32, w: f32, h: f32, fold: f32) {
        self.part(1.6);
        if fold <= 0.0 {
            return self.rect(x, y, w, h);
        }
        self.poly([(x, y), (x + w - fold, y), (x + w, y + fold), (x + w, y + h), (x, y + h)]);
        self.line([(x + w - fold, y), (x + w - fold, y + fold), (x + w, y + fold)]);
    }

    /// Lines of text.
    pub fn rows(&mut self, x0: f32, x1: f32, ys: &[f32], colour: Colour, width: f32) {
        self.pen(colour, width);
        for &y in ys {
            self.line([(x0, y), (x1, y)]);
        }
    }

    /// The 'add' badge.
    pub fn plus(&mut self, cx: f32, cy: f32, r: f32) {
        self.pen(Colour::Paper, 5.6);
        for blue in [false, true] {
            if blue {
                self.flat_pen(Colour::Blue, 2.8);
            }
            self.line([(cx - r, cy), (cx + r, cy)]);
            self.line([(cx, cy - r), (cx, cy + r)]);
        }
    }

    /// A red cross filling the box from corner `a` to corner `b`: 'remove'.
    pub fn cross(&mut self, a: P, b: P, width: f32) {
        self.pen(Colour::Red, width);
        self.line([a, b]);
        self.line([(a.0, b.1), (b.0, a.1)]);
    }

    /// A magnifying glass with its handle to the lower right.
    pub fn lens(&mut self, cx: f32, cy: f32, r: f32) {
        let out = |d: f32| (cx + (r + d) * FRAC_1_SQRT_2, cy + (r + d) * FRAC_1_SQRT_2);
        self.pen(Colour::Ink, 2.8);
        self.line([out(1.5), out(7.0)]);
        self.square_pen(Colour::Blue, 1.8);
        self.brush(Colour::Paper);
        self.circle((cx, cy), r);
    }

    /// A table: its frame, column lines at `xs` and row lines at `ys`.
    pub fn grid(&mut self, x: f32, y: f32, w: f32, h: f32, xs: &[f32], ys: &[f32]) {
        self.rect(x, y, w, h);
        for &column in xs {
            self.line([(column, y), (column, y + h)]);
        }
        for &row in ys {
            self.line([(x, row), (x + w, row)]);
        }
    }

    /// A solid model: a cube seen from a corner.
    pub fn cube(&mut self, cx: f32, cy: f32, r: f32) {
        self.part(1.6);
        let (h, w) = (r * 0.5, r * 0.9);
        self.poly([(cx, cy - r), (cx + w, cy - h), (cx + w, cy + h), (cx, cy + r), (cx - w, cy + h), (cx - w, cy - h)]);
        self.line([(cx - w, cy - h), (cx, cy), (cx + w, cy - h)]);
        self.line([(cx, cy), (cx, cy + r)]);
    }

    /// A rule (the drafting rules are drawn as one).
    pub fn ruler(&mut self, y: f32) {
        self.part(1.5);
        self.rect(2.0, y, 28.0, 8.0);
        self.square_pen(Colour::Ink, 1.1);
        for (x, long) in [(6.0, 4.5), (10.0, 2.8), (14.0, 4.5), (18.0, 2.8), (22.0, 4.5), (26.0, 2.8)] {
            self.line([(x, y), (x, y + long)]);
        }
    }

    /// A blank sheet with its title block corner, and a mark for what is done with it.
    pub fn template_sheet(&mut self, mark: Template) {
        self.dim(1.5);
        self.rect(4.0, 5.0, 20.0, 22.0);
        self.rect(13.0, 21.0, 11.0, 6.0);
        self.pen(Colour::Blue, 2.0);
        match mark {
            Template::Save => {
                self.brush(Colour::Blue);
                self.poly([(20.0, 2.0), (30.0, 2.0), (25.0, 12.0)]);
                self.no_brush();
                self.line([(8.0, 10.0), (16.0, 10.0)]);
            }
            Template::List => {
                for y in [9.0, 13.0, 17.0] {
                    self.circle((8.0, y), 1.0);
                    self.line([(11.5, y), (20.0, y)]);
                }
            }
            Template::Delete => self.cross((8.0, 9.0), (20.0, 19.0), 2.6),
        }
    }

    /// A mark: the box dragged over something.
    pub fn red_box(&mut self, x: f32, y: f32, w: f32, h: f32, width: f32, colour: Colour) {
        self.square_pen(colour, width);
        self.no_brush();
        self.rect(x, y, w, h);
    }

    /// Grab handles: small white squares with a dark edge.
    pub fn grab<const N: usize>(&mut self, points: [P; N]) {
        self.square_pen(Colour::Ink, 1.1);
        self.brush(Colour::Paper);
        for (x, y) in points {
            self.rect(x - 2.5, y - 2.5, 5.0, 5.0);
        }
    }

    /// The mouse pointer, its tip at (x, y).
    pub fn pointer(&mut self, x: f32, y: f32, k: f32) {
        const OUTLINE: [P; 7] = [(0.0, 0.0), (0.0, 22.0), (5.0, 17.0), (9.0, 25.5), (12.5, 24.0), (8.5, 16.0), (16.0, 16.0)];
        self.pen(Colour::Ink, 1.2);
        self.brush(Colour::Paper);
        self.poly(OUTLINE.map(|(dx, dy)| (x + dx * k, y + dy * k)));
    }

    /// A speech bubble with its tail at the lower left.
    pub fn bubble(&mut self, colour: Colour) {
        let (x, y, w, h) = (3.0, 4.0, 26.0, 18.0);
        self.pen(colour, 1.9);
        self.brush(Colour::Paper);
        self.path(rounded(x, y, w, h, 4.0));
        self.poly([(x + 5.0, y + h - 0.5), (x + 4.0, y + h + 6.0), (x + 11.0, y + h - 0.5)]);
        // The mouth of the tail is open: the bubble's edge is painted over there.
        self.square_pen(Colour::Paper, 2.4);
        self.line([(x + 5.8, y + h - 0.6), (x + 10.2, y + h - 0.6)]);
    }
}
