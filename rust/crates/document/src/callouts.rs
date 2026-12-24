//! Callouts on a leader: holes and threads, notes, tapers, chamfers, welds and balloons.

use std::sync::LazyLock;

use dimension_geom::body::{Body, FaceKind};
use dimension_geom::features::{Chamfer, Feature, Hole};
use dimension_geom::geom2d as g;
use dimension_geom::num::{hypot, round_nd};
use dimension_geom::project::{Ent2, EntKind, Orientation, Seen};
use dimension_geom::vec::{Vec3, add, cross, dot, mul, norm, sub};
use dimension_place::{ViewRT, WELD_EXTRAS, WELDS};
use dimension_sheet::style::{Standard, Units, fmt_angle, fmt_length};
use dimension_sheet::value::{g as short, quoted, text};
use regex::Regex;
use serde_json::{Value, json};

use crate::anchors::{entities, entity, is_cut, numbers};
use crate::items::whole;
use crate::round::faces;
use crate::signature::rounded3;
use crate::values::{map, word};
use crate::{Document, Map, Result, Shown, Wording, refuse};

/// What a hole callout says beyond what the model shows.
#[derive(Debug, Clone, Default)]
pub struct HoleCallout<'a> {
    /// How many holes it stands for; the holes of its pattern when left out.
    pub count: Option<i64>,
    /// `M6x1`: makes it a thread callout.
    pub thread: Option<&'a str>,
    pub thread_depth: Option<f64>,
    pub show_drill: bool,
    /// Text of one's own instead of what the program writes.
    pub lines: Vec<String>,
    /// Letter a shallow recess as a counterbore with its depth, and not as a spotface.
    pub plain_cbore: bool,
    /// Surface texture: of the hole, or a group of them by the number of the line they stand on.
    pub finish: Option<&'a Value>,
}

#[derive(Debug, Clone)]
pub struct Weld<'a> {
    pub weld: &'a str,
    pub size: Option<&'a str>,
    pub length: Option<&'a str>,
    /// arrow, other or both
    pub side: &'a str,
    pub all_around: bool,
    pub field: bool,
    pub tail: Option<&'a str>,
    pub contour: Option<&'a str>,
    pub finish_method: Option<&'a str>,
    pub supplementary: Vec<String>,
    pub groove_angle: Option<&'a str>,
    pub root_opening: Option<&'a str>,
    pub method: Option<&'a str>,
    pub count: Option<i64>,
    /// Further reference lines, each with weld, side, size and length.
    pub more_lines: Vec<Value>,
}

impl Default for Weld<'_> {
    fn default() -> Self {
        Weld {
            weld: "fillet",
            size: None,
            length: None,
            side: "arrow",
            all_around: false,
            field: false,
            tail: None,
            contour: None,
            finish_method: None,
            supplementary: vec![],
            groove_angle: None,
            root_opening: None,
            method: None,
            count: None,
            more_lines: vec![],
        }
    }
}

/// Pitches of the coarse metric threads.
const COARSE: [(f64, f64); 16] =
    [(1.6, 0.35), (2.0, 0.4), (2.5, 0.45), (3.0, 0.5), (4.0, 0.7), (5.0, 0.8), (6.0, 1.0), (8.0, 1.25), (10.0, 1.5), (12.0, 1.75), (14.0, 2.0), (16.0, 2.0), (20.0, 2.5), (24.0, 3.0), (30.0, 3.5), (36.0, 4.0)];

/// A metric thread that does not go with the hole it is put on.
fn thread_warning(thread: &str, hole: &Hole) -> Option<String> {
    // The pattern is fixed and covered by the tests.
    static METRIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*M\s*(\d+(?:\.\d+)?)(?:\s*[xX×]\s*(\d+(?:\.\d+)?))?").expect("valid pattern"));
    let size = METRIC.captures(thread)?;
    let major: f64 = size[1].parse().ok()?;
    let pitch = match size.get(2) {
        Some(pitch) => pitch.as_str().parse().ok()?,
        None => COARSE.iter().find(|(m, _)| *m == major)?.1,
    };
    if pitch == 0.0 || ((major - pitch) * 0.9..=major * 1.02).contains(&hole.diameter) {
        return None;
    }
    Some(format!("M{}x{} needs a {} mm tap drill, but {} is ⌀{} in the model: check the thread size or the hole picked.", short(major), short(pitch), short(major - pitch), hole.id, short(hole.diameter)))
}

