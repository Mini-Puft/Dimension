//! A view as it sits on a sheet: camera, scale, position, and its drawn lines in sheet mm.

use std::borrow::Cow;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use dimension_geom::features::FeatureSet;
use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_geom::model::{Model, Placement, Section, SectionSpec, overlay_model, together};
use dimension_geom::num::{self, hypot, key_nd, round0};
use dimension_geom::project::{AlignedGeom, Break, Camera, Cut, Ent2, EntKind, Geom, Seen, Shade, SliceGeom, Swing, ViewGeom, Window, make_camera, standard_camera};
use dimension_geom::vec::{Vec3, add, cross, dot, mul, sub};
use dimension_sheet::drawing::{Drawing, Sheet, View};
use dimension_sheet::value::{Fault, filled, float, text, truthy};
use dimension_sheet::{Error, Map, Result, Value};
use serde_json::from_value;

use crate::aligned::aligned_lines;
use crate::clip::{Polyline, clip_circle, clip_half};
use crate::envelope::common_reach;

/// ISO 5455 scales, largest first.
pub const SCALES: [f64; 12] = [50.0, 20.0, 10.0, 5.0, 2.0, 1.0, 0.5, 0.2, 0.1, 0.05, 0.02, 0.01];

/// Of a half view: keep the points whose coordinate on `axis`, times `sign`, is at least `limit`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HalfPlane {
    pub axis: usize,
    pub sign: f64,
    pub limit: f64,
}

/// The cut of a section view as its record holds it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CutRecord {
    pub cut: Cut,
    pub aligned: Option<Swing>,
    /// A removed or revolved section: the cut face and nothing else.
    pub slice: bool,
}

fn missing(key: &str) -> Error {
    Fault::Missing(key.into()).into()
}

/// A direction or point of three numbers.
pub(crate) fn vec3(v: &Value) -> Result<Vec3> {
    from_value(v.clone()).map_err(|_| Fault::Shape.into())
}

impl CutRecord {
    /// None when the view is not cut.
    pub fn of(view: &View) -> Result<Option<CutRecord>> {
        let Some(Value::Object(rec)) = view.cut.as_ref().filter(|c| truthy(c)) else { return Ok(None) };
        let point = |key: &str| rec.get(key).ok_or_else(|| missing(key)).and_then(vec3);
        let given = |key: &str| filled(rec, key).cloned();
        let read = |_| Error::from(Fault::Shape);
        let cut = Cut {
            point: point("point")?,
            normal: point("normal")?,
            side: given("side").as_ref().map(vec3).transpose()?,
            window: given("box").map(from_value::<Window>).transpose().map_err(read)?,
            steps: given("steps").map(from_value).transpose().map_err(read)?.unwrap_or_default(),
            along: given("along").as_ref().map(vec3).transpose()?,
        };
        Ok(Some(CutRecord { cut, aligned: given("aligned").map(from_value).transpose().map_err(read)?, slice: given("slice").is_some() }))
    }
}

pub fn camera_for(drawing: &Drawing, sheet: &Sheet, view: &View) -> Result<Camera> {
    if view.kind == "detail" {
        let name = view.parent.as_deref().unwrap_or("");
        let Some(parent) = sheet.view(name) else {
            return Err(Error(format!("Detail view {} has lost its parent view {}.", view.id, view.parent.as_deref().unwrap_or("None"))));
        };
        return camera_for(drawing, sheet, parent);
    }
    if let (Some(eye), Some(up)) = (view.eye.as_ref().filter(|v| truthy(v)), view.up.as_ref().filter(|v| truthy(v))) {
        return Ok(make_camera(vec3(eye)?, vec3(up)?));
    }
    standard_camera(&view.direction, &drawing.front, &drawing.up).map_err(|e| Error(e.0))
}

/// Another model drawn over a view, for example a mating part in phantom line.
pub struct Overlay {
    /// In sheet mm.
    pub lines: Vec<Polyline>,
    /// The kind of line: `phantom`, `thin`, ...
    pub line: String,
    pub weight: Option<f64>,
}

/// Visible and hidden polylines.
pub struct DrawnLines {
    pub visible: Vec<Polyline>,
    pub hidden: Vec<Polyline>,
}

/// Tip and root radius of a ring of teeth or fins, in view mm.
pub type Ring = (f64, f64);

/// A centre to four places and a limit.
type RingKey = ([i64; 2], Option<u64>);

