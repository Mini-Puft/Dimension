//! Views: putting them on a sheet, finding room for them, changing, moving and deleting them.

use std::collections::BTreeSet;
use std::path::Path;

use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_geom::model::{Placement, overlay_model};
use dimension_geom::num::{hypot, max_by, round_nd};
use dimension_geom::project::{EntKind, ISO_VIEWS, STANDARD_VIEWS, standard_camera};
use dimension_geom::vec::{Vec3, cross, norm};
use dimension_place::{ViewRT, arrange_standard_views, aux_camera, drawable_area, revision_box};
use dimension_sheet::drawing::{View, format_scale};
use dimension_sheet::value::{g as short, quoted, text, truthy};
use serde_json::{Value, json};

use crate::anchors::entity;
use crate::tables::{live, owned};
use crate::values::{is_set, kind, map, plain_number, point, word};
use crate::{Document, Map, Result, Shown, paths, refuse};

/// The entries of an overlay's placement in the order the file has them.
fn written(placement: &Placement) -> Value {
    let mut out = Map::new();
    for (key, value) in [("offset", placement.offset), ("pitch", placement.pitch), ("axis", placement.axis)] {
        out.extend(value.map(|v| (key.to_owned(), json!(v))));
    }
    out.extend(placement.angle.map(|angle| ("angle".into(), json!(angle))));
    out.extend(placement.count.map(|count| ("count".into(), json!(count))));
    Value::Object(out)
}

/// Where a view goes and how it is drawn.
#[derive(Debug, Clone, Default)]
pub struct ViewLook<'a> {
    /// Full size when left out.
    pub scale: Option<f64>,
    /// Hidden lines; when left out they show where they help.
    pub show_hidden: Option<bool>,
    pub shaded: bool,
    /// A camera of one's own: model directions towards the viewer and up the sheet, `[x, y, z]` each.
    pub eye: Option<&'a Value>,
    pub up: Option<&'a Value>,
}

/// Settings of a view to change. What is left out stays.
#[derive(Debug, Clone, Default)]
pub struct ViewChange<'a> {
    pub scale: Option<f64>,
    pub show_hidden: Option<bool>,
    pub shaded: Option<bool>,
    pub tangent_edges: Option<bool>,
    /// An empty text takes a given name off again.
    pub label: Option<&'a str>,
    /// all or outline
    pub lines: Option<&'a str>,
    /// Of the visible lines, in mm; 0 goes back to the drawing's own.
    pub line_weight: Option<f64>,
    /// left, right, top or bottom; none for the whole view.
    pub half: Option<&'a str>,
}

/// A second model drawn over a view, in the same model coordinates (mating parts, the next assembly).
#[derive(Debug, Clone, Default)]
pub struct OverlayLook<'a> {
    /// phantom, solid, hidden or center
    pub line: Option<&'a str>,
    /// all or outline
    pub lines: Option<&'a str>,
    pub weight: Option<f64>,
    /// `[x, y, z]` in model millimetres, as are axis and pitch.
    pub offset: Option<&'a Value>,
    pub axis: Option<&'a Value>,
    pub angle: Option<f64>,
    pub count: Option<i64>,
    pub pitch: Option<&'a Value>,
}

pub(crate) fn good_scale(scale: f64) -> bool {
    scale > 0.0 && scale <= 1000.0
}

/// The middle of what was, less the middle of what is: how far a view has to go to stay centred.
pub(crate) fn off_center(before: Box2, after: Box2) -> Pt {
    [0, 1].map(|k| (before[k] + before[k + 2] - after[k] - after[k + 2]) / 2.0)
}

/// The view shows nothing but the cut face.
pub(crate) fn only_the_face(view: &View) -> bool {
    view.cut.as_ref().and_then(Value::as_object).is_some_and(|cut| is_set(cut, "slice"))
}

fn three(value: Option<&Value>) -> Option<Vec3> {
    let numbers: Vec<f64> = value?.as_array()?.iter().map(plain_number).collect::<Option<_>>()?;
    numbers.try_into().ok()
}

fn overlays(view: &View) -> Vec<Value> {
    view.overlays.as_ref().and_then(Value::as_array).cloned().unwrap_or_default()
}

fn overlay_path(spec: &Value) -> &str {
    spec.get("path").and_then(Value::as_str).unwrap_or("")
}

