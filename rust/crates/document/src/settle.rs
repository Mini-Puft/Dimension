//! Drawings made with the other geometry kernel.
//!
//! A dimension keeps the id of its feature, and beside it the feature's signature: where it lies and how big it is.
//! The ids of a part as read from its file are the same with both kernels. The body of a section is cut afresh, and
//! there the kernels may number faces and edges differently, or walk an edge the other way. So whenever a drawing is
//! opened, each id is held against its signature, and where the two no longer belong together the signature decides.

use std::collections::BTreeSet;

use dimension_geom::body::Body;
use dimension_geom::features::FeatureSet;
use dimension_geom::project::EntKind;
use dimension_geom::vec::{Vec3, cross, dot, norm, sub, unit};
use dimension_place::ViewRT;
use dimension_sheet::value::truthy;
use serde_json::{Value, json};

use crate::models::{Place, not_checked_note};
use crate::signature::{distance, match_signature, signature_in, signature_of, vector};
use crate::values::{group, word};
use crate::{Document, Map, Result};

/// How a feature agrees with a saved signature.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fit {
    Same,
    /// The same edge, walked from its other end.
    Reversed,
}

/// Whether two signatures speak of one feature. What two kernels work out for it differs by a little: where a hole
/// ends in a curved face, for one, is measured and not read from the file.
///
/// Of the faces that divide one cylinder between them, `whole` asks for the very one. Without it any will do: their
/// outlines are drawn at the same place.
fn fit(saved: &Map, now: &Map, size: f64, whole: bool) -> Option<Fit> {
    // Of a tiny part the features themselves lie close together; signatures are written to a ten thousandth.
    let near = f64::max(5e-3, 2e-5 * size).min(1e-4 + 1e-3 * size);
    let ends_near = f64::max(0.1, near).min(1e-4 + 1e-2 * size);
    let both = |key: &str| Some((vector(saved.get(key)?).ok()?, vector(now.get(key)?).ok()?));
    let numbers = |key: &str| Some((saved.get(key)?.as_f64()?, now.get(key)?.as_f64()?));
    let at = |key: &str, by: f64| both(key).is_some_and(|(a, b)| distance(a, b) <= by);
    let close = |key: &str, by: f64| numbers(key).is_some_and(|(a, b)| (a - b).abs() <= by);
    let along = |key: &str| both(key).is_some_and(|(a, b)| dot(unit(a), unit(b)).abs() >= 0.9995);
    // Two ends, whichever comes first.
    let ends = |p: &str, q: &str, by: f64| -> Option<Fit> {
        let ((p0, r0), (p1, r1)) = (both(p)?, both(q)?);
        if distance(p0, r0) <= by && distance(p1, r1) <= by {
            Some(Fit::Same)
        } else {
            (distance(p0, r1) <= by && distance(p1, r0) <= by).then_some(Fit::Reversed)
        }
    };
    let kind = word(saved, "kind");
    let same = |yes: bool| yes.then_some(Fit::Same);
    let other = word(now, "kind");
    if kind != other {
        return match (kind, other) {
            ("curve", "circle") => same(runs_round(saved, now, near)),
            ("circle", "curve") => same(runs_round(now, saved, near)),
            ("curve", "line" | "arc" | "ellipse") | ("line" | "arc" | "ellipse", "curve") => {
                let (length, _) = numbers("length")?;
                ends("p0", "p1", near).filter(|_| close("length", 0.02 * length + near) && at("mid", 0.02 * length + near))
            }
            _ => None,
        };
    }
    match kind {
        "hole" => {
            let (a, b) = both("entry")?;
            let d: Vec3 = unit(both("direction")?.0);
            same(along("direction") && close("diameter", near) && norm(cross(sub(a, b), d)) <= near && dot(sub(a, b), d).abs() <= ends_near)
        }
        "od" => same(close("diameter", near) && ends("a0", "a1", ends_near).is_some()),
        "silhouette" => {
            let (one, other) = (group(saved.get("face")?.clone()), group(now.get("face")?.clone()));
            let round = fit(&one, &other, size, whole)?;
            same(round == Fit::Same && word(saved, "side") == word(now, "side"))
        }
        // The faces that outlines belong to. Two halves of one cylinder differ in their middle only.
        "cylinder" | "cone" => {
            let turned = both("axis").is_some_and(|(a, b)| dot(a, b) > 0.0);
            same(turned && along("axis") && close("radius", near) && (!whole || at("centroid", ends_near)) && ends("a0", "a1", ends_near).is_some())
        }
        "sphere" => same(close("radius", near) && at("centroid", ends_near)),
        "torus_side" => same(word(saved, "side") == word(now, "side") && along("axis") && at("origin", near) && close("radius", near) && close("major", near)),
        "line" => ends("p0", "p1", near),
        "circle" => same(at("center", near) && close("radius", near) && along("axis")),
        "arc" => ends("p0", "p1", near).filter(|_| at("center", near) && close("radius", near) && at("mid", near)),
        // The middle and the length of a curve follow from how the kernel runs through it.
        "ellipse" | "curve" => {
            let (length, _) = numbers("length")?;
            ends("p0", "p1", near).filter(|_| close("length", 0.02 * length + near) && at("mid", 0.1 * length + near))
        }
        _ => None,
    }
}