/// Run-time view: geometry plus the mapping between view mm and sheet mm.
pub struct ViewRT {
    pub id: String,
    pub rec: View,
    /// The view whose geometry is shown: the parent of a detail, otherwise the view itself.
    pub base: View,
    pub scale: f64,
    /// Where the view's origin lies on the sheet.
    pub center: Pt,
    /// Degrees it is turned on the sheet.
    pub rotation: f64,
    pub camera: Camera,
    pub geom: Geom,
    /// The cut of the view, or of a detail's parent.
    pub cut: Option<CutRecord>,
    section: Option<Arc<Section>>,
    model: Arc<Model>,
    /// The circle of a detail view, in view mm.
    pub clip: Option<(Pt, f64)>,
    origin: Pt,
    cos: f64,
    sin: f64,
    lines: OnceLock<DrawnLines>,
    others: OnceLock<Vec<Overlay>>,
    /// The part with the mating parts drawn in solid line, when there are any.
    joined: OnceLock<Option<Arc<ViewGeom>>>,
    corners: OnceLock<[Pt; 4]>,
    /// Envelope circles found so far, by centre and limit (see `envelope_radius`).
    rings: Mutex<HashMap<RingKey, Ring>>,
}

fn breaks_of(base: &View) -> Result<Vec<Break>> {
    let gap = 4.0 / base.scale.max(1e-9);
    let Some(Value::Array(list)) = &base.breaks else { return Ok(Vec::new()) };
    let one = |b: &Value| -> Result<Break> {
        let end = |key: &str| float(b.get(key).ok_or_else(|| missing(key))?).map_err(Error::from);
        let axis = usize::from(b.get("axis").is_some_and(|a| a.as_str() != Some("h")));
        Ok(Break { axis, from: end("from")?, to: end("to")?, gap })
    };
    list.iter().map(one).collect()
}

impl ViewRT {
    pub fn new(drawing: &Drawing, sheet: &Sheet, view: &View, model: &Arc<Model>) -> Result<ViewRT> {
        let said = |e: dimension_geom::Error| Error(e.0);
        let camera = camera_for(drawing, sheet, view)?;
        let (mut base, mut clip, mut origin) = (view, None, [0.0, 0.0]);
        if view.kind == "detail" {
            base = sheet.view(view.parent.as_deref().unwrap_or("")).unwrap_or(view);
            let Some(Value::Object(detail)) = &view.detail else { return Err(missing("center")) };
            let center = detail.get("center").and_then(Value::as_array).filter(|c| c.len() > 1).ok_or_else(|| missing("center"))?;
            origin = [float(&center[0])?, float(&center[1])?];
            clip = Some((origin, float(detail.get("radius").ok_or_else(|| missing("radius"))?)?));
        }
        let breaks = breaks_of(base)?;
        let cut = CutRecord::of(base)?;
        let mut section = None;
        let geom = if let Some(rec) = &cut {
            // The name the cut body's feature ids start with: the section's letter; for a broken-out section, which has no
            // name of its own, 'B' and the view's id whatever the view is called.
            let name = if rec.cut.window.is_some() {
                format!("B{}", base.id)
            } else if base.label.is_empty() {
                base.id.clone()
            } else {
                base.label.clone()
            };
            let found = model.section(&SectionSpec { label: &name, cut: rec.cut.clone(), aligned: rec.aligned, breaks: &breaks }, camera).map_err(said)?;
            let geom = if rec.slice && !found.loops.is_empty() {
                // A removed or revolved section shows the cut face and nothing else: sizes, the outline that dimensions
                // stand off from and the features on offer are those of the face, not of the part behind it.
                let planes = if rec.cut.steps.is_empty() { vec![rec.cut.point] } else { rec.cut.steps.iter().map(|s| s.point).collect() };
                let depths = planes.iter().map(|&p| dot(p, camera.eye)).collect();
                Geom::Slice(Arc::new(SliceGeom::new(found.geom.clone(), found.loops.clone(), depths)))
            } else if let Some(swing) = rec.aligned.filter(|s| s.arm.is_some() && !rec.slice) {
                // An aligned section: the lines it draws, and the edges it offers, are not simply those of the swung body.
                let straight = Cut { point: rec.cut.point, normal: rec.cut.normal, ..Default::default() };
                let flat = model.section(&SectionSpec { label: &format!("{name}'"), cut: straight, aligned: None, breaks: &breaks }, camera).ok();
                let lines = |hidden| aligned_lines(&found, &camera, rec.cut.point, &swing, flat.as_deref(), hidden);
                Geom::Aligned(Arc::new(AlignedGeom::new(found.geom.clone(), flat.as_ref().map(|f| f.geom.clone()), lines(false), lines(true))))
            } else {
                Geom::Whole(found.geom.clone())
            };
            section = Some(found);
            geom
        } else {
            Geom::Whole(model.view(camera, base.tangent_edges, None, &breaks).map_err(said)?)
        };
        if let Some((_, radius)) = clip.filter(|_| !geom.whole().breaks.is_empty()) {
            // The detail's centre is kept in true view coordinates; a broken parent is drawn shortened.
            origin = geom.whole().squash(origin);
            clip = Some((origin, radius));
        }
        let turn = view.rotation.to_radians();
        Ok(ViewRT {
            id: view.id.clone(),
            rec: view.clone(),
            base: base.clone(),
            scale: view.scale,
            center: view.center,
            rotation: view.rotation,
            camera,
            geom,
            cut,
            section,
            model: model.clone(),
            clip,
            origin,
            cos: turn.cos(),
            sin: turn.sin(),
            lines: OnceLock::new(),
            others: OnceLock::new(),
            joined: OnceLock::new(),
            corners: OnceLock::new(),
            rings: Mutex::default(),
        })
    }

