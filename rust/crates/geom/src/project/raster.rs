//! Coarse pictures of a view: which points fall on the part, which way the surface faces, what lies in front.

use super::Shade;
use crate::geom2d::{self as g, Box2, Pt};
use crate::num;

/// More triangles than this are not looked at one by one.
pub(super) const MANY_TRIANGLES: usize = 150_000;

/// One byte for each small square of a view.
#[derive(Debug, Clone)]
pub struct Mask {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    x0: f64,
    y0: f64,
    /// Pixels to the millimetre.
    res: f64,
}

impl Mask {
    /// `finest` pixels to the millimetre, fewer when the view is so large that it would take more than `across`.
    pub(super) fn new(bbox: Box2, finest: f64, across: f64) -> Mask {
        let [x0, y0, x1, y1] = bbox;
        let res = finest.min(across / (x1 - x0).max(y1 - y0).max(1e-6));
        let size = |d: f64| ((d * res) as i64 + 2).max(1) as usize;
        let (width, height) = (size(x1 - x0), size(y1 - y0));
        Mask { width, height, pixels: vec![0; width * height], x0, y0, res }
    }

    pub(super) fn to_pixels(&self, p: Pt) -> Pt {
        [(p[0] - self.x0) * self.res, (p[1] - self.y0) * self.res]
    }

    /// The value at a view point, 0 outside the picture.
    pub fn at(&self, p: Pt) -> u8 {
        let [x, y] = self.to_pixels(p).map(|c| c as i64);
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 { 0 } else { self.pixels[y as usize * self.width + x as usize] }
    }

    fn row(&mut self, x0: i32, y: i32, x1: i32, value: u8) {
        if y < 0 || y >= self.height as i32 || x1 < 0 {
            return;
        }
        let (from, to) = (x0.max(0) as usize, (x1 as usize).min(self.width - 1));
        if from <= to {
            let start = y as usize * self.width;
            self.pixels[start + from..=start + to].fill(value);
        }
    }

    /// Fills a triangle given in pixels, corners cut to whole pixels, its edges included. Pixel for pixel what the
    /// Pillow library does, which made this picture in the Python version: the outline of a view depends on it.
    pub(super) fn fill_triangle(&mut self, corners: [Pt; 3], value: u8) {
        let c = corners.map(|p| p.map(|v| v as i32));
        let mut edges: [Slope; 3] = [Slope::default(); 3];
        let mut count = 0;
        for i in 0..3 {
            let (p, q) = (c[i], c[(i + 1) % 3]);
            if p[1] == q[1] {
                self.row(p[0].min(q[0]), p[1], p[0].max(q[0]), value);
            } else {
                edges[count] = Slope::new(p, q);
                count += 1;
            }
        }
        let edges = &edges[..count];
        let (top, bottom) = (c[0][1].min(c[1][1]).min(c[2][1]), c[0][1].max(c[1][1]).max(c[2][1]));
        for y in top.max(0)..=bottom.min(self.height as i32) {
            let (mut xs, mut n) = ([0f32; 8], 0);
            for (i, edge) in edges.iter().enumerate() {
                if y < edge.ymin || y > edge.ymax {
                    continue;
                }
                let x = edge.at(y);
                xs[n] = x;
                n += 1;
                if y == edge.ymax && y < bottom {
                    // The edge below starts at the same point: counted twice, inside and outside stay in step.
                    xs[n] = x;
                    n += 1;
                    continue;
                }
                // Where two sides that lean the same way meet in a point, the row reaches on to touch the next row.
                let meets = |other: &&Slope| {
                    let ends_here = (y == edge.ymax && y == other.ymax) || (y == edge.ymin && y == other.ymin);
                    ends_here && ((edge.dx > 0.0 && other.dx > 0.0) || (edge.dx < 0.0 && other.dx < 0.0)) && x == other.at(y)
                };
                if let Some(other) = edges[..i].iter().find(meets) {
                    let near = if y == bottom { y - 1 } else { y + 1 };
                    let (a, b) = (edge.at(near), other.at(near));
                    xs[n - 1] = if (edge.dx > 0.0) == (y == edge.ymax) { (outward(a.max(b)) + 1.0).min(x) } else { (outward(a.min(b)) - 1.0).max(x) };
                }
            }
            let xs = &mut xs[..n];
            xs.sort_by(f32::total_cmp);
            for pair in xs.as_chunks::<2>().0 {
                self.row(outward(pair[0]) as i32, y, inward(pair[1]) as i32, value);
            }
        }
    }
}