impl Document {
    pub(crate) fn view_mut(&mut self, id: &str) -> Result<&mut View> {
        let (sheet, view) = self.drawing.locate_view(id)?;
        Ok(&mut self.drawing.sheets[sheet].views[view])
    }

    /// Arranges views of the model on a sheet, in line with each other. A view that is there already, on the same
    /// spot, is not added again.
    pub fn add_standard_views(&mut self, sheet: Option<&str>, names: &[&str], scale: Option<f64>, shaded_iso: bool, gap: Option<f64>) -> Result<Vec<Map>> {
        let model = self.need_model()?.clone();
        let sheet = self.drawing.sheet(sheet)?.clone();
        let names: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
        if names.iter().collect::<BTreeSet<_>>().len() != names.len() {
            refuse!("Each view is named once: the same view twice would lie on top of itself.");
        }
        if scale.is_some_and(|s| !good_scale(s)) {
            refuse!("Scale must be greater than zero and at most 1000.");
        }
        if gap.is_some_and(|gap| !(10.0..=200.0).contains(&gap)) {
            refuse!("gap is the space between views in mm, from 10 to 200.");
        }
        let asked: Vec<&str> = names.iter().map(String::as_str).collect();
        let arranged = arrange_standard_views(&self.drawing, &sheet, &model, &asked, scale, gap.unwrap_or(45.0))?;
        self.snapshot();
        let mut out = vec![];
        // The layout is worked out from the front view, but only the views asked for are drawn.
        for place in arranged.views.iter().filter(|p| names.contains(&p.name)) {
            let mut row = map! {"id": null, "direction": place.name, "center": point(place.center, 2), "scale": format_scale(place.scale)};
            let twin = |v: &&View| {
                v.direction == place.name
                    && !v.eye.as_ref().is_some_and(truthy)
                    && ["standard", "isometric"].contains(&v.kind.as_str())
                    && hypot(v.center[0] - place.center[0], v.center[1] - place.center[1]) < 1.0
                    && (v.scale - place.scale).abs() < 1e-9
            };
            if let Some(twin) = self.drawing.sheet(Some(&sheet.id))?.views.iter().find(twin) {
                row.insert("id".into(), json!(twin.id));
                row.insert("note".into(), json!("already on the sheet; not added again"));
            } else {
                let id = self.drawing.next_id("V");
                let iso = ISO_VIEWS.contains(&place.name.as_str());
                let view = View {
                    kind: if iso { "isometric" } else { "standard" }.into(),
                    direction: place.name.clone(),
                    center: place.center,
                    scale: place.scale,
                    show_hidden: self.hidden_default(&place.name)?,
                    shaded: iso && shaded_iso && !model.is_assembly(),
                    ..View::new(&id)
                };
                self.drawing.sheet_mut(Some(&sheet.id))?.views.push(view);
                row.insert("id".into(), json!(id));
            }
            out.push(row);
        }
        if let (Some(gap), Some(first)) = (gap.filter(|gap| arranged.gap < gap - 0.5), out.first_mut()) {
            let note = format!("{} The views fit only with {} mm between them, not the {} asked for; use a smaller scale for more room.", word(first, "note"), short(arranged.gap), short(gap));
            first.insert("note".into(), json!(note.trim()));
        }
        self.changed();
        Ok(out)
    }

    /// Hidden lines start off where they would only clutter: pictorial views, assemblies, and thin plates seen on edge.
    fn hidden_default(&self, direction: &str) -> Result<bool> {
        let model = self.need_model()?;
        if ISO_VIEWS.contains(&direction) || model.is_assembly() {
            return Ok(false);
        }
        let b = model.bbox();
        let sizes = [b[3] - b[0], b[4] - b[1], b[5] - b[2]];
        let thin = (1..3).fold(0, |thin, k| if sizes[k] < sizes[thin] { k } else { thin });
        if sizes[thin] < 0.08 * sizes.into_iter().fold(0.0, f64::max) {
            let eye = standard_camera(direction, &self.drawing.front, &self.drawing.up)?.eye;
            return Ok(eye[thin].abs() >= 0.5);
        }
        Ok(true)
    }