    pub fn model(&self) -> &Arc<Model> {
        &self.model
    }

    /// The features on offer: of the cut part in a section, otherwise of the whole part.
    pub fn features(&self) -> &FeatureSet {
        self.section.as_ref().map_or(&self.model.features, |s| &s.features)
    }

    /// The cut faces, in view mm; none in a view that is not cut.
    pub fn loops(&self) -> &[Vec<Vec<Pt>>] {
        self.section.as_ref().map_or(&[], |s| &s.loops)
    }

    /// Which part of an assembly each cut face belongs to.
    pub fn loop_parts(&self) -> &[usize] {
        self.section.as_ref().map_or(&[], |s| &s.body.loop_parts)
    }

    pub fn is_slice(&self) -> bool {
        self.cut.as_ref().is_some_and(|c| c.slice)
    }

    pub(crate) fn whole(&self) -> &ViewGeom {
        self.geom.whole()
    }

    // ---- mapping -------------------------------------------------------------
    pub fn to_sheet(&self, p: Pt) -> Pt {
        let x = (p[0] - self.origin[0]) * self.scale;
        let y = (p[1] - self.origin[1]) * self.scale;
        [self.center[0] + x * self.cos - y * self.sin, self.center[1] + x * self.sin + y * self.cos]
    }

    pub fn from_sheet(&self, p: Pt) -> Pt {
        let (x, y) = (p[0] - self.center[0], p[1] - self.center[1]);
        let u = (x * self.cos + y * self.sin) / self.scale;
        let v = (-x * self.sin + y * self.cos) / self.scale;
        [u + self.origin[0], v + self.origin[1]]
    }

    pub fn model_to_sheet(&self, point: Vec3) -> Pt {
        self.to_sheet(self.whole().project(point))
    }

    pub fn sheet_dir(&self, d: Pt) -> Pt {
        [d[0] * self.cos - d[1] * self.sin, d[0] * self.sin + d[1] * self.cos]
    }

    /// A sheet direction in the view's own axes.
    pub fn view_dir(&self, d: Pt) -> Pt {
        [d[0] * self.cos + d[1] * self.sin, -d[0] * self.sin + d[1] * self.cos]
    }

    fn on_sheet(&self, lines: &[Polyline]) -> Vec<Polyline> {
        lines.iter().map(|line| line.iter().map(|&p| self.to_sheet(p)).collect()).collect()
    }

    // ---- drawn geometry ------------------------------------------------------
    /// Visible and hidden polylines in sheet mm (clipped for a detail view).
    pub fn lines(&self) -> &DrawnLines {
        self.lines.get_or_init(|| self.draw())
    }

