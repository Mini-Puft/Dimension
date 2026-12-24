//! Telling what there is: the features of a view, the items of a sheet, the model.

use std::collections::HashMap;

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::{modulo, order, round_nd};
use dimension_geom::project::{Ent2, EntKind, Seen, Source};
use dimension_geom::vec::dot;
use dimension_place::ViewRT;
use dimension_sheet::drawing::format_scale;
use dimension_sheet::value::truthy;
use serde_json::{Value, json};

use crate::anchors::entities;
use crate::values::{corners, map, point, word};
use crate::{Document, Map, Result, paths};

/// Which features of a view to list.
#[derive(Debug, Clone)]
pub struct Listing<'a> {
    /// line, circle, arc or curve, one or many; all when empty.
    pub kinds: Vec<&'a str>,
    pub visible_only: bool,
    /// Leaves out shorter lines and curves.
    pub min_length: f64,
    pub limit: usize,
}

impl Default for Listing<'_> {
    fn default() -> Self {
        Listing { kinds: vec![], visible_only: true, min_length: 0.0, limit: 200 }
    }
}

/// The feature each face belongs to; the first of several.
fn face_owners(view: &ViewRT) -> HashMap<&str, &str> {
    let f = view.features();
    let of_kinds = (f.holes.iter().map(|x| (&x.id, &x.faces)))
        .chain(f.diameters.iter().map(|x| (&x.id, &x.faces)))
        .chain(f.slots.iter().map(|x| (&x.id, &x.faces)))
        .chain(f.fillets.iter().map(|x| (&x.id, &x.faces)))
        .chain(f.chamfers.iter().map(|x| (&x.id, &x.faces)))
        .chain(f.bends.iter().map(|x| (&x.id, &x.faces)))
        .chain(f.tapers.iter().map(|x| (&x.id, &x.faces)));
    let mut owners = HashMap::new();
    for (id, faces) in of_kinds {
        for face in faces {
            owners.entry(face.as_str()).or_insert(id.as_str());
        }
    }
    owners
}

/// One feature, with the size it is sorted by.
fn feature_row(ent: &Ent2) -> (Map, f64) {
    let mut row = map! {"id": ent.id, "kind": ent.kind.name()};
    if ent.visible != Seen::Visible {
        row.insert("hidden".into(), json!(true));
    }
    let ends = map! {"from": point(ent.p0, 3), "to": point(ent.p1, 3), "length": round_nd(ent.length(), 3)};
    let (center, radius) = (point(ent.center.unwrap_or_default(), 3), ent.radius.unwrap_or(0.0));
    let size = match ent.kind {
        EntKind::Line => {
            row.extend(ends);
            row.insert("lies".into(), json!(ent.orientation().map(|o| o.name())));
            if ent.source == Source::Silhouette {
                row.insert("outline_of_cylinder".into(), json!(true));
            }
            if let Some(radius) = ent.true_radius.filter(|r| *r != 0.0) {
                row.insert("circle_seen_edge_on_diameter".into(), json!(round_nd(2.0 * radius, 3)));
            }
            round_nd(ent.length(), 3)
        }
        EntKind::Circle => {
            row.extend(map! {"center": center, "diameter": round_nd(2.0 * radius, 4)});
            round_nd(2.0 * radius, 4)
        }
        EntKind::Arc => {
            row.extend(map! {"center": center, "radius": round_nd(radius, 4), "from_deg": round_nd(modulo(ent.a0, 360.0), 2), "to_deg": round_nd(modulo(ent.a1, 360.0), 2)});
            round_nd(radius, 4)
        }
        EntKind::Curve => {
            row.extend(ends);
            round_nd(ent.length(), 3)
        }
    };
    (row, size)
}

