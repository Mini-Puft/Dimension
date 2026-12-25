//! Items that go exactly where they are told: notes, centre marks and lines, chain lines, levels, axes.

use dimension_geom::body::FaceKind;
use dimension_geom::features::Feature;
use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::round_nd;
use dimension_geom::vec::{Vec3, add, dot, mul, sub};
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::style::fmt_length;
use dimension_sheet::textblock::{Align, BlockAnchor, BlockStyle, plain_lines, wrap_text};
use dimension_sheet::value::{float, quoted, text};
use dimension_sheet::{Error, Map, Result};
use serde_json::json;

use super::marks::symmetry_lines;
use super::{Attempt, Layout, unresolved};
use crate::item::{kind, list, number, on, said, word};
use crate::view::{ViewRT, vec3};

/// The axis of a feature in the model, for a centre mark or line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Axis {
    pub start: Vec3,
    pub end: Vec3,
    /// The largest radius about it.
    pub radius: f64,
}

/// The entry as a number, or `default` when there is none.
pub(super) fn number_or(item: &Map, key: &str, default: f64) -> Result<f64> {
    Ok(item.get(key).map_or(Ok(default), float)?)
}

fn cross_lines(p: Pt, k: f64) -> [(Vec<Pt>, Role); 2] {
    [(vec![[p[0] - k, p[1] - k], [p[0] + k, p[1] + k]], Role::Symbol), (vec![[p[0] - k, p[1] + k], [p[0] + k, p[1] - k]], Role::Symbol)]
}

/// Do two model directions run along the same line?
pub(super) fn parallel(a: Vec3, b: Vec3) -> bool {
    (dot(a, b).abs() - 1.0).abs() <= 1e-6
}

impl Layout {
    pub(super) fn place_fixed(&self, item: &Map) -> Attempt<Option<Placed>> {
        match kind(item) {
            "note" => return self.place_note(item).map(Some),
            "table" => return Ok(self.place_table(item)?),
            _ => {}
        }
        let rt = self.view_of(item)?;
        let mut placed = Placed::new(item_id(item), kind(item), Some(&rt.id));
        match kind(item) {
            "symmetry" => {
                let through = if on(item, "through") { rt.from_sheet(self.item_anchor(rt, item, "through", None)?) } else { [0.0, 0.0] };
                symmetry_lines(&mut placed, rt, word(item, "axis", "vertical") == "vertical", through);
                let across: Vec<_> = placed.lines.extract_if(.., |(_, role)| *role == Role::Center).collect();
                for (line, role) in across {
                    placed.lines.extend(self.off_other_lines(&placed.id, line[0], line[1], 1.0).into_iter().map(|(a, b)| (vec![a, b], role)));
                }
            }
            "drf" => self.draw_axes(rt, item, &mut placed)?,
            "level" => self.draw_level(rt, item, &mut placed)?,
            "chain_line" => self.draw_chain_line(rt, item, &mut placed)?,
            "bolt_circle" => draw_bolt_circle(rt, item, &mut placed)?,
            "centermark" => return self.draw_center_mark(rt, item, placed),
            _ => return self.draw_center_line(rt, item, placed),
        }
        Ok(Some(placed))
    }

    fn place_note(&self, item: &Map) -> Attempt<Placed> {
        let h = number(item, "height")?.unwrap_or(self.style().text_h);
        let mut content = word(item, "text", "");
        if let Some(width) = number(item, "max_width")? {
            content = wrap_text(&content, h, width, &self.pen.lettering);
        }
        let style = BlockStyle { align: Align::from_word(&word(item, "align", "left")), boxed: on(item, "box"), ..Default::default() };
        let anchor = word(item, "anchor", "top_left");
        let anchor = BlockAnchor::from_word(&anchor).ok_or_else(|| Error(format!("A note has no anchor point {}.", quoted(&anchor))))?;
        let at = [number_or(item, "x", 20.0)?, number_or(item, "y", 20.0)?];
        let mut note = self.pen.block(&plain_lines(&content), h, style).place(at, anchor, number_or(item, "rotation", 0.0)?);
        note.layer = "TEXT".into();
        let mut placed = Placed::new(item_id(item), "note", None);
        placed.texts.push(note);
        Ok(placed)
    }

