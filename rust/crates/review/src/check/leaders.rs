//! The shape of leaders: slope, shoulder, aim, and what they cross.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::project::EntKind;
use dimension_place::ViewRT;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::drawing::item_id;
use dimension_sheet::style::Standard;
use dimension_sheet::value::{float, quoted, truthy};
use serde_json::Value;

use super::{SheetCheck, cut_ahead, first_line, into_material, is_on_leader, on_cut_face, leader_of, move_it};
use crate::Finding;

/// An arrow this near to a line touches it.
const TOUCH: f64 = 0.35;

/// The arc a radius or diameter leader points at.
struct Arc {
    center: Pt,
    radius: f64,
    from: f64,
    to: f64,
    full: bool,
}

impl Arc {
    fn of(placed: &Placed) -> Option<Arc> {
        let number = |v: Option<&Value>| v.and_then(|v| float(v).ok()).unwrap_or(0.0);
        let center = placed.info.get("center")?;
        let sweep = placed.info.get("sweep");
        let part = |n: usize| sweep.and_then(|s| s.get(n));
        Some(Arc {
            center: [number(center.get(0)), number(center.get(1))],
            radius: number(placed.info.get("radius")),
            from: number(part(0)),
            to: number(part(1)),
            full: part(2).is_none_or(truthy),
        })
    }
}

