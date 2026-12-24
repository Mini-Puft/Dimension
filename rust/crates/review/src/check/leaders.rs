//! The shape of leaders: slope, shoulder, aim, and what they cross.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_place::ViewRT;
use dimension_sheet::placed::Placed;
use dimension_sheet::value::{float, quoted, truthy};
use serde_json::Value;

use super::{SheetCheck, cut_ahead, first_line, into_material, is_on_leader, leader_of, move_it};
use crate::Finding;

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

    fn leader(&mut self, placed: &Placed, line: &[Pt]) {
        let id = &placed.id;
        // A leader may jog (a foreshortened radius): the shoulder is always its last piece.
        let [.., before, elbow, end] = *line else { return };
        let tip = line[0];
        let run = g::sub(line[1], tip);
        let runs = g::length(run) > 1e-9;
        let slope = if runs { run[1].abs().atan2(run[0].abs()).to_degrees() } else { 90.0 };
        let arc = Arc::of(placed);

        let mut say = |finding: Finding, at: Pt| self.found.push(finding.on(placed).fix(move_it(placed)).at(at));
        if (end[1] - elbow[1]).abs() > 0.05 || (end[0] - elbow[0]).abs() < 1.5 {
            say(Finding::error("LEADER_NO_SHOULDER", format!("The leader of {id} does not end in a horizontal shoulder.")), elbow);
        }
        if slope < 14.9 {
            say(Finding::error("LEADER_FLAT", format!("The leader of {id} is only {slope:.0}° from horizontal. Leaders should run at 30° to 60°.")), elbow);
        } else if slope > 80.1 && arc.as_ref().is_none_or(|arc| arc.full) {
            say(Finding::warning("LEADER_FLAT", format!("The leader of {id} is nearly vertical ({slope:.0}°). Leaders should run at 30° to 60°.")), elbow);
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
        } else if arc.is_some() && placed.kind == "radius" && crossed >= 2 {
            let message = format!("The leader of {id} ({}) crosses {crossed} part lines before it reaches its arc. A radius leader crosses the outline at most (and only for a feature inside the part); this arc lies behind another edge from every side. Dimension the edge that can be reached (the nearer wall of a slot or groove) and the width, from which this radius follows, or state this radius in the feature's note; or show the feature in a detail view.", quoted(&placed.text()));
            let fix = format!("delete_item('{id}') and give the radius by the nearer wall and the width, or in a note; or add_detail_view of the feature and dimension it there");
            self.found.push(Finding::warning("LEADER_CROSSES_PART", message).on(placed).fix(fix).at(elbow));
        } else if crossed > 3 {
            let message = format!("The leader of {id} crosses {crossed} visible part lines. A shorter route or another view would be cleaner.");
            say(Finding::warning("LEADER_CROSSES_PART", message), elbow);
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
    pub(super) fn finish_symbols(&mut self) {
        for placed in self.layout.placed.iter().filter(|p| p.kind == "finish") {
            let (Some([tip, next, ..]), Some(rt)) = (leader_of(placed).map(Vec::as_slice), self.view_of(placed)) else { continue };
            if g::dist(*tip, *next) < 1e-6 {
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