    /// The axes of the datum reference frame (the model's X, Y, Z) as they lie in this view.
    fn draw_axes(&self, rt: &ViewRT, item: &Map, placed: &mut Placed) -> Attempt<()> {
        let origin = self.item_anchor(rt, item, "at", None)?;
        let length = number_or(item, "length", 10.0)?;
        let mut labels: Vec<String> = list(item, "labels").iter().map(text).collect();
        if labels.is_empty() {
            labels = ["X", "Y", "Z"].map(Into::into).into();
        }
        let mut frame = list(item, "axes").iter().map(vec3).collect::<Result<Vec<Vec3>>>()?;
        if frame.is_empty() {
            frame = vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        }
        for (axis, label) in frame.into_iter().zip(labels) {
            let v = rt.sheet_dir([dot(axis, rt.camera.right), dot(axis, rt.camera.up)]);
            let block = self.pen.line(label, self.style().text_h * 0.9);
            let at = if g::length(v) < 0.2 {
                // Pointing at the viewer: a dot in a circle. Pointing away: a cross in a circle.
                placed.lines.push((g::arc_points(origin, 1.6, 0.0, 360.0, 15.0), Role::Symbol));
                if dot(axis, rt.camera.eye) > 0.0 {
                    placed.fills.push(g::arc_points(origin, 0.45, 0.0, 360.0, 40.0));
                } else {
                    placed.lines.extend(cross_lines(origin, 1.1));
                }
                [origin[0] - 2.6 - block.width / 2.0, origin[1] - 2.6]
            } else {
                let u = g::unit(v);
                let tip = g::add(origin, g::mul(u, length * g::length(v).max(0.45)));
                placed.lines.push((vec![origin, tip], Role::Symbol));
                placed.arrows.push((tip, u));
                g::add(tip, g::mul(u, 1.2 + block.width.max(block.height) / 2.0))
            };
            placed.texts.push(block.place(at, BlockAnchor::Center, 0.0));
        }
        Ok(())
    }

    /// A level mark: an open arrowhead standing on the surface, the level lettered on a line beside it.
    fn draw_level(&self, rt: &ViewRT, item: &Map, placed: &mut Placed) -> Attempt<()> {
        const WING: f64 = 2.4;
        let p = self.item_anchor(rt, item, "target", None)?;
        let value = match said(item, "text") {
            Some(own) => own,
            None => {
                let zero = if on(item, "zero") { rt.from_sheet(self.item_anchor(rt, item, "zero", None)?)[1] } else { 0.0 };
                let height = rt.from_sheet(p)[1] - zero;
                let sign = if height > 1e-9 { "+" } else if height.abs() <= 1e-9 { "±" } else { "" };
                format!("{sign}{}", fmt_length(height, self.style(), None, None))
            }
        };
        let block = self.pen.line(value, self.style().text_h);
        let at = if word(item, "form", "") == "plan" {
            // On a plan view (ISO 129-1, 7.10): the point is marked with a cross, the level sits on a reference line led from it.
            placed.lines.extend(cross_lines(p, 2.0));
            let elbow = [p[0] + 5.0, p[1] + 5.0];
            placed.lines.push((vec![p, elbow, [elbow[0] + block.width + 2.0, elbow[1]]], Role::Symbol));
            [elbow[0] + 1.0, elbow[1] + 0.8]
        } else {
            // On a vertical view: a vertical leader ending in an open 90 degree arrowhead, joined to a reference line.
            let top = p[1] + 2.5 * WING;
            placed.lines.push((vec![[p[0] - WING, p[1] + WING], p, [p[0] + WING, p[1] + WING]], Role::Symbol));
            placed.lines.push((vec![p, [p[0], top], [p[0] + 2.0 + block.width + 1.0, top]], Role::Symbol));
            [p[0] + 1.5, top + 0.8]
        };
        placed.texts.push(block.place(at, BlockAnchor::BottomLeft, 0.0));
        Ok(())
    }

    /// A thick chain line beside a surface, over the limited length it applies to.
    fn draw_chain_line(&self, rt: &ViewRT, item: &Map, placed: &mut Placed) -> Attempt<()> {
        let (a, b) = (self.item_anchor(rt, item, "a", None)?, self.item_anchor(rt, item, "b", None)?);
        if g::dist(a, b) < 1.0 {
            return unresolved("the two ends of the chain line are at the same place");
        }
        let mut n = g::perp(g::unit(g::sub(b, a)));
        let mid = g::lerp(a, b, 0.5);
        if rt.on_material(g::add(mid, g::mul(n, 1.0))) && !rt.on_material(g::add(mid, g::mul(n, -1.0))) {
            n = g::mul(n, -1.0);
        }
        let off = g::mul(n, number_or(item, "offset", 1.5)?);
        placed.lines.push((vec![g::add(a, off), g::add(b, off)], Role::Chain));
        Ok(())
    }