/// To the nearest whole number, a half away from zero.
fn outward(x: f32) -> f32 {
    x.round()
}

/// To the nearest whole number, a half towards zero.
fn inward(x: f32) -> f32 {
    ((x.abs() - 0.5).ceil()).copysign(x)
}

/// A side of a triangle between two rows, in the single precision the original picture was made with.
#[derive(Clone, Copy, Default)]
struct Slope {
    p: [i32; 2],
    q: [i32; 2],
    ymin: i32,
    ymax: i32,
    dx: f32,
}

impl Slope {
    fn new(p: [i32; 2], q: [i32; 2]) -> Slope {
        Slope { p, q, ymin: p[1].min(q[1]), ymax: p[1].max(q[1]), dx: (q[0] - p[0]) as f32 / (q[1] - p[1]) as f32 }
    }

    /// Where the side crosses a row; at its ends exactly the corner, so that sides which meet there are seen to.
    fn at(&self, y: i32) -> f32 {
        if y == self.p[1] {
            self.p[0] as f32
        } else if y == self.q[1] {
            self.q[0] as f32
        } else {
            (y - self.p[1]) as f32 * self.dx + self.p[0] as f32
        }
    }
}

/// What lies nearest to the viewer at each pixel.
pub(super) struct DepthMap {
    width: usize,
    height: usize,
    near: Vec<f64>,
}

impl DepthMap {
    pub(super) fn new(width: usize, height: usize) -> DepthMap {
        DepthMap { width, height, near: vec![f64::NEG_INFINITY; width * height] }
    }

    /// Lays a triangle (corners in pixels, depth at each) into the picture; `won` gets every pixel where it is nearest.
    pub(super) fn lay(&mut self, px: [Pt; 3], dz: [f64; 3], mut won: impl FnMut(usize)) {
        let area = (px[1][0] - px[0][0]) * (px[2][1] - px[0][1]) - (px[2][0] - px[0][0]) * (px[1][1] - px[0][1]);
        if area.abs() < 1e-9 {
            return; // seen edge-on
        }
        let range = |axis: usize, size: usize| {
            let (lo, hi) = (px[0][axis].min(px[1][axis]).min(px[2][axis]), px[0][axis].max(px[1][axis]).max(px[2][axis]));
            ((lo as i64).max(0), (hi as i64 + 1).min(size as i64 - 1))
        };
        let ((cx0, cx1), (cy0, cy1)) = (range(0, self.width), range(1, self.height));
        for y in cy0..=cy1 {
            let gy = y as f64 + 0.5;
            for x in cx0..=cx1 {
                let gx = x as f64 + 0.5;
                let w0 = ((px[1][0] - gx) * (px[2][1] - gy) - (px[2][0] - gx) * (px[1][1] - gy)) / area;
                let w1 = ((px[2][0] - gx) * (px[0][1] - gy) - (px[0][0] - gx) * (px[2][1] - gy)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-6 || w1 < -1e-6 || w2 < -1e-6 {
                    continue;
                }
                let depth = w0 * dz[0] + w1 * dz[1] + w2 * dz[2];
                let at = y as usize * self.width + x as usize;
                if depth > self.near[at] + 1e-7 {
                    self.near[at] = depth;
                    won(at);
                }
            }
        }
    }
}

/// A triangle of the shaded view: corners in view coordinates with the depth of each.
#[derive(Debug, Clone, Copy)]
pub(super) struct Facet {
    pub p: [Pt; 3],
    pub dz: [f64; 3],
    pub depth: f64,
    pub tone: Tone,
    /// A piece that reaches a little under a nearer face: painted before all that is seen whole. (By its middle alone it
    /// could come after a long face in front of it.)
    pub under: bool,
}

/// The grey of a triangle, even or changing across it: what it is at the view's origin and how much it changes per mm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Tone {
    at: f64,
    slope: Pt,
}

