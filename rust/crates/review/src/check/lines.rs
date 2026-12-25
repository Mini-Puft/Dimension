//! Dimension, extension and leader lines against the part and against each other.

use std::collections::HashSet;

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::round0;
use dimension_geom::project::EntKind;
use dimension_place::{PartTag, ViewRT};
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::value::quoted;

use super::{SheetCheck, is_annotation, is_near, move_it, plural};
use crate::Finding;
use crate::values::{group, is_set, kind, word};

impl SheetCheck<'_> {
    pub(super) fn lines(&mut self) {
        let mut said: HashSet<(&str, [String; 2])> = HashSet::new();
        self.measured();
        for placed in self.layout.placed.iter().filter(|p| is_annotation(&p.kind)) {
            if placed.kind == "angular" {
                self.angle(placed);
            }
            self.through_the_part(placed);
            self.dimension_lines(placed);
            self.crossings(placed, &mut said);
        }
    }

    /// What the lengths of this sheet are measured between: edges that can be seen, from the side they are near.
    fn measured(&mut self) {
        for item in self.sheet.items.iter().filter(|i| kind(i) == "linear" && !is_set(i, "lost")) {
            let Some((rt, placed)) = self.view(word(item, "view")).zip(self.by_id.get(item_id(item)).copied()) else { continue };
            let unseen = [group(item, "a"), group(item, "b")].into_iter().flatten().map(|end| word(end, "ref")).find(|id| self.unseen(rt, id, placed));
            if let Some(edge) = unseen {
                let (id, shown, view) = (&placed.id, quoted(&placed.text()), &rt.id);
                let message = format!("{id} ({shown}) is taken to {edge}, which lies behind something and is not drawn in view {view}: the extension line starts at nothing.");
                let fix = format!("give this size in a view or a section where the edge can be seen, or set_view(view='{view}', show_hidden=true)");
                self.found.push(Finding::error("EDGE_NOT_SHOWN", message).on(placed).fix(fix));
            }
            if !is_near(placed) && !is_set(item, "group") {
                self.far_side(rt, placed);
            }
        }
    }

    /// Is this a straight edge of which the view draws nothing?
    fn unseen(&self, rt: &ViewRT, id: &str, placed: &Placed) -> bool {
        const REACH: f64 = 0.3;
        let Some(edge) = rt.entity(id).filter(|e| e.kind == EntKind::Line) else { return false };
        let (a, b) = (rt.to_sheet(edge.p0), rt.to_sheet(edge.p1));
        let drawn = |p: Pt| self.layout.part.near_box(g::box_grow([p[0], p[1], p[0], p[1]], REACH)).into_iter().any(|s| *s.tag.view == rt.id && g::point_seg_dist(p, s.a, s.b) < REACH);
        if !(0..=10).any(|n| drawn(g::lerp(a, b, f64::from(n) / 10.0))) {
            return true;
        }
        // An edge that lies along a line of something else: where the length is taken from it something has to end or to run across.
        let Some(along) = span_way(placed) else { return false };
        let point = |n: usize| Some([placed.info.get("points")?.get(n)?.get(0)?.as_f64()?, placed.info.get("points")?.get(n)?.get(1)?.as_f64()?]);
        let own = [point(0), point(1)].into_iter().flatten().filter(|p| g::point_seg_dist(*p, a, b) < REACH);
        let marked = |p: Pt| {
            let near = self.layout.part.near_box(g::box_grow([p[0], p[1], p[0], p[1]], REACH)).into_iter().filter(|s| *s.tag.view == rt.id && g::point_seg_dist(p, s.a, s.b) < REACH);
            near.into_iter().any(|s| g::dist(p, s.a) < REACH || g::dist(p, s.b) < REACH || (s.b[1 - along] - s.a[1 - along]).abs() > REACH)
        };
        own.into_iter().any(|p| !marked(p))
    }

    /// Extension lines through most of the view, when they would be much shorter to the other side.
    fn far_side(&mut self, rt: &ViewRT, placed: &Placed) {
        let bx = rt.bbox();
        let lines = placed.segments(Some(&[Role::Ext])).filter_map(|(a, b, _)| {
            let up = usize::from((b[1] - a[1]).abs() > (b[0] - a[0]).abs());
            ((b[1 - up] - a[1 - up]).abs() < 0.05).then_some(())?;
            // From the side it runs out at to where it starts, and from there to the other side.
            let (inside, other) = if b[up] < a[up] { (a[up] - bx[up], bx[up + 2] - a[up]) } else { (bx[up + 2] - a[up], a[up] - bx[up]) };
            Some((inside, other, bx[up + 2] - bx[up]))
        });
        let far = |&(inside, other, whole): &(f64, f64, f64)| inside > 40.0 && inside > 0.6 * whole && other < 0.5 * inside;
        let lines: Vec<_> = lines.collect();
        if lines.len() == 2 && lines.iter().all(far) {
            let message = format!("The extension lines of {} ({}) run {:.0} mm through the view to reach their dimension line; the other side is {:.0} mm away.", placed.id, quoted(&placed.text()), lines[0].0, lines[0].1);
            self.found.push(Finding::warning("EXT_LONG", message).on(placed).fix(move_it(placed)));
        }
    }

    /// An extension line drawn across the part, when the dimension could stand on the other side without that.
    fn through_the_part(&mut self, placed: &Placed) {
        /// So many mm more than on the other side are seen: through section lining at once, across a plain face later.
        const LINED: f64 = 8.0;
        const PLAIN: f64 = 30.0;
        let side = word(&placed.info, "side");
        let (Some(rt), true) = (self.view_of(placed), placed.kind == "linear" && !is_near(placed)) else { return };
        let along = match side {
            "top" | "bottom" => 1,
            "left" | "right" => 0,
            _ => return,
        };
        let said = self.found.iter().any(|f| f.code == "EXT_LONG" && f.item.as_deref() == Some(&placed.id));
        let bx = rt.bbox();
        let outwards = ["top", "right"].contains(&side);
        let own: Vec<(Pt, Pt)> = placed.segments(Some(&[Role::Ext])).map(|(a, b, _)| (a, b)).collect();
        // On the other side it would start at the end of its edge that lies there.
        let Some(item) = self.sheet.item(&placed.id) else { return };
        let mut other = 0.0;
        for end in [group(item, "a"), group(item, "b")].into_iter().flatten() {
            let rough = self.layout.anchor(rt, end, None).unwrap_or(rt.center);
            let mut far = rough;
            far[along] = if outwards { bx[along] - 1e4 } else { bx[along + 2] + 1e4 };
            let Ok(from) = self.layout.anchor(rt, end, Some(far)) else { return };
            let mut edge = from;
            edge[along] = if outwards { bx[along] } else { bx[along + 2] };
            other += rt.length_over(from, edge);
        }
        let over: Vec<f64> = own.iter().map(|(a, b)| rt.length_over(*a, *b)).collect();
        let here: f64 = over.iter().sum();
        let seen = if rt.loops().is_empty() { PLAIN } else { LINED };
        if !said && over.iter().any(|o| *o > seen) && here > other + seen && here > 2.0 * other {
            let message = format!("An extension line of {} ({}) runs {:.0} mm across the part to reach its dimension line. On the other side of the view it would not have to.", placed.id, quoted(&placed.text()), over.iter().copied().fold(0.0, f64::max));
            self.found.push(Finding::warning("EXT_LONG", message).on(placed).fix(move_it(placed)));
        }
    }

    fn angle(&mut self, placed: &Placed) {
        const BESIDE: f64 = 4.0;
        let (id, shown, part) = (&placed.id, quoted(&placed.text()), &self.layout.part);
        let met = placed.segments(Some(&[Role::Ext])).flat_map(|(a, b, _)| part.crossings(a, b, 0.6));
        let crossed: HashSet<[i64; 2]> = met.map(|c| c.hit.map(|x| round0(x) as i64)).collect();
        if crossed.len() >= 2 {
            let message = format!("An extension line of {id} ({shown}) runs through {} part lines to reach its arc.", crossed.len());
            let fix = format!("move_item(item='{id}', length=<a radius where the arc crosses the two edges themselves>), or dimension the angle in a view where the edges are clear (a detail view); an angle that belongs to a feature with a callout, such as the point angle of a drilled hole, is better given as a line of that callout or in a note than dimensioned by itself");
            self.found.push(Finding::warning("EXT_CROSSES_PART", message).on(placed).fix(fix));
        }
        if is_near(placed) {
            return;
        }
        // An arc that keeps beside the outline cannot be told from it at a glance.
        let points: Vec<(Pt, Pt)> = placed.segments(Some(&[Role::Dim])).flat_map(|(a, b, _)| [0.25, 0.75].map(|t| (g::lerp(a, b, t), g::unit(g::sub(b, a))))).collect();
        let beside = |(p, way): &&(Pt, Pt)| {
            let with = |s: &g::Seg<PartTag>| !s.tag.hidden && g::point_seg_dist(*p, s.a, s.b) < BESIDE && g::cross(*way, g::unit(g::sub(s.b, s.a))).abs() < 0.3;
            part.near_box(g::box_grow([p[0], p[1], p[0], p[1]], BESIDE)).into_iter().any(with)
        };
        let along = points.iter().filter(beside).count();
        if along * 2 > points.len() {
            let message = format!("The arc of {id} ({shown}) runs along the outline, less than {BESIDE:.0} mm away.");
            let fix = format!("move_item(item='{id}', length=<a radius where the arc stands clear of the outline>)");
            self.found.push(Finding::error("SPACING_FIRST", message).on(placed).fix(fix));
        }
        // The arc itself: looked at as one line, so a crossing at a joint of two of its chords is seen too.
        let arcs = placed.lines.iter().filter(|(_, role)| *role == Role::Dim);
        let over: Vec<Pt> = arcs.flat_map(|(line, _)| part.crossings_along(line, 0.3)).filter(|c| !c.seg.tag.hidden).map(|c| c.hit).collect();
        // What the chord-by-chord look at dimension lines finds is said there, as DIMLINE_CROSSES_PART.
        let by_chord = placed.segments(Some(&[Role::Dim])).any(|(a, b, _)| !part.crossings(a, b, 0.25).is_empty());
        if let Some(&first) = over.first().filter(|_| !by_chord) {
            let message = format!("The arc of {id} ({shown}) crosses {} visible part line{}.", over.len(), plural(over.len()));
            let fix = format!("move_item(item='{id}', length=<a radius where the arc is clear of the outline>), or dimension the angle in a view where the edges are clear");
            self.found.push(Finding::warning("EXT_CROSSES_PART", message).on(placed).fix(fix).at(first));
        }
    }

    fn dimension_lines(&mut self, placed: &Placed) {
        let (id, shown, near) = (&placed.id, quoted(&placed.text()), is_near(placed));
        let linear = self.view_of(placed).filter(|_| placed.kind == "linear");
        let mut met: Option<(Pt, &PartTag)> = None;
        for (a, b, _) in placed.segments(Some(&[Role::Dim])) {
            met = met.or_else(|| self.layout.part.crossings(a, b, 0.25).first().map(|c| (c.hit, &c.seg.tag)));
            let middle = g::lerp(a, b, 0.5);
            if !near && linear.is_some_and(|rt| rt.on_material(middle)) && g::dist(a, b) > 1.0 {
                let message = format!("The dimension line of {id} ({shown}) lies on the part. Dimensions belong outside the outline.");
                self.found.push(Finding::error("DIM_INSIDE_OUTLINE", message).on(placed).fix(move_it(placed)).at(middle));
                break;
            }
        }
        if let (true, Some(rt), Some(text)) = (near, linear, placed.texts.first())
            && (rt.on_material(text.center()) || placed.segments(Some(&[Role::Dim])).any(|(a, b, _)| g::dist(a, b) > 3.0 && [0.25, 0.5, 0.75].iter().all(|t| rt.on_material(g::lerp(a, b, *t)))))
        {
            let message = format!("The dimension {id} ({shown}) stands on the part: near_feature keeps the dimension at its feature, and here the feature lies in solid material. Dimensions belong outside the outline. Give this size where it can stand outside: in the feature's callout or radius note (for a slot: its width with the full-radius note of its ends, or in a general note), or leave out near_feature so extension lines carry the dimension outside the view.");
            let fix = format!("delete_item('{id}') and state the size in the callout or a note of the feature, or add_linear_dimension without near_feature (side=<a side with room>)");
            self.found.push(Finding::warning("DIM_INSIDE_OUTLINE", message).on(placed).fix(fix).at(text.center()));
        }
        if let Some((hit, tag)) = met.filter(|_| !near) {
            let kind = if tag.hidden { "hidden" } else { "visible" };
            let message = format!("The dimension line of {id} ({shown}) crosses a {kind} line of view {}.", tag.view);
            self.found.push(Finding::error("DIMLINE_CROSSES_PART", message).on(placed).fix(move_it(placed)).at(hit));
        }
    }

    /// Lines of other items that the dimension lines and leaders of this one cross; each pair is said once.
    fn crossings(&mut self, placed: &Placed, said: &mut HashSet<(&str, [String; 2])>) {
        let id = &placed.id;
        for (line, role) in placed.lines.iter().filter(|(_, role)| [Role::Dim, Role::Leader].contains(role)) {
            // A leader may meet something where its arrow ends, but its bend and its shoulder count from end to end. An arc is
            // looked at as one line: chord by chord a crossing at a joint would go unseen.
            let (tips, role) = (&placed.arrows, *role);
            let skip = if role == Role::Leader { 0.0 } else { 0.3 };
            for met in self.layout.ann.crossings_along(line, skip).into_iter().filter(|c| role != Role::Leader || !tips.iter().any(|(tip, _)| g::dist(*tip, c.hit) < 0.3)) {
                let tag = &met.seg.tag;
                let Some(&other) = self.by_id.get(&*tag.item).filter(|_| *tag.item != **id) else { continue };
                if (role, tag.role) == (Role::Dim, Role::Ext) && passes_round(other, placed) {
                    continue;
                }
                let finding = match (role, tag.role) {
                    (Role::Dim, Role::Dim) => Finding::error("DIMLINES_CROSS", dimension_lines_cross(placed, other)),
                    (Role::Dim, Role::Ext) => Finding::warning("EXT_CROSSES_DIMLINE", format!("An extension line of {} crosses the dimension line of {id}. Put the shorter dimension nearer the part, or put one of them on the other side.", other.id)),
                    (Role::Leader, Role::Dim | Role::Leader) => {
                        let kind = if tag.role == Role::Leader { "leader" } else { "dimension line" };
                        Finding::error("LEADER_CROSSES_DIM", format!("The leader of {id} crosses a {kind} of {}.", other.id))
                    }
                    _ => continue,
                };
                let mut pair = [id.clone(), other.id.clone()];
                pair.sort();
                if said.insert((finding.code, pair)) {
                    let mover = if role == Role::Leader { placed } else { other };
                    self.found.push(finding.on(placed).fix(move_it(mover)).at(met.hit).other(&other.id));
                }
            }
        }
    }
}