    fn draw_center_mark(&self, rt: &ViewRT, item: &Map, mut placed: Placed) -> Attempt<Option<Placed>> {
        const OVER: f64 = 3.0;
        let Some(axis) = self.axis_of(rt, item)? else { return unresolved(format!("feature {} is not in the model", word(item, "ref", "None"))) };
        if along_eye(rt, &axis) < 1.0 - 1e-6 {
            return unresolved(format!("{} is not seen as a circle in view {}; use a centerline there", word(item, "ref", "None"), rt.id));
        }
        // Only where the view draws the hole: not outside a detail circle, on the half a half view leaves out, or off the
        // cut face of a removed section (there the mark takes the size of the opening the face shows).
        let Some(radius) = rt.shown_hole_radius(rt.whole().project(axis.start), axis.radius) else { return Ok(None) };
        let c = rt.model_to_sheet(axis.start);
        let r = radius * rt.scale;
        let arm = r + OVER;
        let dash = (r * 0.3).clamp(0.6, 1.5);
        let gap = (dash * 0.7).min(1.0);
        let mut strokes = Vec::new();
        for d in [[1.0, 0.0], [0.0, 1.0]] {
            let d = rt.sheet_dir(d);
            let at = |t: f64| g::add(c, g::mul(d, t));
            strokes.push((at(-dash), at(dash)));
            if arm > dash + gap + 0.5 {
                strokes.push((at(dash + gap), at(arm)));
                strokes.push((at(-dash - gap), at(-arm)));
            }
        }
        // Where a cutting line or a centre line runs already it takes the place of the mark's strokes.
        let strokes = strokes.into_iter().flat_map(|(a, b)| self.off_other_lines(&placed.id, a, b, 0.0)).collect::<Vec<_>>();
        for (a, b) in strokes {
            if rt.clip.is_none() && rt.half_plane().is_none() {
                placed.lines.push((vec![a, b], Role::CenterSolid));
                continue;
            }
            // A detail or a half view: an arm ends where the view does, at the circle or the dividing line.
            let shown = rt.shown_stretch(rt.from_sheet(a), rt.from_sheet(b));
            placed.lines.extend(shown.into_iter().map(|(q0, q1)| (vec![rt.to_sheet(q0), rt.to_sheet(q1)], Role::CenterSolid)));
        }
        placed.info.insert("center".into(), json!(c.map(|v| round_nd(v, 2))));
        Ok(Some(placed))
    }

    fn draw_center_line(&self, rt: &ViewRT, item: &Map, mut placed: Placed) -> Attempt<Option<Placed>> {
        const OVER: f64 = 3.0;
        let Some(axis) = self.axis_of(rt, item)? else { return unresolved(format!("feature {} is not in the model", word(item, "ref", "None"))) };
        if along_eye(rt, &axis) > 1e-6 {
            return unresolved(format!("{} is not seen from the side in view {}; use a center mark there", word(item, "ref", "None"), rt.id));
        }
        let (a, b) = (rt.whole().project(axis.start), rt.whole().project(axis.end));
        if g::dist(a, b) < 1e-9 {
            return Ok(None);
        }
        // The stretch of the axis that this view draws (a detail shows what lies in its circle, a half view one half).
        for (q0, q1) in rt.shown_stretch(a, b) {
            let (p0, p1) = (rt.to_sheet(q0), rt.to_sheet(q1));
            let d = g::unit(g::sub(p1, p0));
            // The line runs a little past the feature, but not past the edge of a detail or the dividing line of a half view.
            let from = if g::dist(q0, a) > 1e-9 { p0 } else { g::add(p0, g::mul(d, -OVER)) };
            let to = if g::dist(q1, b) > 1e-9 { p1 } else { g::add(p1, g::mul(d, OVER)) };
            placed.lines.extend(self.off_other_lines(&placed.id, from, to, 1.0).into_iter().map(|(p, q)| (vec![p, q], Role::Center)));
        }
        Ok(Some(placed).filter(|p| !p.lines.is_empty()))
    }

