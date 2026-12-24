//! Fills shapes into a picture with smooth edges.
//!
//! Each pixel is covered by exactly the area of the shape inside it. The edges of a shape are cut at the pixel
//! borders; every piece adds its height, and the area to its right within the pixel, to its cell; summing the cells
//! along a row gives the covered part of each pixel. Qt's painter, which the Python version draws with, and FreeType
//! work the same way, so thin lines and small letters come out alike.

use crate::scene::{Pt, Rgb};

/// A picture being painted: RGB, top row first.
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    /// Kept between shapes so that not every letter allocates.
    cells: Vec<Cell>,
}

/// What the edges passing through one pixel add to the coverage: of the pixel itself, and of all to its right.
#[derive(Clone, Copy)]
struct Cell {
    y: u32,
    /// -1 gathers everything to the left of the picture.
    x: i32,
    cover: f32,
    area: f32,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self { width, height, pixels: vec![255; width * height * 3], cells: Vec::new() }
    }

    /// Fills closed contours by the non-zero rule.
    pub fn fill<C: AsRef<[Pt]>>(&mut self, contours: &[C], color: Rgb) {
        self.coverage(contours, |pixels, _x, _y, alpha| blend(pixels, color, alpha));
    }

    /// Calls `paint` with each run of evenly covered pixels: the bytes, the place, and the coverage from 1 to 255.
    pub fn coverage<C: AsRef<[Pt]>>(&mut self, contours: &[C], mut paint: impl FnMut(&mut [u8], usize, usize, u8)) {
        let mut cells = std::mem::take(&mut self.cells);
        cells.clear();
        for contour in contours.iter().map(AsRef::as_ref) {
            if contour.iter().flatten().all(|v| v.is_finite()) {
                for (n, &p) in contour.iter().enumerate() {
                    self.edge(&mut cells, p, contour[(n + 1) % contour.len()]);
                }
            }
        }
        cells.sort_unstable_by_key(|c| (c.y, c.x));
        for row in cells.chunk_by(|a, b| a.y == b.y) {
            let y = row[0].y as usize;
            let mut covered = 0.0;
            let mut cells = row.chunk_by(|a, b| a.x == b.x).peekable();
            while let Some(cell) = cells.next() {
                let x = cell[0].x;
                let area: f32 = cell.iter().map(|c| c.area).sum();
                if x >= 0 {
                    self.run(x as usize, x as usize + 1, y, covered + area, &mut paint);
                }
                covered += cell.iter().map(|c| c.cover).sum::<f32>();
                // Edges past the right side are left out, so what is still covered there reaches to the border.
                let next = cells.peek().map_or(self.width, |c| c[0].x as usize);
                self.run((x + 1) as usize, next, y, covered, &mut paint);
            }
        }
        self.cells = cells;
    }

    fn run(&mut self, from: usize, to: usize, y: usize, coverage: f32, paint: &mut impl FnMut(&mut [u8], usize, usize, u8)) {
        let alpha = (coverage.abs() * 256.0).min(255.0) as u8;
        if alpha > 0 && from < to {
            let at = (y * self.width + from) * 3;
            paint(&mut self.pixels[at..at + (to - from) * 3], from, y, alpha);
        }
    }

    fn edge(&self, cells: &mut Vec<Cell>, p: Pt, q: Pt) {
        // Always walked downwards, so that the edge two shapes share is cut the same way for both.
        let (a, b, sign) = if p[1] <= q[1] { (p, q, 1.0) } else { (q, p, -1.0) };
        let (top, bottom) = (a[1].max(0.0), b[1].min(self.height as f64));
        if top >= bottom {
            return;
        }
        let slope = (b[0] - a[0]) / (b[1] - a[1]);
        let right = self.width as f64;
        let mut y = top;
        while y < bottom {
            let row = y.floor();
            let end = (row + 1.0).min(bottom);
            let (x0, x1) = (a[0] + (y - a[1]) * slope, a[0] + (end - a[1]) * slope);
            let mut add = |x: i32, height: f64, area: f64| cells.push(Cell { y: row as u32, x, cover: (sign * height) as f32, area: (sign * height * area) as f32 });
            let (low, high) = (x0.min(x1), x0.max(x1));
            if high <= 0.0 {
                add(-1, end - y, 0.0);
            } else if low < right {
                let per_x = if high > low { (end - y) / (high - low) } else { 0.0 };
                if low < 0.0 {
                    add(-1, -low * per_x, 0.0);
                }
                let mut x = low.max(0.0);
                let first = x.floor();
                if high <= first + 1.0 {
                    let height = if low < 0.0 { high * per_x } else { end - y };
                    add(first as i32, height, 1.0 - ((x + high) / 2.0 - first));
                } else {
                    let stop = high.min(right);
                    while x < stop {
                        let cell = x.floor();
                        let next = (cell + 1.0).min(stop);
                        add(cell as i32, (next - x) * per_x, 1.0 - ((x + next) / 2.0 - cell));
                        x = next;
                    }
                }
            }
            y = end;
        }
    }

    /// Fills a polygon without smoothing: a pixel belongs to it when its centre does. Neighbouring polygons then meet
    /// without a seam.
    pub fn fill_hard(&mut self, polygon: &[Pt], color: Rgb) {
        let Some(rows) = self.rows(polygon) else { return };
        let mut crossings: Vec<(f64, i32)> = Vec::new();
        for y in rows {
            let middle = y as f64 + 0.5;
            crossings.clear();
            for (n, &a) in polygon.iter().enumerate() {
                let b = polygon[(n + 1) % polygon.len()];
                if (a[1] <= middle) != (b[1] <= middle) {
                    let x = a[0] + (middle - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
                    crossings.push((x, if a[1] < b[1] { 1 } else { -1 }));
                }
            }
            crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0;
            for pair in crossings.windows(2) {
                winding += pair[0].1;
                if winding != 0 {
                    let edge = |x: f64| (x - 0.5).ceil().clamp(0.0, self.width as f64) as usize;
                    let (from, to) = (edge(pair[0].0), edge(pair[1].0));
                    for x in from..to {
                        self.set(x, y, color);
                    }
                }
            }
        }
    }

    /// The rows whose centres lie within the polygon's height, or None when it has a point at infinity.
    fn rows(&self, polygon: &[Pt]) -> Option<std::ops::Range<usize>> {
        if polygon.is_empty() || !polygon.iter().flatten().all(|v| v.is_finite()) {
            return None;
        }
        let low = polygon.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let high = polygon.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
        let row = |y: f64| (y - 0.5).ceil().clamp(0.0, self.height as f64) as usize;
        Some(row(low)..row(high))
    }

    /// A line one pixel wide without smoothing.
    pub fn line_hard(&mut self, a: Pt, b: Pt, color: Rgb) {
        if !a.iter().chain(&b).all(|v| v.is_finite()) {
            return;
        }
        // Step along the longer direction, one pixel at a time, through the pixel centres.
        let along = usize::from((b[1] - a[1]).abs() > (b[0] - a[0]).abs());
        let across = 1 - along;
        let (a, b) = if a[along] <= b[along] { (a, b) } else { (b, a) };
        let slope = if b[along] > a[along] { (b[across] - a[across]) / (b[along] - a[along]) } else { 0.0 };
        let size = [self.width as f64, self.height as f64];
        let (from, to) = (a[along].floor().max(0.0), b[along].floor().min(size[along] - 1.0));
        let mut step = from;
        while step <= to {
            let mut at = [0.0; 2];
            at[along] = step;
            at[across] = (a[across] + (step + 0.5 - a[along]).clamp(0.0, b[along] - a[along]) * slope).floor();
            if at[across] >= 0.0 && at[across] < size[across] {
                self.set(at[0] as usize, at[1] as usize, color);
            }
            step += 1.0;
        }
    }

    fn set(&mut self, x: usize, y: usize, color: Rgb) {
        let at = (y * self.width + x) * 3;
        self.pixels[at..at + 3].copy_from_slice(&color);
    }
}