/// Whether a curve is this full circle. Many IGES files write an edge twice, once for each of its two faces, and one of
/// them may be a circle and the other a free curve; when the faces are joined, one stands for both.
fn runs_round(curve: &Map, circle: &Map, near: f64) -> bool {
    let of = |map: &Map, key: &str| vector(map.get(key)?).ok();
    let known = || Some((of(circle, "center")?, of(circle, "axis")?, circle.get("radius")?.as_f64()?, curve.get("length")?.as_f64()?));
    let Some((center, axis, radius, length)) = known() else { return false };
    let on = |p: Vec3| {
        let d = sub(p, center);
        dot(d, unit(axis)).abs() <= near && (norm(d) - radius).abs() <= near
    };
    let turn = std::f64::consts::TAU * radius;
    ["p0", "mid", "p1"].iter().all(|key| of(curve, key).is_some_and(on)) && (length - turn).abs() <= 0.02 * turn + near
}

/// What became of an anchor whose id does not fit its signature.
enum Found {
    /// The one feature that has the signature.
    It(String, Fit),
    /// The nearest thing there is.
    Nearest(String),
    Nothing,
}

fn search(view: &ViewRT, saved: &Map) -> Result<Found> {
    let body = &view.geom.whole().body;
    let kind = word(saved, "kind");
    let ids: Vec<String> = match kind {
        "hole" => view.features().holes.iter().map(|h| h.id.clone()).collect(),
        "od" => view.features().diameters.iter().map(|d| d.id.clone()).collect(),
        "silhouette" | "torus_side" => body.faces.keys().map(|f| format!("{f}.{}", word(saved, "side"))).collect(),
        "curve" => body.edges.keys().cloned().collect(),
        _ => body.edges.values().filter(|e| e.kind.name() == kind || e.kind.name() == "curve").map(|e| e.id.clone()).collect(),
    };
    let mut same: Vec<(String, Fit)> = Vec::new();
    for id in ids {
        let Some(how) = fit(saved, &signature_of(view, &id), body.size(), false) else { continue };
        // Of features drawn at one place one stands for all.
        let shown = if matches!(kind, "hole" | "od") { Some(id) } else { view.entity(&id).map(|e| e.id.clone()) };
        if let Some(id) = shown.filter(|id| same.iter().all(|(other, _)| other != id)) {
            same.push((id, how));
        }
    }
    Ok(match same.len() {
        1 => same.remove(0).into(),
        _ => match_signature(view, saved)?.map_or(Found::Nothing, |f| Found::Nearest(f.id)),
    })
}

impl From<(String, Fit)> for Found {
    fn from((id, how): (String, Fit)) -> Found {
        Found::It(id, how)
    }
}

/// The start of an edge that is walked the other way is its end.
fn turn_round(anchor: &mut Map) {
    let other = match word(anchor, "at") {
        "start" => "end",
        "end" => "start",
        _ => return,
    };
    anchor.insert("at".into(), json!(other));
}

