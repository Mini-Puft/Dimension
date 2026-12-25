//! Threads shown as threads.
//!
//! The model has a tapped hole at its drill size. Where a callout says it is tapped, every view that shows the hole gets
//! the usual simplified sign of a thread: at the major diameter dashed lines (ASME Y14.6) or thin lines with three
//! quarters of a circle (ISO 6410).

use dimension_geom::features::Hole;
use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::model::Model;
use dimension_geom::vec::{Vec3, add, dot, mul, norm, sub, unit};
use dimension_sheet::Map;
use dimension_sheet::drawing::Drawing;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::style::{Standard, Units};
use serde_json::from_value;

use super::Layout;
use crate::callout::{count_of, thread_size};
use crate::item::{group, kind, number, said, word};
use crate::view::ViewRT;

/// The tapped stretch of a hole in the model.
#[derive(Debug, Clone, Copy)]
pub struct Tapped {
    pub start: Vec3,
    pub end: Vec3,
    /// Drilled size.
    pub minor: f64,
    pub major: f64,
    /// The hole runs on beyond the thread.
    pub part_way: bool,
    /// A thread on a shaft, not in a hole.
    pub outside: bool,
}

impl Tapped {
    fn of(hole: &Hole, major: f64, tap: f64, depth: Option<f64>) -> Option<Tapped> {
        let way = unit(hole.direction);
        // A port: the wide mouth of a narrower drilling is what is tapped.
        let port = hole.cbore.as_ref().filter(|c| (c.diameter - tap).abs() <= 0.06 * tap + 0.1 && hole.diameter < tap - 0.3);
        let minor = port.map_or(hole.diameter, |c| c.diameter);
        if major < minor + 0.05 || major > 1.45 * minor + 0.3 {
            return None; // not the thread of this hole
        }
        let from = if port.is_some() { 0.0 } else { hole.cbore.as_ref().map_or(0.0, |c| c.depth) };
        let bottom = port.map_or_else(|| hole.depth.filter(|_| !hole.through).unwrap_or(hole.length), |c| c.depth);
        let to = depth.filter(|&d| d > 0.0).map_or(bottom, |d| (from + d).min(bottom));
        let at = |t: f64| add(hole.entry, mul(way, t));
        (to > from + 1e-6).then(|| Tapped { start: at(from), end: at(to), minor, major, part_way: to < bottom - 1e-6, outside: false })
    }
}

/// The hole of the model that an item was put on: by its place, for a section names the holes of the cut body anew.
fn hole_of<'a>(model: &'a Model, item: &Map) -> Option<&'a Hole> {
    let placed = || {
        let sig = group(item, "sig")?;
        let entry: Vec3 = from_value(sig.get("entry")?.clone()).ok()?;
        model.features.holes.iter().find(|h| norm(sub(h.entry, entry)) < 1e-3)
    };
    placed().or_else(|| model.features.hole(&word(item, "ref", "")))
}

/// Every tapped hole of the part that a callout on any sheet names.
pub(super) fn tapped_holes(drawing: &Drawing, model: &Model) -> Vec<Tapped> {
    let mut found: Vec<Tapped> = Vec::new();
    for item in drawing.sheets.iter().flat_map(|s| &s.items).filter(|i| kind(i) == "thread") {
        let Some((major, tap)) = said(item, "thread").as_deref().and_then(thread_size) else { continue };
        let Some(hole) = hole_of(model, item) else { continue };
        let depth = number(item, "thread_depth").ok().flatten();
        let count = count_of(item).ok().flatten().filter(|&n| n > 1);
        let pattern = hole.pattern.as_deref().filter(|_| count.is_some()).and_then(|p| model.features.pattern(p));
        let of_pattern: Vec<&Hole> = pattern.map_or(vec![hole], |p| p.holes.iter().filter_map(|h| model.features.hole(h)).collect());
        // Holes alike that differ in length are no pattern, but the callout counts them.
        let alike = |h: &&Hole| (h.diameter - hole.diameter).abs() < 1e-3 && dot(unit(h.direction), unit(hole.direction)).abs() > 1.0 - 1e-6;
        let holes: Vec<&Hole> = match count {
            Some(n) if of_pattern.len() as i64 != n => Some(model.features.holes.iter().filter(alike).collect::<Vec<_>>()).filter(|all| all.len() as i64 == n).unwrap_or(of_pattern),
            _ => of_pattern,
        };
        for tapped in holes.into_iter().filter_map(|h| Tapped::of(h, major, tap, depth)) {
            if !found.iter().any(|t| norm(sub(t.start, tapped.start)) < 1e-6) {
                found.push(tapped);
            }
        }
    }
    found
}

/// How a view shows a tapped hole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    /// A tapped hole seen as a circle.
    Round,
    /// A tapped hole laid open.
    Cut,
    /// A threaded shaft from the side.
    Side,
}

/// How the view shows the tapped hole in visible lines; None when it does not.
pub fn shows_thread(rt: &ViewRT, t: &Tapped) -> Option<Shows> {
    if rt.rec.kind == "isometric" || rt.is_slice() {
        return None;
    }
    let way = unit(sub(t.end, t.start));
    let along = dot(way, rt.camera.eye).abs();
    let (a, b) = (rt.geom.whole().project(t.start), rt.geom.whole().project(t.end));
    let r = if t.outside { t.major } else { t.minor } / 2.0;
    if t.outside && along < 1e-6 && !rt.shown_stretch(a, b).is_empty() && rt.draws_sides(a, b, r, false) {
        return Some(Shows::Side);
    } else if t.outside {
        return None;
    }
    if along > 1.0 - 1e-6 {
        rt.shown_hole_radius(a, r)?;
        // Its circle is drawn, not hidden behind the part.
        let near = |p: Pt| rt.lines().visible.iter().any(|line| line.windows(2).any(|w| g::point_seg_dist(p, w[0], w[1]) < 0.12));
        let seen = (0..12).filter(|k| near(rt.to_sheet(g::polar(a, r, f64::from(*k) * 30.0 + 7.0)))).count();
        return (seen >= 4).then_some(Shows::Round);
    }
    (along < 1e-6 && !rt.loops().is_empty() && !rt.shown_stretch(a, b).is_empty() && rt.draws_sides(a, b, r, false)).then_some(Shows::Cut)
}

