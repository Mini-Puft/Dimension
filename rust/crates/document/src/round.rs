//! Diameters and radii: finding the circle, arc or pair of outline lines that shows one, and dimensioning it.

use dimension_geom::body::FaceKind;
use dimension_geom::features::Feature;
use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::{hypot, key_nd, modulo, round_nd};
use dimension_geom::project::{Ent2, EntKind, Seen};
use dimension_geom::vec::{Vec3, add, dot, mul, unit};
use dimension_place::ViewRT;
use dimension_sheet::value::float_repr;
use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::anchors::{POINTS, SIDES, anchor_at, entities, entity, is_cut};
use crate::items::side;
use crate::values::{map, point};
use crate::{DraftError, Document, Map, Result, Shown, Wording, refuse};

/// How a diameter is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiameterStyle {
    #[default]
    Auto,
    /// Through the centre.
    Leader,
    /// Across the circle, outside the view.
    Linear,
}

impl std::str::FromStr for DiameterStyle {
    type Err = DraftError;
    fn from_str(word: &str) -> Result<Self> {
        match word {
            "auto" => Ok(DiameterStyle::Auto),
            "leader" => Ok(DiameterStyle::Leader),
            "linear" => Ok(DiameterStyle::Linear),
            _ => refuse!("style is 'auto', 'leader' (through the centre) or 'linear' (a ⌀ dimension across the circle, outside the view)."),
        }
    }
}

fn seen(ent: &Ent2) -> bool {
    ent.visible == Seen::Visible
}

pub(crate) fn is_round(ent: &Ent2) -> bool {
    matches!(ent.kind, EntKind::Circle | EntKind::Arc)
}

/// Degrees an arc runs through; a full turn for a circle.
fn sweep(ent: &Ent2) -> f64 {
    let sweep = modulo(ent.a1 - ent.a0, 360.0);
    if sweep == 0.0 { 360.0 } else { sweep }
}

/// The circle or arc that shows a feature in this view, or None when it is seen from the side.
pub(crate) fn circle_entity(view: &ViewRT, id: &str) -> Option<Ent2> {
    let end_on = |axis: Vec3, at: Vec3, diameter: f64| {
        if (dot(axis, view.camera.eye).abs() - 1.0).abs() > 1e-6 {
            return None;
        }
        let centre = view.geom.whole().project(at);
        let rank = |e: &Ent2| (seen(e), e.kind == EntKind::Circle);
        let fits = |e: &&Ent2| is_round(e) && e.center.zip(e.radius).is_some_and(|(c, r)| g::dist(c, centre) < 1e-4 && (r - diameter / 2.0).abs() < 1e-4);
        entities(view).filter(fits).reduce(|best, e| if rank(e) > rank(best) { e } else { best }).cloned()
    };
    match view.features().find(id) {
        None => entity(view, id).filter(is_round),
        Some(Feature::Hole(h)) => end_on(h.direction, h.entry, h.diameter),
        Some(Feature::Diameter(d)) => end_on(d.axis, d.a0, d.diameter),
        Some(Feature::Fillet(f)) => fillet_arc(view, &f.faces, f.radius),
        Some(Feature::Sphere(s)) => fillet_arc(view, &s.faces, s.radius),
        Some(Feature::Slot(s)) => fillet_arc(view, &s.faces, s.radius?),
        Some(_) => None,
    }
}

/// The arc of this radius that one of the faces shows; one that is seen before a hidden one.
pub(crate) fn fillet_arc(view: &ViewRT, faces: &[String], radius: f64) -> Option<Ent2> {
    let body = &view.geom.whole().body;
    let mut best: Option<Ent2> = None;
    for face in faces.iter().filter_map(|id| body.faces.get(id)) {
        let outlines = ["s1", "s2"].map(|side| format!("{}.{side}", face.id));
        for id in face.edges.iter().chain(&outlines) {
            let Some(ent) = view.entity(id).filter(|e| is_round(e) && e.radius.is_some_and(|r| (r - radius).abs() < 1e-4)) else { continue };
            if best.as_ref().is_none_or(|b| seen(&ent) && !seen(b)) {
                best = Some(ent.into_owned());
            }
        }
    }
    best
}

