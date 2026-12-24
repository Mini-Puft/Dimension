//! Feature signatures: how a saved dimension finds its feature again.

use dimension_geom::body::{Body, EdgeKind, FaceKind};
use dimension_geom::features::{Feature, FeatureSet};
use dimension_geom::num::round_nd;
use dimension_geom::vec::{Vec3, cross, dot, norm, sub, unit};
use dimension_sheet::value::{Fault, float};
use serde_json::{Value, json};

use dimension_place::ViewRT;
use crate::values::group;
use crate::{Map, Result};

/// The feature a signature led to: its id, and whether it lies elsewhere or has another size than before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub id: String,
    pub moved: bool,
}

pub(crate) fn rounded3(v: Vec3, digits: i32) -> [f64; 3] {
    v.map(|c| round_nd(c, digits))
}

/// The part `F3` and the side `s1` of the outline `F3.s1` of a round face.
fn outline_side(id: &str) -> Option<(&str, &str)> {
    id.rsplit_once('.').filter(|(_, side)| matches!(*side, "s1" | "s2"))
}

fn other_side(side: &str) -> &'static str {
    if side == "s1" { "s2" } else { "s1" }
}

/// What is written beside a feature's id, so that the feature is found again when the model has changed.
pub fn signature_of(view: &ViewRT, id: &str) -> Map {
    signature_in(&view.geom.whole().body, view.features(), id)
}

pub(crate) fn signature_in(body: &Body, features: &FeatureSet, id: &str) -> Map {
    let known = match features.find(id) {
        Some(Feature::Hole(hole)) => Some(hole.signature()),
        Some(Feature::Diameter(diameter)) => Some(diameter.signature()),
        _ => None,
    };
    let outline = || {
        let (face, side) = outline_side(id)?;
        let face = body.faces.get(face)?;
        let torus = || Some((face.origin?, face.axis?, face.radius?, face.major_radius?));
        Some(match torus().filter(|_| face.kind == FaceKind::Torus) {
            Some((origin, axis, radius, major)) => {
                json!({"kind": "torus_side", "side": side, "origin": rounded3(origin, 4), "axis": rounded3(axis, 4), "radius": round_nd(radius, 4), "major": round_nd(major, 4)})
            }
            None => json!({"kind": "silhouette", "side": side, "face": face.signature()}),
        })
    };
    group(known.or_else(outline).or_else(|| Some(body.edges.get(id)?.signature())).unwrap_or(Value::Null))
}

/// A saved signature. An entry it lacks is an error: the file was changed by hand.
struct Saved<'a>(&'a Map);

impl Saved<'_> {
    fn value(&self, key: &str) -> Result<&Value> {
        Ok(self.0.get(key).ok_or_else(|| Fault::Missing(key.into()))?)
    }

    fn number(&self, key: &str) -> Result<f64> {
        Ok(float(self.value(key)?)?)
    }

    fn vector(&self, key: &str) -> Result<Vec3> {
        vector(self.value(key)?)
    }

    fn word(&self, key: &str, otherwise: &'static str) -> &str {
        self.0.get(key).and_then(Value::as_str).unwrap_or(otherwise)
    }
}

pub(crate) fn vector(value: &Value) -> Result<Vec3> {
    let numbers = value.as_array().filter(|a| a.len() == 3).ok_or(Fault::Shape)?;
    Ok([float(&numbers[0])?, float(&numbers[1])?, float(&numbers[2])?])
}

fn parallel(a: Vec3, b: Vec3) -> bool {
    dot(unit(a), unit(b)).abs() >= 0.9995
}

pub(crate) fn distance(a: Vec3, b: Vec3) -> f64 {
    norm(sub(a, b))
}

/// The nearest candidate so far; of equally near ones the first.
#[derive(Default)]
struct Best(Option<(String, f64)>);

impl Best {
    fn beaten_by(&self, score: f64) -> bool {
        self.0.as_ref().is_none_or(|(_, best)| score < *best)
    }

    fn consider(&mut self, id: &str, score: f64) {
        if self.beaten_by(score) {
            self.0 = Some((id.into(), score));
        }
    }
}

