//! Exact hidden-line removal: which lines of a shape a viewer sees, and which lie behind it.
//!
//! The lines are the edges of the shape and the outlines of its round faces, both as exact curves. Each is cut where
//! it crosses, in the view, the border of something nearer; between two cuts nothing changes, so one line of sight
//! decides for the whole stretch. All of it follows from the mathematics of the surfaces: lines on cylinders and
//! cones, circles on balls, a closed formula on rings, and traced curves on free-form faces.

mod cover;
mod fast;
mod form;
mod grid;
mod many;
mod meet;
mod model;
mod path;
mod roots;
mod scene;
mod trace;
mod vec;

use std::time::Instant;

use dimension_solid::Shape;

pub use fast::{FastModel, hidden_lines_fast};
pub use model::Model;
pub use vec::{V2, V3, View};

use cover::{Cover, FRONT};
use grid::Grid;
use path::Path;
use scene::{Origin, Piece, Role, Scene};

pub type Polyline = Vec<V2>;

/// Lines in the view: across along `right`, up along `eye` x `right`, measured from the model's origin.
#[derive(Debug, Clone)]
pub struct Lines<T> {
    pub visible: Vec<T>,
    pub hidden: Vec<T>,
    /// Visible edges where two faces run smoothly into each other; only when asked for.
    pub smooth: Vec<T>,
}

impl<T> Default for Lines<T> {
    fn default() -> Self {
        Lines { visible: Vec::new(), hidden: Vec::new(), smooth: Vec::new() }
    }
}

/// What a line of the view is in the part. Numbers count from 1, as everywhere outside the kernel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Edge(usize),
    /// The outline of a round face.
    Outline(usize),
}

/// A line of the view that is seen, or hidden, as a whole.
#[derive(Debug, Clone)]
pub struct Line {
    pub source: Source,
    /// The parameters of its ends; on an edge, those of the edge's curve.
    pub range: [f64; 2],
    /// The point half way in `range`: right, up and towards the viewer.
    pub middle: V3,
    pub points: Polyline,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewError(pub String);

impl ViewError {
    fn directions() -> ViewError {
        ViewError("The directions of the view do not fit together.".into())
    }
}

impl std::fmt::Display for ViewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ViewError {}

/// Lines shorter than this, in millimetres, are not drawn.
const SHORTEST: f64 = 1e-4;
/// Changes closer together than this are one change.
const SLIVER: f64 = 2e-5;
/// The same on outlines that are not lines or circles, whose ends are only known by iteration.
const SLIVER_TRACED: f64 = 5e-3;

/// Exact hidden lines seen from `eye` (a direction from the part to the viewer) with `right` across the paper.
pub fn hidden_lines(shape: &Shape, eye: V3, right: V3, deflection: f64, smooth: bool) -> Result<Lines<Polyline>, ViewError> {
    let lines = Model::new(shape).lines(eye, right, deflection, smooth)?;
    let points = |l: Vec<Line>| l.into_iter().map(|l| l.points).collect();
    Ok(Lines { visible: points(lines.visible), hidden: points(lines.hidden), smooth: points(lines.smooth) })
}

impl Model<'_> {
    /// The lines of one view, each with the edge or face it comes from. Edges come first, in the order of their
    /// numbers, then outlines in the order of the faces.
    pub fn lines(&self, eye: V3, right: V3, deflection: f64, smooth: bool) -> Result<Lines<Line>, ViewError> {
        self.lines_until(eye, right, deflection, smooth, None).map(Option::unwrap_or_default)
    }

    /// The same, but given up at a certain time: then there are none.
    pub fn lines_until(&self, eye: V3, right: V3, deflection: f64, smooth: bool, until: Option<Instant>) -> Result<Option<Lines<Line>>, ViewError> {
        let view = View::new(eye, right).ok_or_else(ViewError::directions)?;
        let Some(scene) = Scene::new(self, view, until) else { return Ok(None) };
        let judge = Judge::new(&scene);
        let mut out = Lines::default();
        let wanted: Vec<&Piece> = scene.pieces.iter().filter(|p| p.role == Role::Line || (p.role == Role::Tangent && smooth)).collect();
        let Some(stretches) = many::each_until(until, wanted.len(), |i| judge.stretches(wanted[i])) else { return Ok(None) };
        for (piece, stretches) in wanted.into_iter().zip(stretches) {
            for (range, hidden) in stretches {
                let list = match (piece.role, hidden) {
                    (Role::Tangent, true) => continue,
                    (Role::Tangent, false) => &mut out.smooth,
                    (_, true) => &mut out.hidden,
                    (_, false) => &mut out.visible,
                };
                let points = path::draw(&piece.path, &piece.look, range, deflection.max(1e-6));
                if points.windows(2).map(|w| vec::dist2(w[0], w[1])).sum::<f64>() <= SHORTEST {
                    continue;
                }
                let source = match piece.origin {
                    Origin::Edge(e) => Source::Edge(e + 1),
                    Origin::Outline(f) => Source::Outline(f + 1),
                };
                list.push(Line { source, range, middle: piece.path.at((range[0] + range[1]) / 2.0), points });
            }
        }
        Ok(Some(out))
    }
}

