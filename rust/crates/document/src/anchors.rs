//! Naming a place on a view: a feature, a point of one, a side of the view, or a free point.

use dimension_geom::features::Feature;
use dimension_geom::geom2d::Pt;
use dimension_geom::project::Ent2;
use dimension_place::ViewRT;
use dimension_sheet::value::{Fault, float, quoted, text, truthy};
use serde_json::{Value, json};

use crate::round::fillet_arc;
use crate::signature::{distance, match_signature, signature_of};
use crate::values::{group, map};
use crate::{Document, Map, Result, refuse};

pub(crate) const SIDES: [&str; 4] = ["left", "right", "top", "bottom"];
pub(crate) const POINTS: [&str; 9] = ["auto", "start", "end", "mid", "center", "left", "right", "top", "bottom"];

/// A feature of the view by its id.
pub(crate) fn entity(view: &ViewRT, id: &str) -> Option<Ent2> {
    view.entity(id).map(|e| e.into_owned())
}

/// The features the view offers, in their order.
pub(crate) fn entities(view: &ViewRT) -> impl Iterator<Item = &Ent2> {
    view.geom.entities().by_id.values()
}

/// The view shows the part cut open. A detail taken from a section does too.
pub(crate) fn is_cut(view: &ViewRT) -> bool {
    view.base.cut.as_ref().is_some_and(truthy)
}

/// Several numbers written with commas between them.
pub(crate) fn numbers<const N: usize>(written: &str) -> Option<[f64; N]> {
    let found: std::result::Result<Vec<f64>, Fault> = written.split(',').map(|c| float(&json!(c))).collect();
    found.ok()?.try_into().ok()
}

impl Document {
    /// Turns `E12`, `E12.start`, `H3`, `left` or `@x,y` into the anchor that is stored.
    pub fn parse_anchor(&self, view: &ViewRT, spec: &Value) -> Result<Map> {
        if let Value::Object(anchor) = spec {
            if ["ref", "extent", "xy", "xyz"].iter().any(|key| anchor.contains_key(*key)) {
                return Ok(anchor.clone());
            }
            refuse!("An anchor object needs 'ref', 'extent', 'xy' or 'xyz'.");
        }
        let spec = text(spec);
        let spec = spec.trim();
        if spec.is_empty() {
            refuse!("A feature id is missing.");
        }
        let side = spec.to_lowercase();
        if SIDES.contains(&side.as_str()) {
            return Ok(map! {"extent": side});
        }
        if let Some(point) = spec.strip_prefix('@') {
            let Some([u, v]) = numbers::<2>(point) else {
                refuse!("{} is not a point. Write it as '@x,y' in view millimetres.", quoted(spec));
            };
            return Ok(map! {"xy": [u, v]});
        }
        let tail = spec.rsplit_once('.').map(|(id, at)| (id, at.to_lowercase())).filter(|(_, at)| POINTS.contains(&at.as_str()));
        let (id, at) = tail.unwrap_or((spec, "auto".into()));
        let id = self.canonical(view, id)?;
        Ok(anchor_at(view, &id, &at))
    }

    /// Where an anchor written as in [`Document::parse_anchor`] lies on the sheet.
    pub(crate) fn locate(&self, view: &crate::Shown, spec: &Value) -> Result<Pt> {
        Ok(view.layout().anchor(view, &self.parse_anchor(view, spec)?, None)?)
    }

    /// The id a feature is kept under, however it was typed.
    pub(crate) fn canonical(&self, view: &ViewRT, id: &str) -> Result<String> {
        let id = id.trim();
        let upper = id.to_uppercase();
        for id in [id, &upper] {
            if view.features().find(id).is_some() {
                return Ok(id.into());
            }
            if let Some(ent) = view.entity(id) {
                return Ok(ent.id.clone());
            }
        }
        if let Some(twin) = self.cut_twin(view, &upper)? {
            return Ok(twin);
        }
        let body = &view.geom.whole().body;
        if body.edges.contains_key(id) || body.faces.contains_key(id) || body.edges.contains_key(&upper) {
            refuse!("{id} exists in the model but is seen end-on or is not drawable in view {}. Call list_features for this view, or use another view.", view.id);
        }
        refuse!("There is no feature {} in view {}. Call list_features(view='{}') to see the ids.", quoted(id), view.id, view.id);
    }

    /// In a section or broken-out view, the feature that a whole-part id (H3, P4, T1, C1) has become.
    ///
    /// The cut body is recognised afresh and its features carry the view's own prefix; people still call them by the
    /// names describe_model gives.
    pub(crate) fn cut_twin(&self, view: &ViewRT, id: &str) -> Result<Option<String>> {
        let Some(model) = self.model.as_ref().filter(|_| is_cut(view)) else { return Ok(None) };
        let Some(whole) = model.features.find(id) else { return Ok(None) };
        let cut = view.features();
        let same = |signature: Value| Ok(match_signature(view, &group(signature))?.map(|f| f.id));
        let close = |a: f64, b: f64| (a - b).abs() < 1e-3;
        let of_holes = |holes: &[String], count: usize| -> Result<Option<String>> {
            for hole in holes.iter().filter_map(|h| model.features.hole(h)) {
                if let Some(found) = same(hole.signature())? {
                    let pattern = cut.hole(&found).and_then(|h| cut.pattern(h.pattern.as_deref()?));
                    return Ok(Some(pattern.filter(|p| p.count == count).map_or(found, |p| p.id.clone())));
                }
            }
            Ok(None)
        };
        Ok(match whole {
            Feature::Pattern(p) => return of_holes(&p.holes, p.count),
            Feature::Inclined(f) => return of_holes(&f.holes, f.count),
            Feature::Hole(h) => return same(h.signature()),
            Feature::Diameter(d) => return same(d.signature()),
            Feature::Taper(t) => {
                let ends = |c: &&_| {
                    let c: &dimension_geom::features::Taper = c;
                    close(c.d0, t.d0) && close(c.d1, t.d1) && close(c.length, t.length)
                };
                let found = cut.tapers.iter().find(ends).or_else(|| cut.tapers.iter().find(|c| close(c.included_angle, t.included_angle)));
                found.map(|c| c.id.clone())
            }
            Feature::Chamfer(c) => cut.chamfers.iter().find(|o| close(o.size, c.size) && close(o.size2, c.size2)).map(|o| o.id.clone()),
            Feature::Bend(b) => cut.bends.iter().find(|o| close(o.inside_radius, b.inside_radius)).map(|o| o.id.clone()),
            Feature::Sphere(s) => cut.spheres.iter().find(|o| close(o.diameter, s.diameter) && distance(o.center, s.center) < 1e-3).map(|o| o.id.clone()),
            Feature::Fillet(_) | Feature::Slot(_) => {
                // The cut body's fillet of that radius whose arc this view shows.
                let radius = match whole {
                    Feature::Fillet(f) => Some(f.radius),
                    Feature::Slot(s) => s.radius,
                    _ => None,
                };
                let same: Vec<_> = cut.fillets.iter().filter(|f| radius.is_some_and(|r| close(f.radius, r))).collect();
                same.iter().find(|f| fillet_arc(view, &f.faces, f.radius).is_some()).or(same.first()).map(|f| f.id.clone())
            }
            Feature::Spline(_) | Feature::Cutout(_) => None,
        })
    }
}

/// The stored anchor for a point of a feature.
pub(crate) fn anchor_at(view: &ViewRT, id: &str, at: &str) -> Map {
    map! {"ref": id, "at": at, "sig": signature_of(view, id)}
}
