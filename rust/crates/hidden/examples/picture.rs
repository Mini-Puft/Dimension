//! Ours beside OpenCascade's: picture out.png file.step view size [--fast]. Visible black, smooth blue, hidden red.
use std::path::Path;

use dimension_kernel::{FileKind, Shape};
mod common;
use common::Polyline;

struct Canvas {
    w: usize,
    h: usize,
    data: Vec<u8>,
}
impl Canvas {
    fn dot(&mut self, x: f64, y: f64, c: [u8; 3]) {
        if x >= 0.0 && y >= 0.0 && (x as usize) < self.w && (y as usize) < self.h {
            let i = (y as usize * self.w + x as usize) * 3;
            self.data[i..i + 3].copy_from_slice(&c);
        }
    }
    fn line(&mut self, a: [f64; 2], b: [f64; 2], c: [u8; 3], thick: bool) {
        let n = ((b[0] - a[0]).abs().max((b[1] - a[1]).abs()) * 1.5).ceil().max(1.0) as usize;
        for k in 0..=n {
            let t = k as f64 / n as f64;
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            self.dot(p[0], p[1], c);
            if thick {
                self.dot(p[0] + 1.0, p[1], c);
                self.dot(p[0], p[1] + 1.0, c);
            }
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let size: usize = a.get(3).map_or(760, |s| s.parse().unwrap());
    let c = common::cameras().into_iter().find(|c| c.0 == a[2]).unwrap().1;
    let own = dimension_solid::Shape::read_step(Path::new(&a[1])).unwrap();
    let occ = Shape::read(Path::new(&a[1]), FileKind::Step).unwrap();
    let o = dimension_hidden::hidden_lines(&own, c.eye, c.right, 0.01, true).unwrap();
    let t = occ.hidden_lines(c.eye, c.right, 0.01, true).unwrap();
    let mut sides: [[Vec<Polyline>; 3]; 2] = [[o.hidden, o.smooth, o.visible], [t.hidden, t.smooth, t.visible]];
    if a.iter().any(|x| x == "--fast") {
        let b = own.bbox();
        let d = ((0..3).map(|k| (b[k + 3] - b[k]).powi(2)).sum::<f64>().sqrt() * 2e-4).clamp(0.02, 0.2);
        let o = dimension_hidden::hidden_lines_fast(&own, d, 0.2, c.eye, c.right, true).unwrap();
        occ.mesh(d, 0.2).unwrap();
        let t = occ.hidden_lines_fast(c.eye, c.right, true).unwrap();
        let l = |s: Vec<[[f64; 2]; 2]>| s.into_iter().map(|s| s.to_vec()).collect::<Vec<_>>();
        sides = [[l(o.hidden), l(o.smooth), l(o.visible)], [l(t.hidden), l(t.smooth), l(t.visible)]];
    }
    let all: Vec<_> = sides.iter().flatten().flatten().flatten().collect();
    let lo = [0, 1].map(|k| all.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min));
    let hi = [0, 1].map(|k| all.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max));
    let scale = (size as f64 - 30.0) / (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let mut out = Canvas { w: 2 * size, h: (((hi[1] - lo[1]) * scale) as usize) + 30, data: Vec::new() };
    out.data = vec![255; out.w * out.h * 3];
    for (n, side) in sides.iter().enumerate() {
        let at = |p: &[f64; 2]| [(p[0] - lo[0]) * scale + 15.0 + (n * size) as f64, (hi[1] - p[1]) * scale + 15.0];
        for (lines, colour) in side.iter().zip([[230, 90, 80], [60, 110, 230], [0, 0, 0]]) {
            for w in lines.iter().flat_map(|l| l.windows(2)) {
                out.line(at(&w[0]), at(&w[1]), colour, colour == [0, 0, 0]);
            }
        }
    }
    let mut e = png::Encoder::new(std::fs::File::create(&a[0]).unwrap(), out.w as u32, out.h as u32);
    e.set_color(png::ColorType::Rgb);
    e.write_header().unwrap().write_image_data(&out.data).unwrap();
}
