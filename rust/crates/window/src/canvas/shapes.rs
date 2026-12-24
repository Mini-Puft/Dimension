//! A sheet's display list as the graphics card draws it: segments and triangles in sheet millimetres.
//!
//! Made once per sheet. Widths stay in millimetres, so panning and zooming need nothing new.

use std::collections::HashMap;
use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use dimension_output::{Prim, Scene, Shape};
use lyon_tessellation::path::Path;
use lyon_tessellation::{BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, VertexBuffers, math::point};

use dimension_geom::geom2d::{self as g, Box2, Pt, dist, lerp};

/// This many segments or triangles share one box; whole chunks outside the picture are not drawn.
const CHUNK: usize = 1024;

pub const ROUND_START: u32 = 1;
pub const ROUND_END: u32 = 2;
/// A level or upright line that may be moved by up to half a pixel, so that it is sharp on the screen.
pub const SNAP: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Segment {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub width: f32,
    pub colour: [u8; 4],
    /// 0 for nothing in particular, else the place in [`Shapes::items`] plus one.
    pub item: u32,
    pub flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Corner {
    pub at: [f32; 2],
    /// The colour, or the place in the picture as two 16 bit fractions.
    pub colour: [u8; 4],
    pub item: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Dark lines: where two overlap, the darker wins, so that the many joints of a curve do not thicken it.
    Lines,
    /// Lines lighter than what may lie under them.
    LightLines,
    Triangles,
    /// The picture with this number.
    Picture(usize),
}

/// A piece of the drawing order.
#[derive(Clone, Debug)]
pub struct Run {
    pub kind: Kind,
    /// Segments, or corners of triangles.
    pub chunks: Vec<(Range<u32>, Box2)>,
}

#[derive(Default)]
pub struct Shapes {
    pub segments: Vec<Segment>,
    pub corners: Vec<Corner>,
    pub runs: Vec<Run>,
    pub items: Vec<String>,
    /// Picture files.
    pub pictures: Vec<String>,
}

impl Shapes {
    pub fn of(scene: &Scene) -> Self {
        let mut made = Builder::default();
        for prim in &scene.prims {
            made.add(prim);
        }
        made.close();
        made.out
    }
}

/// What can be drawn as one: shapes of one colour in any order, or shapes of one kind in the order they come.
#[derive(Default)]
struct Builder {
    out: Shapes,
    places: HashMap<String, u32>,
    tessellator: FillTessellator,
    /// The colour the open batch has throughout, and what is in it.
    colour: Option<[u8; 3]>,
    lines_from: usize,
    corners_from: usize,
    open: bool,
}

/// Dark enough that "the darker wins" is what drawing on top would give.
fn dark(colour: [u8; 3]) -> bool {
    colour.iter().map(|c| u32::from(*c)).sum::<u32>() < 3 * 170
}

impl Builder {
    fn add(&mut self, prim: &Prim) {
        let colour = prim.rgb();
        let line = matches!(prim.shape, Shape::Line(_));
        let picture = matches!(prim.shape, Shape::Image(_));
        let (lines, fills) = (self.out.segments.len() > self.lines_from, self.out.corners.len() > self.corners_from);
        let one_kind = if line { !fills } else { !lines };
        // Light lines are drawn otherwise than dark ones, so they do not share a batch.
        let alike = self.colour == Some(colour) || (one_kind && (!line || self.colour.is_some_and(|c| dark(c) && dark(colour))));
        if self.open && (!alike || picture) {
            self.close();
        }
        if !self.open {
            self.open = true;
            self.colour = Some(colour);
        } else if self.colour != Some(colour) {
            // Still one kind: further colours may follow, the other kind may not.
            self.colour = if line { Some(colour) } else { None };
        }
        let item = self.place_of(prim.item.as_deref());
        let ink = [colour[0], colour[1], colour[2], 255];
        match &prim.shape {
            Shape::Line(points) => self.line(prim, points, ink, item),
            Shape::Fill(points) => self.fill(&[points.as_slice()], ink, item),
            Shape::Glyph(contours) => self.fill(&contours.iter().map(Vec::as_slice).collect::<Vec<_>>(), ink, item),
            Shape::Image([a, b, c, d]) => {
                let known = self.out.pictures.iter().position(|p| *p == prim.image);
                let number = known.unwrap_or_else(|| {
                    self.out.pictures.push(prim.image.clone());
                    self.out.pictures.len() - 1
                });
                let uv = |x: u16, y: u16| bytemuck::cast([x, y]);
                let corners = [(a, uv(0, u16::MAX)), (b, uv(u16::MAX, u16::MAX)), (c, uv(u16::MAX, 0)), (d, uv(0, 0))];
                for i in [0, 1, 2, 0, 2, 3] {
                    let (at, colour) = corners[i];
                    self.out.corners.push(Corner { at: at.map(|v| v as f32), colour, item: 0 });
                }
                self.finish(Kind::Picture(number), self.corners_from);
                (self.corners_from, self.open) = (self.out.corners.len(), false);
            }
        }
    }

    fn place_of(&mut self, item: Option<&str>) -> u32 {
        let Some(item) = item else { return 0 };
        if let Some(place) = self.places.get(item) {
            return *place;
        }
        self.out.items.push(item.to_owned());
        let place = self.out.items.len() as u32;
        self.places.insert(item.to_owned(), place);
        place
    }

    fn line(&mut self, prim: &Prim, points: &[Pt], colour: [u8; 4], item: u32) {
        let width = prim.width as f32;
        let mut put = |a: Pt, b: Pt, long: f64, flags: u32| {
            let level = (a[0] - b[0]).abs() < 1e-6 || (a[1] - b[1]).abs() < 1e-6;
            // The short pieces of a curve are left alone: moving the level ones would put a kink in it.
            let snap = if level && (points.len() <= 5 || long > 3.0) { SNAP } else { 0 };
            self.out.segments.push(Segment { a: a.map(|v| v as f32), b: b.map(|v| v as f32), width, colour, item, flags: flags | snap });
        };
        match prim.linetype.dashes() {
            None => {
                for (a, b) in points.windows(2).map(|w| (w[0], w[1])) {
                    put(a, b, dist(a, b), ROUND_START | ROUND_END);
                }
            }
            Some(pattern) => dashes(points, pattern, |a, b, flags, long| put(a, b, long, flags)),
        }
    }

    fn fill(&mut self, contours: &[&[Pt]], colour: [u8; 4], item: u32) {
        let corner = |at: Pt| Corner { at: at.map(|v| v as f32), colour, item };
        // Shaded faces and arrowheads are triangles already.
        if let &[&[a, b, c, ref rest @ ..]] = contours
            && (rest.is_empty() || (rest.len() == 1 && rest[0] == a))
        {
            self.out.corners.extend([a, b, c].map(corner));
            return;
        }
        let mut path = Path::builder();
        for contour in contours.iter().filter(|c| c.len() >= 3 && c.iter().flatten().all(|v| v.is_finite())) {
            path.begin(point(contour[0][0] as f32, contour[0][1] as f32));
            for p in &contour[1..] {
                path.line_to(point(p[0] as f32, p[1] as f32));
            }
            path.close();
        }
        let mut buffers: VertexBuffers<Corner, u32> = VertexBuffers::new();
        let mut output = BuffersBuilder::new(&mut buffers, |v: FillVertex| Corner { at: v.position().to_array(), colour, item });
        let options = FillOptions::default().with_fill_rule(FillRule::NonZero).with_tolerance(0.001);
        // An outline that cannot be filled is left out, as the other writers do.
        if self.tessellator.tessellate_path(&path.build(), &options, &mut output).is_ok() {
            self.out.corners.extend(buffers.indices.iter().map(|&i| buffers.vertices[i as usize]));
        }
    }

    /// End the batch: its lines first, then its triangles.
    fn close(&mut self) {
        let lines = if self.colour.is_none_or(dark) { Kind::Lines } else { Kind::LightLines };
        self.finish(lines, self.lines_from);
        self.finish(Kind::Triangles, self.corners_from);
        (self.lines_from, self.corners_from) = (self.out.segments.len(), self.out.corners.len());
        self.open = false;
    }

    fn finish(&mut self, kind: Kind, from: usize) {
        let f = |p: [f32; 2]| p.map(f64::from);
        let boxed = |start: usize, len: usize, bounds: Box2| (start as u32..(start + len) as u32, bounds);
        let chunks: Vec<_> = match kind {
            Kind::Lines | Kind::LightLines => {
                let widest = |c: &[Segment]| c.iter().fold(0.0_f32, |w, s| w.max(s.width));
                let bounds = |c: &[Segment]| g::box_grow(around(c.iter().flat_map(|s| [f(s.a), f(s.b)])), f64::from(widest(c)));
                self.out.segments[from..].chunks(CHUNK).enumerate().map(|(i, c)| boxed(from + i * CHUNK, c.len(), bounds(c))).collect()
            }
            Kind::Triangles | Kind::Picture(_) => {
                let size = 3 * CHUNK;
                let bounds = |c: &[Corner]| around(c.iter().map(|v| f(v.at)));
                self.out.corners[from..].chunks(size).enumerate().map(|(i, c)| boxed(from + i * size, c.len(), bounds(c))).collect()
            }
        };
        if !chunks.is_empty() {
            self.out.runs.push(Run { kind, chunks });
        }
    }
}

/// The box round some points.
fn around(points: impl Iterator<Item = Pt>) -> Box2 {
    points.map(|[x, y]| [x, y, x, y]).reduce(g::box_union).unwrap_or_default()
}

/// Cut a polyline into the strokes of a dash pattern (millimetres: line, gap, line, gap), running on round its corners.
/// Strokes have square ends; where one turns a corner, the joint is round.
fn dashes(points: &[Pt], pattern: &[f64], mut put: impl FnMut(Pt, Pt, u32, f64)) {
    let (mut place, mut left) = (0, pattern[0]);
    let mut begun = false;
    for (a, b) in points.windows(2).map(|w| (w[0], w[1])) {
        let length = dist(a, b);
        let mut from = 0.0;
        while from < length {
            let to = (from + left).min(length);
            let ends = left <= length - from;
            if place % 2 == 0 && to > from {
                let flags = if begun { ROUND_START } else { 0 } | if ends { 0 } else { ROUND_END };
                put(lerp(a, b, from / length), lerp(a, b, to / length), flags, length);
                begun = true;
            }
            left -= to - from;
            from = to;
            if ends {
                place = (place + 1) % pattern.len();
                left = pattern[place];
                begun = false;
            }
        }
    }
}


#[cfg(test)]
mod tests {
    use dimension_output::Linetype;

    use super::*;

    fn line(points: &[Pt]) -> Prim {
        Prim::new(Shape::Line(points.to_vec()))
    }

    fn shapes(prims: Vec<Prim>) -> Shapes {
        Shapes::of(&Scene { width: 100., height: 100., prims, ..Scene::default() })
    }

    #[test]
    fn dashes_run_on_round_a_corner() {
        let mut found = Vec::new();
        dashes(&[[0., 0.], [4., 0.], [4., 10.]], &[3., 1.5], |a, b, flags, _| found.push((a, b, flags)));
        assert_eq!(found[0], ([0., 0.], [3., 0.], 0));
        assert_eq!(found[1], ([4., 0.5], [4., 3.5], 0), "the gap goes round the corner");
        let mut found = Vec::new();
        dashes(&[[0., 0.], [2., 0.], [2., 10.]], &[3., 1.5], |a, b, flags, _| found.push((a, b, flags)));
        assert_eq!(found[..2], [([0., 0.], [2., 0.], ROUND_END), ([2., 0.], [2., 1.], ROUND_START)], "one stroke, bent");
    }

    #[test]
    fn drawing_order_is_kept_where_it_shows() {
        let square = |gray| Prim { gray, ..Prim::new(Shape::Fill(g::box_poly([0., 0., 10., 10.]).to_vec())) };
        // Black line, black fill: one batch. White paper over them, then a black line on top: two more.
        let made = shapes(vec![line(&[[0., 0.], [5., 5.]]), square(0), line(&[[1., 0.], [5., 5.]]), square(255), line(&[[2., 0.], [5., 5.]])]);
        let runs: Vec<_> = made.runs.iter().map(|r| (r.kind, r.chunks[0].0.clone())).collect();
        assert_eq!(runs, [(Kind::Lines, 0..2), (Kind::Triangles, 0..6), (Kind::Triangles, 6..12), (Kind::Lines, 2..3)]);
        // A shaded face in many greys is one batch, in the order it came.
        assert_eq!(shapes((0..200).map(square).collect()).runs.len(), 1);
        assert_eq!(shapes(vec![square(0), square(9), line(&[[0., 0.], [1., 1.]])]).runs.len(), 2);
    }

    #[test]
    fn a_letter_keeps_its_hole_and_items_are_numbered() {
        let ring = |b: Box2, turn: bool| { let mut c = g::box_poly(b).to_vec(); if turn { c.reverse(); } c };
        let glyph = Prim { item: Some("n1".into()), ..Prim::new(Shape::Glyph(vec![ring([0., 0., 10., 10.], false), ring([2., 2., 8., 8.], true)])) };
        let made = shapes(vec![glyph.clone(), glyph, line(&[[0., 0.], [1., 0.]])]);
        let area: f32 = made.corners.chunks(3).map(|t| ((t[1].at[0] - t[0].at[0]) * (t[2].at[1] - t[0].at[1]) - (t[2].at[0] - t[0].at[0]) * (t[1].at[1] - t[0].at[1])).abs() / 2.).sum();
        assert!((area - 2. * 64.).abs() < 0.01, "{area}");
        assert_eq!((made.items.as_slice(), made.corners[0].item, made.segments[0].item), (["n1".to_owned()].as_slice(), 1, 0));
        assert_eq!(made.segments[0].flags, ROUND_START | ROUND_END | SNAP);
        assert_eq!(shapes(vec![Prim { linetype: Linetype::Hidden, ..line(&[[0., 0.], [9., 0.]]) }]).segments.len(), 2);
    }
}