    /// One more view of the model, at a place on the sheet. Returns its id.
    pub fn add_view(&mut self, sheet: Option<&str>, direction: &str, at: Pt, look: &ViewLook) -> Result<String> {
        self.need_model()?;
        let sheet = self.drawing.sheet(sheet)?.id.clone();
        let scale = look.scale.unwrap_or(1.0);
        if !good_scale(scale) {
            refuse!("Scale must be greater than zero and at most 1000 (1 is full size, 0.5 is half size, 2 is double).");
        }
        let direction = direction.to_lowercase();
        let base = View { center: at, scale, shaded: look.shaded, ..View::new("") };
        let view = if look.eye.is_some() || look.up.is_some() {
            let Some((eye, up)) = three(look.eye).zip(three(look.up)).filter(|(eye, up)| norm(*eye) >= 1e-9 && norm(cross(*eye, *up)) >= 1e-9) else {
                refuse!("eye and up are two different model directions, each [x, y, z]: eye points from the part to the viewer, up is what should point up on the sheet.");
            };
            View { kind: "isometric".into(), direction: "iso".into(), show_hidden: look.show_hidden.unwrap_or(false), eye: Some(json!(eye)), up: Some(json!(up)), ..base }
        } else {
            let known = || STANDARD_VIEWS.into_iter().chain(ISO_VIEWS);
            if !known().any(|v| v == direction) {
                refuse!("Unknown view direction {}. Choose from: {}.", quoted(&direction), known().collect::<Vec<_>>().join(", "));
            }
            let kind = if ISO_VIEWS.contains(&direction.as_str()) { "isometric" } else { "standard" };
            let show_hidden = look.show_hidden.map_or_else(|| self.hidden_default(&direction), Ok)?;
            View { kind: kind.into(), direction, show_hidden, ..base }
        };
        self.snapshot();
        let id = self.drawing.next_id("V");
        self.drawing.sheet_mut(Some(&sheet))?.views.push(View { id: id.clone(), ..view });
        self.changed();
        Ok(id)
    }

    /// Draws a view once more, on its own sheet or another one, and hands some of its dimensions over: where angles and
    /// lengths run across each other on one view, one carries the lengths and the other the angles. No dimension is given
    /// twice; the centre marks stand in both. Without `items`, all angles go. Returns the id of the new view.
    pub fn repeat_view(&mut self, id: &str, what: Option<&str>, items: Option<&[String]>, sheet: Option<&str>) -> Result<String> {
        const PLACED: [&str; 4] = ["offset", "radius", "text_shift", "side"];
        let (home, original) = self.drawing.find_view(id)?;
        let (home, original) = (home.id.clone(), original.clone());
        let to = match sheet {
            Some(sheet) => self.drawing.sheet(Some(sheet))?.id.clone(),
            None => home.clone(),
        };
        if original.repeats.is_some() || !["standard", "section", "auxiliary"].contains(&original.kind.as_str()) {
            refuse!("Only a whole view can be repeated: not a detail, a picture, or a view that repeats another one already.");
        }
        let own = |i: &&Map| word(i, "view") == original.id;
        let goes = |i: &&Map| items.map_or(kind(i) == "angular", |ids| ids.iter().any(|id| id == word(i, "id")));
        let moved: Vec<Map> = self.drawing.sheet(Some(&home))?.items.iter().filter(own).filter(goes).cloned().collect();
        if moved.is_empty() {
            refuse!("There is nothing on view {} to go to the repeated view.", original.id);
        }
        if let Some(missing) = items.and_then(|ids| ids.iter().find(|id| !moved.iter().any(|i| word(i, "id") == **id))) {
            refuse!("There is no item {missing} on view {}.", original.id);
        }
        let marks: Vec<Map> = self.drawing.sheet(Some(&home))?.items.iter().filter(own).filter(|i| ["centermark", "centerline"].contains(&kind(i))).cloned().collect();
        self.snapshot();
        let new = self.drawing.next_id("V");
        let mut repeated = original.clone();
        repeated.id.clone_from(&new);
        repeated.repeats = Some(json!({"view": original.id, "for": what.unwrap_or("ANGLES").to_uppercase()}));
        if repeated.kind != "section" {
            repeated.parent = None;
            if repeated.label.is_empty() {
                let side = if repeated.direction == "back" { "rear" } else { &repeated.direction };
                repeated.label = format!("{} VIEW", side.to_uppercase());
            }
        }
        let mut taken: Vec<Map> = moved.clone();
        for item in &mut taken {
            PLACED.iter().for_each(|key| drop(item.shift_remove(*key)));
        }
        for mark in marks {
            let mut mark = mark;
            mark.insert("id".into(), json!(self.drawing.next_id("m")));
            taken.push(mark);
        }
        for item in &mut taken {
            item.insert("view".into(), json!(new));
        }
        self.drawing.sheet_mut(Some(&home))?.items.retain(|i| !moved.iter().any(|m| word(m, "id") == word(i, "id")));
        let there = self.drawing.sheet_mut(Some(&to))?;
        there.views.push(repeated);
        there.items.extend(taken);
        self.changed();
        self.seat_repeated(&new)?;
        self.changed();
        self.refresh_tables()?;
        Ok(new)
    }