impl Document {
    /// The features of a view with their ids, circles first, the largest of each kind first.
    pub fn list_features(&mut self, view_id: &str, listing: &Listing) -> Result<Map> {
        let view = self.view(view_id)?;
        let owners = face_owners(&view);
        let body = &view.geom.whole().body;
        let owner = |ent: &Ent2| match ent.source {
            Source::Silhouette => owners.get(ent.id.rsplit_once('.').map_or(ent.id.as_str(), |(face, _)| face)),
            _ => body.edges.get(&ent.id)?.faces.iter().find_map(|f| owners.get(f.as_str())),
        };
        let kinds: Vec<String> = listing.kinds.iter().filter(|k| !k.is_empty()).map(|k| k.to_lowercase().trim_end_matches('s').to_owned()).collect();
        let shown = |ent: &&Ent2| {
            (!listing.visible_only || ent.visible == Seen::Visible)
                && (kinds.is_empty() || kinds.iter().any(|k| k == ent.kind.name()))
                // A detail offers what lies in its circle, also an edge that only passes through it.
                && (view.clip.is_none() || ent.polyline().iter().any(|q| view.in_view(*q)) || ent.kind == EntKind::Line && !view.shown_stretch(ent.p0, ent.p1).is_empty())
                && (!matches!(ent.kind, EntKind::Line | EntKind::Curve) || ent.length() >= listing.min_length)
        };
        let rank = |ent: &Ent2| match ent.kind {
            EntKind::Circle => 0,
            EntKind::Arc => 1,
            EntKind::Line => 2,
            EntKind::Curve => 3,
        };
        let mut rows: Vec<(i32, f64, Map)> = vec![];
        for ent in entities(&view).filter(shown) {
            let (mut row, size) = feature_row(ent);
            if let Some(owner) = owner(ent) {
                row.insert("part_of".into(), json!(owner));
            }
            rows.push((rank(ent), -size, row));
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| order(&a.1, &b.1)));
        let total = rows.len();
        let b = if view.clip.is_some() || view.half_plane().is_some() {
            // A detail or a half view: the outermost points of what it draws, which is what 'left', 'top' ... take.
            let mut points: Vec<Pt> = view.lines().visible.iter().flatten().map(|p| view.from_sheet(*p)).collect();
            if points.is_empty() {
                points.push(view.from_sheet(view.center));
            }
            g::box_of(&points)
        } else {
            view.geom.bbox()
        };
        let [left, bottom, right, top] = b.map(|c| round_nd(c, 3));
        let whole = view.geom.whole();
        let as_circle = |h: &&dimension_geom::features::Hole| (dot(h.direction, view.camera.eye).abs() - 1.0).abs() < 1e-6 && view.shown_hole_radius(whole.project(h.entry), h.diameter / 2.0).is_some();
        let broken = if whole.breaks.is_empty() {
            ""
        } else {
            " THIS VIEW IS BROKEN: the coordinates are positions in the shortened picture (what '@x,y' takes), not true distances along the part; dimensions still state true sizes."
        };
        Ok(map! {
            "view": view_id,
            "note": format!("Coordinates are model millimetres in this view, x to the right and y up, measured from the view centre. Use the ids as dimension targets; add .start .end .mid .left .right .top .bottom to pick a point on a feature. 'left', 'right', 'top', 'bottom' alone mean the outermost point of the whole view.{broken}"),
            "extents": {"left": left, "bottom": bottom, "right": right, "top": top},
            "holes_seen_as_circles": view.features().holes.iter().filter(as_circle).map(|h| &h.id).collect::<Vec<_>>(),
            "features": rows.into_iter().take(listing.limit).map(|(_, _, row)| row).collect::<Vec<_>>(),
            "shown": listing.limit.min(total),
            "total": total
        })
    }

    /// The views and items of a sheet; the items of one view only when it is named.
    pub fn list_items(&mut self, sheet: Option<&str>, view: Option<&str>) -> Result<Map> {
        let sheet = self.drawing.sheet(sheet)?.clone();
        let layout = self.layout(Some(&sheet.id))?;
        let mut views = vec![];
        for view in &sheet.views {
            let mut row = map! {"id": view.id, "kind": view.kind, "direction": view.direction, "scale": format_scale(view.scale), "center": point(view.center, 1)};
            if let Some(drawn) = layout.views.get(&view.id) {
                row.insert("box".into(), corners(drawn.bbox(), 1));
            }
            for (key, said) in [("label", Some(&view.label)), ("parent", view.parent.as_ref())] {
                if let Some(said) = said.filter(|s| !s.is_empty()) {
                    row.insert(key.into(), json!(said));
                }
            }
            views.push(row);
        }
        let wanted = view.filter(|v| !v.is_empty());
        let mut items = vec![];
        for item in sheet.items.iter().filter(|i| wanted.is_none_or(|v| word(i, "view") == v)) {
            items.push(self.describe_item(&sheet.id, word(item, "id"))?);
        }
        let (width, height) = sheet.spec.size_mm()?;
        let problems: Vec<Value> = layout.problems.iter().map(|p| json!({"id": p.id, "message": p.message})).collect();
        Ok(map! {"sheet": sheet.id, "size": sheet.spec.label()?, "width_mm": width, "height_mm": height, "views": views, "items": items, "not_drawn": problems})
    }

    /// What whoever is drawing should know about the model and the sections as they are now: what of the file could not be
    /// read, a view that fell back to the fast method, bodies that are missing in a section.
    pub fn notes(&self) -> Vec<String> {
        let Some(model) = &self.model else { return vec![] };
        let cut = |label: &str| self.drawing.sheets.iter().flat_map(|s| &s.views).any(|v| v.label == label && v.cut.as_ref().is_some_and(truthy));
        let missing = model.incomplete_sections().into_iter().filter(|(label, _)| cut(label)).map(|(_, note)| note);
        model.notes().into_iter().chain(missing).collect()
    }

    /// The model's size, orientation and recognised features.
    pub fn describe_model(&self) -> Result<Map> {
        let model = self.need_model()?;
        let b = model.bbox();
        let size = |k: usize| round_nd(b[k + 3] - b[k], 4);
        let mut out = map! {
            "file": model.path.as_ref().map(|p| paths::shown(p)),
            "size_mm": {"x": size(0), "y": size(1), "z": size(2)},
            "bounding_box": b.map(|c| round_nd(c, 4))
        };
        let extend = |out: &mut Map, more: Value| {
            if let Value::Object(more) = more {
                out.extend(more);
            }
        };
        extend(&mut out, model.info());
        let notes = self.notes();
        if !notes.is_empty() {
            out.insert("notes".into(), json!(notes));
        }
        out.insert("orientation".into(), json!({"front_view_looks_from": self.drawing.front, "up": self.drawing.up}));
        extend(&mut out, model.features.summary());
        for key in ["holes", "outside_diameters", "fillets", "chamfers", "slots", "tapers", "bends"] {
            for row in out.get_mut(key).and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut) {
                row.shift_remove("faces");
            }
        }
        Ok(out)
    }
}
