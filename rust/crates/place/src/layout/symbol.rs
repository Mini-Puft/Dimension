//! Symbols that stand on their feature: datum triangles, surface texture symbols, free feature control frames.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::modulo;
use dimension_geom::project::EntKind;
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::textblock::{BlockAnchor, BlockStyle, RowKind, TextBlock};
use dimension_sheet::style::Standard;
use dimension_sheet::{Map, Result, Value};
use serde_json::json;

use super::apart::{Outline, outline_of, stands_on};
use super::conflicts::{SegCheck, on_part};
use super::fixed::number_or;
use super::leader::Round;
use super::leader_item::is_bore;
use super::surface::{EdgeFrame, round_of, sweep_of, turn_of};
use super::{Attempt, Layout, unresolved};
use crate::gdt::gdt_frame_lines;
use crate::item::{group, kind, number, said, word};
use crate::symbols::finish::{Shapes, carries_values, finish_shapes};
use crate::view::ViewRT;

/// How far past the outline an extension line is looked for.
const FARTHEST: f64 = 120.0;
const STEP: f64 = 0.6;

/// A place a datum symbol may stand.
struct Spot {
    at: EdgeFrame,
    /// The extension line it stands on, when it does not stand on the edge itself.
    line: Option<[Pt; 2]>,
    /// On the frame that hangs under a dimension.
    frame: bool,
    /// At lettering, where it touches no line: only when there is no better place.
    loose: bool,
}

impl Spot {
    fn on(point: Pt, along: Pt, normal: Pt) -> Spot {
        Spot { at: EdgeFrame { point, along, normal }, line: None, frame: false, loose: false }
    }
}

/// The two ends of an edge on the sheet, each with the direction that carries the edge on past it.
fn ways_out(rt: &ViewRT, target: &Map) -> Option<[(Pt, Pt); 2]> {
    let ent = target.get("ref").and_then(Value::as_str).and_then(|id| rt.entity(id)).filter(|e| e.kind == EntKind::Line)?;
    let (a, b) = (rt.to_sheet(ent.p0), rt.to_sheet(ent.p1));
    if g::dist(a, b) < 1e-6 {
        return None;
    }
    let along = g::unit(g::sub(b, a));
    Some([(b, along), (a, g::mul(along, -1.0))])
}

/// How far on from `end` the part goes; None when it does not end within reach.
fn leaves_part(end: Pt, way: Pt, solid: impl Fn(Pt) -> bool) -> Option<f64> {
    let mut t = 0.0;
    while t < FARTHEST && solid(g::add(end, g::mul(way, t + STEP))) {
        t += STEP;
    }
    (t < FARTHEST).then_some(t)
}

/// A symbol reads from the bottom of the sheet or, on a vertical surface, turned to read from the right (ASME Y14.36
/// para. 4.5); one that carries values is not set at a slant.
fn reads(rot: f64, expanded: bool) -> bool {
    (-1.0..=91.0).contains(&rot) && !(expanded && 1.0 < rot.abs() && rot.abs() < 89.0)
}

impl Layout {
    pub(super) fn place_symbol(&self, item: &Map) -> Attempt<Placed> {
        let h = self.pen.height(item)?;
        match kind(item) {
            "gdt" => {
                let block = self.pen.block(&gdt_frame_lines(item), h, BlockStyle::default());
                let mut placed = Placed::new(item_id(item), "gdt", item.get("view").and_then(Value::as_str));
                placed.texts.push(block.place(sheet_place(item)?, BlockAnchor::BottomLeft, 0.0));
                Ok(placed)
            }
            "datum" => self.place_datum(item, h),
            _ => self.place_finish(item, h),
        }
    }