impl Tone {
    pub(super) fn even(tone: f64) -> Tone {
        Tone { at: tone, slope: [0.0, 0.0] }
    }

    /// With these greys at the corners of a triangle; a sliver gets one grey all over.
    pub(super) fn across(p: [Pt; 3], tones: [f64; 3]) -> Tone {
        let (u, v) = (g::sub(p[1], p[0]), g::sub(p[2], p[0]));
        let area = g::cross(u, v);
        let long = longest_side(p);
        if area.abs() < 1e-3 * long * long {
            return Tone::even(num::sum(tones) / 3.0);
        }
        let (a, b) = (tones[1] - tones[0], tones[2] - tones[0]);
        let slope = [(a * v[1] - b * u[1]) / area, (b * u[0] - a * v[0]) / area];
        Tone { at: tones[0] - g::dot(slope, p[0]), slope }
    }

    fn of(self, q: Pt) -> f64 {
        self.at + g::dot(self.slope, q)
    }
}

/// The part of a polygon where the grey is at least `limit`, or at most when `below`.
fn toned(polygon: &[Pt], tone: Tone, limit: f64, below: bool) -> Vec<Pt> {
    let over = |q: Pt| if below { limit - tone.of(q) } else { tone.of(q) - limit };
    let mut out = Vec::with_capacity(polygon.len() + 1);
    for (i, &p) in polygon.iter().enumerate() {
        let q = polygon[(i + 1) % polygon.len()];
        let (dp, dq) = (over(p), over(q));
        if dp >= 0.0 {
            out.push(p);
        }
        if (dp > 0.0 && dq < 0.0) || (dp < 0.0 && dq > 0.0) {
            out.push(g::lerp(p, q, dp / (dp - dq)));
        }
    }
    out
}

impl Facet {
    /// The facet in pieces of one grey each, so fine that a curved surface shows no bands.
    pub(super) fn shades(&self, out: &mut Vec<Shade>) {
        const STEP: f64 = 4.0;
        let tones = self.p.map(|q| self.tone.of(q));
        let (lo, hi) = (tones[0].min(tones[1]).min(tones[2]), tones[0].max(tones[1]).max(tones[2]));
        let grey = |tone: f64| (tone as i64).clamp(0, 250) as u8;
        if hi - lo <= STEP {
            out.push(Shade { points: self.p, under: self.under, depth: self.depth, tone: grey(num::sum(tones) / 3.0) });
            return;
        }
        for k in (lo / STEP).floor() as i64..=(hi / STEP).floor() as i64 {
            let from = k as f64 * STEP;
            let band = toned(&toned(&self.p, self.tone, from, false), self.tone, from + STEP, true);
            for i in 1..band.len().saturating_sub(1) {
                out.push(Shade { points: [band[0], band[i], band[i + 1]], under: self.under, depth: self.depth, tone: grey(from + STEP / 2.0) });
            }
        }
    }
}

fn longest_side([a, b, c]: [Pt; 3]) -> f64 {
    g::dist(a, b).max(g::dist(b, c)).max(g::dist(c, a))
}

/// How much the depth changes per millimetre in the direction it changes most. Along a sliver it may hardly change though
/// the face falls away steeply across it.
fn steepness(p: [Pt; 3], dz: [f64; 3]) -> f64 {
    let range = dz[0].max(dz[1]).max(dz[2]) - dz[0].min(dz[1]).min(dz[2]);
    let along = range / longest_side(p).max(1e-9);
    let (u, v) = (g::sub(p[1], p[0]), g::sub(p[2], p[0]));
    let area = g::cross(u, v);
    if area.abs() < 1e-12 {
        return along;
    }
    let (a, b) = (dz[1] - dz[0], dz[2] - dz[0]);
    let gradient = [(a * v[1] - b * u[1]) / area, (b * u[0] - a * v[0]) / area];
    along.max(g::length(gradient).min(10.0))
}

fn middle([a, b, c]: [Pt; 3]) -> Pt {
    [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0]
}

/// The depth picture that tells which triangles are in front somewhere.
struct Front {
    map: DepthMap,
    x0: f64,
    y0: f64,
    span: f64,
    res: f64,
}

