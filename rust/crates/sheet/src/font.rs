//! Lettering. Glyph outlines come from the fonts in the data folder (free licences, see fonts/LICENSE_FONTS.md):
//! osifont for the ISO 3098 lettering of ISO drawings, Routed Gothic for the single-stroke Gothic lettering that ASME
//! Y14.2 asks for, and DejaVu Sans as the plain face and for any character the other two lack. Drafting symbols no
//! font has are drawn here.
//!
//! `Fonts` holds the faces; `Lettering` is one of them chosen for a drawing, and is handed to whatever lays out or draws
//! text. (The Python version keeps the face in use in a global.)
//!
//! `height` is always the capital-letter height in millimetres, the way drawing standards state text size. Text comes
//! back as shapes in a local frame: x to the right from 0, y up from the baseline.

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use dimension_geom::geom2d::Pt;
use dimension_geom::num;
use read_fonts::tables::glyf::{Anchor, CurvePoint, Glyph as Outline};
use read_fonts::types::GlyphId;
use read_fonts::{FontRef, ReadError, TableProvider};

use crate::style::{LetteringChoice, Standard};
use crate::{DataFolder, Error, Result};

/// Depth below the baseline of letters like g and p, in capital heights.
pub const DESCENT: f64 = 0.29;

pub type Contour = Vec<Pt>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Plain,
    Iso,
    Gothic,
}

impl Face {
    pub const ALL: [Face; 3] = [Face::Plain, Face::Iso, Face::Gothic];

    pub fn file_name(self) -> &'static str {
        match self {
            Face::Plain => "DejaVuSans.ttf",
            Face::Iso => "osifont-lgpl3fe.ttf",
            Face::Gothic => "routed-gothic.ttf",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Face::Plain => "plain",
            Face::Iso => "iso",
            Face::Gothic => "gothic",
        }
    }

    /// The face a drawing letters with: its own choice, or the one its standard calls for.
    pub fn of(standard: Standard, choice: LetteringChoice) -> Face {
        match (choice, standard) {
            (LetteringChoice::Plain, _) => Face::Plain,
            (LetteringChoice::Iso, _) | (LetteringChoice::Standard, Standard::Iso) => Face::Iso,
            (LetteringChoice::Gothic, _) | (LetteringChoice::Standard, Standard::Asme) => Face::Gothic,
        }
    }
}

/// One character with the capital height scaled to 1.
#[derive(Debug, Default)]
struct Glyph {
    advance: f64,
    /// Closed outlines to fill, holes included.
    fills: Vec<Contour>,
    /// Open lines to draw with the lettering's stroke width.
    strokes: Vec<Contour>,
}

/// The faces of the data folder. Glyphs are worked out when first asked for and kept.
#[derive(Debug)]
pub struct Fonts {
    /// The bytes of each font file and its capital height in font units. Plain is always there.
    faces: HashMap<Face, (Vec<u8>, f64)>,
    glyphs: RwLock<HashMap<(Face, char), Arc<Glyph>>>,
}

impl Fonts {
    /// Reads the faces. The plain one must be there; it stands in for either of the others when that is missing.
    pub fn load(data: &DataFolder) -> Result<Arc<Fonts>> {
        let mut faces = HashMap::new();
        for face in Face::ALL {
            let path = data.join("fonts").join(face.file_name());
            if face != Face::Plain && !path.is_file() {
                continue;
            }
            let bad = |why: String| Error(format!("The lettering font {} cannot be used: {why}. Install Dimension again.", path.display()));
            let bytes = std::fs::read(&path).map_err(|e| bad(e.to_string()))?;
            let (_, capital) = outline(&bytes, 'H').map_err(|e| bad(e.to_string()))?.ok_or_else(|| bad("it has no letters".into()))?;
            let cap = capital.iter().flatten().map(|p| p[1]).fold(0.0, f64::max);
            if cap <= 0.0 {
                return Err(bad("its capital H is empty".into()));
            }
            faces.insert(face, (bytes, cap));
        }
        Ok(Arc::new(Fonts { faces, glyphs: RwLock::default() }))
    }

    /// Lettering in this face, or in the plain one when its font is not there.
    pub fn lettering(self: &Arc<Self>, face: Face) -> Lettering {
        Lettering { fonts: Arc::clone(self), face: if self.faces.contains_key(&face) { face } else { Face::Plain } }
    }