    // ------------------------------------------------------------------ datums
    pub(super) fn place_datum(&self, item: &Map, h: f64) -> Attempt<Placed> {
        let own = item_id(item);
        let letter = datum_letter(self.pen.boxed_line(word(item, "letter", "A"), h));
        let half = letter.width / 2.0;
        let (rt, view, spots) = if let Some(host) = said(item, "on") {
            let host = self.find(&host).filter(|host| host.arrows.len() >= 2 || !host.texts.is_empty());
            let Some(host) = host else { return unresolved(format!("dimension {} is not drawn, so the datum cannot attach to it", word(item, "on", ""))) };
            (self.view_named(host.view.as_deref()), host.view.clone(), self.spots_on(host))
        } else {
            let rt = self.view_of(item)?;
            let mut spots = self.spots_on_edge(rt, item)?;
            spots.extend(self.spots_on_same_cylinder(rt, item));
            (Some(rt), Some(rt.id.clone()), spots)
        };
        let stems = match number(item, "length")? {
            Some(length) => vec![length],
            None => vec![6.0, 4.0, 2.5, 10.0, 15.0, 22.0],
        };
        let mut best: Option<(f64, Placed)> = None;
        for spot in &spots {
            let EdgeFrame { point: p, along: d, normal: n } = spot.at;
            for &stem in &stems {
                let mut placed = Placed::new(own, "datum", view.as_deref());
                let apex = g::add(p, g::mul(n, h));
                let foot = h * 1.15 / 2.0;
                placed.fills.push(vec![g::add(p, g::mul(d, foot)), g::add(p, g::mul(d, -foot)), apex]);
                let slanting = n[0].abs() > 1e-6 && n[1].abs() > 1e-6;
                let extent = if slanting { half * (n[0].abs() + n[1].abs()) } else { half };
                let center = g::add(apex, g::mul(n, stem + extent));
                let end = g::add(apex, g::mul(n, stem));
                placed.lines.push((vec![apex, end], Role::Leader));
                placed.texts.push(letter.clone().place(center, BlockAnchor::Center, 0.0));
                placed.lines.extend(spot.line.map(|line| (line.to_vec(), Role::Ext)));
                let text = &placed.texts[0];
                let mut bad = (self.text_conflicts(text, own, view.as_deref()).len() + self.seg_conflicts(apex, end, own, SegCheck::all(0.2))) as f64;
                bad += 2.0 * self.cramped(&self.too_near(&placed));
                let triangle = &placed.fills[0];
                bad += self.symbols_met(triangle, own) as f64;
                bad += 2.0 * f64::from(u8::from(self.runs_along_part(apex, end)));
                // Under a frame the triangle may meet the dimension line that runs below it.
                let on_line = spot.frame && self.ann.poly_hits(&g::shrunk(triangle, 0.7)).iter().any(|s| *s.tag.item != *own && s.tag.role == Role::Dim);
                bad += 2.0 * f64::from(u8::from(on_line));
                bad += self.ann.crossings(apex, end, 0.0).iter().filter(|c| c.seg.tag.role == Role::Phantom).count().min(1) as f64; // the circle of a detail
                if spot.loose {
                    bad += 2.5; // it would touch no line
                }
                if spot.line.is_some() {
                    bad += 0.25; // directly on the edge is preferred where it is clear
                }
                if rt.is_some_and(|rt| text.polygon(0.3).into_iter().chain([center, apex]).any(|q| rt.on_material(q))) {
                    bad += 5.0; // the letter box would sit on the part
                }
                if best.as_ref().is_none_or(|(least, _)| bad < *least) {
                    best = Some((bad, placed));
                }
                if bad == 0.0 {
                    break;
                }
            }
            if best.as_ref().is_some_and(|(least, _)| *least == 0.0) {
                break;
            }
        }
        best.map_or_else(|| unresolved("there is no place for it"), |(_, placed)| Ok(placed))
    }