    /// The axis a centre mark or line belongs to: of its feature `ref`, of the whole part (`axis`), or between `p1` and
    /// `p2`. None when the model has no such feature.
    pub fn axis_of(&self, rt: &ViewRT, item: &Map) -> Result<Option<Axis>> {
        if let (true, Some(p1), Some(p2)) = (on(item, "p1") && on(item, "p2"), item.get("p1"), item.get("p2")) {
            return Ok(Some(Axis { start: vec3(p1)?, end: vec3(p2)?, radius: number_or(item, "radius", 0.0)? }));
        }
        let id = word(item, "ref", "");
        let body = &rt.whole().body;
        if id == "axis" {
            return Ok(part_axis(rt));
        }
        let from = |start: Vec3, way: Vec3, radius: f64| Axis { start, end: add(start, way), radius };
        Ok(match rt.features().find(&id) {
            Some(Feature::Hole(hole)) => {
                let widest = [hole.cbore.as_ref().map(|c| c.diameter), hole.csk.as_ref().map(|c| c.diameter)].into_iter().flatten().map(|d| d / 2.0).fold(hole.diameter / 2.0, f64::max);
                Some(from(hole.entry, mul(hole.direction, hole.length), widest))
            }
            Some(Feature::Diameter(d)) => Some(Axis { start: d.a0, end: d.a1, radius: d.diameter / 2.0 }),
            Some(Feature::Slot(slot)) => {
                let half = (slot.length - slot.width) / 2.0;
                let at = |t: f64| add(slot.center, mul(slot.long_dir, t));
                Some(Axis { start: at(-half), end: at(half), radius: slot.width / 2.0 })
            }
            Some(_) => None,
            None => {
                let edge = body.edges.get(&id).or_else(|| body.edges.get(rt.geom.entities().alias.get(&id)?));
                let round = edge.and_then(|e| Some(from(e.center?, e.axis?, e.radius?)));
                round.or_else(|| {
                    let face = body.faces.get(&id)?;
                    Some(Axis { start: face.a0?, end: face.a1?, radius: face.radius.unwrap_or(0.0) })
                })
            }
        })
    }
}

/// The axis of a turned part, or the main axis of any other, over the whole length of the part.
fn part_axis(rt: &ViewRT) -> Option<Axis> {
    let features = rt.features();
    let way = features.turned_axis.or(features.main_axis)?;
    let body = &rt.whole().body;
    let b = body.bbox;
    let corners = (0..8).map(|n| [b[if n & 4 == 0 { 0 } else { 3 }], b[if n & 2 == 0 { 1 } else { 4 }], b[if n & 1 == 0 { 2 } else { 5 }]]);
    let (from, to) = corners.map(|c| dot(c, way)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), t| (lo.min(t), hi.max(t)));
    // It runs through the middle of the largest full cylinder about that direction.
    let (mut base, mut largest) = (None, 0.0);
    for face in body.faces.values() {
        let about = face.kind == FaceKind::Cylinder && face.axis.is_some_and(|a| (dot(a, way).abs() - 1.0).abs() < 1e-6);
        if about && face.a0.is_some() && face.span > 6.0 && face.area > largest {
            (base, largest) = (face.a0, face.area);
        }
    }
    let base = base?;
    let foot = add(base, mul(way, -dot(base, way)));
    Some(Axis { start: add(foot, mul(way, from)), end: add(foot, mul(way, to)), radius: 0.0 })
}

/// How far an axis points along the line of sight: 1 seen end on, 0 seen from the side.
fn along_eye(rt: &ViewRT, axis: &Axis) -> f64 {
    let way = sub(axis.end, axis.start);
    let length = dot(way, way).sqrt();
    dot(way, rt.camera.eye).abs() / if length == 0.0 { 1.0 } else { length }
}

fn draw_bolt_circle(rt: &ViewRT, item: &Map, placed: &mut Placed) -> Attempt<()> {
    let id = word(item, "ref", "");
    let features = rt.features();
    let pattern = features.pattern(&id);
    let known = pattern.and_then(|p| Some((p.center?, p.bolt_circle?, features.hole(p.holes.first()?)?)));
    let Some((center, circle, hole)) = known else { return unresolved(format!("hole pattern {} is not a bolt circle in the model", word(item, "ref", "None"))) };
    if !parallel(hole.direction, rt.camera.eye) {
        return unresolved(format!("the bolt circle is not seen face-on in view {}", rt.id));
    }
    let c = rt.model_to_sheet(add(center, mul(hole.direction, dot(hole.entry, hole.direction))));
    placed.lines.push((g::arc_points(c, circle / 2.0 * rt.scale, 0.0, 360.0, 3.0), Role::Center));
    Ok(())
}