    /// Puts a repeated view in line with the first one where there is room, so that the two are seen as the same view; or
    /// anywhere, and on another sheet where it stood on its own.
    pub(crate) fn seat_repeated(&mut self, id: &str) -> Result<()> {
        let (home, view) = self.drawing.find_view(id)?;
        let (home, first) = (home.id.clone(), view.repeated().map(|(of, _)| of.to_owned()));
        let first = first.and_then(|of| self.drawing.find_view(&of).ok()).filter(|(s, _)| s.id == home).map(|(_, v)| v.center);
        if let Some(at) = first {
            let layout = self.layout(Some(&home))?;
            let b = layout.views.get(id).map_or([0.0; 4], ViewRT::bbox);
            let (wide, high) = (b[2] - b[0] + 45.0, b[3] - b[1] + 45.0);
            for by in [[0.0, -high], [wide, 0.0], [0.0, high], [-wide, 0.0]] {
                self.view_mut(id)?.center = g::add(at, by);
                if self.settle_view(&home, id, Some(at))?.is_none() {
                    return Ok(());
                }
            }
            // Nowhere as the other views stand now: under the first one or beside it, whichever takes less of the sheet, and
            // the spacing makes all of them give way.
            let (border, _) = drawable_area(&self.drawing, self.drawing.sheet(Some(&home))?)?;
            let under = high / (border[3] - border[1]) <= wide / (border[2] - border[0]);
            self.view_mut(id)?.center = g::add(at, if under { [0.0, -high] } else { [wide, 0.0] });
            return Ok(());
        }
        self.settle_view(&home, id, None).map(drop)
    }

    /// The name a new section, detail or auxiliary view gets: the first letter no view and no datum has.
    pub(crate) fn next_label(&self) -> String {
        let used = |letter: &str| self.drawing.sheets.iter().any(|s| s.views.iter().any(|v| v.label == letter) || s.items.iter().any(|i| kind(i) == "datum" && word(i, "letter") == letter));
        "ABCDEFGHJKLMNPRTUVWXY".chars().map(String::from).find(|c| !used(c)).unwrap_or_else(|| "Z".into())
    }

    /// The name asked for, or the next free letter.
    pub(crate) fn label_or_next(&self, label: Option<&str>) -> String {
        label.filter(|l| !l.is_empty()).map_or_else(|| self.next_label(), str::to_uppercase)
    }

    /// Part of a view drawn larger: the circle of `radius` model mm about `center`.
    pub fn add_detail_view(&mut self, parent: &str, center: &Value, radius: f64, scale: f64, at: Option<Pt>, label: Option<&str>) -> Result<Map> {
        self.need_model()?;
        let (sheet, parent) = self.drawing.find_view(parent)?;
        let (sheet, parent) = (sheet.id.clone(), parent.clone());
        if parent.kind == "detail" {
            refuse!("A detail view cannot be taken from another detail view. Use its parent view.");
        }
        if radius <= 0.0 || scale <= 0.0 {
            refuse!("radius (model mm) and scale must be greater than zero.");
        }
        let view = self.view(&parent.id)?;
        // Stored as the true position, so later breaks of the parent do not move it.
        let middle = view.geom.whole().true_point(view.from_sheet(self.locate(&view, center)?));
        let label = self.label_or_next(label);
        let at = match at {
            Some(at) => at,
            None => self.room_for_circle(&sheet, &view, radius * scale)?,
        };
        self.snapshot();
        let id = self.drawing.next_id("V");
        let detail = View {
            kind: "detail".into(),
            direction: parent.direction,
            center: at,
            scale,
            show_hidden: parent.show_hidden,
            label: label.clone(),
            parent: Some(parent.id),
            detail: Some(json!({"center": point(middle, 5), "radius": radius})),
            ..View::new(&id)
        };
        self.drawing.sheet_mut(Some(&sheet))?.views.push(detail);
        self.changed();
        if !self.view(&id).is_ok_and(|v| !v.lines().visible.is_empty() || !v.lines().hidden.is_empty()) {
            let refused = self.undone("Nothing of the part lies inside that circle, so the detail would be empty. Put the centre on the feature to enlarge, or use a larger radius.");
            self.changed();
            return Err(refused);
        }
        Ok(map! {"id": id, "label": label, "center": point(at, 2)})
    }