    /// What a triangle on an edge would stand on: the circle of a detail, a leader, or the arrow of one.
    fn symbols_met(&self, triangle: &[Pt], own: &str) -> usize {
        const CLEAR: f64 = 1.5;
        let line = |s: &&g::Seg<super::AnnTag>| *s.tag.item != *own && matches!(s.tag.role, Role::Phantom | Role::Leader | Role::Center | Role::CenterSolid) && !stands_on(triangle, s.a, s.b);
        let leaders = self.placed.iter().filter(|p| p.id != own && p.lines.first().is_some_and(|(_, role)| *role == Role::Leader));
        usize::from(self.ann.poly_hits(triangle).iter().any(line)) + leaders.filter(|p| p.arrows.iter().any(|(tip, _)| g::poly_dist(*tip, triangle) < CLEAR)).count()
    }

    /// Where a datum symbol may hang from a dimension or a callout.
    fn spots_on(&self, host: &Placed) -> Vec<Spot> {
        const DOWN: Pt = [0.0, -1.0];
        const LEVEL: Pt = [1.0, 0.0];
        const UP: Pt = [0.0, 1.0];
        let mut spots = Vec::new();
        if let [first, second, ..] = host.arrows[..] {
            let line = g::unit(g::sub(second.0, first.0));
            let mut ends = [(second, g::mul(line, 1.0)), (first, g::mul(line, -1.0))];
            // The end the value does not stand at first.
            if let Some(text) = host.texts.first().map(|t| t.center()) {
                ends.sort_by(|a, b| g::dist(b.0.0, text).total_cmp(&g::dist(a.0.0, text)));
            }
            for ((tip, way), n) in ends {
                // Where the arrow comes from outside, the triangle would lie on top of it.
                let taken = g::dot(way, n) < 0.0;
                spots.push(Spot { loose: taken, ..Spot::on(tip, g::perp(n), n) });
            }
            // A feature control frame hangs under this dimension: the datum symbol may hang from the frame (ASME Y14.5
            // 6.3.2.1), which is where it goes when the ends of the dimension line are taken.
            for text in host.texts.iter().filter(|t| t.rotation.abs() < 1e-6) {
                if let Some(row) = text.block.rows.last()
                    && let RowKind::Frame { frame_width, .. } = &row.kind
                {
                    let half = (row.top + row.bottom) / 2.0;
                    for (at, along, out) in [([row.x + frame_width / 2.0, row.bottom - 0.1], LEVEL, DOWN), ([row.x + frame_width + 0.1, half], UP, LEVEL), ([row.x - 0.1, half], UP, [-1.0, 0.0])] {
                        spots.push(Spot { frame: true, ..Spot::on(text.at(at), along, out) });
                    }
                }
            }
            return spots;
        }
        // A hole, thread or diameter callout on a leader. With a tolerance frame the symbol hangs from the frame.
        let mut framed = false;
        for text in host.texts.iter().filter(|t| t.rotation.abs() < 1e-6) {
            if let Some(row) = text.block.rows.last()
                && let RowKind::Frame { frame_width, .. } = &row.kind
            {
                framed = true;
                let half = (row.top + row.bottom) / 2.0;
                spots.extend([0.5, 0.25, 0.75, 0.12, 0.88].map(|f| Spot::on(text.at([row.x + frame_width * f, row.bottom - 0.1]), LEVEL, DOWN)));
                spots.push(Spot::on(text.at([row.x - 0.1, half]), UP, [-1.0, 0.0]));
                spots.push(Spot::on(text.at([row.x + frame_width + 0.1, half]), UP, LEVEL));
            }
        }
        // Without one it stands on the shoulder of the leader, on the side the leader does not come from.
        if let Some((line, _)) = host.lines.first().filter(|(line, role)| !framed && *role == Role::Leader && line.len() >= 3) {
            let [before, elbow, end] = [line[line.len() - 3], line[line.len() - 2], line[line.len() - 1]];
            if (elbow[1] - end[1]).abs() < 0.05 {
                let away = if before[1] < elbow[1] { UP } else { DOWN };
                spots.push(Spot::on(g::lerp(elbow, end, 0.45), LEVEL, away));
                spots.push(Spot::on(g::lerp(elbow, end, 0.45), LEVEL, g::mul(away, -1.0)));
            }
        }
        // Or under the lettering (or on top of it), which makes the axis of that feature the datum. (Under the lettering, not
        // under the leader: the leader runs back over the part to its hole.)
        let corners: Vec<Pt> = host.texts.iter().flat_map(|t| t.polygon(0.0)).collect();
        let b = g::box_of(&corners);
        let frames = self.placed.iter().filter(|p| p.id != host.id && p.kind == "gdt").filter_map(Placed::bounds);
        let under = frames.filter(|f| f[0] < b[2] && f[2] > b[0] && f[3] <= b[1] + 1.0 && f[3] > b[1] - 30.0);
        let low = under.map(|f| f[1]).fold(b[1], f64::min);
        let first = g::box_of(&host.texts[0].lettering());
        // The middle first, then along the lettering to where there is room.
        let along = [0.5, 0.25, 0.75, 0.1, 0.9].map(|f| first[0] + (first[2] - first[0]) * f);
        spots.extend(along.map(|at| Spot { loose: true, ..Spot::on([at, low - 0.4], LEVEL, DOWN) }));
        spots.extend(along.map(|at| Spot { loose: true, ..Spot::on([at, first[3] + 0.4], LEVEL, UP) }));
        spots
    }