/// Whether a length is measured level (0) or upright (1).
fn span_way(p: &Placed) -> Option<usize> {
    match p.arrows[..] {
        [(a, _), (b, _), ..] => Some(usize::from((b[0] - a[0]).abs() < (b[1] - a[1]).abs())),
        _ => None,
    }
}

/// Does the longer dimension reach past the shorter one inside it, whose value does not fit between its own extension lines?
/// Its extension lines then have to cross the tail beside that value: the one crossing that no other order avoids.
fn passes_round(longer: &Placed, shorter: &Placed) -> bool {
    let span = |p: &Placed, k: usize| -> Option<[f64; 2]> {
        let at = |n: usize| p.info.get("points")?.get(n)?.get(k)?.as_f64();
        let (a, b) = (at(0)?, at(1)?);
        Some([a.min(b), a.max(b)])
    };
    let outside = shorter.info.get("text_inside").and_then(|v| v.as_bool()) == Some(false);
    let (Some(k), Some(other)) = (span_way(longer), span_way(shorter)) else { return false };
    let (Some(wide), Some(narrow)) = (span(longer, k), span(shorter, k)) else { return false };
    outside && k == other && longer.view == shorter.view && wide[0] < narrow[0] - 0.5 && wide[1] > narrow[1] + 0.5
}

fn dimension_lines_cross(a: &Placed, b: &Placed) -> String {
    // An angle and a length that start at the same point: say which one has to give way, and how.
    let (arc, straight) = match (a.kind.as_str(), b.kind.as_str()) {
        ("angular", "linear") => (a, b),
        ("linear", "angular") => (b, a),
        _ => return format!("The dimension lines of {} and {} cross.", a.id, b.id),
    };
    let (line, arc_text, line_text) = (&straight.id, quoted(&arc.text()), quoted(&straight.text()));
    format!("The arc of the angle {} ({arc_text}) crosses the dimension line of {line} ({line_text}). The two cannot stand at the same distance from the part: put the dimension line of {line} outside the arc with move_item('{line}', offset=<mm>) (when a neighbouring view or the border is in the way there is no room for it: first move that view with move_view, or draw the views at a smaller scale), or put {line} on the other side of the view.", arc.id)
}