    fn glyph(&self, face: Face, ch: char) -> Arc<Glyph> {
        let ch = alias(ch);
        let known = self.glyphs.read().unwrap_or_else(PoisonError::into_inner).get(&(face, ch)).cloned();
        known.unwrap_or_else(|| {
            let made = Arc::new(self.make(face, ch));
            self.glyphs.write().unwrap_or_else(PoisonError::into_inner).insert((face, ch), Arc::clone(&made));
            made
        })
    }

    fn make(&self, face: Face, ch: char) -> Glyph {
        if let Some((width, strokes)) = symbol(ch) {
            return Glyph { advance: width / 10.0, fills: vec![], strokes: strokes.into_iter().map(tenth).collect() };
        }
        if let Some(letters) = framed(ch) {
            let (k, mut x) = (0.62, 0.55);
            let mut fills = Vec::new();
            for letter in letters {
                let g = self.glyph(face, letter);
                fills.extend(g.fills.iter().map(|c| c.iter().map(|p| [x + p[0] * k, 0.5 + (p[1] - 0.5) * k]).collect()));
                x += g.advance * k;
            }
            let w = x + 0.55;
            let ring = vec![[0.0, 0.5], [0.42, 1.08], [w - 0.42, 1.08], [w, 0.5], [w - 0.42, -0.08], [0.42, -0.08], [0.0, 0.5]];
            return Glyph { advance: w + 0.12, fills, strokes: vec![ring] };
        }
        if let Some(letter) = circled(ch) {
            let g = self.glyph(face, letter);
            let k = 0.62;
            let fills = g.fills.iter().map(|c| c.iter().map(|p| [0.62 + (p[0] - g.advance / 2.0) * k, 0.5 + (p[1] - 0.5) * k]).collect()).collect();
            return Glyph { advance: 1.24, fills, strokes: vec![tenth(arc(6.2, 5.0, 5.9, 0.0, 360.0, 44))] };
        }
        let Some((bytes, cap)) = self.faces.get(&face) else { return Glyph::default() };
        // A glyph that cannot be read counts as one the font lacks.
        match outline(bytes, ch).ok().flatten() {
            Some((advance, contours)) => Glyph { advance: advance / cap, fills: contours.into_iter().map(|c| c.into_iter().map(|p| [p[0] / cap, p[1] / cap]).collect()).collect(), strokes: vec![] },
            // A character this face lacks is lettered in the plain one, not as "?".
            None if face != Face::Plain => self.make(Face::Plain, ch),
            None if ch != '?' => self.make(Face::Plain, '?'),
            None => Glyph::default(),
        }
    }

    fn has(&self, face: Face, ch: char) -> bool {
        self.faces.get(&face).is_some_and(|(bytes, _)| FontRef::new(bytes).ok().and_then(|f| glyph_id(&f, ch).ok().flatten()).is_some())
    }
}

/// Text as shapes, x from 0 and y from the baseline, in millimetres.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextShapes {
    /// One list of closed contours for each glyph, holes included.
    pub fills: Vec<Vec<Contour>>,
    /// Open lines, to draw with `stroke_width`.
    pub strokes: Vec<Contour>,
    pub width: f64,
}

/// One face, ready to measure and draw text with. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Lettering {
    fonts: Arc<Fonts>,
    face: Face,
}

impl Lettering {
    pub fn face(&self) -> Face {
        self.face
    }

    pub fn text_width(&self, text: &str, height: f64) -> f64 {
        num::sum(text.chars().map(|ch| self.fonts.glyph(self.face, ch).advance)) * height
    }

    pub fn text_shapes(&self, text: &str, height: f64) -> TextShapes {
        let mut out = TextShapes::default();
        for ch in text.chars() {
            let glyph = self.fonts.glyph(self.face, ch);
            let x = out.width;
            let place = |c: &Contour| -> Contour { c.iter().map(|p| [x + p[0] * height, p[1] * height]).collect() };
            if !glyph.fills.is_empty() {
                out.fills.push(glyph.fills.iter().map(place).collect());
            }
            out.strokes.extend(glyph.strokes.iter().map(place));
            out.width += glyph.advance * height;
        }
        out
    }

    /// Characters of `text` that cannot be drawn (they would come out as a question mark), each once.
    pub fn missing(&self, text: &str) -> Vec<char> {
        let mut out = Vec::new();
        for ch in text.chars().map(alias) {
            let drawn = "\n\r\t ".contains(ch) || symbol(ch).is_some() || framed(ch).is_some() || circled(ch).is_some();
            if !drawn && !out.contains(&ch) && !self.fonts.has(self.face, ch) && !self.fonts.has(Face::Plain, ch) {
                out.push(ch);
            }
        }
        out
    }
}