    /// A datum on a cylinder seen from the side may as well stand on the other outline of it, or hang from the callout of
    /// its diameter (ASME Y14.5 6.3.2.1): both name the same feature.
    fn spots_on_same_cylinder(&self, rt: &ViewRT, item: &Map) -> Vec<Spot> {
        let Some(target) = group(item, "target") else { return vec![] };
        let named = word(target, "ref", "");
        let Some((face, side)) = named.rsplit_once('.').filter(|(_, side)| ["s1", "s2"].contains(side)) else { return vec![] };
        let mut other = target.clone();
        other.insert("ref".into(), format!("{face}.{}", if side == "s1" { "s2" } else { "s1" }).into());
        let mut spots: Vec<Spot> = vec![];
        if rt.entity(&word(&other, "ref", "")).is_some() {
            for f in [None, Some(0.25), Some(0.75), Some(0.12), Some(0.88)] {
                spots.extend(self.edge_frame(rt, &other, f).ok().map(|at| Spot { at, line: None, frame: false, loose: false }));
            }
        }
        if self.style().standard != Standard::Iso {
            let sized = |i: &&Map| kind(i) == "diameter" && word(i, "view", "") == rt.id && group(i, "target").is_some_and(|t| word(t, "ref", "").rsplit_once('.').is_some_and(|(f, _)| f == face));
            spots.extend(self.sheet.items.iter().filter(sized).filter_map(|i| self.find(item_id(i))).flat_map(|host| self.spots_on(host)));
        }
        spots
    }

    fn spots_on_edge(&self, rt: &ViewRT, item: &Map) -> Attempt<Vec<Spot>> {
        let Some(target) = group(item, "target") else { return unresolved("an anchor is missing") };
        let mut spots = Vec::new();
        for f in [None, Some(0.25), Some(0.75), Some(0.12), Some(0.88), Some(0.4), Some(0.6), Some(0.32), Some(0.68), Some(0.18), Some(0.82), Some(0.06), Some(0.94)] {
            spots.push(Spot { at: self.edge_frame(rt, target, f)?, line: None, frame: false, loose: false });
        }
        // An edge inside the outline (a shoulder, a face seen on edge): the symbol stands on an extension line carried out
        // past the part, as ASME Y14.5 6.3.2.1 shows.
        for (end, way) in ways_out(rt, target).into_iter().flatten() {
            // (the Python version asks about the point in view mm where one in sheet mm belongs; kept, so that the symbols
            // stand where they stand)
            let Some(t) = leaves_part(end, way, |q| rt.on_material(rt.from_sheet(q))) else { continue };
            let foot = g::add(end, g::mul(way, t + 6.0));
            let line = [g::add(end, g::mul(way, t + self.style().ext_gap)), g::add(foot, g::mul(way, 3.0))];
            for normal in [g::perp(way), g::mul(g::perp(way), -1.0)] {
                spots.push(Spot { at: EdgeFrame { point: foot, along: way, normal }, line: Some(line), frame: false, loose: false });
            }
        }
        Ok(spots)
    }

