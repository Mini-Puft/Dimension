//! Centre marks, centre lines and bolt circles.

use std::collections::HashSet;

use dimension_geom::features::{Feature, PatternKind};
use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::{key_nd, order, round_nd};
use dimension_geom::vec::{Vec3, add, cross, dot, mul, norm, sub, unit};
use dimension_place::Axis;
use dimension_sheet::value::{Fault, float, truthy};
use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::callouts::far_end;
use crate::signature::{rounded3, vector};
use crate::values::{is_set, kind, map, word};
use crate::{Document, Map, Result, Shown, refuse};

/// Two directions along one line, whichever way each points.
fn along_one_line(a: Vec3, b: Vec3) -> bool {
    (dot(a, b).abs() - 1.0).abs() < 1e-6
}

/// What a centre line shares with every other that runs along it.
fn line_key(a: Pt, b: Pt) -> [i64; 3] {
    let mut way = g::unit(g::sub(b, a));
    if way[0] < -1e-9 || way[0].abs() < 1e-9 && way[1] < 0.0 {
        way = way.map(|c| -c);
    }
    [key_nd(way[0], 4), key_nd(way[1], 4), key_nd(g::cross(a, way), 3)]
}

/// Writes an axis into an item that no feature of its view stands for any more.
pub(crate) fn fix_axis(item: &mut Map, axis: &Axis) {
    item.insert("p1".into(), json!(rounded3(axis.start, 6)));
    item.insert("p2".into(), json!(rounded3(axis.end, 6)));
    item.insert("radius".into(), json!(round_nd(axis.radius, 6)));
}

impl Document {
    /// Centre marks on circles and centre lines on cylinders seen from the side; on everything round when no targets
    /// are named.
    pub fn add_center_marks(&mut self, view_id: &str, targets: &[String]) -> Result<Vec<Map>> {
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let features = view.features();
        let of_view: Vec<Map> = self.drawing.sheet(Some(&sheet))?.items.iter().filter(|i| word(i, "view") == view_id).cloned().collect();
        let mut refs: Vec<String> = vec![];
        if targets.is_empty() {
            refs.extend(features.holes.iter().map(|h| h.id.clone()));
            for od in &features.diameters {
                let same_axis = |at: Vec3, way: Vec3| along_one_line(od.axis, way) && norm(cross(sub(od.a0, at), way)) < 1e-4;
                let marked = features.holes.iter().any(|h| same_axis(h.entry, h.direction)) || features.diameters.iter().any(|o| same_axis(o.a0, o.axis) && refs.contains(&o.id));
                if !marked {
                    refs.push(od.id.clone());
                }
            }
            if features.turned_axis.or(features.main_axis).is_some() {
                refs.push("axis".into());
            }
        } else {
            for target in targets {
                refs.push(if target.to_lowercase() == "axis" { "axis".into() } else { self.canonical(&view, target)? });
            }
        }
        self.snapshot();
        let whole = view.geom.whole().clone();
        let on_view = |axis: &Axis| (whole.project(axis.start), whole.project(axis.end));
        let mut marks = HashSet::new();
        let mut lines = HashSet::new();
        // Lines this view already has are not drawn a second time under another feature's name.
        for old in of_view.iter().filter(|i| kind(i) == "centerline" && word(i, "ref") != "axis" && !is_set(i, "lost")) {
            if let Some((a, b)) = view.layout().axis_of(&view, old)?.map(|axis| on_view(&axis)).filter(|(a, b)| g::dist(*a, *b) > 1e-9) {
                lines.insert(line_key(a, b));
            }
        }
        let opened = if targets.is_empty() { self.cut_open_holes(&view)? } else { IndexMap::new() };
        let mut ids = vec![];
        for id in refs.iter().chain(opened.keys()) {
            let axis = match opened.get(id) {
                Some(axis) => Some(*axis),
                None => view.layout().axis_of(&view, &map! {"ref": id})?,
            };
            let Some(axis) = axis else { continue };
            let way = sub(axis.end, axis.start);
            let size = norm(way);
            let along = dot(way, view.camera.eye).abs() / if size == 0.0 { 1.0 } else { size };
            let (a, b) = on_view(&axis);
            let kind_of = if along > 1.0 - 1e-6 {
                if !marks.insert(a.map(|c| key_nd(c, 3))) || view.shown_hole_radius(a, axis.radius).is_none() {
                    continue; // marked already, outside the detail circle, on the half left out, or not an opening of the cut face of a removed section
                }
                "centermark"
            } else if along < 1e-6 {
                if view.shown_stretch(a, b).is_empty() {
                    continue; // the axis does not pass through what this view draws
                }
                if !lines.insert(line_key(a, b)) && id != "axis" {
                    continue;
                }
                "centerline"
            } else {
                continue;
            };
            if of_view.iter().any(|i| kind(i) == kind_of && word(i, "ref") == id) {
                continue;
            }
            let mut item = map! {"type": kind_of, "view": view_id, "ref": id};
            match features.find(id) {
                Some(Feature::Hole(hole)) => item.insert("sig".into(), hole.signature()),
                Some(Feature::Diameter(od)) => item.insert("sig".into(), od.signature()),
                _ => None,
            };
            if opened.contains_key(id) {
                fix_axis(&mut item, &axis);
            }
            ids.push(self.put(&sheet, "m", item)?);
        }
        // A whole-part axis line replaces the shorter coaxial centrelines.
        self.changed();
        let layout = self.layout(Some(&sheet))?;
        let bad = |id: &str| layout.problems.iter().any(|p| p.id == id);
        self.drawing.sheet_mut(Some(&sheet))?.items.retain(|i| !(ids.iter().any(|id| id == word(i, "id")) && bad(word(i, "id"))));
        ids.retain(|id| !bad(id));
        self.changed();
        ids.iter().map(|id| self.describe_item(&sheet, id)).collect()
    }

