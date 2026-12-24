//! Cutting a body for a section view.

use std::time::{Duration, Instant};

use dimension_shape::{Shape, limit};
use serde::{Deserialize, Serialize};

use crate::body::{Body, FaceKind};
use crate::error::{Error, Result};
use crate::vec::{Vec3, add, cross, dot, mul, sub, unit};

/// The window of a broken-out section: half sizes `u` along `right` and `v` square to it, about the plane's point.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub right: Vec3,
    pub u: f64,
    pub v: f64,
}

/// One stretch of an offset section: the plane passes through `point` between `lo` and `hi` along the section line.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub point: Vec3,
    pub lo: f64,
    pub hi: f64,
}

/// An aligned section: the half of the part on the far side of the plane's point is turned by `angle` degrees about
/// `axis` into line with the half on the `keep` side.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Swing {
    pub axis: Vec3,
    pub keep: Vec3,
    pub angle: f64,
    /// Points from the centre to the feature that is swung. The swung piece is then the half of the part on that side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arm: Option<Vec3>,
}

/// What to remove from a body: everything on the `normal` side of the plane through `point`, or less of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cut {
    pub point: Vec3,
    pub normal: Vec3,
    /// Half section: only the quarter on this side of `point`.
    pub side: Option<Vec3>,
    /// Broken-out section: only a rectangular window in front of the plane.
    pub window: Option<Window>,
    /// Offset section: the plane steps sideways along `along`; each stretch removes its own slab.
    pub steps: Vec<Step>,
    pub along: Option<Vec3>,
}

/// Loops of 3D points of each cut face, the outer one first, then any openings.
pub type Loops3 = Vec<Vec<Vec<Vec3>>>;

/// Seconds that one body may take to be cut, and all bodies of a section together. When these are used up, each body
/// that is left still gets the last.
const BODY_LIMIT: f64 = 30.0;
const SECTION_LIMIT: f64 = 120.0;
const LEAST_LIMIT: f64 = 2.0;

/// Which part of a shape a tool leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leaves {
    Outside,
    Common,
}

/// How far files may write a corner or an edge off its faces, in millimetres, without being called damaged.
const LOOSE: f64 = 0.005;

/// What does the cutting: the geometry kernel, see [`kernel`], or in tests something that fails where it is told to.
pub type Knife<'a> = &'a dyn Fn(Leaves, &Shape, &Shape) -> Option<Shape>;

pub fn kernel(leaves: Leaves, shape: &Shape, tool: &Shape) -> Option<Shape> {
    match leaves {
        Leaves::Outside => shape.cut(tool),
        Leaves::Common => shape.common(tool),
    }
    .ok()
}

/// Cuts body after body, so that a difficult one fails by itself.
struct Bench<'a> {
    knife: Knife<'a>,
    started: Instant,
    /// How far a plane may be moved without the section being another.
    tol: f64,
    /// Bodies that were cut a hair beside the plane, and bodies that could not be cut.
    retried: usize,
    left_out: usize,
}