    // ------------------------------------------------------------------ surface texture
    fn place_finish(&self, item: &Map, h: f64) -> Attempt<Placed> {
        let own = item_id(item);
        let Some(target) = group(item, "target").filter(|t| !t.is_empty()) else {
            // A symbol standing free on the sheet, for a general note such as "UOS ALL SURFACES" (ASME Y14.36 Figure 4-4).
            let mut placed = Placed::new(own, "finish", item.get("view").and_then(Value::as_str));
            finish_shapes(item, h, sheet_place(item)?, 0.0, &self.pen).add_to(&mut placed);
            return Ok(placed);
        };
        let rt = self.view_of(item)?;
        let expanded = carries_values(item);
        let mut best: Option<(usize, Placed)> = None;
        let upright = self.upright_places(rt, target)?.into_iter().map(Some);
        let usual = [None, Some(0.3), Some(0.7), Some(0.15), Some(0.85), Some(0.4), Some(0.6), Some(0.22), Some(0.78), Some(0.07), Some(0.93)];
        let between = [0.53, 0.47, 0.57, 0.43, 0.65, 0.35, 0.63, 0.37, 0.74, 0.26, 0.82, 0.18, 0.89, 0.11].map(Some);
        for f in upright.chain(usual).chain(between) {
            let EdgeFrame { point: p, normal: n, .. } = self.edge_frame(rt, target, f)?;
            let rot = turn_of(n);
            if !reads(rot, expanded) {
                // ASME Y14.36 para. 4.5: a symbol carrying values reads from the bottom of the sheet or, on a vertical surface,
                // is turned to read from the right; only the bare symbol may stand at a slant. Facing down or to the right it
                // would read upside down, so it goes on a leader.
                return self.finish_elsewhere(item, rt, h, expanded);
            }
            let shapes = finish_shapes(item, h, p, rot, &self.pen);
            if expanded && rot.abs() > 1.0 && shapes.texts.iter().any(|t| on_part(rt, t, 0.3)) {
                // Turned to read from the right it would be lettered on the part (the face looks into the material of a
                // section, or the wall is too close to the next one): on a leader.
                return self.finish_elsewhere(item, rt, h, expanded);
            }
            let bad = self.finish_conflicts(&shapes, own, rt) + shapes.segments().filter(|&(a, b)| self.lies_on_another_edge(a, b, p)).count();
            if best.as_ref().is_none_or(|(least, _)| bad < *least) {
                let mut placed = Placed::new(own, "finish", Some(&rt.id));
                shapes.add_to(&mut placed);
                best = Some((bad, placed));
            }
            if bad == 0 {
                break;
            }
        }
        let Some((bad, placed)) = best else { return unresolved("there is no place for it") };
        if bad > 0
            // No clean place on the surface itself: on its line carried out past the outline, where that is clear.
            && let Some((worse, standing)) = self.finish_on_extension(item, rt, h, expanded)
            && worse < bad
        {
            return Ok(standing);
        }
        Ok(placed)
    }

    /// Off the surface itself: on the extension line of its size, or else on a leader.
    fn finish_elsewhere(&self, item: &Map, rt: &ViewRT, h: f64, expanded: bool) -> Attempt<Placed> {
        if let Some(standing) = self.finish_on_size_extension(item, rt, h, expanded) {
            return Ok(standing);
        }
        let mut on_leader = item.clone();
        on_leader.insert("leader".into(), true.into());
        self.place_leader_item(&on_leader)
    }