    fn room_for_circle(&self, sheet: &str, parent: &Shown, r: f64) -> Result<Pt> {
        let (border, title) = drawable_area(&self.drawing, self.drawing.sheet(Some(sheet))?)?;
        let taken: Vec<Box2> = parent.layout().views.values().map(|v| v.bbox()).chain([title]).collect();
        let ys = [border[3] - 18.0 - r, (border[1] + border[3]) / 2.0, title[3] + 26.0 + r, border[1] + 26.0 + r];
        let xs = [border[2] - 18.0 - r, (border[0] + border[2]) / 2.0, border[0] + 18.0 + r];
        let clear = |[x, y]: &Pt| {
            let b = [x - r - 8.0, y - r - 18.0, x + r + 8.0, y + r + 8.0];
            g::box_inside(b, border, 2.0) && !taken.iter().any(|t| g::box_overlap(b, *t, 6.0))
        };
        match ys.into_iter().flat_map(|y| xs.map(|x| [x, y])).find(clear) {
            Some(spot) => Ok(spot),
            None => refuse!("No free space was found for the detail view. Give x and y (sheet mm), or use a smaller scale or radius."),
        }
    }

    /// A view square to a sloping edge of its parent, turned so that it stands in line with it.
    pub fn add_auxiliary_view(&mut self, parent: &str, edge: &Value, at: Option<Pt>, label: Option<&str>) -> Result<Map> {
        let model = self.need_model()?.clone();
        let (sheet, record) = self.drawing.find_view(parent)?;
        let (sheet, record) = (sheet.id.clone(), record.clone());
        let view = self.view(parent)?;
        let anchor = self.parse_anchor(&view, edge)?;
        let Some(ent) = entity(&view, word(&anchor, "ref")).filter(|e| e.kind == EntKind::Line) else {
            refuse!("An auxiliary view needs a straight inclined edge of the parent view, for example 'E12'. Call list_features to find it.");
        };
        let frame = view.layout().edge_frame(&view, &anchor, None)?;
        let (mut along, away) = (frame.along, frame.normal);
        if along[0] < -1e-9 || along[0].abs() < 1e-9 && along[1] < 0.0 {
            along = along.map(|c| -c);
        }
        let in_view = |d: Pt| g::rotate(d, -view.rotation, [0.0, 0.0]);
        let (eye, up) = aux_camera(&view.camera, in_view(along), in_view(away));
        let label = self.label_or_next(label);
        let nine = |v: Vec3| Some(json!(v.map(|c| round_nd(c, 9))));
        self.snapshot();
        let id = self.drawing.next_id("V");
        let mut made = View {
            kind: "auxiliary".into(),
            direction: record.direction,
            center: at.unwrap_or_default(),
            scale: record.scale,
            // Turned on the sheet so that its horizontal axis lies along the inclined edge.
            rotation: along[1].atan2(along[0]).to_degrees(),
            show_hidden: false,
            label: label.clone(),
            parent: Some(record.id),
            eye: nine(eye),
            up: nine(up),
            ..View::new(&id)
        };
        let child = ViewRT::new(&self.drawing, self.drawing.sheet(Some(&sheet))?, &made, &model);
        if at.is_none()
            && let Ok(child) = &child
        {
            let b = child.geom.bbox();
            let reach = b[1].abs().max(b[3].abs()) * made.scale;
            let middle = view.to_sheet(g::lerp(ent.p0, ent.p1, 0.5));
            let out = g::mul(away, if self.drawing.projection == "first_angle" { -1.0 } else { 1.0 });
            let far = max_by(g::box_poly(view.bbox()).map(|c| g::dot(g::sub(c, middle), out)), |d| *d).unwrap_or(0.0);
            // Slides along the fold line, so that the view centre projects from the part centre.
            made.center = g::add(middle, g::mul(out, far + 40.0 + reach));
        }
        self.drawing.sheet_mut(Some(&sheet))?.views.push(made);
        self.changed();
        child?;
        let note = if at.is_none() { self.settle_view(&sheet, &id, Some(view.center))? } else { None };
        self.changed();
        let made = self.drawing.find_view(&id)?.1;
        let mut out = map! {"id": id, "label": label, "center": point(made.center, 2), "rotation": round_nd(made.rotation, 2)};
        if let Some(note) = note {
            out.insert("note".into(), json!(note));
        }
        Ok(out)
    }