impl<'a> Bench<'a> {
    fn new(knife: Knife<'a>, size: f64) -> Bench<'a> {
        Bench { knife, started: Instant::now(), tol: 1e-5 * size.max(1.0), retried: 0, left_out: 0 }
    }

    /// Tries a cut in its place, and where our own kernel cannot make it exactly there, for a corner that the plane all
    /// but touches, a hair beside.
    fn attempt<T>(&mut self, cut: impl Fn(Knife, f64) -> Option<T>) -> Option<T> {
        // Files write corners and edges up to some thousandths of a millimetre off. The last step leads out of that.
        let far = 3.0 + LOOSE / self.tol;
        let shifts = if cfg!(feature = "occt") { &[0.0][..] } else { &[0.0, 0.3, -0.3, 0.9, -0.9, far, -far] };
        let left = SECTION_LIMIT - self.started.elapsed().as_secs_f64();
        let limit = Duration::from_secs_f64(left.clamp(LEAST_LIMIT, BODY_LIMIT));
        let made = limit::within(limit, || shifts.iter().enumerate().find_map(|(n, k)| Some((n, cut(self.knife, k * self.tol)?))));
        let (tries, made) = made.flatten()?;
        self.retried += usize::from(tries > 0);
        Some(made)
    }

    /// The same for one body of several, which is left out when nothing helps.
    fn attempt_one<T>(&mut self, cut: impl Fn(Knife, f64) -> Option<T>) -> Option<T> {
        let made = self.attempt(cut);
        self.left_out += usize::from(made.is_none());
        made
    }
}

/// Makes the cut. Returns the cut body, its ids starting with `prefix`, and the cut faces on the plane, ready to hatch.
pub fn cut_body(body: &Body, cut: &Cut, prefix: &str) -> Result<(Body, Loops3)> {
    section_body(body, cut, None, prefix, &kernel)
}

/// The same for any section: an aligned one is turned into line first.
pub(crate) fn section_body(body: &Body, cut: &Cut, aligned: Option<&Swing>, prefix: &str, knife: Knife) -> Result<(Body, Loops3)> {
    let mut bench = Bench::new(knife, body.size());
    let (mut done, loops) = match aligned {
        Some(swing) => {
            let turned = aligned_shape(&body.shape, cut.point, swing, body.size() * 4.0 + 10.0, &mut bench)?;
            cut_with(&Body::new(turned, "")?, cut, prefix, &mut bench)?
        }
        None => cut_with(body, cut, prefix, &mut bench)?,
    };
    (done.left_out, done.retried) = (bench.left_out, bench.retried);
    Ok((done, loops))
}

/// For an aligned section: the half of the part on the far side of `point` turned about the axis into line with the near half.
fn aligned_shape(shape: &Shape, point: Vec3, swing: &Swing, reach: f64, bench: &mut Bench) -> Result<Shape> {
    let failed = || Error::new("The part could not be divided for an aligned section. Try a centre or a feature a little to one side.");
    let count = shape.solid_count();
    if count < 2 {
        return bench.attempt(|knife, by| aligned_part(shape, point, swing, reach, knife, by)).ok_or_else(failed);
    }
    if cfg!(feature = "occt")
        && let Some(done) = bench.attempt(|knife, by| aligned_part(shape, point, swing, reach, knife, by))
    {
        return Ok(done);
    }
    // Part by part: a bolt that is not where the swing brings its hole would else weld the parts it crosses into one.
    let mut parts = Vec::new();
    for part in (0..count).filter_map(|n| shape.solid(n)) {
        parts.extend(bench.attempt_one(|knife, by| aligned_part(&part, point, swing, reach, knife, by)));
    }
    if parts.is_empty() {
        return Err(failed());
    }
    parts.retain(|part| part.solid_count() > 0);
    Ok(Shape::compound(&parts)?)
}

/// `by` moves the plane that divides the part, for both halves alike.
fn aligned_part(shape: &Shape, point: Vec3, swing: &Swing, reach: f64, knife: Knife, by: f64) -> Option<Shape> {
    let keep = unit(swing.keep);
    let beside = add(point, mul(keep, by));
    let near = Shape::half_space(beside, keep, reach, true).ok()?;
    let far = match swing.arm {
        // The swung piece is the half of the part on the feature's side of the centre: once turned it fills exactly
        // the other half, so nothing behind the cutting plane is missing or doubled.
        Some(arm) => Shape::half_space(sub(point, mul(unit(arm), by)), unit(arm), reach, true).ok()?,
        None => Shape::half_space(beside, keep, reach, false).ok()?,
    };
    let kept = knife(Leaves::Common, shape, &near)?;
    let turned = knife(Leaves::Common, shape, &far)?.moved(point, unit(swing.axis), swing.angle.to_radians(), [0.0; 3]).ok()?;
    // Join the two pieces so no line shows where they meet (ASME Y14.3: the bend of the plane is not drawn).
    if swing.arm.is_some()
        && let Ok(joined) = kept.fuse(&turned)
    {
        return Some(joined);
    }
    Shape::compound(&[kept, turned]).ok()
}

/// What a section takes away: everything in front of a plane, or blocks in front of it.
struct Tools {
    normal: Vec3,
    reach: f64,
    /// Along the section line, and square to it and the normal.
    across: [Vec3; 2],
    pieces: Vec<Piece>,
}

/// `size` is along `across[0]`, the normal and `across[1]`. Without one it is the whole half space.
struct Piece {
    origin: Vec3,
    size: Option<Vec3>,
}

/// How a body lies to the tools.
#[derive(PartialEq, Eq)]
enum Lies {
    Clear,
    Within,
    Across,
}

impl Tools {
    fn new(cut: &Cut, reach: f64) -> Result<Tools> {
        let normal = unit(cut.normal);
        let point = cut.point;
        let frame = |along: Vec3| {
            let sx = unit(sub(along, mul(normal, dot(along, normal))));
            [sx, cross(sx, normal)]
        };
        let (across, pieces) = if !cut.steps.is_empty() {
            let along = cut.along.ok_or_else(|| Error::new("An offset section needs the direction its cutting plane steps along."))?;
            let [sx, third] = frame(along);
            let slab = |s: &Step| {
                let at = dot(s.point, sx);
                let (lo, hi) = (s.lo.max(at - reach), s.hi.min(at + reach));
                Piece { origin: sub(add(s.point, mul(sx, lo - at)), mul(third, reach)), size: Some([hi - lo, reach, 2.0 * reach]) }
            };
            ([sx, third], cut.steps.iter().map(slab).collect())
        } else if let Some(side) = cut.side {
            let [sx, third] = frame(side);
            ([sx, third], vec![Piece { origin: sub(point, mul(third, reach)), size: Some([reach, reach, 2.0 * reach]) }])
        } else if let Some(w) = cut.window {
            let sx = unit(w.right);
            let third = cross(sx, normal);
            ([sx, third], vec![Piece { origin: sub(sub(point, mul(sx, w.u)), mul(third, w.v)), size: Some([2.0 * w.u, reach, 2.0 * w.v]) }])
        } else {
            ([[0.0; 3]; 2], vec![Piece { origin: point, size: None }])
        };
        Ok(Tools { normal, reach, across, pieces })
    }

