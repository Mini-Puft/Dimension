//! Where a symbol stands on an edge, and which side of it is material.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::modulo;
use dimension_geom::project::{Ent2, EntKind};
use dimension_sheet::Map;

use super::anchor::place_word;
use super::{Attempt, Layout, unresolved};
use crate::item::word;
use crate::view::ViewRT;

/// A point on an edge, on the sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgeFrame {
    pub point: Pt,
    /// Along the edge.
    pub along: Pt,
    /// Square to the edge, away from the material.
    pub normal: Pt,
}

/// Degrees an arc runs round; a whole circle for one that ends where it starts.
pub(super) fn sweep_of(a0: f64, a1: f64) -> f64 {
    let sweep = modulo(a1 - a0, 360.0);
    if sweep == 0.0 { 360.0 } else { sweep }
}

/// Centre and radius of a circle or an arc, in view mm.
pub(super) fn round_of(ent: &Ent2) -> Option<(Pt, f64)> {
    ent.center.zip(ent.radius).filter(|_| matches!(ent.kind, EntKind::Circle | EntKind::Arc))
}

/// The turn in degrees of a symbol that stands with `n` upwards, from -180 up to 180.
pub(super) fn turn_of(n: Pt) -> f64 {
    modulo(n[1].atan2(n[0]).to_degrees() - 90.0 + 180.0, 360.0) - 180.0
}

impl Layout {
    /// A point on the edge an anchor names, `fraction` of the way along it (or where the anchor says).
    pub fn edge_frame(&self, rt: &ViewRT, anchor: &Map, fraction: Option<f64>) -> Attempt<EdgeFrame> {
        let ent = anchor.contains_key("ref").then(|| rt.entity(&word(anchor, "ref", ""))).flatten();
        let Some(ent) = ent else { return unresolved(format!("feature {} is not in view {}", word(anchor, "ref", "None"), rt.id)) };
        let (point, along, mut normal) = if let Some((center, radius)) = round_of(&ent) {
            let angle = match (ent.kind, fraction) {
                (EntKind::Arc, f) => ent.a0 + sweep_of(ent.a0, ent.a1) * f.unwrap_or(0.5),
                (_, None) => 45.0,
                (_, Some(f)) => 360.0 * f,
            };
            let c = rt.to_sheet(center);
            let p = g::polar(c, radius * rt.scale, angle + rt.rotation);
            let n = g::unit(g::sub(p, c));
            (p, g::perp(n), n)
        } else {
            let (p0, p1) = (rt.to_sheet(ent.p0), rt.to_sheet(ent.p1));
            let f = fraction.unwrap_or(match place_word(anchor) {
                "start" => 0.0,
                "end" => 1.0,
                _ => 0.5,
            });
            let d = g::unit(g::sub(p1, p0));
            let f = rt.drawn_part(ent.p0, ent.p1, f);
            (g::lerp(p0, p1, f), d, g::perp(d))
        };
        let solid = |way: f64| rt.on_material(g::add(point, g::mul(normal, way)));
        // In a section the lined cut face is the material: a bore the plane runs along is open, though the view shows its
        // far wall there.
        let (ahead, behind) = match cut_side(rt, point, normal) {
            Some(ahead) => (ahead, !ahead),
            None => (solid(0.7), solid(-0.7)),
        };
        let inward = g::dot(g::sub(point, g::box_center(rt.bbox())), normal) < 0.0;
        if (ahead && !behind) || (ahead == behind && inward) {
            normal = g::mul(normal, -1.0);
        }
        Ok(EdgeFrame { point, along, normal })
    }
}

/// In a section view: does the cut face (the section lining) lie on the side of the sheet point `p` that `n` points to?
/// None when the point is not on the boundary of a cut face or the view is no section.
pub(super) fn cut_side(rt: &ViewRT, p: Pt, n: Pt) -> Option<bool> {
    const STEP: f64 = 0.7;
    let lined = |way: f64| on_cut_face(rt, g::add(p, g::mul(n, way)));
    let (ahead, behind) = (lined(STEP)?, lined(-STEP)?);
    (ahead != behind).then_some(ahead)
}

/// In a section view: does this point of an edge have the cut face beside it? Where a hole opens in the edge it does not:
/// the line there is the rim behind the cut, not the surface.
pub(super) fn beside_cut(rt: &ViewRT, p: Pt) -> bool {
    [0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0].iter().any(|&a| on_cut_face(rt, g::polar(p, 0.7, a)) == Some(true))
}

/// Is the sheet point on a cut face (the section lining) of this section view? None when the view is no section, or a
/// removed section, which shows the cut face only (`on_material` is the cut face there already).
fn on_cut_face(rt: &ViewRT, q: Pt) -> Option<bool> {
    let faces = rt.loops();
    if faces.is_empty() || rt.is_slice() {
        return None;
    }
    let v = rt.from_sheet(q);
    Some(faces.iter().any(|face| g::point_in_poly(v, &face[0]) && !face[1..].iter().any(|hole| g::point_in_poly(v, hole))))
}