/// A taper ratio's second number: 10, 7.5, 3.33.
pub fn fmt_ratio(value: f64) -> String {
    dimension_sheet::value::trim_zeros(&format!("{value:.2}")).to_owned()
}

fn is_slope(ent: &Ent2) -> bool {
    ent.kind == EntKind::Line && ent.visible == Seen::Visible && ent.orientation() == Some(Orientation::Angled)
}

/// An entity of this view that shows the feature: the outline of one of its faces, or a sloping edge of one.
fn feature_line(view: &ViewRT, feature: Feature) -> Option<String> {
    let own = faces(feature);
    let outlines = own.iter().flat_map(|f| ["s1", "s2"].map(|side| format!("{f}.{side}")));
    if let Some(found) = outlines.into_iter().find(|id| view.entity(id).is_some()) {
        return Some(found);
    }
    let body = &view.geom.whole().body;
    let of_it = |e: &&Ent2| is_slope(e) && body.edges.get(&e.id).is_some_and(|edge| edge.faces.iter().any(|f| own.contains(f)));
    entities(view).find(of_it).map(|e| e.id.clone())
}

impl Document {
    fn hole_in_view(&self, view: &ViewRT, target: &str) -> Result<Hole> {
        let id = self.canonical(view, target)?;
        let features = view.features();
        let named = match features.find(&id) {
            Some(Feature::Hole(hole)) => Some(hole),
            Some(Feature::Pattern(pattern)) => pattern.holes.first().and_then(|h| features.hole(h)),
            Some(Feature::Inclined(face)) => face.holes.first().and_then(|h| features.hole(h)),
            _ => None,
        };
        // Or a circle edge that belongs to a hole.
        let by_edge = || {
            let edge = view.geom.whole().body.edges.get(&view.entity(&id)?.id)?;
            features.holes.iter().find(|h| h.faces.iter().any(|f| edge.faces.contains(f)))
        };
        match named.or_else(by_edge) {
            Some(hole) => Ok(hole.clone()),
            None => refuse!("{id} is not a hole. describe_model lists the holes (H1, H2, ...) and hole patterns (P1, ...)."),
        }
    }

    /// Calls out a hole with its depth and enlargements, or its thread.
    pub fn add_hole_callout(&mut self, view_id: &str, hole: &str, callout: &HoleCallout, wording: &Wording) -> Result<Map> {
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let hole = self.hole_in_view(&view, hole)?;
        let count = callout.count.unwrap_or_else(|| view.features().pattern(hole.pattern.as_deref().unwrap_or("")).map_or(1, |p| p.count as i64));
        let thread = callout.thread.filter(|t| !t.is_empty());
        let mut item = map! {"type": if thread.is_some() { "thread" } else { "hole_callout" }, "view": view_id, "ref": hole.id, "sig": hole.signature(), "count": count};
        if wording.has("spotface") && hole.cbore.is_none() {
            refuse!("{} has no counterbore in the model, so there is nothing to call a spotface. Leave spotface out, or model the shallow cut first.", hole.id);
        }
        let mut warning = None;
        if let Some(thread) = thread {
            let deepest = if hole.through { hole.length } else { hole.depth.unwrap_or(hole.length) };
            let depth = callout.thread_depth.filter(|d| *d != 0.0);
            if let Some(depth) = depth.filter(|d| *d > deepest + 1e-6) {
                refuse!("A thread depth of {} is more than the hole: {} is {} mm {}.", short(depth), hole.id, short(deepest), if hole.through { "through" } else { "deep" });
            }
            warning = thread_warning(thread, &hole);
            item.insert("thread".into(), json!(thread));
            if let Some(depth) = depth {
                item.insert("thread_depth".into(), json!(depth));
            }
            if callout.show_drill {
                item.insert("show_drill".into(), json!(true));
            }
        }
        if !callout.lines.is_empty() {
            item.insert("lines".into(), json!(callout.lines));
        }
        if callout.plain_cbore {
            item.insert("spotface".into(), json!(false));
        }
        if let Some(finish) = callout.finish.filter(|f| dimension_sheet::value::truthy(f)) {
            let lines = match finish {
                Value::Object(lines) => lines.clone(),
                one => map! {"1": one},
            };
            let specs = lines.iter().map(|(line, spec)| Ok((whole(&json!(line))?.to_string(), Value::Object(self.finish_spec(spec)?))));
            item.insert("finish".into(), Value::Object(specs.collect::<Result<Map>>()?));
        }
        self.word_item(&mut item, &Wording { count: None, ..wording.clone() })?;
        let mut made = self.add_item(&sheet, "c", item)?;
        if let Some(warning) = warning {
            made.insert("warning".into(), json!(warning));
        }
        Ok(made)
    }

