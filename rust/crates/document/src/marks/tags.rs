//! How marks are drawn: their outlines and numbered tags.

use std::collections::HashMap;
use std::hash::BuildHasher;

use dimension_geom::geom2d::{self as g, Box2, Pt, dist};
use dimension_geom::num::{max_by, min_by, sum};
use dimension_output::{Layer, Prim, Scene, Shape as Drawn};
use dimension_place::{TextLook, simple_text};
use dimension_sheet::font::Lettering;
use dimension_sheet::textblock::BlockAnchor;
use indexmap::IndexMap;

use super::taking::edges;
use super::{CIRCLE_POINTS, Mark, Status};

/// Radius of the numbered tag in sheet millimetres.
pub const TAG_R: f64 = 3.2;
/// How far beside a tag a click still means it, in sheet millimetres.
pub const TAG_SLACK: f64 = 0.8;

/// Boxes by the id of what they stand round.
pub trait Boxes {
    fn of(&self, id: &str) -> Option<Box2>;
}

impl<S: BuildHasher> Boxes for HashMap<String, Box2, S> {
    fn of(&self, id: &str) -> Option<Box2> {
        self.get(id).copied()
    }
}

impl<S: BuildHasher> Boxes for IndexMap<String, Box2, S> {
    fn of(&self, id: &str) -> Option<Box2> {
        self.get(id).copied()
    }
}

/// A box with rounded corners, a little larger than what it stands round.
fn rounded(bounds: Box2, pad: f64) -> Vec<Pt> {
    let [x0, y0, x1, y1] = g::box_grow(bounds, pad);
    let r = 1.6_f64.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0);
    let turns = [([x1 - r, y1 - r], 0.0), ([x0 + r, y1 - r], 90.0), ([x0 + r, y0 + r], 180.0), ([x1 - r, y0 + r], 270.0)];
    turns.into_iter().flat_map(|(c, from)| (0..5).map(move |step| g::polar(c, r, from + f64::from(step) * 22.5))).collect()
}

fn nearest_on(outline: &[Pt], p: Pt) -> Pt {
    let on = edges(outline).map(|(a, b)| g::lerp(a, b, g::seg_param(p, a, b).clamp(0.0, 1.0)));
    min_by(on, |q| dist(p, *q)).unwrap_or(p)
}

/// Points all the way round an outline, about 48 of them: a box, which has only its four corners, offers as many places for
/// a tag as a circle does.
fn all_round(outline: &[Pt]) -> Vec<Pt> {
    if outline.len() >= CIRCLE_POINTS / 2 {
        return outline.to_vec();
    }
    let step = (sum(edges(outline).map(|(a, b)| dist(a, b))) / CIRCLE_POINTS as f64).max(1e-6);
    let along = |(a, b): (Pt, Pt)| {
        let pieces = ((dist(a, b) / step).ceil() as usize).max(1);
        (0..pieces).map(move |k| g::lerp(a, b, k as f64 / pieces as f64))
    };
    edges(outline).flat_map(along).collect()
}

/// Where a mark's outlines and its numbered tag are drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct TagRow {
    pub number: u32,
    pub status: Status,
    pub outlines: Vec<Vec<Pt>>,
    /// Centre and radius of the tag.
    pub tag: Pt,
    pub r: f64,
    /// A thin line from the tag to the outline, when the tag had to go further away.
    pub connector: Option<(Pt, Pt)>,
    /// The point of the outline the tag was set out from.
    pub anchor: Pt,
}

impl Mark {
    /// The closed outlines to draw: the mark's own, or a rounded box round each clicked item where it is now, so that
    /// the mark follows an item that has been moved.
    pub fn outlines(&self, boxes: &impl Boxes) -> Vec<Vec<Pt>> {
        if let Some(outline) = self.outline() {
            return vec![outline];
        }
        let found: Vec<_> = self.items.iter().filter(|i| self.view.as_ref() != Some(*i)).filter_map(|i| boxes.of(i)).map(|b| rounded(b, 1.6)).collect();
        if found.is_empty() { self.bounds.map(|b| rounded(b, 0.0)).into_iter().collect() } else { found }
    }
}