    /// Moves a newly placed view to where it fits: on the sheet, clear of the title block and of other views.
    ///
    /// The view's centre holds the wanted place (in line with its parent). Tried in order: that place; farther out
    /// along the same line; the other side of the parent; any free space. Returns a note when it had to be moved.
    pub(crate) fn settle_view(&mut self, sheet: &str, id: &str, parent: Option<Pt>) -> Result<Option<String>> {
        let record = self.drawing.find_view(id)?.1.clone();
        self.forget_layout(sheet);
        let layout = self.layout(Some(sheet))?;
        let on = self.drawing.sheet(Some(sheet))?;
        let (border, title) = drawable_area(&self.drawing, on)?;
        let Some(own) = layout.views.get(id).map(|v| v.bbox()) else { return Ok(None) };
        let want = record.center;
        let others = layout.views.values().filter(|v| v.id != id && !only_the_face(&record)).map(|v| v.bbox());
        let taken: Vec<Box2> = others.chain([title]).chain(revision_box(&self.drawing, on)?).collect();
        let fits = |c: &Pt| {
            let [dx, dy] = g::sub(*c, want);
            // Room for the view's name underneath.
            let b = [own[0] + dx - 4.0, own[1] + dy - 14.0, own[2] + dx + 4.0, own[3] + dy + 4.0];
            g::box_inside(b, border, 2.0) && !taken.iter().any(|t| g::box_overlap(b, *t, 4.0))
        };
        if fits(&want) {
            return Ok(None);
        }
        let mut in_line: Vec<Pt> = vec![];
        if let Some(parent) = parent {
            let way = g::sub(want, parent);
            let size = g::length(way);
            if size > 1e-6 {
                let u = way.map(|c| c / size);
                in_line.extend((10..400).step_by(10).map(|k| g::add(want, g::mul(u, f64::from(k)))));
                in_line.extend(((size * 0.5) as i32..600).step_by(10).map(|k| g::sub(parent, g::mul(u, f64::from(k)))));
            }
        }
        let (w, h) = (own[2] - own[0], own[3] - own[1]);
        let (wide, high) = (border[2] - border[0], border[3] - border[1]);
        let xs = [0.5, 0.0, 1.0, 0.25, 0.75].map(|f| border[0] + 10.0 + w / 2.0 + (wide - w - 20.0) * f);
        let ys = [0.5, 1.0, 0.0, 0.75, 0.25].map(|f| border[1] + 22.0 + h / 2.0 + (high - h - 34.0) * f);
        let off = [want[0] - (own[0] + own[2]) / 2.0, want[1] - (own[1] + own[3]) / 2.0];
        let has_room = wide > w + 20.0 && high > h + 34.0;
        let free = ys.into_iter().flat_map(|y| xs.map(|x| g::add([x, y], off))).filter(|_| has_room);
        let found = in_line.iter().copied().map(|c| (c, true)).chain(free.map(|c| (c, false))).find(|(c, _)| fits(c));
        let Some((center, lined_up)) = found else {
            return Ok(Some("No clear place was found for this view on the sheet: it overlaps something. Move it with move_view, use a smaller scale, or put it on another sheet.".into()));
        };
        self.view_mut(id)?.center = center.map(|c| round_nd(c, 3));
        self.forget_layout(sheet);
        let tie = if record.kind == "auxiliary" { "lettered arrow on the parent view" } else { "cutting line" };
        Ok((!lined_up).then(|| format!("There was no room in line with its parent view, so this view stands apart from it; its name and the {tie} tie the two together.")))
    }