    fn draw(&self) -> DrawnLines {
        let (mut visible, mut hidden) = match self.joined() {
            Some(joined) => (joined.visible.clone(), joined.hidden.clone()),
            None => (self.geom.visible().to_vec(), self.geom.hidden().to_vec()),
        };
        if let Some(CutRecord { cut, .. }) = &self.cut {
            if let (Some(along), Some((_, inner))) = (cut.along, cut.steps.split_last()) {
                // Offset section (ASME Y14.3, 3.7.1): the offsets are not shown in the section view, so the edges the
                // steps of the cutting plane leave behind are taken out.
                let across = g::unit([dot(along, self.camera.right), dot(along, self.camera.up)]);
                let base = dot(self.whole().center3, along);
                let marks: Vec<f64> = inner.iter().map(|s| s.hi - base).collect();
                let on_step = |line: &Polyline| marks.iter().any(|m| line.iter().all(|&p| (g::dot(p, across) - m).abs() < 1e-4));
                visible.retain(|line| !on_step(line));
                hidden.retain(|line| !on_step(line));
            }
            if let Some(w) = cut.window {
                // Broken-out section (ASME Y14.3, 3.10): bounded by a break line, not by the straight sides of the cut.
                let c = self.whole().project(cut.point);
                visible.retain(|line| {
                    // Only the straight sides of the window itself: a part edge that merely lines up with one, elsewhere in the view, stays.
                    let upright = line.iter().all(|p| ((p[0] - c[0]).abs() - w.u).abs() < 1e-4 && (p[1] - c[1]).abs() <= w.v + 1e-4);
                    let level = line.iter().all(|p| ((p[1] - c[1]).abs() - w.v).abs() < 1e-4 && (p[0] - c[0]).abs() <= w.u + 1e-4);
                    !(upright || level)
                });
            }
        }
        if self.is_slice() {
            // A removed or revolved section shows only the cut face itself.
            visible = self.loops().iter().flatten().map(|ring| closed(ring)).collect();
            hidden.clear();
        }
        if self.rec.lines == "outline" {
            visible = self.geom.outline().to_vec();
            hidden.clear();
        }
        if let Some(half) = self.half_plane() {
            visible = clip_half(&visible, half);
            hidden = clip_half(&hidden, half);
        }
        if let Some((p0, n)) = self.half_divide() {
            // A half section: the edge where the cut half meets the uncut half is not a real edge of the part. It is drawn
            // as a centre line (by the layout), never as an outline.
            visible.retain(|line| !line.iter().all(|&q| g::dot(g::sub(q, p0), n).abs() < 1e-3));
        }
        if let Some((center, radius)) = self.clip {
            visible = clip_circle(&visible, center, radius);
            hidden = clip_circle(&hidden, center, radius);
        }
        DrawnLines { visible: self.on_sheet(&visible), hidden: if self.rec.show_hidden { self.on_sheet(&hidden) } else { Vec::new() } }
    }

    /// Point and normal in view mm of the line that divides a half section, or None.
    pub fn half_divide(&self) -> Option<(Pt, Pt)> {
        let rec = self.cut.as_ref()?;
        let side = rec.cut.side.filter(|_| !rec.slice && rec.cut.window.is_none())?;
        let n = [dot(side, self.camera.right), dot(side, self.camera.up)];
        let size = hypot(n[0], n[1]);
        (size >= 1e-6).then(|| (self.whole().project(rec.cut.point), [n[0] / size, n[1] / size]))
    }

    /// What a half view keeps; None for a whole view.
    pub fn half_plane(&self) -> Option<HalfPlane> {
        let limit = -2.0 / self.base.scale.max(1e-9); // the outline runs a little past the centre line
        let half = |axis, sign| Some(HalfPlane { axis, sign, limit });
        match self.base.half.as_str() {
            "right" => half(0, 1.0),
            "left" => half(0, -1.0),
            "top" => half(1, 1.0),
            "bottom" => half(1, -1.0),
            _ => None,
        }
    }

    /// Break lines in sheet mm: of a broken view, and round the window of a broken-out section.
    pub fn break_lines(&self) -> Vec<Polyline> {
        let mut lines = self.whole().break_lines.clone();
        if let Some((point, w)) = self.cut.as_ref().and_then(|r| r.cut.window.map(|w| (r.cut.point, w))) {
            // The irregular break line around a broken-out section, drawn only where it runs over material.
            let c = self.whole().project(point);
            let path = wavy_window(c, w.u, w.v, (0.9 / self.base.scale.max(1e-9)).min(0.12 * w.u.min(w.v)));
            lines.extend(path.split(|&p| !self.geom.on_material(p)).filter(|run| run.len() >= 2).map(<[Pt]>::to_vec));
        }
        if let Some((center, radius)) = self.clip {
            lines = clip_circle(&lines, center, radius);
        }
        self.on_sheet(&lines)
    }

    /// Model distance between two sheet points along sheet direction `d` (a broken view draws it shorter).
    pub fn true_distance(&self, a: Pt, b: Pt, d: Pt) -> f64 {
        if self.whole().breaks.is_empty() {
            return g::dot(g::sub(b, a), d).abs() / self.scale;
        }
        let real = |p| self.whole().true_point(self.from_sheet(p));
        g::dot(g::sub(real(b), real(a)), self.view_dir(d)).abs()
    }