impl Document {
    /// Puts right the ids that do not fit their signatures. What comes back are remarks for the person.
    pub(crate) fn settle(&mut self) -> Vec<String> {
        let Some(model) = self.model.clone() else { return vec![] };
        let (mut nearest, mut lost) = (BTreeSet::new(), BTreeSet::new());
        // Some feature has another number than it had, so others may have too.
        let mut renumbered = false;
        for n in 0..self.drawing.sheets.len() {
            let sheet = &self.drawing.sheets[n];
            // In a view of the whole part all is known without drawing the view; a cut one has to be worked out.
            let cut: Vec<String> = sheet.views.iter().filter(|v| self.shows_cut(v)).map(|v| v.id.clone()).collect();
            let doubtful = |item: &Map| {
                !item.contains_key("lost") && {
                    let anchors = Place::all_in(item).into_iter().filter_map(|p| p.look(item));
                    let signed = anchors.filter(|a| a.get("sig").and_then(Value::as_object).is_some_and(|s| s.contains_key("kind")));
                    let view = word(item, "view");
                    signed.into_iter().any(|a| cut.iter().any(|c| c == view) || !agrees(&model.body, &model.features, a, model.features_skipped))
                }
            };
            let rows: Vec<usize> = (0..sheet.items.len()).filter(|&k| doubtful(&sheet.items[k])).collect();
            if rows.is_empty() {
                continue;
            }
            let id = sheet.id.clone();
            if cfg!(feature = "occt") {
                // OpenCascade meshes a body differently after a section of it was meshed. The sheets are drawn in their
                // order, as they would have been, so that the shades of a drawing stay what they were.
                for earlier in 0..n {
                    let earlier = self.drawing.sheets[earlier].id.clone();
                    let _ = self.layout(Some(&earlier));
                }
            }
            // A sheet that cannot be drawn has its own message where it is shown.
            let Ok(layout) = self.layout(Some(&id)) else { continue };
            let mut changed = false;
            for k in rows {
                let item = &mut self.drawing.sheets[n].items[k];
                let Some(view) = layout.views.get(word(item, "view")) else { continue };
                let body = view.geom.whole().body.clone();
                let name = word(item, "id").to_owned();
                for place in Place::all_in(item) {
                    let Some(anchor) = place.anchor(item) else { continue };
                    let Some(saved) = anchor.get("sig").and_then(Value::as_object).filter(|s| s.contains_key("kind")).cloned() else { continue };
                    if agrees(&body, view.features(), anchor, model.features_skipped) {
                        if turned(&body, anchor, &saved) && view.entity(word(anchor, "ref")).is_some_and(|e| e.kind != EntKind::Arc) {
                            turn_round(anchor);
                            anchor.insert("sig".into(), Value::Object(signature_of(view, word(anchor, "ref"))));
                            changed = true;
                        }
                        continue;
                    }
                    renumbered = true;
                    let to = match search(view, &saved) {
                        Ok(Found::It(id, how)) => {
                            // Which end of an arc is its start is told by the view, not by the edge.
                            if how == Fit::Reversed && view.entity(&id).is_some_and(|e| e.kind != EntKind::Arc) {
                                turn_round(anchor);
                            }
                            id
                        }
                        Ok(Found::Nearest(id)) => {
                            nearest.insert(name.clone());
                            id
                        }
                        Ok(Found::Nothing) => {
                            lost.insert(name.clone());
                            let named = word(anchor, "ref").to_owned();
                            // An id that is not there at all says so itself; one that is there now names something else.
                            if !signature_of(view, &named).is_empty() {
                                item.insert("lost".into(), json!(true));
                                item.insert("lost_reason".into(), json!(format!("feature {named} is no longer in the model")));
                                changed = true;
                            }
                            break;
                        }
                        // A signature that was changed by hand and cannot be read says nothing about the id.
                        Err(_) => continue,
                    };
                    anchor.insert("sig".into(), Value::Object(signature_of(view, &to)));
                    anchor.insert("ref".into(), json!(to));
                    changed = true;
                }
            }
            if changed {
                self.forget_layout(&id);
            }
        }
        let list = |names: BTreeSet<String>| names.into_iter().collect::<Vec<_>>().join(", ");
        let mut notes = vec![];
        if !nearest.is_empty() {
            notes.push(format!("The features of these items are not exactly where the drawing has them, and the nearest ones were taken: {}. Look at them before you use the drawing.", list(nearest)));
        }
        if !lost.is_empty() {
            notes.push(format!("The features of these items were not found in the model: {}. Attach them again or delete them.", list(lost)));
        }
        if renumbered {
            notes.extend(not_checked_note(&self.not_checked()));
        }
        notes
    }

    /// The view, or the one it is a detail of, shows the part cut open.
    fn shows_cut(&self, view: &dimension_sheet::drawing::View) -> bool {
        let is_cut = |v: &dimension_sheet::drawing::View| v.cut.as_ref().is_some_and(truthy);
        is_cut(view) || view.detail.is_some() && view.parent.as_ref().and_then(|p| self.drawing.find_view(p).ok()).is_some_and(|(_, parent)| is_cut(parent))
    }
}

/// The id of an anchor still names the feature of its signature.
fn agrees(body: &Body, features: &FeatureSet, anchor: &Map, skipped: bool) -> bool {
    let Some(saved) = anchor.get("sig").and_then(Value::as_object) else { return true };
    if skipped && matches!(word(saved, "kind"), "hole" | "od") {
        return true; // Holes were not looked for in this model.
    }
    fit(saved, &signature_in(body, features, word(anchor, "ref")), body.size(), true).is_some()
}

fn turned(body: &Body, anchor: &Map, saved: &Map) -> bool {
    body.edges.get(word(anchor, "ref")).is_some_and(|e| fit(saved, &group(e.signature()), body.size(), true) == Some(Fit::Reversed))
}