    /// Moves a view to a place, or by a distance. The front view takes the views in line with it along, and every view
    /// the sections and auxiliary views taken from it. Returns the views that moved.
    pub fn move_view(&mut self, id: &str, x: Option<f64>, y: Option<f64>, by: Pt, keep_aligned: bool) -> Result<Vec<String>> {
        let (sheet, at) = self.drawing.locate_view(id)?;
        let on = self.drawing.sheets[sheet].id.clone();
        let riders = self.riders(&on)?;
        self.snapshot();
        let views = &mut self.drawing.sheets[sheet].views;
        let was = views[at].center;
        let center = [x.unwrap_or(was[0] + by[0]), y.unwrap_or(was[1] + by[1])];
        let shift = g::sub(center, was);
        views[at].center = center;
        let mut moved = vec![views[at].id.clone()];
        let take = |view: &mut View, moved: &mut Vec<String>| {
            view.center = g::add(view.center, shift);
            moved.push(view.id.clone());
        };
        if keep_aligned && views[at].kind == "standard" && views[at].direction == "front" && views[at].repeats.is_none() {
            for (_, other) in views.iter_mut().enumerate().filter(|(n, v)| *n != at && v.kind == "standard" && v.repeats.is_none()) {
                take(other, &mut moved);
            }
        }
        // Sections and auxiliary views are drawn in line with the view they are taken from: they go along.
        let mut grew = keep_aligned;
        while grew {
            grew = false;
            for other in views.iter_mut() {
                let taken_from_moved = other.parent.as_ref().is_some_and(|p| moved.contains(p));
                if !moved.contains(&other.id) && taken_from_moved && ["section", "auxiliary"].contains(&other.kind.as_str()) && !only_the_face(other) {
                    take(other, &mut moved);
                    grew = true;
                }
            }
        }
        // So do the loose letters that stand beside a view.
        for (note, _) in riders.iter().filter(|(_, view)| moved.contains(view)) {
            self.shift_note(&on, note, shift);
        }
        self.changed();
        self.refresh_tables()?;
        Ok(moved)
    }

    pub fn set_view(&mut self, id: &str, change: &ViewChange) -> Result<()> {
        self.drawing.find_view(id)?;
        if change.scale.is_some_and(|s| !good_scale(s)) {
            refuse!("Scale must be greater than zero and at most 1000.");
        }
        if change.lines.is_some_and(|l| !["all", "outline"].contains(&l)) {
            refuse!("lines is 'all' (every edge) or 'outline' (only the outside shape and through openings).");
        }
        if change.line_weight.is_some_and(|w| w != 0.0 && !(0.05..=2.0).contains(&w)) {
            refuse!("line_weight is the visible line width in mm for this view, from 0.05 to 2; 0 goes back to the drawing's standard width.");
        }
        if change.half.is_some_and(|h| !["", "none", "left", "right", "top", "bottom"].contains(&h)) {
            refuse!("half is 'left', 'right', 'top' or 'bottom' (the half of a symmetrical part to show), or 'none' for the whole view.");
        }
        self.snapshot();
        let view = self.view_mut(id)?;
        if let Some(half) = change.half {
            view.half = if half == "none" { "" } else { half }.into();
        }
        if let Some(lines) = change.lines {
            view.lines = lines.into();
        }
        if let Some(weight) = change.line_weight {
            view.line_weight = (weight != 0.0).then(|| json!(weight));
        }
        view.show_hidden = change.show_hidden.unwrap_or(view.show_hidden);
        view.shaded = change.shaded.unwrap_or(view.shaded);
        view.tangent_edges = change.tangent_edges.unwrap_or(view.tangent_edges);
        if let Some(label) = change.label {
            view.label = label.trim().to_uppercase();
            let window = view.cut.as_ref().and_then(|c| c.get("box")).is_some_and(truthy);
            if view.label.is_empty() && window {
                // A view with a broken-out section keeps the name its own feature ids start with.
                view.label = format!("B{}", view.id);
            }
        }
        if let Some(scale) = change.scale {
            self.scale_view(id, scale)?;
        }
        self.changed();
        if change.scale.is_some() {
            self.refresh_tables()?;
        }
        Ok(())
    }