impl Front {
    fn in_front(&self, q: Pt, depth: f64, slack: f64) -> bool {
        let place = |c: f64, size: usize| ((c * self.res) as i64).max(0).min(size as i64 - 1) as usize;
        depth >= self.map.near[place(q[1] - self.y0, self.map.height) * self.map.width + place(q[0] - self.x0, self.map.width)] - slack
    }

    /// Is the triangle seen at its corners, its middle and the middle of its sides? In the order a, b, c, middle, ab, bc, ca.
    fn probes(&self, p: [Pt; 3], dz: [f64; 3]) -> [bool; 7] {
        let slack = 1.5 / self.res * steepness(p, dz) + 1e-4 * self.span;
        let half = |i: usize, j: usize| self.in_front(g::lerp(p[i], p[j], 0.5), (dz[i] + dz[j]) / 2.0, slack);
        [
            self.in_front(p[0], dz[0], slack),
            self.in_front(p[1], dz[1], slack),
            self.in_front(p[2], dz[2], slack),
            self.in_front(middle(p), num::sum(dz) / 3.0, slack),
            half(0, 1),
            half(1, 2),
            half(2, 0),
        ]
    }

    /// A triangle partly behind something, cut into four again and again; the pieces seen are kept.
    fn pieces(&self, p: [Pt; 3], dz: [f64; 3], level: u32, out: &mut Vec<([Pt; 3], [f64; 3], bool)>) {
        let front = self.probes(p, dz);
        let every = front.iter().all(|&f| f);
        if level == 0 || longest_side(p) * self.res < 3.0 {
            // Kept when any of it may be seen: a piece on the edge of what hides it is then painted a little too far,
            // under the nearer face, rather than leaving a gap.
            if front[..4].contains(&true) {
                out.push((p, dz, !every));
            }
            return;
        }
        if level <= 2 && every {
            out.push((p, dz, false)); // a small piece seen at every point tried: no need to cut it further
            return;
        }
        if level <= 2 && !front.contains(&true) {
            return;
        }
        let [a, b, c] = p;
        let (ab, bc, ca) = (g::lerp(a, b, 0.5), g::lerp(b, c, 0.5), g::lerp(c, a, 0.5));
        let (dab, dbc, dca) = ((dz[0] + dz[1]) / 2.0, (dz[1] + dz[2]) / 2.0, (dz[2] + dz[0]) / 2.0);
        for (tri, depths) in [([a, ab, ca], [dz[0], dab, dca]), ([ab, b, bc], [dab, dz[1], dbc]), ([ca, bc, c], [dca, dbc, dz[2]]), ([ab, bc, ca], [dab, dbc, dca])] {
            self.pieces(tri, depths, level - 1, out);
        }
    }
}