    /// The centre line of another item that a texture symbol of these strokes stands on, or so near that it seems to.
    pub fn on_centre_line(&self, strokes: &[(Pt, Pt)], own: &str) -> Option<Pt> {
        const BESIDE: f64 = 0.6;
        let [x0, y0, x1, y1] = g::box_of(&outline_of(strokes)?);
        let about = [[x0 - BESIDE, y0], [x1 + BESIDE, y0], [x1 + BESIDE, y1], [x0 - BESIDE, y1]];
        let center = |s: &&g::Seg<super::AnnTag>| *s.tag.item != *own && matches!(s.tag.role, Role::Center | Role::CenterSolid);
        self.ann.poly_hits(&about).into_iter().find(center).map(|s| g::lerp(s.a, s.b, 0.5))
    }

    /// What its lettering and its lines run into: ten for each trouble with the lettering, one for each line crossed.
    fn finish_conflicts(&self, shapes: &Shapes, own: &str, rt: &ViewRT) -> usize {
        let (met, near) = self.finish_troubles(shapes, own, rt);
        met + near
    }

    /// The same, apart from what only stands too near.
    fn finish_troubles(&self, shapes: &Shapes, own: &str, rt: &ViewRT) -> (usize, usize) {
        let texts: usize = shapes.texts.iter().map(|t| self.text_conflicts(t, own, Some(&rt.id)).len()).sum();
        let lines: usize = shapes.segments().map(|(a, b)| self.seg_conflicts(a, b, own, SegCheck::all(0.3))).sum();
        let outlines: Vec<Outline> = shapes.texts.iter().map(|t| t.polygon(0.0)).chain(outline_of(&shapes.segments().collect::<Vec<_>>())).collect();
        let centres = usize::from(self.on_centre_line(&shapes.segments().collect::<Vec<_>>(), own).is_some());
        (10 * texts + lines + centres, self.near_parts(own, "finish", &outlines, &[], &[]).len())
    }

    /// Does this line of a symbol lie on or beside another edge (the bar along the side of a keyway)? Points of it away from
    /// the surface it stands on, at `foot`, are looked at with a little room round them.
    fn lies_on_another_edge(&self, a: Pt, b: Pt, foot: Pt) -> bool {
        const ROOM: f64 = 0.5;
        let run = g::dist(a, b);
        (0..(run / 1.5) as i64 + 2).any(|k| {
            let q = g::lerp(a, b, (k as f64 * 1.5 / run.max(1e-6)).min(1.0));
            g::dist(q, foot) > 2.5 && !self.part.poly_hits(&g::box_poly([q[0] - ROOM, q[1] - ROOM, q[0] + ROOM, q[1] + ROOM])).is_empty()
        })
    }

    /// A texture symbol the program had to put on a leader (its face looks down or to the right) and for which no clean leader
    /// was found, even after the callouts near it made room: the leader comes to the surface through the part, or the symbol
    /// stands on the part. It is not left so: the symbol stands on an extension line of the surface instead, carried out past
    /// the outline (ASME Y14.36 para. 4.5), where that is clear.
    pub(super) fn finish_off_the_part(&mut self, item: &Map) -> Result<()> {
        let Some(mine) = self.find(item_id(item)).filter(|p| p.info.contains_key("tip")) else { return Ok(()) };
        let (Some(rt), Some((run, _))) = (self.view_named(mine.view.as_deref()), mine.lines.first()) else { return Ok(()) };
        let inside = matches!(run[..], [a, b, ..] if g::dist(a, b) > 1e-6 && rt.on_material(g::add(a, g::mul(g::unit(g::sub(b, a)), 0.8))));
        if !inside && !mine.texts.iter().any(|t| on_part(rt, t, 0.3)) {
            return Ok(());
        }
        if let Some((_, standing)) = self.finish_on_extension(item, rt, self.pen.height(item)?, carries_values(item)) {
            self.unregister(item_id(item));
            self.register(standing);
        }
        Ok(())
    }