/// The two outline lines of a cylinder seen from the side.
fn side_lines(view: &ViewRT, id: &str) -> Option<[Ent2; 2]> {
    let body = &view.geom.whole().body;
    let outline = |face: &str, side: &str| entity(view, &format!("{face}.{side}"));
    // One of the two outline lines of a cylinder, as list_features names them: the pair is the diameter.
    let named = id.strip_suffix(".s1").or(id.strip_suffix(".s2")).filter(|f| f.strip_prefix('F').is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())));
    if let Some(face) = named {
        let pair = (outline(face, "s1"), outline(face, "s2"));
        return match (body.faces.get(face)?.kind, pair) {
            (FaceKind::Cylinder, (Some(a), Some(b))) => Some([a, b]),
            _ => None,
        };
    }
    let feature = view.features().find(id)?;
    let mut cylinders: Vec<_> = faces(feature).iter().filter_map(|f| body.faces.get(f)).filter(|f| f.kind == FaceKind::Cylinder).collect();
    if let Some(diameter) = diameter(feature) {
        let own: Vec<_> = cylinders.iter().copied().filter(|f| f.radius.is_some_and(|r| (2.0 * r - diameter).abs() < 1e-4)).collect();
        if !own.is_empty() {
            cylinders = own;
        }
    }
    let first = |side: &str| cylinders.iter().find_map(|f| outline(&f.id, side));
    Some([first("s1")?, first("s2")?])
}

/// The faces a feature is made of.
pub(crate) fn faces(feature: Feature<'_>) -> &[String] {
    match feature {
        Feature::Hole(f) => &f.faces,
        Feature::Pattern(_) => &[],
        Feature::Diameter(f) => &f.faces,
        Feature::Fillet(f) => &f.faces,
        Feature::Chamfer(f) => &f.faces,
        Feature::Slot(f) => &f.faces,
        Feature::Taper(f) => &f.faces,
        Feature::Bend(f) => &f.faces,
        Feature::Sphere(f) => &f.faces,
        Feature::Spline(f) => &f.faces,
        Feature::Inclined(f) => &f.faces,
        Feature::Cutout(f) => &f.faces,
    }
}

fn diameter(feature: Feature) -> Option<f64> {
    match feature {
        Feature::Hole(h) => Some(h.diameter),
        Feature::Diameter(d) => Some(d.diameter),
        Feature::Sphere(s) => Some(s.diameter),
        _ => None,
    }
}

fn sorted(a: f64, b: f64) -> (f64, f64) {
    if b < a { (b, a) } else { (a, b) }
}

/// The visible lines that lie one radius either side of an axis seen from the side, each the one that runs beside most
/// of it. `least` is what it must at least share with the axis. None when neither shows.
fn walls(view: &ViewRT, ends: [Vec3; 2], diameter: f64, least: f64) -> Option<Option<[Option<Ent2>; 2]>> {
    let [p0, p1] = ends.map(|p| view.geom.whole().project(p));
    if g::dist(p0, p1) < 1e-6 {
        return None; // seen end-on
    }
    let axis = g::unit(g::sub(p1, p0));
    let normal = g::perp(axis);
    let (lo, hi) = sorted(g::dot(p0, axis), g::dot(p1, axis));
    let mut best = [(least, None), (least, None)];
    for ent in entities(view) {
        if ent.kind != EntKind::Line || !seen(ent) || g::dist(ent.p0, ent.p1) < 1e-6 || g::cross(g::unit(g::sub(ent.p1, ent.p0)), axis).abs() > 1e-3 {
            continue;
        }
        let off = g::dot(g::sub(ent.p0, p0), normal);
        let (t0, t1) = sorted(g::dot(ent.p0, axis), g::dot(ent.p1, axis));
        let shared = t1.min(hi) - t0.max(lo);
        for (best, sign) in best.iter_mut().zip([1.0, -1.0]) {
            if (off - sign * diameter / 2.0).abs() < 1e-3 && shared > best.0 + 1e-9 {
                *best = (shared, Some(ent));
            }
        }
    }
    let found = best.map(|(_, ent)| ent.cloned());
    Some(Some(found).filter(|f| f.iter().any(Option::is_some)))
}