/// The triangles of which the viewer sees at least a part.
///
/// Shading is painted far to near, triangle by triangle. A face that lies wholly behind another must not be painted at
/// all: ordered by its middle alone, a small hidden triangle can come after the large one in front of it and show
/// through it, and whatever lies underneath shines through the joints between triangles as streaks on a flat face.
pub(super) fn seen(tris: Vec<Facet>) -> Vec<Facet> {
    if tris.is_empty() || tris.len() > MANY_TRIANGLES {
        return tris;
    }
    let [x0, y0, x1, y1] = g::box_of(tris.iter().flat_map(|t| &t.p));
    let span = (x1 - x0).max(y1 - y0).max(1e-6);
    let res = 16f64.min(900.0 / span);
    let (w, h) = (((x1 - x0) * res) as usize + 2, ((y1 - y0) * res) as usize + 2);
    let mut map = DepthMap::new(w, h);
    let mut owner = vec![usize::MAX; w * h];
    for (n, t) in tris.iter().enumerate() {
        map.lay(t.p.map(|q| [(q[0] - x0) * res, (q[1] - y0) * res]), t.dz, |at| owner[at] = n);
    }
    let mut owned = vec![0usize; tris.len()];
    for n in owner {
        if let Some(count) = owned.get_mut(n) {
            *count += 1;
        }
    }
    let front = Front { map, x0, y0, span, res };
    let mut kept = Vec::new();
    for (tri, owned) in tris.into_iter().zip(owned) {
        let [a, b, c] = tri.p;
        let long = longest_side(tri.p);
        let probes = front.probes(tri.p, tri.dz);
        let some = owned > 0 || probes.contains(&true);
        if long * res < 3.0 {
            // Too small to own a point of the picture: kept when it lies on the surface seen at its place.
            if some {
                kept.push(tri);
            }
            continue;
        }
        let area = ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0 * res * res;
        if probes.iter().all(|&f| f) && owned as f64 >= 0.9 * area - 1.5 * long * res - 2.0 {
            kept.push(tri); // seen whole, or nearly
        } else if some {
            let mut parts = Vec::new();
            front.pieces(tri.p, tri.dz, 4, &mut parts);
            kept.extend(parts.into_iter().map(|(p, dz, under)| Facet { p, dz, under, depth: num::sum(dz) / 3.0, tone: tri.tone }));
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask() -> Mask {
        Mask::new([0.0, 0.0, 10.0, 10.0], 1.0, 1400.0)
    }

    #[test]
    fn a_filled_triangle_holds_its_corners_and_middle() {
        let mut m = mask();
        m.fill_triangle([[1.0, 1.0], [9.0, 1.0], [1.0, 9.0]], 255);
        for p in [[1.5, 1.5], [9.0, 1.0], [1.0, 9.0], [4.0, 4.0]] {
            assert_eq!(m.at(p), 255, "{p:?}");
        }
        for p in [[0.5, 0.5], [8.0, 8.0], [-0.5, 3.0], [40.0, 3.0]] {
            assert_eq!(m.at(p), 0, "{p:?}");
        }
    }

    #[test]
    fn the_points_of_a_triangle_reach_the_next_row() {
        // Rows as Pillow 13 fills them.
        let mut wide = Mask::new([0.0, 0.0, 18.0, 6.0], 1.0, 1400.0);
        wide.fill_triangle([[2.0, 2.0], [13.0, 4.0], [-3.0, 3.0]], 1);
        let row = |y: usize| wide.pixels[y * wide.width..(y + 1) * wide.width].iter().map(|&p| if p > 0 { '#' } else { '.' }).collect::<String>();
        assert_eq!([row(2), row(3), row(4)], ["..#.................", "########............", ".........#####......"]);
    }

    #[test]
    fn a_sliver_is_as_steep_as_its_face() {
        // On the face z = 2x, along a line of equal depth.
        let p = [[0.0, 0.0], [0.01, 10.0], [0.0, 20.0]];
        assert!((steepness(p, p.map(|q| 2.0 * q[0])) - 2.0).abs() < 1e-9);
        assert_eq!(steepness([[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]], [0.0, 1.0, 2.0]), 1.0);
    }

    #[test]
    fn a_face_that_gets_darker_is_cut_into_even_greys() {
        let p = [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]];
        let mut out = vec![];
        Facet { p, under: false, dz: [0.0; 3], depth: 0.0, tone: Tone::across(p, [100.0, 120.0, 100.0]) }.shades(&mut out);
        let area = |s: &Shade| g::cross(g::sub(s.points[1], s.points[0]), g::sub(s.points[2], s.points[0])).abs() / 2.0;
        assert!((num::sum(out.iter().map(area)) - 50.0).abs() < 1e-9, "nothing is lost");
        assert_eq!(out.iter().map(|s| s.tone).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>(), [102, 106, 110, 114, 118]);
        // Where it is even, it stays whole.
        out.clear();
        Facet { p, under: false, dz: [0.0; 3], depth: 0.0, tone: Tone::even(200.0) }.shades(&mut out);
        assert_eq!((out.len(), out[0].tone), (1, 200));
    }

    #[test]
    fn the_nearer_triangle_wins_and_the_hidden_one_goes() {
        let facet = |size: f64, z: f64| Facet { under: false, p: [[0.0, 0.0], [size, 0.0], [0.0, size]], dz: [z; 3], depth: z, tone: Tone::even(200.0) };
        let kept = seen(vec![facet(20.0, 5.0), facet(5.0, 1.0)]);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].depth, 5.0);
    }
}