    /// Draws a second model over a view, or draws it another way when it is there already.
    pub fn add_overlay(&mut self, id: &str, path: &Path, look: &OverlayLook) -> Result<Map> {
        self.drawing.find_view(id)?;
        let line = look.line.unwrap_or("phantom");
        if !["phantom", "solid", "hidden", "center"].contains(&line) {
            refuse!("line is 'phantom', 'solid', 'hidden' or 'center'.");
        }
        let lines = look.lines.unwrap_or("all");
        if !["all", "outline"].contains(&lines) {
            refuse!("lines is 'all' or 'outline'.");
        }
        let triple = |value: Option<&Value>, name: &str| match value {
            None => Ok(None),
            Some(_) => match three(value) {
                Some(v) => Ok(Some(v).filter(|v| v.iter().any(|c| c.abs() > 1e-12))),
                None => refuse!("{name} is three numbers [x, y, z] in model millimetres."),
            },
        };
        let mut placement = Placement { offset: triple(look.offset, "offset")?, pitch: triple(look.pitch, "pitch")?, axis: triple(look.axis, "axis")?, ..Default::default() };
        placement.angle = look.angle.filter(|a| *a != 0.0);
        if placement.angle.is_none() {
            placement.axis = None;
        } else if placement.axis.is_none() {
            refuse!("Give the axis to turn about with angle, for example axis=[0, 0, 1].");
        }
        placement.count = look.count.filter(|c| *c != 1);
        if let Some(count) = placement.count {
            if !(1..=500).contains(&count) {
                refuse!("count is the number of copies, from 1 to 500.");
            }
            if placement.pitch.is_none() {
                refuse!("Give the pitch [dx, dy, dz] from one copy to the next along with count.");
            }
        } else {
            placement.pitch = None;
        }
        let placed = placement != Placement::default();
        let file = paths::resolved(path);
        let other = overlay_model(&file, placed.then_some(&placement))?;
        let mut spec = map! {"path": paths::shown(&file), "line": line};
        if placed {
            spec.insert("placement".into(), written(&placement));
        }
        if lines != "all" {
            spec.insert("lines".into(), json!(lines));
        }
        if let Some(weight) = look.weight.filter(|w| *w != 0.0) {
            spec.insert("weight".into(), json!(weight));
        }
        self.snapshot();
        let view = self.view_mut(id)?;
        let mut all = overlays(view);
        all.retain(|o| overlay_path(o) != word(&spec, "path"));
        all.push(json!(spec));
        view.overlays = Some(Value::Array(all));
        self.changed();
        Ok(map! {"view": id, "overlay": spec, "bodies": other.body.solids})
    }

    /// Takes one overlay off a view, by its file name, or all of them. Returns how many went.
    pub fn remove_overlay(&mut self, id: &str, path: Option<&Path>) -> Result<usize> {
        self.drawing.find_view(id)?;
        self.snapshot();
        let view = self.view_mut(id)?;
        let mut kept = overlays(view);
        let before = kept.len();
        kept.retain(|o| path.is_some_and(|path| paths::name(Path::new(overlay_path(o))) != paths::name(path)));
        let gone = before - kept.len();
        view.overlays = Some(kept).filter(|k| !k.is_empty()).map(Value::Array);
        self.changed();
        Ok(gone)
    }

    /// Deletes a view with every view taken from it and all that is attached to them. Returns what went: views, then
    /// items.
    pub fn delete_view(&mut self, id: &str) -> Result<Vec<String>> {
        let (sheet, at) = self.drawing.locate_view(id)?;
        self.snapshot();
        let sheet = &mut self.drawing.sheets[sheet];
        let mut gone = BTreeSet::from([sheet.views[at].id.clone()]);
        loop {
            let more: Vec<String> = sheet.views.iter().filter(|v| !gone.contains(&v.id) && v.parent.as_ref().is_some_and(|p| gone.contains(p))).map(|v| v.id.clone()).collect();
            if more.is_empty() {
                break;
            }
            gone.extend(more);
        }
        sheet.views.retain(|v| !gone.contains(&v.id));
        let tables: Vec<String> = sheet.items.iter().filter(|i| live(i).is_some_and(|l| gone.contains(&l.get("view").map_or(String::new(), text)))).map(|i| word(i, "id").to_owned()).collect();
        let doomed = |i: &Map| gone.contains(word(i, "view")) || tables.iter().any(|t| owned(i, t));
        let mut removed: Vec<String> = gone.iter().cloned().collect();
        removed.extend(sheet.items.iter().filter(|i| doomed(i)).map(|i| word(i, "id").to_owned()));
        sheet.items.retain(|i| !doomed(i));
        self.changed();
        Ok(removed)
    }
}
