//! From a stored anchor to a point on the sheet or in the model.

use dimension_geom::features::Feature;
use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::{max_by, min_by, order};
use dimension_geom::project::EntKind;
use dimension_geom::vec::Vec3;
use dimension_sheet::value::{float, text, truthy};
use dimension_sheet::{Map, Result, Value};

use super::{Attempt, Layout, unresolved};
use crate::item::{group, word};
use crate::view::{ViewRT, vec3};

/// The place on its feature an anchor names.
pub(super) fn place_word(anchor: &Map) -> &str {
    anchor.get("at").map_or("auto", |at| at.as_str().unwrap_or(""))
}

impl Layout {
    /// Sheet point for a stored anchor. `hint` picks the nearer end of a line.
    pub fn anchor(&self, rt: &ViewRT, anchor: &Map, hint: Option<Pt>) -> Attempt<Pt> {
        if let Some(xy) = anchor.get("xy") {
            let at = |n: usize| xy.get(n).map_or(Ok(0.0), float);
            return Ok(rt.to_sheet([at(0)?, at(1)?]));
        }
        if let Some(xyz) = anchor.get("xyz").filter(|_| !anchor.contains_key("ref")) {
            return Ok(rt.model_to_sheet(vec3(xyz)?));
        }
        if let Some(side) = anchor.get("extent") {
            return extent_point(rt, side.as_str().unwrap_or(""), hint);
        }
        let id = word(anchor, "ref", "");
        let at = place_word(anchor);
        if let Some(Feature::Hole(hole)) = rt.features().find(&id) {
            return Ok(rt.model_to_sheet(hole.entry));
        }
        let Some(ent) = rt.entity(&id) else { return unresolved(format!("feature {id} is not in view {}", rt.id)) };
        if let (EntKind::Circle | EntKind::Arc, Some(center), Some(radius)) = (ent.kind, ent.center, ent.radius) {
            let c = rt.to_sheet(center);
            let r = radius * rt.scale;
            return Ok(match at {
                "left" => [c[0] - r, c[1]],
                "right" => [c[0] + r, c[1]],
                "top" => [c[0], c[1] + r],
                "bottom" => [c[0], c[1] - r],
                "start" => rt.to_sheet(ent.p0),
                "end" => rt.to_sheet(ent.p1),
                "mid" if ent.kind == EntKind::Arc => rt.to_sheet(ent.mid()),
                _ => c,
            });
        }
        let (p0, p1) = (rt.to_sheet(ent.p0), rt.to_sheet(ent.p1));
        // Of two ends that are equal in this respect the first counts.
        let second_if = |second: bool| if second { p1 } else { p0 };
        Ok(match (at, hint) {
            ("start", _) => p0,
            ("end", _) => p1,
            ("left", _) => second_if(p1[0] < p0[0]),
            ("right", _) => second_if(p1[0] > p0[0]),
            ("bottom", _) => second_if(p1[1] < p0[1]),
            ("top", _) => second_if(p1[1] > p0[1]),
            ("mid", _) | (_, None) => g::lerp(p0, p1, 0.5),
            (_, Some(hint)) => second_if(g::dist(p1, hint) < g::dist(p0, hint)),
        })
    }

    /// The anchor an item holds under `key`.
    pub(super) fn item_anchor(&self, rt: &ViewRT, item: &Map, key: &str, hint: Option<Pt>) -> Attempt<Pt> {
        match group(item, key) {
            Some(anchor) => self.anchor(rt, anchor, hint),
            None => unresolved("an anchor is missing"),
        }
    }

    /// The model point an anchor stands for: the end, middle or centre of its edge that projects onto `sheet_pt`.
    pub fn anchor3d(&self, rt: &ViewRT, anchor: &Map, sheet_pt: Pt) -> Result<Option<Vec3>> {
        if let Some(xyz) = anchor.get("xyz") {
            return vec3(xyz).map(Some);
        }
        let id = word(anchor, "ref", "");
        if let Some(Feature::Hole(hole)) = rt.features().find(&id) {
            return Ok(Some(hole.entry));
        }
        let Some(ent) = rt.entity(&id) else { return Ok(None) };
        let Some(edge) = rt.whole().body.edges.get(&ent.id) else { return Ok(None) };
        let off = |q: &Vec3| g::dist(rt.model_to_sheet(*q), sheet_pt);
        let best = min_by([edge.p0, edge.p1, edge.mid].into_iter().chain(edge.center), off);
        Ok(best.filter(|q| off(q) < 0.05 * rt.scale.max(1.0) + 0.05))
    }
}

/// The outermost point of the view on one side.
fn extent_point(rt: &ViewRT, side: &str, hint: Option<Pt>) -> Attempt<Pt> {
    // Left, right, top and bottom are the view's own: in a view turned on the sheet (an auxiliary view) they follow its
    // axes, the ones list_features gives coordinates in.
    let main = rt.sheet_dir(if matches!(side, "left" | "right") { [1.0, 0.0] } else { [0.0, 1.0] });
    let across = g::perp(main);
    let points = || rt.lines().visible.iter().flatten().copied();
    let along = points().map(|p| g::dot(p, main));
    let extreme = if matches!(side, "left" | "bottom") { min_by(along, |&t| t) } else { max_by(along, |&t| t) };
    let Some(extreme) = extreme else { return unresolved(format!("view {} is empty", rt.id)) };
    let near: Vec<Pt> = points().filter(|&p| (g::dot(p, main) - extreme).abs() < 1e-4 * rt.scale.max(1.0)).collect();
    let found = match hint {
        Some(hint) => min_by(near, |&p| g::dist(p, hint)),
        None => {
            let mut other: Vec<f64> = near.iter().map(|&p| g::dot(p, across)).collect();
            other.sort_by(order);
            let mid = other[other.len() / 2];
            min_by(near, |&p| (g::dot(p, across) - mid).abs())
        }
    };
    Ok(found.unwrap_or_default())
}

/// What an anchor is called in a message.
pub(super) fn anchor_name(anchor: Option<&Map>) -> String {
    let named = |key: &str| anchor.and_then(|a| a.get(key)).filter(|v: &&Value| truthy(v)).map(text);
    named("ref").or_else(|| named("extent")).unwrap_or("the point".into())
}