    /// A note on a leader, to an edge or (with a dot) to a surface.
    pub fn add_leader_note(&mut self, view_id: &str, target: &Value, note: &str, end: &str, boxed: bool, all_around: bool) -> Result<Map> {
        self.note_on_leader(view_id, target, note, end, "leader_note", [boxed, all_around])
    }

    fn note_on_leader(&mut self, view_id: &str, target: &Value, note: &str, end: &str, kind: &str, [boxed, all_around]: [bool; 2]) -> Result<Map> {
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        if note.trim().is_empty() {
            refuse!("The note text is empty.");
        }
        if !["arrow", "dot"].contains(&end) {
            refuse!("end must be 'arrow' (points at an edge) or 'dot' (sits on a surface).");
        }
        let mut item = map! {"type": kind, "view": view_id, "target": self.parse_anchor(&view, target)?, "text": note};
        if end == "dot" {
            item.insert("end".into(), json!("dot"));
        }
        for (key, asked) in [("box", boxed), ("all_around", all_around)] {
            if asked {
                item.insert(key.into(), json!(true));
            }
        }
        self.add_item(&sheet, "n", item)
    }

    /// Conical taper or flat slope symbol with its ratio, on a leader. The ratio is worked out when it is not given.
    pub fn add_taper_callout(&mut self, view_id: &str, target: &Value, kind: &str, ratio: Option<&str>) -> Result<Map> {
        if !["conical", "slope"].contains(&kind) {
            refuse!("kind is 'conical' (a taper on a round part) or 'slope' (an inclined flat).");
        }
        let view = self.view(view_id)?;
        let model = self.model.clone();
        let mut target = target.clone();
        let mut ratio = ratio.map(str::to_owned);
        let mut feature = target.as_str().and_then(|t| view.features().find(t));
        let mut from_whole = false;
        if let (None, Some(id), Some(model), true) = (feature, target.as_str(), &model, is_cut(&view)) {
            // A taper of the whole part named in a section view: the cut leaves half a cone, which is still that taper.
            feature = model.features.find(&id.trim().to_uppercase());
            from_whole = feature.is_some();
        }
        let named = text(&target);
        if let Some(chamfer @ Feature::Chamfer(_)) = feature {
            // A turned chamfer is a short cone: work the ratio out from its sloping line in this view.
            let Some(line) = feature_line(&view, chamfer) else {
                refuse!("{named} does not show as a sloping line in view {view_id}; use a view that shows it from the side, or give the ratio.");
            };
            target = json!(line);
            feature = None;
        }
        if let (Some(point), None) = (target.as_str().and_then(|t| t.trim().strip_prefix('@')), &ratio) {
            // A free point: take the sloping line nearest to it.
            let Some(p) = numbers::<2>(point) else { refuse!("A free point is written '@x,y' in view mm, for example '@12,8.3'.") };
            let far = |e: &&Ent2| g::point_seg_dist(p, e.p0, e.p1);
            let Some(near) = dimension_geom::num::min_by(entities(&view).filter(|e| is_slope(e)), far).filter(|e| far(e) <= 3.0) else {
                refuse!("There is no sloping edge within 3 mm of {} in view {view_id}. Point at the taper's outline, give its id (T1), or give the ratio.", text(&target));
            };
            target = json!(near.id);
        }
        let mut anchor = target.clone();
        if let Some(Feature::Taper(taper)) = feature {
            if ratio.is_none() {
                let change = (taper.d0 - taper.d1).abs();
                if change > 1e-9 && taper.length > 1e-9 {
                    ratio = Some(if taper.length >= change { format!("1:{}", fmt_ratio(taper.length / change)) } else { format!("{}:1", fmt_ratio(change / taper.length)) });
                }
            }
            // Point at the middle of the cone where it shows in this view. A cut view has its own body, with its own face ids.
            let whole = model.as_ref().filter(|_| from_whole || !is_cut(&view));
            let body: &Body = whole.map_or(&view.geom.whole().body, |m| &m.body);
            let face = taper.faces.first().and_then(|f| body.faces.get(f));
            let Some((face, span)) = face.and_then(|f| Some((f, (f.a0?, f.a1?, f.axis?)))) else {
                refuse!("{named} cannot be located in view {view_id}; give an edge of the taper instead.");
            };
            let (a0, a1, axis) = span;
            let side = cross(axis, view.camera.eye);
            if norm(side) < 1e-6 {
                refuse!("The taper {named} is seen end-on in view {view_id}; use a view that shows it from the side.");
            }
            let side = mul(side, (face.r0.unwrap_or(0.0) + face.r1.unwrap_or(0.0)) / 2.0 / norm(side));
            anchor = json!({"xyz": rounded3(add(mul(add(a0, a1), 0.5), side), 5)});
        } else if ratio.is_none() {
            ratio = Some(self.slope_of(&view, &target, kind)?);
        }
        let symbol = if kind == "conical" { "⌲" } else { "⌳" };
        let ratio = ratio.unwrap_or_else(|| "None".into()).replace('.', self.drawing.style.decimal_marker.word());
        self.add_leader_note(view_id, &anchor, &format!("{symbol} {ratio}"), "arrow", false, false)
    }