    /// The texture symbol of a face seen as an edge, standing on that edge carried out past the outline as an extension line.
    /// None when the target is no straight edge or it meets something in every such place; how many things stand too near it
    /// comes with it.
    fn finish_on_extension(&self, item: &Map, rt: &ViewRT, h: f64, expanded: bool) -> Option<(usize, Placed)> {
        let own = item_id(item);
        let mut best: Option<(usize, Placed)> = None;
        for (end, way) in ways_out(rt, group(item, "target")?)? {
            let Some(t) = leaves_part(end, way, |q| rt.on_material(q)) else { continue };
            let start = g::add(end, g::mul(way, t + self.style().ext_gap));
            for normal in [g::perp(way), g::mul(g::perp(way), -1.0)] {
                let rot = turn_of(normal);
                if !reads(rot, expanded) {
                    continue;
                }
                for clear in [6.0, 10.0, 14.0, 18.0, 24.0, 30.0, 36.0, 42.0] {
                    let foot = g::add(end, g::mul(way, t + clear));
                    let reach = g::add(foot, g::mul(way, 3.0));
                    if !(self.in_sheet(foot, 1.0) && self.in_sheet(reach, 1.0)) {
                        continue;
                    }
                    let shapes = finish_shapes(item, h, foot, rot, &self.pen);
                    let astray = shapes.points(0.3).any(|q| rt.on_material(q) || !self.in_sheet(q, 1.0));
                    let (met, near) = self.finish_troubles(&shapes, own, rt);
                    if astray || met > 0 || best.as_ref().is_some_and(|b| b.0 <= near) || self.seg_conflicts(start, reach, own, SegCheck::all(0.05)) > 0 {
                        continue;
                    }
                    let mut placed = Placed::new(own, "finish", Some(&rt.id));
                    shapes.add_to(&mut placed);
                    placed.lines.push((vec![start, reach], Role::Ext));
                    placed.info.insert("on_extension_line".into(), json!(true));
                    if near == 0 {
                        return Some((0, placed));
                    }
                    best = Some((near, placed));
                }
            }
        }
        best
    }