    /// Width of the visible lines, where it is set for this view.
    pub fn line_weight(&self) -> Option<f64> {
        let own = |view: &View| view.line_weight.as_ref().filter(|w| truthy(w)).and_then(|w| float(w).ok());
        own(&self.rec).or_else(|| own(&self.base))
    }

    /// Other models drawn over this view. One that cannot be read is left out.
    pub fn overlay_lines(&self) -> &[Overlay] {
        self.others.get_or_init(|| {
            let Some(Value::Array(specs)) = &self.base.overlays else { return Vec::new() };
            let apart = |spec: &&Map| self.joined().is_none() || !in_solid(spec);
            specs.iter().filter_map(Value::as_object).filter(apart).filter_map(|spec| self.overlay(spec)).collect()
        })
    }

    /// Mating parts drawn in solid line stand in the view like the part itself: what is behind is hidden, and a shaded view
    /// shades them too. None when there are none, or in a cut or broken view, where they are only drawn over it.
    fn joined(&self) -> Option<&ViewGeom> {
        let made = self.joined.get_or_init(|| {
            let Some(Value::Array(specs)) = &self.base.overlays else { return None };
            if self.cut.is_some() || !self.whole().breaks.is_empty() {
                return None;
            }
            let others: Vec<Arc<Model>> = specs.iter().filter_map(Value::as_object).filter(|spec| in_solid(spec)).filter_map(mating).collect();
            if others.is_empty() {
                return None;
            }
            together(&self.model, &others).ok()?.view(self.camera, self.base.tangent_edges, Some(self.whole().center3), &[]).ok()
        });
        made.as_deref()
    }

    /// The facets of a shaded view.
    pub(crate) fn shades(&self) -> &[Shade] {
        self.joined().unwrap_or_else(|| self.whole()).triangles()
    }

    fn overlay(&self, spec: &Map) -> Option<Overlay> {
        let other = mating(spec)?;
        let geom = other.view(self.camera, false, Some(self.whole().center3), &[]).ok()?;
        let drawn = if spec.get("lines").and_then(Value::as_str) == Some("outline") { geom.outline() } else { &geom.visible };
        let lines = match self.clip {
            Some((center, radius)) => self.on_sheet(&clip_circle(drawn, center, radius)),
            None => self.on_sheet(drawn),
        };
        Some(Overlay { lines, line: spec.get("line").map_or("phantom".into(), text), weight: spec.get("weight").and_then(|w| float(w).ok()) })
    }

    /// The same with the other parts drawn over it.
    pub fn extent(&self) -> Box2 {
        let joined = self.joined().map(|_| &self.lines().visible);
        let points: Vec<Pt> = self.overlay_lines().iter().map(|o| &o.lines).chain(joined).flatten().flatten().copied().collect();
        if points.is_empty() { self.bbox() } else { g::box_union(self.bbox(), g::box_of(&points)) }
    }

    /// Sheet box around everything this view draws.
    pub fn bbox(&self) -> Box2 {
        g::box_of(&self.corners())
    }

    /// Sheet corners of the box around the view along its own axes: for a view turned on the sheet (an auxiliary view)
    /// the turned rectangle that hugs it, not the upright box around that.
    pub fn corners(&self) -> [Pt; 4] {
        *self.corners.get_or_init(|| {
            if let Some((_, radius)) = self.clip {
                let r = radius * self.scale;
                return g::box_poly([self.center[0] - r, self.center[1] - r, self.center[0] + r, self.center[1] + r]);
            }
            let [mut x0, mut y0, mut x1, mut y1] = self.geom.bbox();
            if self.is_slice() && !self.loops().is_empty() {
                [x0, y0, x1, y1] = g::box_of(self.loops().iter().flatten().flatten());
            }
            if let Some(HalfPlane { axis, sign, limit }) = self.half_plane() {
                let edge = limit * sign;
                match (axis, sign > 0.0) {
                    (0, true) => x0 = x0.max(edge),
                    (0, false) => x1 = x1.min(edge),
                    (_, true) => y0 = y0.max(edge),
                    (_, false) => y1 = y1.min(edge),
                }
            }
            [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|p| self.to_sheet(p))
        })
    }