/// Decides along each piece what is seen.
struct Judge<'s, 'a> {
    scene: &'s Scene<'a>,
    cover: Cover<'s, 'a>,
    /// The pieces across which the cover changes.
    borders: Vec<usize>,
    grid: Grid,
    sheets: Grid,
}

fn flat_box(p: &Piece) -> [V2; 2] {
    [[p.lo[0] - 1e-6, p.lo[1] - 1e-6], [p.hi[0] + 1e-6, p.hi[1] + 1e-6]]
}

impl<'s, 'a> Judge<'s, 'a> {
    fn new(scene: &'s Scene<'a>) -> Judge<'s, 'a> {
        let borders: Vec<usize> = (0..scene.pieces.len()).filter(|&i| scene.pieces[i].step != 0).collect();
        let boxes: Vec<_> = borders.iter().map(|&i| flat_box(&scene.pieces[i])).collect();
        // Only parts of different bodies can go through each other.
        let sheets: Vec<_> = if scene.model.bodies > 1 { scene.sheets.iter().map(|s| [s.lo, s.hi]).collect() } else { Vec::new() };
        Judge { cover: Cover::new(scene), grid: Grid::new(&boxes), sheets: Grid::new(&sheets), borders, scene }
    }

    /// The parts of a piece between which it comes out from behind something or goes there, and whether each is hidden.
    fn stretches(&self, piece: &Piece) -> Vec<([f64; 2], bool)> {
        let [t0, t1] = piece.t;
        let mut cuts: Vec<f64> = Vec::new();
        let mut near = Vec::new();
        let around = flat_box(piece);
        let apart = |lo: V2, hi: V2| (0..2).any(|k| lo[k] > around[1][k] || hi[k] < around[0][k]);
        self.grid.meeting(around, &mut near);
        for &i in &near {
            let other = &self.scene.pieces[self.borders[i as usize]];
            if other.hi[2] < piece.lo[2] - FRONT || std::ptr::eq(other, piece) || apart([other.lo[0], other.lo[1]], [other.hi[0], other.hi[1]]) {
                continue;
            }
            meet::meets(piece, other, &mut |t, s| {
                // What passes behind changes nothing.
                if t > t0 && t < t1 && other.path.at(s)[2] > piece.path.at(t)[2] - 10.0 * FRONT {
                    cuts.push(t);
                }
            });
        }
        self.sheets.meeting(around, &mut near);
        for &i in &near {
            let sheet = &self.scene.sheets[i as usize];
            if sheet.solid != piece.solid && sheet.top > piece.lo[2] && !apart(sheet.lo, sheet.hi) {
                meet::pierces(piece, &sheet.form, &mut |t| {
                    if t > t0 && t < t1 {
                        cuts.push(t);
                    }
                });
            }
        }
        cuts.sort_by(f64::total_cmp);
        cuts.push(t1);
        // Cuts that lie on one place in the view are one.
        let at = |t: f64| vec::flat(piece.path.at(t));
        let mut out: Vec<([f64; 2], bool)> = Vec::new();
        let (mut from, mut p) = (t0, at(t0));
        let end = at(t1);
        let sliver = if matches!(piece.path, Path::Trace(_) | Path::Rim(_)) { SLIVER_TRACED } else { SLIVER };
        for (i, &t) in cuts.iter().enumerate() {
            let last = i + 1 == cuts.len();
            let q = at(t);
            let middle = || at((from + t) / 2.0);
            let short = vec::dist2(p, q) < sliver && vec::dist2(p, middle()) < sliver;
            if short || (!last && vec::dist2(q, end) < sliver && vec::dist2(at((t + t1) / 2.0), end) < sliver) {
                if last && let Some(before) = out.last_mut() {
                    before.0[1] = t1;
                }
                if !(last && out.is_empty()) {
                    continue;
                }
            }
            let hidden = self.cover.hides(piece, (from + t) / 2.0);
            match out.last_mut() {
                Some(before) if before.1 == hidden => before.0[1] = t,
                _ => out.push(([from, t], hidden)),
            }
            (from, p) = (t, q);
        }
        out
    }
}