/// The lines that show a diameter from the side.
enum Outline {
    Both([Ent2; 2]),
    /// One side is taken up by a keyseat or a flat: the other still shows the diameter, on a leader.
    One(Ent2, f64),
}

impl Outline {
    fn of(found: [Option<Ent2>; 2], diameter: f64) -> Option<Outline> {
        Some(match found {
            [Some(a), Some(b)] => Outline::Both([a, b]),
            [a, b] => Outline::One(a.or(b)?, diameter),
        })
    }
}

/// Text options for a diameter drawn as a linear dimension: the ⌀ always shows, after any count such as `2X `.
fn diameter_text(wording: &Wording, sign: &str) -> Wording {
    let lead = wording.prefix.clone().unwrap_or_default();
    let prefix = if lead.contains('⌀') { lead } else { lead + sign };
    let text = wording.text.as_ref().map(|t| if t.contains("<>") && !t.contains('⌀') { t.replacen("<>", &format!("{prefix}<>"), 1) } else { t.clone() });
    Wording { prefix: Some(prefix), text, ..wording.clone() }
}

impl Document {
    /// In a section view, the lines that show a diameter of the whole part (D1, D2 as describe_model names them).
    ///
    /// The cut leaves half a cylinder, which is no longer found as a diameter of its own; its two outline lines are
    /// still there, each one radius from the axis.
    fn cut_pair(&self, view: &ViewRT, target: &str) -> Result<Option<Outline>> {
        let id = target.trim().to_uppercase();
        let Some(model) = self.model.as_ref().filter(|_| is_cut(view) && view.features().find(&id).is_none()) else { return Ok(None) };
        let (ends, diameter) = match model.features.find(&id) {
            // A hole or bore the plane cuts along its axis: its two walls show, like the outline of a diameter.
            Some(Feature::Hole(h)) => {
                if self.cut_twin(view, &id)?.is_some() {
                    return Ok(None); // the cut body still has it as a hole
                }
                ([h.entry, add(h.entry, mul(unit(h.direction), h.length))], h.diameter)
            }
            Some(Feature::Diameter(d)) => ([d.a0, d.a1], d.diameter),
            _ => return Ok(None),
        };
        match walls(view, ends, diameter, 0.0) {
            None => Ok(None),
            Some(Some(found)) => Ok(Outline::of(found, diameter)),
            Some(None) => refuse!("{target} is a diameter of the part, but neither of its outline lines shows in view {} (the cut may pass beside it). Use a view that shows it from the side.", view.id),
        }
    }