    /// The ratio of a sloping edge.
    fn slope_of(&self, view: &Shown, target: &Value, kind: &str) -> Result<String> {
        let line = match target.as_str() {
            Some(t) => match entity(view, t) {
                Some(line) => Some(line),
                None => entity(view, &self.canonical(view, t.split('.').next().unwrap_or(t))?),
            },
            None => None,
        };
        let Some(line) = line.filter(|l| l.kind == EntKind::Line) else {
            refuse!("Give the ratio (for example '1:10'), or point at a straight sloping edge or a taper (T1) so it can be worked out.");
        };
        let d = g::sub(line.p1, line.p0);
        let [dx, dy] = d.map(f64::abs);
        let (lo, hi) = (dx.min(dy), dx.max(dy));
        if lo < 1e-9 {
            refuse!("That edge is not sloping in this view.");
        }
        if kind != "conical" {
            return Ok(format!("1:{}", fmt_ratio(hi / lo)));
        }
        // Diameter change per length along the axis. The axis is the part's own where it is known and shows in this view.
        let (mut along, mut across) = (hi, lo);
        if let Some(axis) = view.features().main_axis.or(view.features().turned_axis) {
            let axis = [dot(axis, view.camera.right), dot(axis, view.camera.up)];
            let size = hypot(axis[0], axis[1]);
            if size > 1e-6 {
                let axis = axis.map(|c| c / size);
                (along, across) = (g::dot(d, axis).abs(), g::cross(d, axis).abs());
            }
        }
        if along < 1e-9 || across < 1e-9 {
            refuse!("That edge does not slope against the part's axis in this view.");
        }
        let taper = 2.0 * across / along;
        Ok(if taper <= 1.0 { format!("1:{}", fmt_ratio(1.0 / taper)) } else { format!("{}:1", fmt_ratio(taper)) })
    }