/// Width of the lines of drawn symbols.
pub fn stroke_width(height: f64) -> f64 {
    height * 0.105
}

// ---- drafting symbols -----------------------------------------------------------------

/// Characters drawn here rather than taken from a font.
pub const SYMBOLS: &str = "⌀⌴⌵↧⟂⌖⌭⌒⌓⏤⏥⌯⫽∠○◎↗⌰⌲⌳□";
/// Letters in a circle (modifiers), and two letters in a long six-sided frame: statistical tolerance and continuous feature.
pub const CIRCLED: &str = "ⓂⓁⓅⒻⓊⓈⓉⒺⒾⒶ";
pub const FRAMED: &str = "\u{e001}\u{e002}";

/// Characters that look like a symbol and are taken for it.
fn alias(ch: char) -> char {
    match ch {
        '∅' | 'Ø' => '⌀',
        '↓' => '↧',
        '⊥' => '⟂',
        '⊕' => '⌖',
        '∕' => '/',
        '∥' => '⫽',
        _ => ch,
    }
}

fn circled(ch: char) -> Option<char> {
    Some(match ch {
        'Ⓜ' => 'M',
        'Ⓛ' => 'L',
        'Ⓟ' => 'P',
        'Ⓕ' => 'F',
        'Ⓤ' => 'U',
        'Ⓢ' => 'S',
        'Ⓣ' => 'T',
        'Ⓔ' => 'E',
        'Ⓘ' => 'I',
        'Ⓐ' => 'A',
        _ => return None,
    })
}

fn framed(ch: char) -> Option<[char; 2]> {
    match ch {
        '\u{e001}' => Some(['S', 'T']),
        '\u{e002}' => Some(['C', 'F']),
        _ => None,
    }
}

fn arc(cx: f64, cy: f64, r: f64, a0: f64, a1: f64, n: u32) -> Contour {
    let angle = |i: u32| (a0 + (a1 - a0) * f64::from(i) / f64::from(n)).to_radians();
    (0..=n).map(|i| [cx + r * angle(i).cos(), cy + r * angle(i).sin()]).collect()
}

fn tenth(line: Contour) -> Contour {
    line.into_iter().map(|p| [p[0] / 10.0, p[1] / 10.0]).collect()
}

/// Width and lines of a symbol, on a grid where the capital height is 10.
fn symbol(ch: char) -> Option<(f64, Vec<Contour>)> {
    let bow = || arc(5.5, 2.2, 4.6, 0.0, 180.0, 28);
    Some(match ch {
        '⌀' => (9.6, vec![arc(4.8, 5.0, 3.7, 0.0, 360.0, 40), vec![[1.3, 0.3], [8.3, 9.7]]]),
        '⌴' => (8.4, vec![vec![[1.0, 8.0], [1.0, 1.2], [7.4, 1.2], [7.4, 8.0]]]),
        '⌵' => (8.4, vec![vec![[0.8, 8.0], [4.2, 1.2], [7.6, 8.0]]]),
        '↧' => (6.6, vec![vec![[0.9, 9.4], [5.7, 9.4]], vec![[3.3, 9.4], [3.3, 0.5]], vec![[1.1, 3.4], [3.3, 0.5], [5.5, 3.4]]]),
        '⟂' => (9.6, vec![vec![[1.0, 0.6], [8.6, 0.6]], vec![[4.8, 0.6], [4.8, 9.0]]]),
        '⌖' => (11.0, vec![arc(5.5, 5.0, 3.2, 0.0, 360.0, 36), vec![[0.6, 5.0], [10.4, 5.0]], vec![[5.5, 0.1], [5.5, 9.9]]]),
        '⌭' => (11.0, vec![arc(5.5, 5.0, 2.7, 0.0, 360.0, 32), vec![[0.8, 0.6], [4.4, 9.4]], vec![[6.6, 0.6], [10.2, 9.4]]]),
        '⌒' => (11.0, vec![bow()]),
        '⌓' => (11.0, vec![bow().into_iter().chain([[0.9, 2.2], [10.1, 2.2]]).collect()]),
        '⏤' => (11.0, vec![vec![[0.9, 5.0], [10.1, 5.0]]]),
        '⏥' => (12.0, vec![vec![[0.8, 1.6], [3.6, 8.4], [11.2, 8.4], [8.4, 1.6], [0.8, 1.6]]]),
        '⌯' => (11.0, vec![vec![[0.9, 5.0], [10.1, 5.0]], vec![[2.7, 7.5], [8.3, 7.5]], vec![[2.7, 2.5], [8.3, 2.5]]]),
        '⫽' => (9.6, vec![vec![[1.0, 0.6], [4.6, 9.4]], vec![[5.0, 0.6], [8.6, 9.4]]]),
        '∠' => (10.0, vec![vec![[9.2, 0.8], [0.9, 0.8], [8.2, 8.6]]]),
        '○' => (10.4, vec![arc(5.2, 5.0, 4.2, 0.0, 360.0, 40)]),
        '◎' => (10.4, vec![arc(5.2, 5.0, 4.4, 0.0, 360.0, 40), arc(5.2, 5.0, 2.3, 0.0, 360.0, 28)]),
        '↗' => (9.6, vec![vec![[1.0, 0.8], [8.4, 9.0]], vec![[5.2, 8.6], [8.4, 9.0], [8.2, 5.8]]]),
        '⌰' => (
            12.6,
            vec![
                vec![[1.0, 0.8], [5.4, 9.0]],
                vec![[3.0, 8.3], [5.4, 9.0], [5.7, 6.5]],
                vec![[6.6, 0.8], [11.0, 9.0]],
                vec![[8.6, 8.3], [11.0, 9.0], [11.3, 6.5]],
                vec![[1.0, 0.8], [6.6, 0.8]],
            ],
        ),
        '⌲' => (15.0, vec![vec![[1.0, 5.0], [14.0, 5.0]], vec![[2.5, 5.0], [12.0, 8.2], [12.0, 1.8], [2.5, 5.0]]]),
        '⌳' => (13.0, vec![vec![[1.0, 1.2], [12.0, 1.2], [12.0, 6.0], [1.0, 1.2]]]),
        '□' => (10.0, vec![vec![[1.0, 0.8], [9.0, 0.8], [9.0, 8.8], [1.0, 8.8], [1.0, 0.8]]]),
        _ => return None,
    })
}