    /// Holes of the whole part that the cutting plane of this view lays open along their axis. The cut body no longer
    /// has them as holes, but the view shows them in section and they keep their centre lines.
    fn cut_open_holes(&self, view: &Shown) -> Result<IndexMap<String, Axis>> {
        let mut found: IndexMap<String, Axis> = IndexMap::new();
        let cut = view.base.cut.as_ref().and_then(Value::as_object).filter(|c| !c.is_empty());
        let (Some(cut), Some(model)) = (cut, &self.model) else { return Ok(found) };
        if view.is_slice() || is_set(cut, "aligned") {
            return Ok(found);
        }
        let need = |of: &Map, key: &str| of.get(key).cloned().ok_or(Fault::Missing(key.into()));
        let normal = unit(vector(&need(cut, "normal")?)?);
        let point = vector(&need(cut, "point")?)?;
        let mut planes = vec![];
        for step in cut.get("steps").and_then(Value::as_array).into_iter().flatten() {
            planes.push(vector(step.get("point").unwrap_or(&Value::Null))?);
        }
        if planes.is_empty() {
            planes.push(point);
        }
        let whole = view.geom.whole();
        let window = match cut.get("box").filter(|b| truthy(b)).and_then(Value::as_object) {
            Some(window) => {
                let (c, u, v) = (whole.project(point), float(&need(window, "u")?)?, float(&need(window, "v")?)?);
                Some([c[0] - u, c[1] - v, c[0] + u, c[1] + v])
            }
            None => None,
        };
        for hole in &model.features.holes {
            let way = unit(hole.direction);
            if dot(way, normal).abs() > 1e-6 || dot(way, view.camera.eye).abs() > 1e-6 {
                continue; // not lying in the plane, or seen end-on
            }
            let mouths = [hole.cbore.as_ref().map(|c| c.diameter), hole.csk.as_ref().map(|c| c.diameter)];
            let radius = mouths.into_iter().flatten().map(|d| d / 2.0).fold(hole.diameter / 2.0, f64::max);
            if !planes.iter().any(|p| dot(sub(hole.entry, *p), normal).abs() < hole.diameter / 2.0 - 1e-6) {
                continue; // the plane passes beside it
            }
            let end = far_end(hole, way);
            if window.is_some_and(|w| !g::seg_box_hit(whole.project(hole.entry), whole.project(end), w)) {
                continue;
            }
            if self.cut_twin(view, &hole.id)?.is_some() {
                continue; // still a hole of the cut body
            }
            // Holes on one axis (a bore from each side) share one line, as long as both together.
            let same = found.values_mut().find(|axis| along_one_line(unit(sub(axis.end, axis.start)), way) && norm(cross(sub(hole.entry, axis.start), way)) < 1e-4);
            match same {
                None => {
                    found.insert(hole.id.clone(), Axis { start: hole.entry, end, radius });
                }
                Some(axis) => {
                    let a = axis.start;
                    let along = unit(sub(axis.end, a));
                    let mut reach = [a, axis.end, hole.entry, end].map(|q| dot(sub(q, a), along));
                    reach.sort_by(order);
                    *axis = Axis { start: add(a, mul(along, reach[0])), end: add(a, mul(along, reach[3])), radius: axis.radius.max(radius) };
                }
            }
        }
        Ok(found)
    }

    /// The circle through the holes of a circular pattern.
    pub fn add_bolt_circle(&mut self, view_id: &str, pattern: &str) -> Result<Map> {
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let Some(found) = view.features().pattern(&pattern.to_uppercase()).filter(|p| p.kind == PatternKind::Circular) else {
            refuse!("{pattern} is not a circular hole pattern. describe_model lists patterns; circular ones show a bolt_circle diameter.");
        };
        self.add_item(&sheet, "m", map! {"type": "bolt_circle", "view": view_id, "ref": found.id})
    }
}