    /// The tools as shapes, moved by a hair: a plane along its normal, blocks sideways too, as it may be a side of theirs
    /// that all but touches a corner.
    fn shapes(&self, by: f64) -> Option<Vec<Shape>> {
        let [sx, third] = self.across;
        let to = add(mul(self.normal, by), add(mul(sx, 0.7 * by), mul(third, 0.5 * by)));
        let shape = |p: &Piece| match p.size {
            Some(size) => Shape::block(add(p.origin, to), third, sx, size),
            None => Shape::half_space(add(p.origin, to), self.normal, self.reach, true),
        };
        self.pieces.iter().map(shape).collect::<std::result::Result<_, _>>().ok()
    }

    fn cut(&self, shape: &Shape, knife: Knife, by: f64) -> Option<Shape> {
        self.shapes(by)?.iter().try_fold(shape.clone(), |shape, tool| knife(Leaves::Outside, &shape, tool))
    }

    /// Told from the box round the body alone.
    fn side_of(&self, solid: &Shape) -> Result<Lies> {
        let b = solid.bbox()?;
        let corners: [Vec3; 8] = std::array::from_fn(|k| [b[if k & 4 == 0 { 0 } else { 3 }], b[if k & 2 == 0 { 1 } else { 4 }], b[if k & 1 == 0 { 2 } else { 5 }]]);
        let along = |p: &Piece, d: Vec3| corners.iter().map(|&c| dot(sub(c, p.origin), d)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x), hi.max(x)));
        const NEAR: f64 = 1e-9;
        let one = |p: &Piece| {
            let (lo, hi) = along(p, self.normal);
            if hi <= NEAR {
                return Lies::Clear;
            }
            let Some([width, _, height]) = p.size else { return if lo >= -NEAR { Lies::Within } else { Lies::Across } };
            let [(l0, h0), (l1, h1)] = self.across.map(|d| along(p, d));
            if h0 <= NEAR || l0 >= width - NEAR || h1 <= NEAR || l1 >= height - NEAR {
                Lies::Clear
            } else if lo >= -NEAR && l0 >= -NEAR && h0 <= width + NEAR && l1 >= -NEAR && h1 <= height + NEAR {
                Lies::Within
            } else {
                Lies::Across
            }
        };
        let all: Vec<Lies> = self.pieces.iter().map(one).collect();
        Ok(if all.contains(&Lies::Within) {
            Lies::Within
        } else if all.contains(&Lies::Across) {
            Lies::Across
        } else {
            Lies::Clear
        })
    }
}