    /// Size and angle of a chamfer on a leader, measured where they are not given.
    pub fn add_chamfer_callout(&mut self, view_id: &str, edge: &Value, size: Option<f64>, angle: Option<f64>, words: Option<&str>) -> Result<Map> {
        let view = self.view(view_id)?;
        let model = self.model.clone();
        let words = words.filter(|w| !w.is_empty());
        let (mut edge, mut size, mut angle) = (edge.clone(), size, angle);
        let asked = text(&edge);
        let mut take = |size: &mut Option<f64>, c: &Chamfer| {
            if size.is_none() && words.is_none() {
                (*size, angle) = (Some(c.size), angle.or(Some(c.angle)));
            }
        };
        let mut named = match edge.as_str().and_then(|e| view.features().find(e)) {
            Some(Feature::Chamfer(c)) => Some(c),
            Some(_) => None,
            None => {
                let whole = model.as_ref().filter(|_| is_cut(&view)).zip(edge.as_str()).and_then(|(m, e)| m.features.find(&e.trim().to_uppercase()));
                match whole {
                    Some(Feature::Chamfer(whole)) => {
                        // A chamfer of the whole part, named in a section view: the cut body has it under another id.
                        let near = view.features().chamfers.iter().find(|c| (c.size - whole.size).abs() < 1e-4 && (c.angle - whole.angle).abs() < 1e-2);
                        if near.is_none() {
                            let long = |e: &Ent2| hypot(e.p1[0] - e.p0[0], e.p1[1] - e.p0[1]);
                            let Some(slope) = entities(&view).find(|e| is_slope(e) && (long(e) - hypot(whole.size, whole.size2)).abs() < 1e-3) else {
                                refuse!("The chamfer {asked} does not show as a sloping edge in view {view_id}; use a view that shows it from the side.");
                            };
                            take(&mut size, whole);
                            edge = json!(slope.id);
                        }
                        near
                    }
                    _ => None,
                }
            }
        };
        if let Some(chamfer) = named.take() {
            // A chamfer by its id (C1): point at the line of it that shows in this view.
            let Some(line) = feature_line(&view, Feature::Chamfer(chamfer)) else {
                refuse!("The chamfer {asked} does not show as an edge in view {view_id}; use a view that shows it from the side.");
            };
            take(&mut size, chamfer);
            edge = json!(line);
        }
        let words = match (words, size) {
            (Some(words), _) => words.to_owned(),
            (None, Some(size)) => self.chamfer_text(size, angle),
            (None, None) => {
                let (size, angle) = self.measured_chamfer(&view, &edge)?;
                self.chamfer_text(size, Some(angle))
            }
        };
        self.note_on_leader(view_id, &edge, &words, "arrow", "chamfer", [false, false])
    }

    fn measured_chamfer(&self, view: &Shown, edge: &Value) -> Result<(f64, f64)> {
        let anchor = self.parse_anchor(view, edge)?;
        let (body, chamfers) = (&view.geom.whole().body, &view.features().chamfers);
        let id = word(&anchor, "ref");
        let face_id = id.split('.').next().unwrap_or(id).to_owned();
        let of_edge = body.edges.get(id).and_then(|e| chamfers.iter().find(|c| c.faces.iter().any(|f| e.faces.contains(f))));
        if let Some(found) = of_edge.or_else(|| chamfers.iter().find(|c| c.faces.contains(&face_id) || text(edge) == c.id)) {
            return Ok((found.size, found.angle));
        }
        // The sloping outline of a conical face: its size along the axis and its angle to the axis.
        let cone = body.faces.get(&face_id).filter(|f| f.kind == FaceKind::Cone);
        let measured = cone.and_then(|c| {
            let length = norm(sub(c.a1?, c.a0?));
            let rise = (c.r1.unwrap_or(0.0) - c.r0.unwrap_or(0.0)).abs();
            (length > 1e-9 && rise > 1e-9).then(|| (length, rise.atan2(length).to_degrees()))
        });
        match measured {
            Some(found) => Ok(found),
            None => refuse!("That edge is not on a recognised chamfer. Give size (and angle), or text."),
        }
    }

    fn chamfer_text(&self, size: f64, angle: Option<f64>) -> String {
        let style = &self.drawing.style;
        let places = if style.units == Units::Mm { 2 } else { 3 };
        // A measured size, not a typed one: usual places.
        let exact = (size - round_nd(size, places)).abs() < 1e-9;
        let size = fmt_length(size, style, (!exact).then_some(places as u32), None);
        let angle = fmt_angle(round_nd(angle.unwrap_or(45.0), 1), style, None);
        // ISO 129-1 Annex B: size x angle, with a small x.
        format!("{size} {} {angle}", if style.standard == Standard::Iso { 'x' } else { 'X' })
    }