/// Lays a colour over pixels, `alpha` of 255 parts of it.
pub fn blend(pixels: &mut [u8], color: Rgb, alpha: u8) {
    let (pixels, _) = pixels.as_chunks_mut::<3>();
    if alpha == 255 {
        pixels.fill(color);
        return;
    }
    let alpha = u32::from(alpha);
    for pixel in pixels {
        for (old, new) in pixel.iter_mut().zip(color) {
            let t = u32::from(new) * alpha + u32::from(*old) * (255 - alpha);
            *old = ((t + (t >> 8) + 0x80) >> 8) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn darkness(canvas: &Canvas) -> f64 {
        canvas.pixels.as_chunks::<3>().0.iter().map(|p| f64::from(255 - p[0]) / 255.0).sum()
    }

    #[test]
    fn a_pixel_is_as_dark_as_the_part_of_it_that_is_covered() {
        let mut canvas = Canvas::new(8, 8);
        canvas.fill(&[[[1.25, 1.5], [3.5, 1.5], [3.5, 3.0], [1.25, 3.0]]], [0; 3]);
        assert!((darkness(&canvas) - 2.25 * 1.5).abs() < 0.03);
        let left = canvas.pixels[(2 * 8 + 1) * 3];
        assert!((i32::from(left) - 64).abs() <= 1, "{left}"); // three quarters covered
    }

    #[test]
    fn shapes_reaching_past_the_picture_fill_only_the_picture() {
        let mut canvas = Canvas::new(6, 5);
        canvas.fill(&[[[-50.0, -40.0], [90.0, -40.0], [90.0, 70.0], [-50.0, 70.0]]], [0; 3]);
        assert!(canvas.pixels.iter().all(|&p| p == 0));
        let mut half = Canvas::new(6, 6);
        half.fill(&[[[-6.0, -6.0], [12.0, 12.0], [-6.0, 12.0]]], [0; 3]);
        assert!((darkness(&half) - 18.0).abs() < 0.05);
    }

    #[test]
    fn hard_edged_neighbours_share_no_pixel_and_leave_none_out() {
        let (a, b, c, d) = ([0.3, 0.2], [9.6, 1.1], [8.9, 9.7], [0.8, 8.8]);
        let count = |canvas: &Canvas| canvas.pixels.as_chunks::<3>().0.iter().filter(|p| p[0] == 0).count();
        let mut one = Canvas::new(10, 10);
        one.fill_hard(&[a, b, c], [0; 3]);
        let first = count(&one);
        one.fill_hard(&[a, c, d], [0; 3]);
        let mut whole = Canvas::new(10, 10);
        whole.fill_hard(&[a, b, c, d], [0; 3]);
        assert_eq!(one.pixels, whole.pixels);
        let mut two = Canvas::new(10, 10);
        two.fill_hard(&[a, c, d], [0; 3]);
        assert_eq!(first + count(&two), count(&whole));
    }
}