fn cut_with(body: &Body, cut: &Cut, prefix: &str, bench: &mut Bench) -> Result<(Body, Loops3)> {
    let normal = unit(cut.normal);
    let tools = Tools::new(cut, body.size() * 4.0 + 10.0)?;
    let planes: Vec<Vec3> = if cut.steps.is_empty() { vec![cut.point] } else { cut.steps.iter().map(|s| s.point).collect() };
    let plain = cut.steps.is_empty() && cut.side.is_none() && cut.window.is_none();
    // For each solid of the result, in order: the part of the assembly it came from.
    let mut origin_of: Vec<usize> = Vec::new();
    let failed = || Error::new("The section cut failed on this model. Try a cutting plane a little to one side.");
    // OpenCascade is given a whole assembly to take blocks out of, as it always was, and its bodies only if that fails.
    let whole = body.solids < 2 || cfg!(feature = "occt") && !plain;
    let whole = whole.then(|| bench.attempt(|knife, by| tools.cut(&body.shape, knife, by))).flatten();
    let shape = match whole {
        Some(shape) => shape,
        None if body.solids < 2 => return Err(failed()),
        None => cut_assembly(body, &tools, &mut origin_of, bench)?,
    };
    if !plain {
        origin_of.clear(); // the pieces of these sections are lined each by itself
    }
    let mut done = Body::new(shape, prefix)?;
    if done.faces.is_empty() {
        return Err(Error::new("The cutting plane does not pass through the part."));
    }
    let (mut loops, mut parts) = (Vec::new(), Vec::new());
    for face in done.faces.values().filter(|f| f.kind == FaceKind::Plane) {
        let Some(n) = face.normal else { continue };
        if (dot(n, normal).abs() - 1.0).abs() > 1e-6 || planes.iter().all(|&q| dot(sub(face.centroid, q), normal).abs() > bench.tol) {
            continue;
        }
        let rings = done.shape.face_loops(face.number)?;
        if rings.is_empty() {
            continue;
        }
        loops.push(rings);
        let piece = done.face_solid.get(&face.id).copied().unwrap_or(0);
        parts.push(if origin_of.len() == done.solids { origin_of.get(piece).copied().unwrap_or(piece) } else { piece });
    }
    done.loop_parts = parts;
    Ok((done, loops))
}

/// Bodies clear of the tools are kept as they are, bodies wholly in front of the plane are dropped, and only the bodies
/// the plane passes through are cut.
fn cut_assembly(body: &Body, tools: &Tools, origin_of: &mut Vec<usize>, bench: &mut Bench) -> Result<Shape> {
    let mut kept = Vec::new();
    let before = bench.left_out;
    for (number, solid) in (0..body.solids).filter_map(|n| body.shape.solid(n).map(|s| (n, s))) {
        let piece = match tools.side_of(&solid)? {
            Lies::Clear => solid,
            Lies::Within => continue,
            Lies::Across => match bench.attempt_one(|knife, by| tools.cut(&solid, knife, by)) {
                Some(piece) => piece,
                None => continue,
            },
        };
        origin_of.extend(std::iter::repeat_n(number, piece.solid_count()));
        kept.push(piece);
    }
    if kept.is_empty() {
        let why = if bench.left_out > before { "None of the bodies could be cut there. Try a cutting plane a little to one side." } else { "The cutting plane does not pass through the assembly." };
        return Err(Error::new(why));
    }
    Ok(Shape::compound(&kept)?)
}