    /// Dimensions a diameter: across the circle, on a leader, or between the outline lines of a round part.
    pub fn add_diameter(&mut self, view_id: &str, target: &str, given_side: Option<&str>, style: &str, wording: &Wording) -> Result<Map> {
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let mut wording = wording.clone();
        let named = target.trim().to_uppercase();
        let whole = self.model.clone();
        let feature = view.features().find(&named).or_else(|| whole.as_ref()?.features.find(&named));
        if matches!(feature, Some(Feature::Sphere(_))) && !wording.has("spherical") {
            wording.extra.insert("spherical".into(), json!(true)); // a sphere named by its id is lettered S⌀ without being told
        }
        let spherical = wording.has("spherical");
        let sign = if spherical { "S⌀" } else { "⌀" };
        let on_leader = |line: &Ent2, size: f64| map! {"type": "diameter", "view": view_id, "target": anchor_at(&view, &line.id, "mid"), "pair": {"size": round_nd(size, 6)}};
        match self.cut_pair(&view, target)? {
            Some(Outline::One(line, size)) => {
                let mut item = on_leader(&line, size);
                self.word_item(&mut item, &wording)?;
                return self.add_item(&sheet, "d", item);
            }
            Some(Outline::Both(pair)) => return self.diameter_between(&sheet, &view, &pair, given_side, sign, style, &wording),
            None => {}
        }
        let pointed = target.rsplit('.').next().is_some_and(|tail| POINTS.contains(&tail));
        let id = self.canonical(&view, if pointed { target.split('.').next().unwrap_or(target) } else { target })?;
        let style: DiameterStyle = style.parse()?;
        if let Some(ent) = circle_entity(&view, &id) {
            if style == DiameterStyle::Linear {
                // Across the full circle, even when only pieces of it exist (an interrupted ring).
                let side = given_side.filter(|s| !s.is_empty()).unwrap_or("bottom").to_lowercase();
                if !SIDES.contains(&side.as_str()) {
                    refuse!("side is 'top', 'bottom', 'left' or 'right'.");
                }
                let across = ["top", "bottom"].contains(&side.as_str());
                let ends = if across { ["left", "right"] } else { ["bottom", "top"] };
                let [a, b] = ends.map(|at| anchor_at(&view, &ent.id, at));
                let mut item = map! {"type": "linear", "view": view_id, "a": a, "b": b, "dir": if across { "h" } else { "v" }, "side": side, "prefix": sign};
                self.word_item(&mut item, &diameter_text(&wording, sign))?;
                return self.add_item(&sheet, "d", item);
            }
            let mut item = map! {"type": "diameter", "view": view_id, "target": anchor_at(&view, &ent.id, "auto")};
            self.word_item(&mut item, &wording)?;
            let mut made = self.add_item(&sheet, "d", item)?;
            if ent.kind == EntKind::Arc && sweep(&ent) <= 180.0 + 1e-6 && !spherical {
                let advice = format!("{target} is an arc of half a circle or less. Practice is to give such an arc by its radius (add_radius_dimension); a diameter suits a full circle or a ring of arcs about one centre.");
                made.insert("warning".into(), json!(advice));
            }
            return Ok(made);
        }
        // A keyseat or a flat takes one outline line away, or cuts it in pieces: the lines that still lie one radius from
        // the axis show the diameter (both: a dimension between them; one: a leader to it).
        let outline = side_lines(&view, &id).map(Outline::Both).or_else(|| match view.features().find(&id) {
            Some(Feature::Diameter(d)) => Outline::of(walls(&view, [d.a0, d.a1], d.diameter, 1e-6)??, d.diameter),
            _ => None,
        });
        match outline {
            Some(Outline::Both(pair)) => return self.diameter_between(&sheet, &view, &pair, given_side, sign, style_word(style), &wording),
            Some(Outline::One(line, size)) => {
                let mut item = on_leader(&line, size);
                self.word_item(&mut item, &wording)?;
                return self.add_item(&sheet, "d", item);
            }
            None => {}
        }
        let Some(line) = entity(&view, &id).filter(|l| l.kind == EntKind::Line && l.true_radius.is_some_and(|r| r != 0.0)) else {
            refuse!("{target} is not a circle, arc, hole or cylinder in view {view_id}. Call list_features to see what this view offers.");
        };
        // A circular edge seen edge-on: its two ends are a diameter apart.
        let [dx, dy] = g::unit(g::sub(view.to_sheet(line.p1), view.to_sheet(line.p0))).map(f64::abs);
        let direction = if dx.min(dy) > 1e-6 {
            "aligned"
        } else if dx > dy {
            "h"
        } else {
            "v"
        };
        let [a, b] = ["start", "end"].map(|at| anchor_at(&view, &line.id, at));
        let mut item = map! {"type": "linear", "view": view_id, "a": a, "b": b, "dir": direction, "prefix": sign};
        if let Some(side) = side(given_side, direction)? {
            item.insert("side".into(), json!(side));
        }
        self.word_item(&mut item, &diameter_text(&wording, sign))?;
        self.add_item(&sheet, "d", item)
    }

