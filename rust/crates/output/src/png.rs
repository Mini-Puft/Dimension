//! A scene as a picture, whole or in part.

use std::borrow::Cow;
use std::collections::HashSet;

use crate::raster::{Canvas, blend};
use crate::scene::{Layer, Linetype, Prim, Pt, Rgb, Scene, Shape};
use crate::{Error, picture, stroke};

/// A larger picture is made at a lower resolution instead.
const MAX_PIXELS: f64 = 60_000_000.0;
const HIGHLIGHT: Rgb = [200, 30, 30];

/// A rectangle on the sheet in millimetres: x0, y0, x1, y1, from the lower left corner.
pub type Region = [f64; 4];

/// A rendered picture.
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// RGB, three bytes per pixel, top row first.
    pub pixels: Vec<u8>,
}

/// Renders the sheet, or a region of it. The items in `highlight` are drawn in red.
pub fn to_image(scene: &Scene, dpi: f64, region: Option<Region>, highlight: &HashSet<String>) -> Result<Image, Error> {
    let [x0, y0, x1, y1] = region.unwrap_or([0.0, 0.0, scene.width, scene.height]);
    let (x0, x1) = (x0.min(x1).max(0.0), x0.max(x1).min(scene.width));
    let (y0, y1) = (y0.min(y1).max(0.0), y0.max(y1).min(scene.height));
    let (w, h) = (x1 - x0, y1 - y0);
    if !(w >= 1e-6 && h >= 1e-6) {
        return Err(Error::EmptyRegion);
    }
    let mut k = dpi / 25.4;
    if w * k * h * k > MAX_PIXELS {
        k = (MAX_PIXELS / (w * h)).sqrt();
    }
    let size = |mm: f64| (mm * k).round_ties_even().max(1.0) as usize;
    let mut painter = Painter { canvas: Canvas::new(size(w), size(h)), k, x0, y1 };
    for prim in &scene.prims {
        let lit = prim.item.as_ref().is_some_and(|item| highlight.contains(item));
        painter.draw(prim, if lit { HIGHLIGHT } else { prim.rgb() });
    }
    let canvas = painter.canvas;
    Ok(Image { width: canvas.width as u32, height: canvas.height as u32, pixels: canvas.pixels })
}

struct Painter {
    canvas: Canvas,
    /// Pixels per millimetre.
    k: f64,
    /// The sheet position of the picture's top left corner.
    x0: f64,
    y1: f64,
}

impl Painter {
    fn at(&self, p: Pt) -> Pt {
        [(p[0] - self.x0) * self.k, (self.y1 - p[1]) * self.k]
    }

    /// True when nothing of these points, with a pen's width around them, can touch the picture.
    fn outside(&self, pts: &[Pt], around: f64) -> bool {
        let size = [self.canvas.width as f64, self.canvas.height as f64];
        (0..2).any(|axis| pts.iter().all(|p| p[axis] < -around) || pts.iter().all(|p| p[axis] > size[axis] + around))
    }

    fn draw(&mut self, prim: &Prim, color: Rgb) {
        let place = |pts: &[Pt]| pts.iter().map(|&p| self.at(p)).collect::<Vec<_>>();
        match &prim.shape {
            Shape::Line(pts) if pts.len() >= 2 => {
                let pts = place(pts);
                let width = (prim.width * self.k).max(1.0);
                if self.outside(&pts, width) {
                    return;
                }
                let pieces = match prim.linetype.dashes() {
                    None => Cow::from(vec![pts]),
                    Some(pattern) => Cow::from(stroke::dashes(&pts, &pattern.iter().map(|v| v * self.k).collect::<Vec<_>>())),
                };
                let outlines: Vec<Vec<Pt>> = pieces.iter().flat_map(|piece| stroke::outline(piece, width, prim.linetype == Linetype::Solid)).collect();
                self.canvas.fill(&outlines, color);
            }
            Shape::Fill(pts) => {
                let pts = place(pts);
                if self.outside(&pts, 1.0) {
                    return;
                }
                if prim.layer == Layer::Shade {
                    // The triangles of a shaded face are painted without smoothing: smoothed edges of neighbouring
                    // triangles do not quite add up, and what lies underneath would show as faint streaks on a flat face.
                    self.canvas.fill_hard(&pts, color);
                    for (n, &p) in pts.iter().enumerate() {
                        self.canvas.line_hard(p, pts[(n + 1) % pts.len()], color);
                    }
                } else {
                    self.canvas.fill(&[pts], color);
                }
            }
            Shape::Glyph(contours) => {
                let contours: Vec<Vec<Pt>> = contours.iter().map(|c| place(c)).collect();
                if !contours.iter().all(|c| self.outside(c, 0.0)) {
                    self.canvas.fill(&contours, color);
                }
            }
            Shape::Image([_, low_right, _, top_left]) => {
                let Some(picture) = picture::load(&prim.image) else { return };
                let (a, c) = (self.at(*top_left), self.at(*low_right));
                let scale = [f64::from(picture.width()) / (c[0] - a[0]), f64::from(picture.height()) / (c[1] - a[1])];
                self.canvas.coverage(&[[a, [c[0], a[1]], c, [a[0], c[1]]]], |pixels, x, y, alpha| {
                    for (n, pixel) in pixels.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                        let color = picture.sample(((x + n) as f64 + 0.5 - a[0]) * scale[0], (y as f64 + 0.5 - a[1]) * scale[1]);
                        blend(pixel, color.map(|v| v.round() as u8), alpha);
                    }
                });
            }
            Shape::Line(_) => {}
        }
    }
}

/// The sheet as a PNG file that states its true resolution, so that it prints at full size.
pub fn to_png(scene: &Scene, dpi: f64, region: Option<Region>) -> Result<Vec<u8>, Error> {
    let image = to_image(scene, dpi, region, &HashSet::new())?;
    let [x0, _, x1, _] = region.unwrap_or([0.0, 0.0, scene.width, scene.height]);
    let span = (x0.max(x1).min(scene.width) - x0.min(x1).max(0.0)).max(1e-6);
    // The density actually used, which the pixel limit may have lowered.
    let per_metre = (f64::from(image.width) / span * 1000.0).round_ties_even() as u32;
    Ok(encode(image.width, image.height, &image.pixels, Some(per_metre)))
}

/// A preview as PNG, with items highlighted in red.
pub fn png_bytes(scene: &Scene, dpi: f64, region: Option<Region>, highlight: &HashSet<String>) -> Result<Vec<u8>, Error> {
    let image = to_image(scene, dpi, region, highlight)?;
    Ok(encode(image.width, image.height, &image.pixels, None))
}

/// RGB pixels as a PNG file; `per_metre` states the resolution.
pub(crate) fn encode(width: u32, height: u32, pixels: &[u8], per_metre: Option<u32>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = ::png::Encoder::new(&mut out, width, height);
    encoder.set_color(::png::ColorType::Rgb);
    encoder.set_depth(::png::BitDepth::Eight);
    encoder.set_compression(::png::Compression::Balanced);
    encoder.set_pixel_dims(per_metre.map(|n| ::png::PixelDimensions { xppu: n, yppu: n, unit: ::png::Unit::Meter }));
    let written = encoder.write_header().and_then(|mut writer| writer.write_image_data(pixels).and_then(|()| writer.finish()));
    written.expect("writing to memory cannot fail, and there are width x height x 3 bytes");
    out
}