/// What to tell whoever is drawing when bodies are missing in a section.
pub(crate) fn left_out_note(count: usize, cut: &Cut, label: &str) -> Option<String> {
    let what = match count {
        0 => return None,
        1 => "One body of the assembly could not be cut and is".to_owned(),
        n => format!("{n} bodies of the assembly could not be cut and are"),
    };
    // The letters of a broken-out section stand nowhere on the sheet: they are B and the id of its view.
    let place = match label.strip_prefix('B').filter(|_| cut.window.is_some()) {
        Some(view) => format!("the broken-out section of view {view}"),
        None => format!("section {label}"),
    };
    Some(format!("{what} missing in {place}. Move the cutting plane a little to one side."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(at: f64) -> Shape {
        Shape::block([at, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [30.0, 20.0, 10.0]).unwrap()
    }

    #[test]
    fn a_block_cut_in_half() {
        let body = Body::new(block(0.0), "").unwrap();
        let cut = Cut { point: [15.0, 10.0, 5.0], normal: [0.0, -1.0, 0.0], ..Default::default() };
        let (half, loops) = cut_body(&body, &cut, "A:").unwrap();
        assert!((half.shape.volume() - 3000.0).abs() < 1e-6);
        assert_eq!((loops.len(), loops[0].len(), &half.loop_parts), (1, 1, &vec![0]));
        assert!(half.faces.keys().all(|id| id.starts_with("A:F")));
        let quarter = Cut { side: Some([1.0, 0.0, 0.0]), ..cut.clone() };
        assert!((cut_body(&body, &quarter, "A:").unwrap().0.shape.volume() - 4500.0).abs() < 1e-6);
        let window = Cut { window: Some(Window { right: [1.0, 0.0, 0.0], u: 3.0, v: 2.0 }), ..cut.clone() };
        assert!((cut_body(&body, &window, "A:").unwrap().0.shape.volume() - (6000.0 - 6.0 * 4.0 * 10.0)).abs() < 1e-6);
        let beside = Cut { point: [15.0, 40.0, 5.0], ..cut };
        assert_eq!(cut_body(&body, &beside, "A:").err().unwrap().0, "The cutting plane does not pass through the part.");
    }

    #[test]
    fn an_assembly_keeps_track_of_its_parts() {
        let body = Body::new(Shape::compound(&[block(0.0), block(30.0), block(80.0)]).unwrap(), "").unwrap();
        let cut = Cut { point: [70.0, 10.0, 5.0], normal: [1.0, 0.0, 0.0], ..Default::default() };
        assert_eq!(cut_body(&body, &cut, "A:").unwrap().0.solids, 2);
        let along = Cut { normal: [0.0, -1.0, 0.0], ..cut };
        let (_, loops) = cut_body(&body, &along, "A:").unwrap();
        assert_eq!(loops.len(), 3);
    }

    #[cfg(not(feature = "occt"))]
    #[test]
    fn swung_parts_stay_apart() {
        // A plate on a plate with a bolt through both, which the swing by 60 degrees brings beside the other half's bolt.
        let plate = |z: f64| Shape::block([-20.0, -20.0, z], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [40.0, 40.0, 5.0]).unwrap();
        let bolt = Shape::block([-15.0, -2.0, -1.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [4.0, 4.0, 12.0]).unwrap();
        let hole = |plate: Shape| plate.cut(&bolt).unwrap();
        let whole = Shape::compound(&[hole(plate(0.0)), hole(plate(5.0)), bolt.clone()]).unwrap();
        let swing = Swing { axis: [0.0, 0.0, 1.0], keep: [1.0, 0.0, 0.0], angle: 60.0, arm: Some([-1.0, 0.0, 0.0]) };
        assert_eq!(aligned_shape(&whole, [0.0; 3], &swing, 200.0, &mut Bench::new(&kernel, 60.0)).unwrap().solid_count(), 3);
    }

    /// Every kind of section through the middle of three blocks in a row, 30 x 20 x 10 each, from the front.
    fn kinds() -> Vec<(&'static str, Cut, Option<Swing>)> {
        let full = Cut { point: [45.0, 10.0, 5.0], normal: [0.0, -1.0, 0.0], ..Default::default() };
        let step = |x: f64, y: f64, lo: f64, hi: f64| Step { point: [x, y, 5.0], lo, hi };
        // The outer bodies are swung by half a turn about the middle one.
        let swing = Swing { axis: [0.0, 1.0, 0.0], keep: [1.0, 0.0, 0.0], angle: 180.0, arm: None };
        vec![
            ("full", full.clone(), None),
            ("half", Cut { side: Some([1.0, 0.0, 0.0]), ..full.clone() }, None),
            ("offset", Cut { steps: vec![step(20.0, 8.0, -1e6, 45.0), step(70.0, 12.0, 45.0, 1e6)], along: Some([1.0, 0.0, 0.0]), ..full.clone() }, None),
            ("broken out", Cut { window: Some(Window { right: [1.0, 0.0, 0.0], u: 40.0, v: 2.0 }), ..full.clone() }, None),
            ("aligned", full, Some(swing)),
        ]
    }

    fn three_blocks() -> Body {
        Body::new(Shape::compound(&[block(0.0), block(30.0), block(60.0)]).unwrap(), "").unwrap()
    }

    fn is_middle(shape: &Shape) -> bool {
        shape.bbox().is_ok_and(|b| b[0] > 29.0 && b[3] < 61.0)
    }

    #[test]
    fn one_difficult_body_does_not_fail_a_section() {
        let body = three_blocks();
        let spoiled = |leaves: Leaves, shape: &Shape, tool: &Shape| if shape.solid_count() > 1 || is_middle(shape) { None } else { kernel(leaves, shape, tool) };
        for (kind, cut, swing) in kinds() {
            let (good, all) = section_body(&body, &cut, swing.as_ref(), "A:", &kernel).unwrap();
            assert_eq!((good.left_out, good.retried), (0, 0), "{kind}");
            let (rest, some) = section_body(&body, &cut, swing.as_ref(), "A:", &spoiled).unwrap();
            assert_eq!(rest.left_out, 1, "{kind}");
            assert!(some.len() < all.len() && !some.is_empty(), "{kind}: {} of {} cut faces", some.len(), all.len());
            assert!(rest.shape.volume() < good.shape.volume() - 1000.0, "{kind}");
        }
    }

    #[cfg(not(feature = "occt"))]
    #[test]
    fn a_failed_cut_is_made_a_hair_beside() {
        let body = three_blocks();
        for (kind, cut, swing) in kinds() {
            let (good, all) = section_body(&body, &cut, swing.as_ref(), "A:", &kernel).unwrap();
            // The first cut of the middle body fails, the others do not.
            let first = std::cell::Cell::new(true);
            let knife = |leaves: Leaves, shape: &Shape, tool: &Shape| if is_middle(shape) && first.replace(false) { None } else { kernel(leaves, shape, tool) };
            let (again, some) = section_body(&body, &cut, swing.as_ref(), "A:", &knife).unwrap();
            assert_eq!((again.left_out, again.retried), (0, 1), "{kind}");
            assert_eq!(some.len(), all.len(), "{kind}");
            let (a, b) = (again.shape.volume(), good.shape.volume());
            assert!((a - b).abs() < 5.0, "{kind}: {a} for {b}");
        }
    }

    #[test]
    fn a_body_beside_the_window_is_not_cut_at_all() {
        let body = three_blocks();
        let window = Window { right: [1.0, 0.0, 0.0], u: 5.0, v: 2.0 };
        let cut = Cut { point: [15.0, 10.0, 5.0], normal: [0.0, -1.0, 0.0], window: Some(window), ..Default::default() };
        // Whatever is wrong with the others does not matter then.
        let knife = |leaves: Leaves, shape: &Shape, tool: &Shape| if shape.bbox().unwrap()[3] > 31.0 { None } else { kernel(leaves, shape, tool) };
        let (done, _) = section_body(&body, &cut, None, "A:", &knife).unwrap();
        assert_eq!((done.solids, done.left_out), (3, 0));
        assert!((done.shape.volume() - (18000.0 - 400.0)).abs() < 1e-6);
    }

    #[test]
    fn a_single_part_that_cannot_be_cut_says_so() {
        let body = Body::new(block(0.0), "").unwrap();
        for (kind, cut, swing) in kinds() {
            let why = section_body(&body, &cut, swing.as_ref(), "A:", &|_, _, _| None).err().unwrap().0;
            assert!(why.contains("to one side"), "{kind}: {why}");
        }
    }

    #[test]
    fn a_cut_that_never_ends_is_given_up() {
        let body = three_blocks();
        let endless = |leaves: Leaves, shape: &Shape, tool: &Shape| {
            while is_middle(shape) {
                limit::check();
            }
            kernel(leaves, shape, tool)
        };
        let cut = kinds().remove(0).1;
        // All but the last moments of the time are gone already.
        let mut bench = Bench::new(&endless, body.size());
        bench.started = Instant::now().checked_sub(Duration::from_secs(1000)).unwrap();
        let tools = Tools::new(&cut, 400.0).unwrap();
        cut_assembly(&body, &tools, &mut Vec::new(), &mut bench).unwrap();
        assert_eq!(bench.left_out, 1);
    }

    #[test]
    fn the_note_counts_the_bodies() {
        let plane = Cut::default();
        assert_eq!(left_out_note(0, &plane, "A"), None);
        assert!(left_out_note(1, &plane, "A").unwrap().starts_with("One body of the assembly could not be cut and is missing in section A."));
        assert!(left_out_note(3, &plane, "B").unwrap().starts_with("3 bodies of the assembly could not be cut and are missing in section B."));
        let window = Cut { window: Some(Window { right: [1.0, 0.0, 0.0], u: 1.0, v: 1.0 }), ..plane };
        assert!(left_out_note(1, &window, "BV2").unwrap().contains("missing in the broken-out section of view V2."));
    }
}