    #[allow(clippy::too_many_arguments)] // one call, split off because two ways lead here
    fn diameter_between(&mut self, sheet: &str, view: &Shown, [s1, s2]: &[Ent2; 2], given_side: Option<&str>, sign: &str, style: &str, wording: &Wording) -> Result<Map> {
        let d = g::unit(g::sub(view.to_sheet(s1.p1), view.to_sheet(s1.p0)));
        let direction = if d[0].abs() > 1.0 - 1e-6 {
            "v".to_owned()
        } else if d[1].abs() > 1.0 - 1e-6 {
            "h".to_owned()
        } else {
            float_repr(round_nd(d[1].atan2(d[0]).to_degrees() + 90.0 - view.rotation, 4))
        };
        let mut style = style;
        let given_side = given_side.filter(|s| !s.is_empty());
        if given_side.is_none() && (direction == "h" || direction == "v") {
            // Where along the part does this step lie? A step at an end of the view is dimensioned beyond that end. A step
            // in the middle would need extension lines running the length of the part across the other steps, so it gets a
            // leader to its own outline instead.
            let k = usize::from(direction != "v"); // the axis runs along x when the dimension is vertical
            let bounds = view.geom.bbox();
            let (lo, hi) = sorted(s1.p0[k], s1.p1[k]);
            let near = f64::max(2.0, 0.05 * (bounds[k + 2] - bounds[k])); // an end chamfer or a centre still counts as the end
            if style == "auto" && lo - bounds[k] >= near && bounds[k + 2] - hi >= near {
                style = "leader";
            }
        }
        if style == "leader" {
            let mut item = map! {"type": "diameter", "view": view.id, "target": anchor_at(view, &s1.id, "mid"), "pair": anchor_at(view, &s2.id, "mid")};
            self.word_item(&mut item, wording)?;
            return self.add_item(sheet, "d", item);
        }
        let mut item = map! {"type": "linear", "view": view.id, "a": anchor_at(view, &s1.id, "auto"), "b": anchor_at(view, &s2.id, "auto"), "dir": direction, "prefix": sign};
        if let Some(side) = side(given_side, &direction)? {
            item.insert("side".into(), json!(side));
        }
        self.word_item(&mut item, &diameter_text(wording, sign))?;
        self.add_item(sheet, "d", item)
    }

    /// Diameter of the circle over the tips (or along the roots) of a ring of fins, teeth or splines.
    pub fn add_envelope_diameter(&mut self, view_id: &str, which: &str, center: Option<&Value>, within: Option<f64>, wording: &Wording) -> Result<Map> {
        if !["tip", "root"].contains(&which) {
            refuse!("which is 'tip' (the circle that encloses the features) or 'root' (the circle at their base).");
        }
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let axis = view.features().main_axis.or(view.features().turned_axis);
        if axis.is_some_and(|a| (dot(unit(a), view.camera.eye).abs() - 1.0).abs() > 1e-3) {
            refuse!("View {view_id} shows the part from the side. An envelope diameter belongs on a view that looks along the axis of the ring.");
        }
        if within.is_some_and(|w| w.is_nan() || w <= 0.0) {
            refuse!("within is a diameter in mm: outline beyond it (mounting feet, lugs) is left out of the circle.");
        }
        let middle = match center {
            Some(center) => view.from_sheet(self.locate(&view, center)?),
            None => ring_center(&view),
        };
        let about = |e: &Ent2| is_round(e) && e.center.is_some_and(|c| hypot(c[0] - middle[0], c[1] - middle[1]) < 0.05);
        if !entities(&view).any(about) {
            refuse!("Nothing in view {view_id} is round about that centre. Use the view that looks along the axis of the ring, or give its centre.");
        }
        let mut item = map! {"type": "envelope", "view": view_id, "which": which, "center": point(middle, 4)};
        if let Some(within) = within {
            item.insert("within".into(), json!(within));
        }
        self.word_item(&mut item, wording)?;
        self.add_item(&sheet, "d", item)
    }

    /// Dimensions an arc by its radius.
    pub fn add_radius(&mut self, view_id: &str, target: &str, wording: &Wording) -> Result<Map> {
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let id = self.canonical(&view, target)?;
        let symbol = wording.symbol();
        let Some(ent) = circle_entity(&view, &id) else {
            if symbol != "TRUE R" {
                refuse!("{target} is not seen as an arc in view {view_id}. Pick the view that shows the radius as a curve; list_features lists its arcs.");
            }
            let Some((curve, radius)) = slanted_arc(&view, &id) else {
                refuse!("{target} shows neither as an arc nor as a foreshortened curve in view {view_id}. list_features lists what this view shows.");
            };
            let mut item = map! {"type": "radius", "view": view_id, "target": anchor_at(&view, &curve, "mid"), "true_value": round_nd(radius, 6)};
            self.word_item(&mut item, wording)?;
            return self.add_item(&sheet, "d", item);
        };
        let mut item = map! {"type": "radius", "view": view_id, "target": anchor_at(&view, &ent.id, "auto")};
        self.word_item(&mut item, wording)?;
        let mut made = self.add_item(&sheet, "d", item)?;
        if ent.kind == EntKind::Circle && symbol != "SR" {
            let advice = format!("{target} is a full circle. Practice is to give a full circle by its diameter (add_diameter_dimension) and only an arc by its radius.");
            made.insert("warning".into(), json!(advice));
        }
        Ok(made)
    }