/// The thread and its depth that a line of a note names, such as `M8x1.25 - 6H ↧ 16`: major diameter, tap drill, depth in
/// millimetres.
fn named(line: &str, per_unit: f64) -> Option<(f64, f64, Option<f64>)> {
    let (major, tap) = thread_size(line)?;
    let deep = line.split_once('↧').and_then(|(_, after)| after.split_whitespace().next()?.replace(',', ".").parse::<f64>().ok());
    Some((major, tap, deep.map(|d| d * per_unit)))
}

impl Layout {
    /// Threads that a note on a leader names, on the hole or the shaft that its arrow touches.
    pub(super) fn threads_in_notes(&self, model: &Model) -> Vec<Tapped> {
        let per_unit = if self.style().units == Units::Inch { 25.4 } else { 1.0 };
        let mut found = Vec::new();
        for item in self.sheet.items.iter().filter(|i| kind(i) == "leader_note") {
            let words = word(item, "text", "");
            let Some((major, tap, depth)) = words.lines().find_map(|line| named(line, per_unit)) else { continue };
            let Some(rt) = said(item, "view").and_then(|v| self.views.get(&v)) else { continue };
            let Ok(tip) = self.item_anchor(rt, item, "target", None) else { continue };
            let tip = rt.from_sheet(tip);
            // The arrow touches the feature: within its length, and as far from its axis as its radius (a hole: at most).
            let touches = |start: Vec3, end: Vec3, radius: f64, hole: bool| {
                let (a, b) = (rt.geom.whole().project(start), rt.geom.whole().project(end));
                let off = if g::dist(a, b) < 1e-6 { g::dist(tip, a) } else { g::point_seg_dist(tip, a, b) };
                if hole { off < radius + 0.5 } else { (off - radius).abs() < 0.2 }
            };
            let shaft = model.features.diameters.iter().find(|d| (d.diameter - major).abs() < 0.02 && touches(d.a0, d.a1, major / 2.0, false));
            if let Some(d) = shaft {
                let minor = major - 1.2268 * (major - tap);
                found.push(Tapped { start: d.a0, end: d.a1, minor, major, part_way: false, outside: true });
                continue;
            }
            let holes = model.features.holes.iter().filter(|h| touches(h.entry, add(h.entry, mul(h.direction, h.length)), h.diameter.max(major) / 2.0, true));
            found.extend(holes.filter_map(|h| Tapped::of(h, major, tap, depth)).next());
        }
        found
    }

    /// The threads that a view shows, all in one mark.
    pub(super) fn thread_marks(&self, rt: &ViewRT, _: f64) -> Option<Placed> {
        let iso = self.style().standard == Standard::Iso;
        let role = if iso { Role::Symbol } else { Role::HiddenThin };
        let mut mark = Placed::new(format!("{}.threads", rt.id), "thread_mark", Some(&rt.id));
        for t in &self.tapped {
            let Some(shows) = shows_thread(rt, t) else { continue };
            let (a, b) = (rt.geom.whole().project(t.start), rt.geom.whole().project(t.end));
            let major = t.major / 2.0;
            if shows == Shows::Round {
                let (from, to) = if iso { (100.0, 350.0) } else { (0.0, 360.0) };
                // (only as far as the view goes: a half view and a detail end somewhere)
                let ring = g::arc_points(rt.to_sheet(a), major * rt.scale, from, to, 6.0);
                let shown = |p: &Pt| rt.shows(rt.from_sheet(*p));
                mark.lines.extend(ring.chunk_by(|p, q| shown(p) == shown(q)).filter(|piece| piece.len() > 1 && shown(&piece[0])).map(|piece| (piece.to_vec(), role)));
                continue;
            }
            let side = g::perp(g::unit(g::sub(b, a)));
            if shows == Shows::Side {
                for r in [t.minor / 2.0, -t.minor / 2.0] {
                    let off = |p: Pt| g::add(p, g::mul(side, r));
                    mark.lines.extend(rt.shown_stretch(off(a), off(b)).into_iter().map(|(p, q)| (vec![rt.to_sheet(p), rt.to_sheet(q)], role)));
                }
                continue;
            }
            // Only where the cut face meets the hole: half of a half section shows none.
            let cut_at = |p: Pt| rt.loops().iter().any(|face| g::point_in_poly(p, &face[0]) && !face[1..].iter().any(|hole| g::point_in_poly(p, hole)));
            for sign in [1.0, -1.0] {
                let off = |p: Pt, r: f64| g::add(p, g::mul(side, sign * r));
                let beside = t.minor / 4.0 + major / 2.0;
                if ![0.3, 0.5, 0.7].iter().any(|&k| cut_at(off(g::lerp(a, b, k), beside))) {
                    continue;
                }
                for (p, q) in rt.shown_stretch(off(a, major), off(b, major)) {
                    mark.lines.push((vec![rt.to_sheet(p), rt.to_sheet(q)], role));
                }
                if t.part_way && rt.shows(b) {
                    mark.lines.push((vec![rt.to_sheet(off(b, major)), rt.to_sheet(off(b, t.minor / 2.0))], role));
                }
            }
        }
        Some(mark).filter(|m| !m.lines.is_empty())
    }
}
