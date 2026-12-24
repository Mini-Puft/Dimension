//! Dimension, extension and leader lines against the part and against each other.

use std::collections::HashSet;

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::round0;
use dimension_place::PartTag;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::value::quoted;

use super::{SheetCheck, is_annotation, is_near, move_it, plural};
use crate::Finding;

impl SheetCheck<'_> {
    pub(super) fn lines(&mut self) {
        let mut said: HashSet<(&str, [String; 2])> = HashSet::new();
        for placed in self.layout.placed.iter().filter(|p| is_annotation(&p.kind)) {
            if placed.kind == "angular" {
                self.angle(placed);
            }
            self.dimension_lines(placed);
            self.crossings(placed, &mut said);
        }
    }

    fn angle(&mut self, placed: &Placed) {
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
            && rt.on_material(text.center())
        {
            let message = format!("The value of {id} ({shown}) is lettered on the part: near_feature keeps the dimension at its feature, and here the feature lies in solid material. Dimensions belong outside the outline. Give this size where it can stand outside: in the feature's callout or radius note (for a slot: its width with the full-radius note of its ends, or in a general note), or leave out near_feature so extension lines carry the dimension outside the view.");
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
        for (a, b, role) in placed.segments(Some(&[Role::Dim, Role::Leader])) {
            for met in self.layout.ann.crossings(a, b, 0.3) {
                let tag = &met.seg.tag;
                let Some(&other) = self.by_id.get(&*tag.item).filter(|_| *tag.item != **id) else { continue };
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

fn dimension_lines_cross(a: &Placed, b: &Placed) -> String {
    // An angle and a length that start at the same point: say which one has to give way, and how.
    let (arc, straight) = match (a.kind.as_str(), b.kind.as_str()) {
        ("angular", "linear") => (a, b),
        ("linear", "angular") => (b, a),
        _ => return format!("The dimension lines of {} and {} cross.", a.id, b.id),
    };
    let (line, arc_text, line_text) = (&straight.id, quoted(&arc.text()), quoted(&straight.text()));
    format!("The arc of the angle {} ({arc_text}) crosses the dimension line of {line} ({line_text}). The two cannot stand at the same distance from the part: put the dimension line of {line} outside the arc with move_item('{line}', offset=<mm>) (when a neighbouring view or the border is in the way there is no room for it: first move that view with move_view, or use a larger sheet), or put {line} on the other side of the view.", arc.id)
}