    /// The length along an arc, lettered with the arc symbol, on a dimension arc outside the part.
    pub fn add_arc_length(&mut self, view_id: &str, target: &str, wording: &Wording) -> Result<Map> {
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let Some(ent) = circle_entity(&view, &self.canonical(&view, target)?).filter(|e| e.kind == EntKind::Arc) else {
            refuse!("{target} is not seen as an arc in view {view_id}. list_features(kinds=['arc']) lists the arcs.");
        };
        let [vertex, a, b] = ["center", "start", "end"].map(|at| anchor_at(&view, &ent.id, at));
        let mut item = map! {"type": "angular", "view": view_id, "arc_length": true, "vertex": vertex, "a": a, "b": b};
        self.word_item(&mut item, wording)?;
        if wording.extra.contains_key("symbol_over") {
            // 'before' must be stored too, or the standard's default wins.
            item.insert("symbol_over".into(), json!(wording.has("symbol_over")));
        }
        self.add_item(&sheet, "d", item)
    }
}

fn style_word(style: DiameterStyle) -> &'static str {
    match style {
        DiameterStyle::Auto => "auto",
        DiameterStyle::Leader => "leader",
        DiameterStyle::Linear => "linear",
    }
}

/// The middle of a ring: the part's own axis where several circles share one, for an outline with feet or lugs is not
/// centred on it; otherwise the middle of the view.
fn ring_center(view: &ViewRT) -> Pt {
    let mut votes: IndexMap<[i64; 2], (usize, Pt)> = IndexMap::new();
    for c in entities(view).filter(|e| e.kind == EntKind::Circle).filter_map(|e| e.center) {
        votes.entry(c.map(|v| key_nd(v, 2))).or_insert((0, c.map(|v| round_nd(v, 2)))).0 += 1;
    }
    let most = votes.values().reduce(|best, v| if v.0 > best.0 { v } else { best });
    most.filter(|(count, _)| *count >= 2).map_or_else(|| g::box_center(view.geom.bbox()), |(_, c)| *c)
}

/// The view shows the arc foreshortened (a pictorial, or a face seen at a slant): the curve as drawn, for the leader, and
/// the arc's true radius from the model.
fn slanted_arc(view: &ViewRT, id: &str) -> Option<(String, f64)> {
    let body = &view.geom.whole().body;
    let feature = view.features().find(id);
    let ids: Vec<&String> = match feature {
        Some(f) => faces(f).iter().filter_map(|f| body.faces.get(f)).flat_map(|f| &f.edges).collect(),
        None => body.edges.get_key_value(id).map(|(id, _)| id).into_iter().collect(),
    };
    let wanted = match feature {
        Some(Feature::Fillet(f)) => Some(f.radius),
        Some(Feature::Sphere(s)) => Some(s.radius),
        Some(Feature::Slot(s)) => s.radius,
        _ => None,
    };
    let curves = ids.into_iter().filter_map(|id| {
        let edge = body.edges.get(id).filter(|e| e.kind.is_round())?;
        let curve = view.entity(id).filter(|c| c.kind == EntKind::Curve)?;
        Some((edge.radius?, edge.length, seen(&curve), curve.id.clone()))
    });
    let mut curves: Vec<_> = curves.collect();
    if let Some(wanted) = wanted
        && curves.iter().any(|c| (c.0 - wanted).abs() < 1e-4)
    {
        curves.retain(|c| (c.0 - wanted).abs() < 1e-4);
    }
    curves.sort_by(|a, b| b.2.cmp(&a.2).then(b.1.total_cmp(&a.1)));
    curves.into_iter().next().map(|(radius, _, _, id)| (id, radius))
}