// ---- outlines from a font file -----------------------------------------------------------

/// The glyph a font has for a character, by the character table fontTools calls the best: the largest first.
fn glyph_id(font: &FontRef, ch: char) -> std::result::Result<Option<GlyphId>, ReadError> {
    let cmap = font.cmap()?;
    for wanted in [(3, 10), (0, 6), (0, 4), (3, 1), (0, 3), (0, 2), (0, 1), (0, 0)] {
        let Some(record) = cmap.encoding_records().iter().find(|r| (r.platform_id() as u16, r.encoding_id()) == wanted) else { continue };
        return Ok(record.subtable(cmap.offset_data())?.map_codepoint(ch).filter(|g| g.to_u32() != 0));
    }
    Ok(None)
}

/// Advance and contours of a character in font units; None when the font lacks it.
fn outline(bytes: &[u8], ch: char) -> std::result::Result<Option<(f64, Vec<Contour>)>, ReadError> {
    let font = FontRef::new(bytes)?;
    let Some(id) = glyph_id(&font, ch)? else { return Ok(None) };
    let metrics = font.hmtx()?;
    let mut contours = Vec::new();
    // A glyph that stands alone is moved so that it begins at its left side bearing; the parts of a composite are not.
    if let Some(Outline::Simple(glyph)) = font.loca(None)?.get_glyf(id, &font.glyf()?)? {
        let shift = f64::from(metrics.side_bearing(id).unwrap_or(0)) - f64::from(glyph.x_min());
        draw(&font, id, [1.0, 0.0, 0.0, 1.0, shift, 0.0], 0, &mut contours)?;
    } else {
        draw(&font, id, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 0, &mut contours)?;
    }
    Ok(Some((f64::from(metrics.advance(id).unwrap_or(0)), contours)))
}