    pub fn add_weld_symbol(&mut self, view_id: &str, target: &Value, weld: &Weld) -> Result<Map> {
        let name = weld.weld.to_lowercase().replace(['-', ' '], "_");
        if !WELDS.contains(&name.as_str()) {
            refuse!("Unknown weld type {}. Use one of: {}.", quoted(&name), WELDS.join(", "));
        }
        let sides = ["arrow", "other", "both"];
        if !sides.contains(&weld.side) {
            refuse!("side is 'arrow' (the weld is on the side the arrow touches), 'other' or 'both'.");
        }
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let mut item = map! {"type": "weld", "view": view_id, "target": self.parse_anchor(&view, target)?, "weld": name, "side": weld.side};
        let mut put = |key: &str, value: Option<&str>| {
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                item.insert(key.into(), json!(value));
            }
        };
        put("size", weld.size);
        put("weld_length", weld.length);
        put("tail", weld.tail);
        for (key, asked) in [("all_around", weld.all_around), ("field", weld.field)] {
            if asked {
                item.insert(key.into(), json!(true));
            }
        }
        if let Some(contour) = weld.contour.filter(|c| !c.is_empty()) {
            if !["flush", "convex", "concave"].contains(&contour) {
                refuse!("contour is 'flush', 'convex' or 'concave'.");
            }
            item.insert("contour".into(), json!(contour));
        }
        if let Some(finish) = weld.finish_method.filter(|f| !f.is_empty()) {
            item.insert("finish_method".into(), json!(finish.to_uppercase().chars().take(2).collect::<String>()));
        }
        for (key, value) in [("groove_angle", weld.groove_angle), ("root_opening", weld.root_opening), ("method", weld.method)] {
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                item.insert(key.into(), json!(value));
            }
        }
        if let Some(count) = weld.count.filter(|c| *c != 0) {
            item.insert("count".into(), json!(count));
        }
        if !weld.more_lines.is_empty() {
            let said = |line: &Map, key: &str, usual: &str| line.get(key).map_or(usual.to_owned(), text);
            let mut lines = vec![];
            for line in &weld.more_lines {
                let Some(line) = line.as_object().filter(|l| WELDS.contains(&said(l, "weld", "fillet").as_str()) && sides.contains(&said(l, "side", "arrow").as_str())) else {
                    refuse!("more_lines is a list of further reference lines, each {{weld, side, size, length}}, in the order the welds are made.");
                };
                let kept = line.iter().filter(|(k, _)| ["weld", "side", "size", "length"].contains(&k.as_str()));
                lines.push(kept.map(|(k, v)| (k.clone(), json!(text(v)))).collect::<Map>());
            }
            item.insert("more_lines".into(), json!(lines));
        }
        if name == "examine" && weld.method.is_none_or(str::is_empty) {
            refuse!("An examination symbol needs the method letters, for example VT, PT, MT, RT or UT.");
        }
        if !weld.supplementary.is_empty() {
            if let Some(wrong) = weld.supplementary.iter().find(|x| !WELD_EXTRAS.contains(&x.as_str())) {
                refuse!("Unknown supplementary symbol {}. Use: {}.", quoted(wrong), WELD_EXTRAS.join(", "));
            }
            item.insert("supplementary".into(), json!(weld.supplementary));
        }
        self.add_item(&sheet, "w", item)
    }

    /// A numbered circle on a leader, for the parts list.
    pub fn add_balloon(&mut self, view_id: &str, target: &Value, number: &str, end: &str) -> Result<Map> {
        let number = number.trim();
        if number.is_empty() {
            refuse!("Give the item number to show in the balloon.");
        }
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let mut item = map! {"type": "balloon", "view": view_id, "target": self.parse_anchor(&view, target)?, "number": number};
        if end == "dot" {
            item.insert("end".into(), json!("dot"));
        }
        self.add_item(&sheet, "b", item)
    }
}

/// The point at the far end of a hole's axis.
pub(crate) fn far_end(hole: &Hole, along: Vec3) -> Vec3 {
    add(hole.entry, mul(along, hole.length))
}