/// The feature with this signature in the model as it is now; None when it is gone.
pub fn match_signature(view: &ViewRT, signature: &Map) -> Result<Option<Found>> {
    let body = &view.geom.whole().body;
    let limit = f64::max(2.0, 0.2 * body.size());
    let tight = f64::max(1e-3, 1e-5 * body.size());
    let sig = Saved(signature);
    let mut best = Best::default();
    let kind = sig.word("kind", "");
    match kind {
        "hole" => {
            for hole in &view.features().holes {
                if !parallel(hole.direction, sig.vector("direction")?) {
                    continue;
                }
                let delta = sub(hole.entry, sig.vector("entry")?);
                let across = norm(cross(delta, unit(hole.direction)));
                let wider = (hole.diameter - sig.number("diameter")?).abs();
                if across > tight && wider > tight {
                    continue; // neither in the same place nor the same size: a different hole
                }
                best.consider(&hole.id, across + 2.0 * wider + 0.05 * dot(delta, unit(hole.direction)).abs());
            }
        }
        "od" => {
            for od in &view.features().diameters {
                let (a0, a1) = (sig.vector("a0")?, sig.vector("a1")?);
                if !parallel(od.axis, sub(a1, a0)) {
                    continue;
                }
                let ends = f64::min(distance(od.a0, a0) + distance(od.a1, a1), distance(od.a0, a1) + distance(od.a1, a0));
                if norm(cross(sub(od.a0, a0), unit(od.axis))) > tight {
                    continue;
                }
                best.consider(&od.id, 0.5 * ends + 2.0 * (od.diameter - sig.number("diameter")?).abs());
            }
        }
        "silhouette" => {
            let empty = Map::new();
            let saved = Saved(signature.get("face").and_then(Value::as_object).unwrap_or(&empty));
            for face in body.faces.values() {
                // The outline of a cylinder, or of a cone (a taper or turned chamfer): the same face after a cut elsewhere.
                if face.kind.name() != saved.word("kind", "cylinder") || !matches!(face.kind, FaceKind::Cylinder | FaceKind::Cone) || !saved.0.contains_key("axis") {
                    continue;
                }
                let (Some(axis), Some(a0), Some(a1)) = (face.axis, face.a0, face.a1) else { continue };
                if !parallel(axis, saved.vector("axis")?) {
                    continue;
                }
                let (b0, b1) = (saved.vector("a0")?, saved.vector("a1")?);
                let ends = f64::min(distance(a0, b0) + distance(a1, b1), distance(a0, b1) + distance(a1, b0));
                let mut side = sig.word("side", "s1");
                if dot(axis, saved.vector("axis")?) < 0.0 {
                    side = other_side(side);
                }
                let Some(ent) = view.entity(&format!("{}.{side}", face.id)) else { continue };
                let off_axis = norm(cross(sub(a0, b0), unit(axis)));
                let radius = face.radius.unwrap_or(0.0);
                let wanted = saved.0.get("radius").filter(|r| !r.is_null()).map_or(Ok(radius), float)?;
                if off_axis > tight && (radius - wanted).abs() > tight || face.kind == FaceKind::Cone && ends > limit {
                    continue;
                }
                best.consider(&ent.id, 0.5 * ends + 2.0 * (radius - wanted).abs());
            }
        }
        "torus_side" => {
            for face in body.faces.values().filter(|f| f.kind == FaceKind::Torus) {
                let (Some(axis), Some(origin), Some(radius), Some(major)) = (face.axis, face.origin, face.radius, face.major_radius) else { continue };
                if !parallel(axis, sig.vector("axis")?) {
                    continue;
                }
                let mut side = sig.word("side", "s1");
                if dot(axis, sig.vector("axis")?) < 0.0 {
                    side = other_side(side);
                }
                let Some(ent) = view.entity(&format!("{}.{side}", face.id)) else { continue };
                best.consider(&ent.id, distance(origin, sig.vector("origin")?) + 2.0 * (radius - sig.number("radius")?).abs() + (major - sig.number("major")?).abs());
            }
        }
        "line" | "circle" | "arc" | "ellipse" | "curve" => {
            let is_round = |kind: EdgeKind| matches!(kind, EdgeKind::Circle | EdgeKind::Arc);
            for edge in body.edges.values() {
                let score = match kind {
                    "line" => {
                        let along = sub(edge.p1, edge.p0);
                        if edge.kind != EdgeKind::Line || !parallel(along, sub(sig.vector("p1")?, sig.vector("p0")?)) {
                            continue;
                        }
                        let (mid, longer) = (sig.vector("mid")?, (edge.length - sig.number("length")?).abs());
                        let collinear = norm(cross(sub(edge.mid, mid), unit(along))) <= tight;
                        if !collinear && longer > tight {
                            continue; // moved sideways and changed length: not the same edge
                        }
                        distance(edge.mid, mid) + 0.5 * longer
                    }
                    "circle" | "arc" => {
                        let (Some(axis), Some(center), Some(radius), true) = (edge.axis, edge.center, edge.radius, is_round(edge.kind)) else { continue };
                        if !parallel(axis, sig.vector("axis")?) {
                            continue;
                        }
                        let (off, wider) = (distance(center, sig.vector("center")?), (radius - sig.number("radius")?).abs());
                        if off > tight && wider > tight {
                            continue; // neither in the same place nor the same size
                        }
                        let same_kind = edge.kind.name() == kind;
                        let mut score = off + 2.0 * wider + if same_kind { 0.0 } else { 0.5 };
                        if kind == "arc" && same_kind {
                            score += 0.5 * distance(edge.mid, sig.vector("mid")?);
                        }
                        score
                    }
                    _ if edge.kind.name() != kind => continue,
                    _ => distance(edge.mid, sig.vector("mid")?) + 0.5 * (edge.length - sig.number("length")?).abs(),
                };
                if best.beaten_by(score)
                    && let Some(ent) = view.entity(&edge.id)
                {
                    best.consider(&ent.id, score);
                }
            }
        }
        _ => return Ok(None),
    }
    Ok(best.0.filter(|(_, score)| *score <= limit).map(|(id, score)| Found { id, moved: score > 1e-4 }))
}