    /// A drawn edge by its id.
    pub fn entity(&self, id: &str) -> Option<Cow<'_, Ent2>> {
        let ent = self.geom.entity(id)?;
        if let Some((center, radius)) = self.clip.filter(|_| ent.kind == EntKind::Line) {
            // A detail view shows only the stretch of an edge inside its circle: that stretch is what a dimension is
            // attached to, so extension lines start at the circle and not at an end the detail does not show.
            let pieces = clip_circle(&[vec![ent.p0, ent.p1]], center, radius);
            if let Some([p0, .., p1]) = pieces.first().map(Vec::as_slice)
                && (g::dist(*p0, ent.p0) > 1e-9 || g::dist(*p1, ent.p1) > 1e-9)
            {
                return Some(Cow::Owned(Ent2 { p0: *p0, p1: *p1, ..ent.clone() }));
            }
        }
        Some(Cow::Borrowed(ent))
    }

    /// Is this view position inside what the view draws (the detail circle, the half shown, the cut face of a removed
    /// section, not in the gap of a break)? `p` is in drawn view coordinates.
    pub fn shows(&self, p: Pt) -> bool {
        let cut_off = self.half_plane().is_some_and(|h| p[h.axis] * h.sign < h.limit - 1e-9);
        let in_gap = || !self.whole().breaks.is_empty() && self.whole().in_gap(p);
        let off_face = || matches!(&self.geom, Geom::Slice(face) if !face.within(p));
        self.in_view(p) && !cut_off && !in_gap() && !off_face()
    }

    /// The place on the line a-b (drawn view coordinates) nearest to the fraction `f` of it where the line is drawn: a view
    /// that is broken off shows nothing in the gap, and right beside the break line there is no room for an arrow.
    pub fn drawn_part(&self, a: Pt, b: Pt, f: f64) -> f64 {
        let whole = self.whole();
        let run = g::dist(a, b);
        if whole.breaks.is_empty() || run < 1e-9 {
            return f;
        }
        let beside = 2.5 / self.scale / run;
        let drawn = |f: f64| (0.0..=1.0).contains(&f) && [-beside, 0.0, beside].iter().all(|by| !whole.in_gap(g::lerp(a, b, f + by)));
        let steps = (0..=100).flat_map(|n| [f - 0.01 * f64::from(n), f + 0.01 * f64::from(n)]);
        steps.into_iter().find(|f| drawn(*f)).unwrap_or(f)
    }

    /// The pieces of the line a-b (drawn view coordinates) that lie inside what this view draws: within the detail
    /// circle, on the half shown, across the cut face of a removed section. Empty when the view shows none of it.
    pub fn shown_stretch(&self, a: Pt, b: Pt) -> Vec<(Pt, Pt)> {
        let mut runs = vec![vec![a, b]];
        if let Some((center, radius)) = self.clip {
            runs = clip_circle(&runs, center, radius);
        }
        if let Some(half) = self.half_plane() {
            runs = clip_half(&runs, half);
        }
        let ends = runs.iter().filter_map(|r| Some((*r.first()?, *r.last()?)));
        let on_face = |&(p, q): &(Pt, Pt)| !matches!(&self.geom, Geom::Slice(face) if !g::seg_box_hit(p, q, face.bbox));
        ends.filter(on_face).filter(|&(p, q)| g::dist(p, q) > 1e-9).collect()
    }

    /// Radius at which a hole centred on `p` shows in this view, or None when the view does not draw it.
    pub fn shown_hole_radius(&self, p: Pt, radius: f64) -> Option<f64> {
        if !self.shows(p) {
            return None;
        }
        match &self.geom {
            Geom::Slice(face) => face.opening_radius(p), // only an opening of the cut face itself is a circle here
            _ => Some(radius),
        }
    }

    /// Where an aligned section draws a hole of the part, as its entry and direction: what lies on the arm is swung into
    /// the plane with it. Every other view draws it where it is.
    pub fn swung(&self, entry: Vec3, way: Vec3) -> (Vec3, Vec3) {
        let Some(CutRecord { cut, aligned: Some(Swing { axis, keep, angle, arm: Some(arm) }), .. }) = &self.cut else { return (entry, way) };
        let rel = sub(entry, cut.point);
        if dot(rel, *arm) <= dot(rel, *keep) {
            return (entry, way);
        }
        let (sin, cos) = angle.to_radians().sin_cos();
        let turned = |v: Vec3| add(add(mul(v, cos), mul(cross(*axis, v), sin)), mul(*axis, dot(*axis, v) * (1.0 - cos)));
        (add(cut.point, turned(rel)), turned(way))
    }

    /// Does this view draw the two sides of something round whose axis runs from `a` to `b` (view mm), `radius` its largest?
    /// They are straight lines along the axis, as far to one side of it as to the other. A hole behind solid material has
    /// none unless hidden lines are shown, and then its centre line would stand for nothing that can be seen.
    pub fn draws_sides(&self, a: Pt, b: Pt, radius: f64, hidden_too: bool) -> bool {
        let u = g::unit(g::sub(b, a));
        let length = g::dist(a, b);
        let drawn = self.lines();
        let mut sides: [Vec<f64>; 2] = [vec![], vec![]];
        for line in drawn.visible.iter().chain(drawn.hidden.iter().filter(|_| hidden_too)) {
            for w in line.windows(2) {
                let (p, q) = (self.from_sheet(w[0]), self.from_sheet(w[1]));
                if g::cross(u, g::unit(g::sub(q, p))).abs() > 0.01 {
                    continue;
                }
                let (tp, tq) = (g::dot(g::sub(p, a), u), g::dot(g::sub(q, a), u));
                let along = tp.max(tq).min(length) - tp.min(tq).max(0.0);
                let off = g::cross(u, g::sub(p, a));
                if along > (0.1 * length).min(0.5) && off.abs() > 0.05 * radius && off.abs() < radius + 0.05 {
                    sides[usize::from(off > 0.0)].push(off.abs());
                }
            }
        }
        // A view cut short (a detail, one half) may leave only one of them, when the other lies beyond the cut.
        let across = g::mul(g::perp(u), radius);
        let ends = [g::add(g::lerp(a, b, 0.5), across), g::sub(g::lerp(a, b, 0.5), across)];
        let beyond = |p: Pt| self.half_plane().is_some_and(|h| p[h.axis] * h.sign < 0.0) || !self.in_view(p);
        let parted = self.half_divide().is_some_and(|(at, n)| ends.iter().any(|p| g::dot(g::sub(*p, at), n) < 0.0) && ends.iter().any(|p| g::dot(g::sub(*p, at), n) > 0.0));
        if parted || ends.into_iter().any(beyond) {
            return sides.iter().any(|s| !s.is_empty());
        }
        sides[0].iter().any(|one| sides[1].iter().any(|other| (one - other).abs() < 0.05))
    }

    /// Tip and root radius in view mm of a ring of teeth or fins that stands on a larger body, inside `limit`.
    ///
    /// Seen along its axis such a ring has no outline of its own in the part's shadow: the flange behind it fills every
    /// direction out past the limit. What the view still shows of it are its drawn lines, so the ring is read from them:
    /// in each direction the outermost visible line inside the limit. None when the shadow does end inside the limit
    /// somewhere (feet or lugs on a ring that is its own outline: the shadow gives that one).
    pub fn drawn_envelope(&self, center: Pt, limit: f64) -> Option<Ring> {
        const COUNT: usize = 720;
        let count = COUNT as f64;
        let [x0, y0, x1, y1] = self.geom.bbox();
        let far = [[x0, y0], [x0, y1], [x1, y0], [x1, y1]].iter().map(|p| hypot(p[0] - center[0], p[1] - center[1])).fold(f64::NEG_INFINITY, f64::max) + 1.0;
        if far <= limit {
            return None;
        }
        let step = ((far - limit) / 400.0).max(0.02);
        for k in 0..COUNT {
            let a = 2.0 * PI * k as f64 / count;
            let (ux, uy) = (a.cos(), a.sin());
            let mut t = far;
            while t > limit && !self.geom.on_material([center[0] + ux * t, center[1] + uy * t]) {
                t -= step;
            }
            if t <= limit {
                return None;
            }
        }
        let mut reach = [0.0f64; COUNT];
        for (p, q) in self.geom.visible().iter().flat_map(|line| line.windows(2)).map(|w| (w[0], w[1])) {
            let span = hypot(q[0] - p[0], q[1] - p[1]);
            let off = |p: Pt| hypot(p[0] - center[0], p[1] - center[1]);
            let near = off(p).min(off(q)).max(1e-6);
            // Two samples to each direction it spans.
            let pieces = ((span / (near * PI / count).max(1e-6)) as i64 + 1).max(1);
            for i in 0..=pieces {
                let (i, n) = (i as f64, pieces as f64);
                let x = p[0] + (q[0] - p[0]) * i / n - center[0];
                let y = p[1] + (q[1] - p[1]) * i / n - center[1];
                let d = hypot(x, y);
                if 1e-9 < d && d <= limit {
                    let k = (round0(y.atan2(x) / (2.0 * PI) * count) as i64).rem_euclid(COUNT as i64) as usize;
                    reach[k] = reach[k].max(d);
                }
            }
        }
        let mut ordered: Vec<f64> = reach.into_iter().filter(|&r| r > 0.0).collect();
        if ordered.len() < COUNT / 2 {
            return None; // too little is drawn about this centre to be a ring
        }
        ordered.sort_by(|a, b| b.total_cmp(a));
        let tip = common_reach(&ordered);
        let root = ordered[ordered.len() - 1];
        // Exact sizes from arcs about this centre where the ring has them.
        let arcs: Vec<f64> = self
            .geom
            .entities()
            .by_id
            .values()
            .filter(|e| matches!(e.kind, EntKind::Arc | EntKind::Circle) && e.visible == Seen::Visible)
            .filter(|e| e.center.is_some_and(|c| hypot(c[0] - center[0], c[1] - center[1]) < 0.02))
            .filter_map(|e| e.radius)
            .collect();
        let snap = |r: f64| {
            let near = arcs.iter().copied().filter(|a| (a - r).abs() < (0.005 * r).max(0.3));
            num::min_by(near, |a| (a - r).abs()).unwrap_or(r)
        };
        Some((snap(tip), snap(root)))
    }

    /// How many mm of the line a-b on the sheet lie over the part.
    pub fn length_over(&self, a: Pt, b: Pt) -> f64 {
        let run = g::dist(a, b);
        let steps = run.ceil().max(1.0) as usize;
        let over = (0..steps).filter(|&k| self.on_material(g::lerp(a, b, (k as f64 + 0.5) / steps as f64))).count();
        over as f64 * run / steps as f64
    }

    /// Does this sheet point fall on the part as the view shows it?
    pub fn on_material(&self, sheet_pt: Pt) -> bool {
        let p = self.from_sheet(sheet_pt);
        let inside = self.clip.is_none_or(|(center, radius)| g::dist(p, center) <= radius);
        inside && self.half_plane().is_none_or(|h| p[h.axis] * h.sign >= h.limit) && self.geom.on_material(p)
    }

    /// Inside the circle of a detail view; always so in any other view.
    pub fn in_view(&self, p: Pt) -> bool {
        self.clip.is_none_or(|(center, radius)| g::dist(p, center) <= radius * 1.001)
    }

    /// The ring about a centre inside a limit, worked out once for each.
    pub(crate) fn kept_ring(&self, center: Pt, limit: Option<f64>, work_out: impl FnOnce() -> Ring) -> Ring {
        let key = (center.map(|c| key_nd(c, 4)), limit.map(f64::to_bits));
        let mut rings = self.rings.lock().unwrap_or_else(PoisonError::into_inner);
        *rings.entry(key).or_insert_with(work_out)
    }
}