    /// The texture symbol of a round surface seen as a circle (a bore, a boss) that cannot stand on the circle itself: when the
    /// view carries a dimension of that surface whose extension line is the surface carried out (a diameter given between two
    /// extension lines), the symbol stands on that extension line, outside the part, pointing at it from the open side (ASME
    /// Y14.36 para. 4.5 (b)). None when there is no such line or no clear place on it.
    fn finish_on_size_extension(&self, item: &Map, rt: &ViewRT, h: f64, expanded: bool) -> Option<Placed> {
        let _ = expanded; // such a line is level or upright: the symbol reads either way
        let ent = rt.entity(group(item, "target")?.get("ref")?.as_str()?)?;
        let (center, radius) = round_of(&ent)?;
        let own = item_id(item);
        let (c, r) = (rt.to_sheet(center), radius * rt.scale);
        let bore = is_bore(rt, &ent, &Round { center: c, r, a0: 0.0, a1: 0.0, full: true, inside: false, open_inside: false });
        let sizes = self.placed.iter().filter(|p| p.view.as_deref() == Some(&rt.id) && p.id != own && matches!(p.kind.as_str(), "linear" | "diameter"));
        for other in sizes {
            // The dimension line meets the extension lines here.
            let ends: Vec<Pt> = other.lines.iter().filter(|(_, role)| *role == Role::Dim).flat_map(|(line, _)| [line[0], line[line.len() - 1]]).collect();
            for (a, b, _) in other.segments(Some(&[Role::Ext])).filter(|(a, b, _)| g::dist(*a, *b) >= 8.0) {
                let d = g::unit(g::sub(b, a));
                if d[0].abs().min(d[1].abs()) > 1e-3 {
                    continue;
                }
                // Where the line touches the circle (or would, carried back).
                let touch = g::add(a, g::mul(d, g::dot(g::sub(c, a), d)));
                if (g::dist(touch, c) - r).abs() > 0.06 {
                    continue;
                }
                let toward = g::unit(g::sub(c, touch));
                let rot = turn_of(if bore { toward } else { g::mul(toward, -1.0) }); // away from the material
                if !(rot.abs() < 1.0 || (rot - 90.0).abs() < 1.0) {
                    continue; // it would read upside down or from the left
                }
                let run = g::dist(a, b);
                let feet = (0..=(run / 1.5) as i64).map(|k| g::add(a, g::mul(d, run.min(1.5 * k as f64))));
                let clear = |foot: Pt| {
                    // Clear of the arrowhead, and of a datum triangle that may stand there.
                    if ends.iter().any(|&q| g::dist(foot, q) < 4.5) || rt.on_material(foot) {
                        return None;
                    }
                    let shapes = finish_shapes(item, h, foot, rot, &self.pen);
                    let mut points = shapes.points(0.5).chain(shapes.texts.iter().map(|t| t.center()));
                    let astray = points.any(|q| rt.on_material(q) || !self.in_sheet(q, 1.0));
                    drop(points);
                    (!astray && self.finish_conflicts(&shapes, own, rt) == 0).then_some(shapes)
                };
                let mut places: Vec<Shapes> = feet.filter_map(clear).collect();
                if places.is_empty() {
                    continue;
                }
                let mut placed = Placed::new(own, "finish", Some(&rt.id));
                places.swap_remove(places.len() / 2).add_to(&mut placed); // the middle of the clear stretch
                placed.info.insert("on_extension_line".into(), json!(true));
                placed.info.insert("extension_of".into(), json!(other.id));
                return Some(placed);
            }
        }
        None
    }

    /// On a round surface seen as a circle or an arc: the places (fractions along it) where a texture symbol stands upright on
    /// it, to be read from the bottom of the sheet, or turned to be read from the right (ASME Y14.36 para. 4.5). They are tried
    /// before any other place, so a symbol that carries values stands on a bore or a boss where it can be read instead of going
    /// to a leader. None on a straight edge.
    fn upright_places(&self, rt: &ViewRT, target: &Map) -> Attempt<Vec<f64>> {
        let ent = target.get("ref").and_then(Value::as_str).and_then(|id| rt.entity(id));
        let Some(ent) = ent.filter(|e| round_of(e).is_some()) else { return Ok(Vec::new()) };
        let arc = ent.kind == EntKind::Arc;
        let (start, sweep) = if arc { (ent.a0, sweep_of(ent.a0, ent.a1)) } else { (0.0, 360.0) };
        let mut out = Vec::new();
        for want in [0.0, 90.0] {
            // The normal away from the material is the radius there, or its opposite.
            for theta in [want + 90.0, want + 270.0] {
                let f = modulo(theta - rt.rotation - start, 360.0) / sweep;
                if arc && !(0.02..=0.98).contains(&f) {
                    continue;
                }
                let n = self.edge_frame(rt, target, Some(f))?.normal;
                if (turn_of(n) - want).abs() < 0.5 {
                    out.push(f);
                }
            }
        }
        Ok(out)
    }
}

/// Where the item stands on the sheet.
fn sheet_place(item: &Map) -> Result<Pt> {
    Ok([number_or(item, "x", 30.0)?, number_or(item, "y", 30.0)?])
}

/// The letter in a square box, in the middle of it.
fn datum_letter(mut letter: TextBlock) -> TextBlock {
    let half = letter.width.max(letter.height) / 2.0;
    letter.width = 2.0 * half;
    letter.height = 2.0 * half;
    let row = &mut std::sync::Arc::make_mut(&mut letter.rows)[0];
    row.x = (2.0 * half - row.width) / 2.0;
    row.mid = half;
    letter
}