/// Adds the contours of a glyph, through the transformation [xx, xy, yx, yy, dx, dy].
fn draw(font: &FontRef, id: GlyphId, t: [f64; 6], depth: u32, out: &mut Vec<Contour>) -> std::result::Result<(), ReadError> {
    match font.loca(None)?.get_glyf(id, &font.glyf()?)? {
        None => {}
        Some(Outline::Simple(glyph)) => {
            let points: Vec<CurvePoint> = glyph.points().collect();
            let mut start = 0;
            for end in glyph.end_pts_of_contours() {
                let end = usize::from(end.get()) + 1;
                let line = flatten(points.get(start..end).unwrap_or(&[]), t);
                if line.len() >= 3 {
                    out.push(line);
                }
                start = end;
            }
        }
        Some(Outline::Composite(glyph)) if depth < 8 => {
            for part in glyph.components() {
                let m = part.transform;
                let (xx, xy, yx, yy) = (f64::from(m.xx.to_f32()), f64::from(m.yx.to_f32()), f64::from(m.xy.to_f32()), f64::from(m.yy.to_f32()));
                let (dx, dy) = match part.anchor {
                    Anchor::Offset { x, y } => (f64::from(x), f64::from(y)),
                    Anchor::Point { .. } => (0.0, 0.0),
                };
                let inner = [
                    xx * t[0] + xy * t[2],
                    xx * t[1] + xy * t[3],
                    yx * t[0] + yy * t[2],
                    yx * t[1] + yy * t[3],
                    t[0] * dx + t[2] * dy + t[4],
                    t[1] * dx + t[3] * dy + t[5],
                ];
                draw(font, part.glyph, inner, depth + 1, out)?;
            }
        }
        Some(Outline::Composite(_)) => {} // a font that refers to itself
    }
    Ok(())
}

/// One contour as a polygon: straight parts as they are, each curve in five steps. It starts at the first point that
/// lies on the curve, as fontTools has it, so the points come in the same order as in Python.
fn flatten(points: &[CurvePoint], t: [f64; 6]) -> Contour {
    if points.is_empty() {
        return vec![];
    }
    let place = |p: &CurvePoint| -> Pt {
        let (x, y) = (f64::from(p.x), f64::from(p.y));
        [t[0] * x + t[2] * y + t[4], t[1] * x + t[3] * y + t[5]]
    };
    let middle = |a: Pt, b: Pt| [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
    let n = points.len();
    let first = points.iter().position(|p| p.on_curve);
    // Points after the start, which itself comes last; without any point on the curve it lies between two controls.
    let (begin, ahead): (Pt, Vec<(Pt, bool)>) = match first {
        Some(i) => (place(&points[i]), (1..=n).map(|k| &points[(i + k) % n]).map(|p| (place(p), p.on_curve)).collect()),
        None => {
            let begin = middle(place(&points[n - 1]), place(&points[0]));
            (begin, points.iter().map(|p| (place(p), false)).chain([(begin, true)]).collect())
        }
    };
    let mut out = vec![begin];
    let mut control: Option<Pt> = None;
    let curve = |from: Pt, c: Pt, to: Pt, out: &mut Contour| {
        for i in 1..6 {
            let t = f64::from(i) / 5.0;
            let mt = 1.0 - t;
            out.push([mt * mt * from[0] + 2.0 * mt * t * c[0] + t * t * to[0], mt * mt * from[1] + 2.0 * mt * t * c[1] + t * t * to[1]]);
        }
    };
    let last = ahead.len() - 1;
    let mut from = begin;
    for (i, (p, on)) in ahead.into_iter().enumerate() {
        match (control.take(), on) {
            (None, true) if i == last => {} // the straight line that closes the contour is implied
            (None, true) => {
                out.push(p);
                from = p;
            }
            (Some(c), true) => {
                curve(from, c, p, &mut out);
                from = p;
            }
            (None, false) => control = Some(p),
            (Some(c), false) => {
                let between = middle(c, p);
                curve(from, c, between, &mut out);
                from = between;
                control = Some(p);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lettering_follows_the_standard() {
        assert_eq!(Face::of(Standard::Iso, LetteringChoice::Standard), Face::Iso);
        assert_eq!(Face::of(Standard::Asme, LetteringChoice::Standard), Face::Gothic);
        assert_eq!(Face::of(Standard::Iso, LetteringChoice::Plain), Face::Plain);
        let fonts = Fonts::load(&DataFolder::find().unwrap()).unwrap();
        let mut widths = Vec::new();
        for face in Face::ALL {
            let letters = fonts.lettering(face);
            widths.push(letters.text_width("120 H7 THRU", 3.0));
            let shapes = letters.text_shapes("⌀12 ±0.1 Ⓜ", 3.0);
            assert!(!shapes.fills.is_empty() && !shapes.strokes.is_empty() && shapes.width > 0.0);
            assert!(letters.missing("ABC xyz 0123456789 .,-+/()°±×").is_empty(), "{}", face.name());
        }
        assert!(widths[0] != widths[1] && widths[1] != widths[2] && widths[0] != widths[2], "{widths:?}");
    }

    #[test]
    fn a_missing_data_folder_is_named() {
        let error = DataFolder::at("no such folder").unwrap_err();
        assert!(error.0.contains("no such folder"), "{error}");
    }
}