impl SheetCheck<'_> {
    pub(super) fn leaders(&mut self) {
        for placed in self.layout.placed.iter().filter(|p| is_on_leader(&p.kind)) {
            match leader_of(placed).map(Vec::as_slice) {
                Some(line @ [_, _, _, ..]) => self.leader(placed, line),
                Some(_) => {
                    let message = format!("The leader of {} has no shoulder.", placed.id);
                    self.found.push(Finding::error("LEADER_NO_SHOULDER", message).on(placed).fix(move_it(placed)));
                }
                None => {}
            }
        }
    }

    /// An arrow touches what it points at, and there is a line to see behind it.
    fn landing(&mut self, placed: &Placed, tip: Pt, run: f64) {
        let id = &placed.id;
        if placed.arrows.is_empty() {
            return; // a dot on a surface, a datum triangle
        }
        let least = self.drawing.style.arrow_len + 2.0;
        if run < least {
            let message = format!("The leader of {id} is {run:.1} mm long, nearly all of it arrowhead; at least {least:.1} mm are needed.");
            self.found.push(Finding::error("LEADER_SHORT", message).on(placed).fix(move_it(placed)).at(tip));
        }
        let about = g::box_grow([tip[0], tip[1], tip[0], tip[1]], TOUCH);
        let part = self.layout.part.near_box(about).into_iter().any(|s| g::point_seg_dist(tip, s.a, s.b) < TOUCH);
        let drawn = || self.layout.ann.near_box(about).into_iter().any(|s| *s.tag.item != **id && g::point_seg_dist(tip, s.a, s.b) < TOUCH);
        // A circle round the tips or the roots of teeth is drawn with its own diameter.
        let own = || placed.segments(Some(&[Role::Phantom])).any(|(a, b, _)| g::point_seg_dist(tip, a, b) < TOUCH);
        if !part && !drawn() && !own() {
            let message = format!("The arrow of {id} ({}) points at nothing: no line is where it ends.", first_line(placed));
            let fix = format!("edit_item('{id}', changes={{'target': <an edge or hole id>}}), or for a surface edit_item('{id}', changes={{'end': 'dot'}})");
            self.found.push(Finding::error("ARROW_ON_NOTHING", message).on(placed).fix(fix).at(tip));
        }
    }

    /// The fewest part lines a leader to this feature has to cross, whatever way it comes: a hole in the middle of a stepped
    /// shaft lies inside many circles.
    fn fewest(&self, placed: &Placed, tip: Pt, arc: Option<&Arc>) -> usize {
        let Some(rt) = self.view_of(placed) else { return 0 };
        let b = rt.bbox();
        let far = g::dist([b[0], b[1]], [b[2], b[3]]);
        let ways = (0..36).map(|n| f64::from(n) * 10.0).filter(|a| arc.is_none_or(|c| c.full || g::angle_in_sweep(*a, c.from, c.to, 0.0)));
        let crossed = ways.map(|angle| {
            let from = arc.map_or(tip, |c| g::polar(c.center, c.radius, angle));
            self.layout.part.crossings(from, g::polar(from, far, angle), 0.35).iter().filter(|c| !c.seg.tag.hidden).count()
        });
        crossed.min().unwrap_or(0)
    }

    /// How far the leader runs over the part, when it could come through the open all the way: None when that is nothing to
    /// speak of.
    fn over_the_part(&self, placed: &Placed, tip: Pt, elbow: Pt) -> Option<f64> {
        const LITTLE: f64 = 5.0;
        let rt = self.view_of(placed)?;
        let over = rt.length_over(tip, elbow);
        let b = rt.bbox();
        let far = g::dist([b[0], b[1]], [b[2], b[3]]);
        // (the open side is wide: three ways next to each other)
        let open = |angle: f64| rt.length_over(g::polar(tip, 0.4, angle), g::polar(tip, far, angle)) < 1.5;
        let free = || (0..36).any(|n| [-10.0, 0.0, 10.0].iter().all(|by| open(f64::from(n) * 10.0 + by)));
        (over > LITTLE && free()).then_some(over)
    }

    fn leader(&mut self, placed: &Placed, line: &[Pt]) {
        let id = &placed.id;
        // A leader may jog (a foreshortened radius): the shoulder is always its last piece.
        let [.., before, elbow, end] = *line else { return };
        let tip = line[0];
        let run = g::sub(line[1], tip);
        let runs = g::length(run) > 1e-9;
        let slope = if runs { run[1].abs().atan2(run[0].abs()).to_degrees() } else { 90.0 };
        let arc = Arc::of(placed);
        self.landing(placed, tip, g::length(run));

        let fewest = self.fewest(placed, tip, arc.as_ref());
        let mut say = |finding: Finding, at: Pt| self.found.push(finding.on(placed).fix(move_it(placed)).at(at));
        if (end[1] - elbow[1]).abs() > 0.05 || (end[0] - elbow[0]).abs() < 1.5 {
            say(Finding::error("LEADER_NO_SHOULDER", format!("The leader of {id} does not end in a horizontal shoulder.")), elbow);
        }
        if slope < 14.9 {
            say(Finding::error("LEADER_FLAT", format!("The leader of {id} is only {slope:.0}° from horizontal. Leaders should run at 30° to 60°.")), elbow);
        } else if slope > 80.1 && arc.as_ref().is_none_or(|arc| arc.full) {
            say(Finding::warning("LEADER_FLAT", format!("The leader of {id} is nearly vertical ({slope:.0}°). Leaders should run at 30° to 60°.")), elbow);
        }
        if arc.is_none() && !placed.arrows.is_empty() && runs && self.layout.runs_along_its_line(tip, line[1]) {
            say(Finding::error("LEADER_ALONG_LINE", format!("The leader of {id} runs along the line it points at, so the two read as one. It meets the line at a clear angle.")), tip);
        }
        if ["gdt", "finish"].contains(&placed.kind.as_str()) && !placed.arrows.is_empty() && self.layout.at_a_corner(tip) {
            say(Finding::error("ARROW_AT_CORNER", format!("The arrow of {id} ends in a corner of the outline, so it does not say which of the two faces is meant. It points at the middle part of its edge.")), tip);
        }
        if g::dot(g::unit(g::sub(before, elbow)), g::unit(g::sub(end, elbow))) > 0.02 {
            say(Finding::error("LEADER_ACUTE", format!("The leader of {id} doubles back on its shoulder at an acute angle.")), elbow);
        }
        if let Some(arc) = &arc {
            let off = if runs { g::cross(g::sub(arc.center, tip), g::unit(run)).abs() } else { 0.0 };
            if off > 0.06 {
                let message = format!("The leader of {id} misses the arc centre by {off:.2} mm. Radial leaders point through the centre.");
                say(Finding::error("LEADER_NOT_RADIAL", message), tip);
            }
            let angle = g::angle_deg(g::sub(tip, arc.center));
            let beside = !arc.full && !g::angle_in_sweep(angle, arc.from, arc.to, -0.5);
            if (g::dist(tip, arc.center) - arc.radius).abs() > 0.06 || beside {
                say(Finding::error("LEADER_OFF_ARC", format!("The arrow of {id} does not touch the arc it dimensions.")), tip);
            }
        }
        if placed.texts.iter().any(|text| text.row_hit(tip, elbow, 0.0)) {
            let message = format!("The leader of {id} runs through its own text ({}).", quoted(&placed.text()));
            say(Finding::error("LEADER_CROSSES_TEXT", message), elbow);
        }
        let inside = |rt: &ViewRT| into_material(rt, tip, g::unit(run));
        let through = arc.is_none() && !placed.arrows.is_empty() && runs && self.layout.views.get(placed.view.as_deref().unwrap_or("")).is_some_and(inside);
        if through {
            let message = format!("The leader of {id} crosses the part to reach its edge from the inside. Point it at the edge from outside the part, or attach it to an edge on the near side.");
            say(Finding::error("LEADER_THROUGH_PART", message), tip);
        }

        let part = &self.layout.part;
        let crossed = part.crossings(tip, elbow, 0.35).iter().filter(|c| !c.seg.tag.hidden).count();
        if let Some(met) = part.crossings(elbow, end, 0.0).first() {
            say(Finding::error("LEADER_CROSSES_PART", format!("The shoulder of the leader of {id} crosses a part line.")), met.hit);
        } else if arc.is_some() && placed.kind == "radius" && crossed >= 2 && (fewest >= 2 || crossed > fewest + 1) {
            let message = format!("The leader of {id} ({}) crosses {crossed} part lines before it reaches its arc. A radius leader crosses the outline at most (and only for a feature inside the part); this arc lies behind another edge from every side. Dimension the edge that can be reached (the nearer wall of a slot or groove) and the width, from which this radius follows, or state this radius in the feature's note; or show the feature in a detail view.", quoted(&placed.text()));
            let fix = format!("delete_item('{id}') and give the radius by the nearer wall and the width, or in a note; or add_detail_view of the feature and dimension it there");
            self.found.push(Finding::warning("LEADER_CROSSES_PART", message).on(placed).fix(fix).at(elbow));
        } else if crossed > 2 && crossed > fewest + 1 {
            let message = format!("The leader of {id} crosses {crossed} visible part lines. A shorter route or another view would be cleaner.");
            say(Finding::warning("LEADER_CROSSES_PART", message), elbow);
        } else if let Some(over) = (["gdt", "finish", "diameter", "thread", "chamfer", "leader_note"].contains(&placed.kind.as_str()) && arc.is_none() && !placed.arrows.is_empty()).then_some(line).and_then(|_| self.over_the_part(placed, tip, elbow)) {
            let message = format!("The leader of {id} runs {over:.0} mm over the part to a face that lies open on the other side. It comes to the face from the open side.");
            self.found.push(Finding::warning("LEADER_CROSSES_PART", message).on(placed).fix(move_it(placed)).at(tip));
        } else if let Some(rt) = self.view_of(placed).filter(|_| arc.is_none() && !placed.arrows.is_empty() && runs && !through) {
            // Not from inside to an open edge (said above), but nearly so: only a gasket or a thin plate lies behind the edge.
            let u = g::unit(run);
            let over = rt.length_over(tip, elbow);
            if over > 10.0 && rt.on_material(g::add(tip, g::mul(u, 0.8))) && !rt.on_material(g::add(tip, g::mul(u, -4.5))) {
                let message = format!("The leader of {id} runs {over:.0} mm over the part to an edge with open space close behind it. Point it at the edge from that side.");
                self.found.push(Finding::warning("LEADER_CROSSES_PART", message).on(placed).fix(move_it(placed)).at(tip));
            }
        }
    }

    /// Texture symbols on a leader that reaches its surface from inside the material.
    /// In a section the line across the mouth of a hole is the rim behind the cut: what is said of a surface points beside it.
    pub(super) fn openings(&mut self) {
        for placed in self.layout.placed.iter().filter(|p| ["finish", "gdt", "datum", "leader_note"].contains(&p.kind.as_str())) {
            let (Some([tip, ..]), Some(rt)) = (leader_of(placed).map(Vec::as_slice), self.view_of(placed)) else { continue };
            let target = self.sheet.item(&placed.id).and_then(|i| i.get("target")?.get("ref")?.as_str());
            let Some(edge) = target.and_then(|id| rt.entity(id)).filter(|e| e.kind == EntKind::Line) else { continue };
            let (a, b) = (rt.to_sheet(edge.p0), rt.to_sheet(edge.p1));
            let cut = |p: Pt| (0..8).any(|n| on_cut_face(rt, g::polar(p, 0.7, 45.0 * f64::from(n))) == Some(true));
            if g::point_seg_dist(*tip, a, b) < 0.1 && !cut(*tip) && (1..20).any(|n| cut(g::lerp(a, b, f64::from(n) / 20.0))) {
                let message = format!("The arrow of {} ({}) points at the open mouth of a hole. Point it at the cut surface beside it.", placed.id, first_line(placed));
                self.found.push(Finding::warning("ARROW_ON_OPENING", message).on(placed).fix(format!("move_item('{}', auto=True)", placed.id)).at(*tip));
            }
        }
    }

    /// A datum in line with a dimension: its triangle stands outside, so the arrows of that dimension have to stand inside.
    pub(super) fn datum_arrows(&mut self) {
        for placed in self.layout.placed.iter().filter(|p| p.kind == "datum") {
            let host = self.sheet.item(&placed.id).and_then(|i| i.get("on")?.as_str()).and_then(|id| self.layout.find(id));
            let (Some(host), Some([one, two, apex])) = (host, placed.fills.first().map(Vec::as_slice)) else { continue };
            let foot = g::lerp(*one, *two, 0.5);
            let out = g::sub(*apex, foot);
            if host.kind == "linear" && host.arrows.iter().any(|(tip, way)| g::dist(*tip, foot) < TOUCH && g::dot(*way, out) < 0.0) {
                let message = format!("The triangle of datum {} lies on an arrow of {}, which comes from outside there.", placed.id, host.id);
                self.found.push(Finding::warning("DATUM_ON_ARROW", message).on(placed).other(&host.id).fix(format!("move_item('{}', text_shift=0) so that its arrows stand inside", host.id)).at(foot));
            }
        }
    }

    /// One drawing writes its arc lengths one way.
    pub(super) fn arc_symbols(&mut self) {
        let arcs = |i: &&dimension_sheet::Map| i.get("arc_length").and_then(serde_json::Value::as_bool) == Some(true);
        let way = |i: &dimension_sheet::Map| i.get("symbol_over").and_then(serde_json::Value::as_bool);
        let mut all = self.drawing.sheets.iter().flat_map(|s| &s.items).filter(arcs).map(way);
        let Some(first) = all.next() else { return };
        if all.all(|w| w == first) {
            return;
        }
        let over = self.drawing.style.standard == Standard::Asme;
        for item in self.sheet.items.iter().filter(arcs).filter(|i| way(i).is_some_and(|w| w != over)) {
            let id = item_id(item);
            let message = format!("The arc symbol of {id} does not stand where the other arc lengths of the drawing have it.");
            self.found.push(Finding::warning("ARC_SYMBOL_MIXED", message).item(id).fix(format!("edit_item('{id}', {{'symbol_over': None}})")));
        }
    }

    pub(super) fn finish_symbols(&mut self) {
        for placed in self.layout.placed.iter().filter(|p| p.kind == "finish") {
            let (Some([tip, next, ..]), Some(rt)) = (leader_of(placed).map(Vec::as_slice), self.view_of(placed)) else { continue };
            if g::dist(*tip, *next) < 1e-6 {
                continue;
            }
            // A bore seen from its end has material all round it: from outside there is no other way to it, as for the callout
            // of a hole.
            let target = self.sheet.item(&placed.id).and_then(|i| i.get("target")?.get("ref")?.as_str());
            let bore = target.and_then(|id| rt.entity(id)).filter(|e| [EntKind::Circle, EntKind::Arc].contains(&e.kind));
            let half = bore.as_ref().is_some_and(|e| e.kind == EntKind::Circle || (e.a1 - e.a0).rem_euclid(360.0) > 180.0);
            if half && bore.and_then(|e| e.center).is_some_and(|c| !rt.on_material(rt.to_sheet(c))) {
                continue;
            }
            let u = g::unit(g::sub(*next, *tip));
            if cut_ahead(rt, *tip, u).unwrap_or_else(|| into_material(rt, *tip, u)) {
                let message = format!("The leader of the texture symbol {} ({}) comes to its surface through the material. A texture symbol points at its surface from the open side; here there is no room for it on the surface itself, on the surface's line carried out past the outline, or on an extension line of the surface's size dimension. Make room: give that dimension a longer extension line with move_item(<dimension>, offset=<mm>) or move what stands at the end of the surface, and the symbol is placed again by itself; or put the symbol in a view (an enlarged section or a detail view) where the surface has open space beside it.", placed.id, first_line(placed));
                let fix = format!("move_item(<the size dimension of that surface>, offset=<mm further out>) so the symbol can stand on its extension line, or delete_item('{}') and add_surface_finish in a larger view of the surface", placed.id);
                self.found.push(Finding::warning("LEADER_THROUGH_PART", message).on(placed).fix(fix).at(*tip));
            }
        }
    }
}