/// Where each mark's outline and tag go. The tag sits just outside the outline at its upper right; when another tag, the
/// outline itself or the edge of the sheet is in the way it moves round or further out, and a thin connector then joins it
/// to the outline.
pub fn place_tags<'a>(marks: impl IntoIterator<Item = &'a Mark>, boxes: &impl Boxes, sheet: Option<Pt>, r: f64) -> Vec<TagRow> {
    const GAPS: [f64; 7] = [0.9, 3.5, 7.0, 12.0, 20.0, 30.0, 42.0];
    const ANGLES: [f64; 12] = [45.0, 20.0, 70.0, 0.0, 90.0, 135.0, -20.0, -45.0, 160.0, 180.0, -90.0, -135.0];
    let mut rows: Vec<TagRow> = vec![];
    for mark in marks {
        let outlines = mark.outlines(boxes);
        let Some(first) = outlines.first().map(|o| all_round(o)) else { continue };
        let middle = g::box_center(g::box_of(&first));
        let clear = |c: Pt| {
            sheet.is_none_or(|[w, h]| r <= c[0] && c[0] <= w - r && r <= c[1] && c[1] <= h - r)
                && !rows.iter().any(|other| dist(c, other.tag) < r + other.r + 0.6)
                && !outlines.iter().any(|o| g::point_in_poly(c, o) || dist(nearest_on(o, c), c) < r + 0.3)
        };
        // The point of the outline furthest out in a direction, then straight on from there.
        let spot = |gap: f64, angle: f64| {
            let d = g::polar([0.0, 0.0], 1.0, angle);
            let on = max_by(first.iter().copied(), |p| g::dot(g::sub(*p, middle), d))?;
            Some(([on[0] + d[0] * (r + gap), on[1] + d[1] * (r + gap)], on)).filter(|(tag, _)| clear(*tag))
        };
        let found = GAPS.iter().find_map(|gap| ANGLES.iter().find_map(|angle| spot(*gap, *angle)));
        let (tag, anchor) = found.unwrap_or_else(|| {
            let on = max_by(first.iter().copied(), |p| p[0] + p[1]).unwrap_or(middle);
            (on.map(|c| c + r), on)
        });
        let near = nearest_on(&first, tag);
        let connector = (dist(near, tag) > r + 1.6).then(|| (g::add(tag, g::mul(g::unit(g::sub(near, tag)), r)), near));
        rows.push(TagRow { number: mark.number, status: mark.status, outlines, tag, r, connector, anchor });
    }
    rows
}

/// The number of the mark whose tag is under a point.
pub fn tag_at(rows: &[TagRow], p: Pt, slack: f64) -> Option<u32> {
    rows.iter().rev().find(|row| dist(row.tag, p) <= row.r + slack).map(|row| row.number)
}

/// The mark under a point: its tag, or the line of its outline.
pub fn mark_at(rows: &[TagRow], p: Pt, slack: f64) -> Option<u32> {
    let on_line = |row: &&TagRow| row.outlines.iter().any(|o| dist(nearest_on(o, p), p) <= slack);
    tag_at(rows, p, slack).or_else(|| rows.iter().rev().find(on_line).map(|row| row.number))
}

/// Lays the marks of one sheet over its finished scene, for a preview or a marked-up proof.
pub fn draw_marks(scene: &mut Scene, marks: &[Mark], boxes: &impl Boxes, lettering: &Lettering) {
    let sheet = Some([scene.width, scene.height]);
    for row in place_tags(marks, boxes, sheet, TAG_R) {
        let drawn = |shape: Drawn, width: f64| Prim { width, layer: Layer::Markup, color: Some(row.status.colour()), ..Prim::new(shape) };
        for outline in &row.outlines {
            let closed = outline.iter().chain(outline.first()).copied().collect();
            scene.prims.push(drawn(Drawn::Line(closed), 0.6));
        }
        if let Some((from, to)) = row.connector {
            scene.prims.push(drawn(Drawn::Line(vec![from, to]), 0.3));
        }
        let ring = (0..360).step_by(12).map(|a| g::polar(row.tag, row.r, f64::from(a))).collect();
        scene.prims.push(drawn(Drawn::Fill(ring), 0.3));
        let before = scene.prims.len();
        let label = row.number.to_string();
        let height = if label.len() < 3 { 3.2 } else { 2.4 };
        simple_text(scene, lettering, &label, row.tag, TextLook::new(height, BlockAnchor::Center, Layer::Markup));
        for prim in &mut scene.prims[before..] {
            prim.color = Some([255; 3]);
        }
    }
}
