//! The logo picture of a title block: any common picture file, as RGB pixels on white.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

/// Wider pictures are scaled down to this: finer than any plotter needs for a logo, and the files stay small.
const MAX_WIDTH: u32 = 1600;

#[derive(Debug, PartialEq, Eq)]
pub struct Picture {
    width: u32,
    height: u32,
    /// Three bytes per pixel, top row first.
    pixels: Vec<u8>,
}

type Cache = HashMap<String, (SystemTime, Option<Arc<Picture>>)>;
static LOADED: LazyLock<Mutex<Cache>> = LazyLock::new(Mutex::default);

/// The picture in a file, or None when the file cannot be used. Kept once read, until the file changes.
pub fn load(path: &str) -> Option<Arc<Picture>> {
    let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
    // A cache is still good after another thread failed while holding it.
    let mut loaded = LOADED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((when, picture)) = loaded.get(path)
        && *when == changed
    {
        return picture.clone();
    }
    let picture = Picture::read(Path::new(path)).map(Arc::new);
    loaded.insert(path.to_owned(), (changed, picture.clone()));
    picture
}

impl Picture {
    fn read(path: &Path) -> Option<Self> {
        // The kind is taken from the content: a .png that is really a JPEG still opens.
        let raw = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?.into_rgba8();
        let (mut width, mut height) = raw.dimensions();
        let mut rgba = raw.into_raw();
        if width > MAX_WIDTH {
            let to = ((f64::from(height) * f64::from(MAX_WIDTH) / f64::from(width)).round_ties_even() as u32).max(1);
            rgba = shrink(&rgba, (width, height), (MAX_WIDTH, to));
            (width, height) = (MAX_WIDTH, to);
        }
        let on_white = |channel: u8, alpha: u8| over_255(u32::from(channel) * u32::from(alpha) + 255 * (255 - u32::from(alpha)));
        let pixels = rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, a]| [r, g, b].map(|c| on_white(c, a))).collect();
        Some(Self { width, height, pixels })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// The colour between pixel centres, by linear interpolation. (u, v) are in pixels from the top left corner.
    pub(crate) fn sample(&self, u: f64, v: f64) -> [f64; 3] {
        let clamp = |t: f64, size: u32| (t - 0.5).clamp(0.0, f64::from(size - 1));
        let (x, y) = (clamp(u, self.width), clamp(v, self.height));
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.width as usize - 1), (y0 + 1).min(self.height as usize - 1));
        let (fx, fy) = (x.fract(), y.fract());
        let at = |x: usize, y: usize, c: usize| f64::from(self.pixels[(y * self.width as usize + x) * 3 + c]);
        std::array::from_fn(|c| {
            let top = at(x0, y0, c) * (1.0 - fx) + at(x1, y0, c) * fx;
            let bottom = at(x0, y1, c) * (1.0 - fx) + at(x1, y1, c) * fx;
            top * (1.0 - fy) + bottom * fy
        })
    }

    pub fn to_png(&self) -> Vec<u8> {
        crate::png::encode(self.width, self.height, &self.pixels, None)
    }
}

/// A product of two bytes back in the range of a byte, rounded: x / 255.
fn over_255(x: u32) -> u8 {
    let t = x + 128;
    (((t >> 8) + t) >> 8) as u8
}

/// Bicubic reduction as the Python version's picture library does it: colours weighted by their opacity, the filter
/// widened to the reduction, 22-bit whole-number weights, rows first and then columns.
fn shrink(rgba: &[u8], from: (u32, u32), to: (u32, u32)) -> Vec<u8> {
    let weighted: Vec<[u8; 4]> = rgba.as_chunks::<4>().0.iter().map(|&[r, g, b, a]| {
        let by = |c: u8| over_255(u32::from(c) * u32::from(a));
        [by(r), by(g), by(b), a]
    }).collect();
    let (w0, h0, w1, h1) = (from.0 as usize, from.1 as usize, to.0 as usize, to.1 as usize);
    let across = weights(w0, w1);
    let mut rows = Vec::with_capacity(w1 * h0);
    for row in weighted.chunks_exact(w0) {
        rows.extend(across.iter().map(|(first, k)| blend(k, |n| row[first + n])));
    }
    let mut out = Vec::with_capacity(w1 * h1 * 4);
    for (first, k) in weights(h0, h1) {
        for x in 0..w1 {
            let [r, g, b, a] = blend(&k, |n| rows[(first + n) * w1 + x]);
            let back = |c: u8| if a == 0 || a == 255 { c } else { (255 * u32::from(c) / u32::from(a)).min(255) as u8 };
            out.extend_from_slice(&[back(r), back(g), back(b), a]);
        }
    }
    out
}

const PRECISION: u32 = 22;

fn blend(weights: &[i32], pixel: impl Fn(usize) -> [u8; 4]) -> [u8; 4] {
    let mut sums = [1i32 << (PRECISION - 1); 4];
    for (n, &k) in weights.iter().enumerate() {
        for (sum, c) in sums.iter_mut().zip(pixel(n)) {
            *sum += i32::from(c) * k;
        }
    }
    sums.map(|s| (s >> PRECISION).clamp(0, 255) as u8)
}

/// For each output pixel: the first input pixel it draws from, and the weight of that and the following ones.
fn weights(from: usize, to: usize) -> Vec<(usize, Vec<i32>)> {
    const A: f64 = -0.5;
    let cubic = |x: f64| {
        let x = x.abs();
        if x < 1.0 {
            ((A + 2.0) * x - (A + 3.0)) * x * x + 1.0
        } else if x < 2.0 {
            (((x - 5.0) * x + 8.0) * x - 4.0) * A
        } else {
            0.0
        }
    };
    let scale = from as f64 / to as f64;
    let widen = scale.max(1.0);
    let support = 2.0 * widen;
    (0..to).map(|n| {
        let center = (n as f64 + 0.5) * scale;
        let first = (center - support + 0.5).max(0.0) as usize;
        let last = ((center + support + 0.5) as usize).min(from);
        let raw: Vec<f64> = (first..last).map(|x| cubic((x as f64 - center + 0.5) / widen)).collect();
        let total: f64 = raw.iter().sum();
        let whole = raw.iter().map(|w| (w / total * f64::from(1 << PRECISION)).round() as i32).collect();
        (first, whole)
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_colour_stays_flat_when_shrunk() {
        let rgba = [200u8, 100, 50, 255].repeat(40 * 30);
        let small = shrink(&rgba, (40, 30), (16, 12));
        assert_eq!(small.len(), 16 * 12 * 4);
        assert!(small.as_chunks::<4>().0.iter().all(|p| *p == [200, 100, 50, 255]));
    }

    #[test]
    fn a_missing_picture_is_none() {
        assert!(load("no such file.png").is_none());
    }
}