/// A mating part drawn like the part itself, all its visible edges in solid line.
fn in_solid(spec: &Map) -> bool {
    spec.get("line").and_then(Value::as_str) == Some("solid") && spec.get("lines").and_then(Value::as_str) != Some("outline")
}

/// The model of a mating part where it stands; None when it cannot be read.
fn mating(spec: &Map) -> Option<Arc<Model>> {
    let placement: Option<Placement> = filled(spec, "placement").map(|p| from_value(p.clone())).transpose().ok()?;
    overlay_model(Path::new(spec.get("path")?.as_str()?), placement.as_ref()).ok()
}

/// A ring of points with its first point again at the end.
pub(crate) fn closed(ring: &[Pt]) -> Polyline {
    ring.iter().chain(ring.first()).copied().collect()
}

/// The free-hand line round a window: a wave that never quite repeats, along the four sides from the lower left corner.
fn wavy_window(c: Pt, hu: f64, hv: f64, amp: f64) -> Polyline {
    let corners = [[c[0] - hu, c[1] - hv], [c[0] + hu, c[1] - hv], [c[0] + hu, c[1] + hv], [c[0] - hu, c[1] + hv]];
    let mut path = Vec::new();
    let mut k = 0.0f64;
    for (n, &a) in corners.iter().enumerate() {
        let b = corners[(n + 1) % 4];
        let steps = ((g::dist(a, b) / (amp * 3.0).max(1e-6)) as i64).max(6);
        let across = g::perp(g::unit(g::sub(b, a)));
        for i in 0..steps {
            k += 1.0;
            let wobble = amp * (k * 1.9).sin() * (0.55 + 0.45 * (k * 0.73 + 1.0).sin());
            let p = g::lerp(a, b, i as f64 / steps as f64);
            path.push([p[0] + across[0] * wobble, p[1] + across[1] * wobble]);
        }
    }
    closed(&path)
}
