//! What a view brings with it: its name, the circle round a detail, the cutting line of a section, lines of symmetry.

use std::collections::HashMap;

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::{self, hypot};
use dimension_geom::vec::dot;
use dimension_sheet::drawing::{Drawing, Sheet, format_scale};
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::textblock::{Align, BlockAnchor, BlockStyle, PlacedText, TextBlock};
use dimension_sheet::{Map, Result, Value};
use serde_json::{from_value, json};

use super::Layout;
use crate::item::on;
use crate::pen::text_line;
use crate::view::ViewRT;

fn on_text_layer(mut text: PlacedText) -> PlacedText {
    text.layer = "TEXT".into();
    text
}

/// The entry `key` of the view's cut holds something.
fn cut_has(rt: &ViewRT, key: &str) -> bool {
    rt.rec.cut.as_ref().and_then(Value::as_object).is_some_and(|cut| on(cut, key))
}

/// What is lettered under a view.
fn view_name(rt: &ViewRT) -> Option<String> {
    let rec = &rt.rec;
    let label = rec.label.as_str();
    match rec.kind.as_str() {
        "section" if cut_has(rt, "revolved") => None, // a revolved section sits on its parent view and needs no name
        "section" => Some(format!("SECTION {label}-{label}")),
        "detail" => Some(format!("DETAIL {label}")),
        // A broken-out section needs no name; this one is only the program's prefix for its feature ids.
        _ if cut_has(rt, "box") && label == format!("B{}", rec.id) => None,
        _ if label.is_empty() => None,
        "auxiliary" => Some(format!("VIEW {label}")),
        // A view given a name (set_view): a removed view is identified as VIEW A under it (ASME Y14.3, 1.7.2); a name of
        // several words, such as VIEW FROM BELOW, is lettered as written.
        "standard" | "isometric" => Some(if label.trim().contains(' ') { label.into() } else { format!("VIEW {label}") }),
        _ => None,
    }
}

/// For a view that repeats another one, what for; and for a view that is repeated on another sheet, where that is. The two
/// have to lead to each other when they are not on one sheet (ASME Y14.3, 1.7.7).
pub(super) fn referred(drawing: &Drawing, sheet: &Sheet) -> HashMap<String, String> {
    let number = |view: &str| drawing.sheets.iter().position(|s| s.view(view).is_some()).map(|n| n + 1);
    let mut found = HashMap::new();
    for other in &drawing.sheets {
        for view in &other.views {
            let Some((of, what)) = view.repeated() else { continue };
            if other.id == sheet.id {
                let from = number(of).filter(|_| sheet.view(of).is_none()).map_or(String::new(), |n| format!("FROM SHEET {n} "));
                found.insert(view.id.clone(), format!("REPEATED {from}FOR {what}"));
            } else if let (Some(_), Some(n)) = (sheet.view(of), number(&view.id)) {
                found.insert(of.to_owned(), format!("{what} ON SHEET {n}"));
            }
        }
    }
    found
}

impl Layout {
    pub(super) fn view_marks(&mut self) -> Result<()> {
        let scale = self.sheet_scale();
        for n in 0..self.views.len() {
            // One after the other: each keeps clear of those before it.
            for mark in [Layout::detail_circle, Layout::detail_edge, Layout::cut_line, Layout::view_arrow, Layout::half_line, Layout::half_view_mark, Layout::thread_marks] {
                if let Some(placed) = mark(self, &self.views[n], scale) {
                    self.register(placed);
                }
            }
        }
        Ok(())
    }

    /// The names of the views, last of all: each under its view and what belongs to it, or else as near to the view as it
    /// can stand clear.
    pub(super) fn names(&mut self) {
        const NEAR: i32 = 24;
        const LOWEST: i32 = 70;
        let scale = self.sheet_scale();
        for n in 0..self.views.len() {
            let Some(mut placed) = self.label_mark(&self.views[n], scale) else { continue };
            let start = placed.texts[0].clone();
            let id = self.views[n].id.clone();
            let clear = |t: &PlacedText| self.text_conflicts(t, &placed.id, None).is_empty() && self.near_parts(&placed.id, &placed.kind, &[t.polygon(0.0)], &[], &[]).is_empty() && self.nearer_view(&id, t.bounds(0.0)).is_none();
            let at = |by: Pt| PlacedText { origin: g::add(start.origin, by), ..start.clone() };
            // Near its view: under it, a little to one side, or over it, whichever is nearest.
            let (own, over) = (self.views[n].bbox(), self.views[n].extent()[3] + 6.0 - start.bounds(0.0)[1]);
            let aside = (own[2] - own[0]) / 2.0;
            let mut near: Vec<(f64, Pt)> = vec![];
            for off in (0..=NEAR).map(f64::from) {
                for part in [0.0, -0.33, 0.33, -0.66, 0.66, -1.0, 1.0] {
                    near.push((off + 6.0 * f64::abs(part), [part * aside, -off]));
                    near.push((off + 6.0 * f64::abs(part) + 8.0, [part * aside, over + off]));
                }
            }
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            let lower = (NEAR..=LOWEST).map(|down| [0.0, -f64::from(down)]);
            if let Some(text) = near.into_iter().map(|(_, by)| by).chain(lower).map(at).find(clear) {
                placed.texts[0] = text;
            }
            self.register(placed);
        }
    }

    /// Another view that stands nearer to this name than the one it belongs to: a reader would take it for the name of that.
    pub fn nearer_view(&self, own: &str, name: g::Box2) -> Option<&str> {
        let gap = |b: g::Box2| {
            let away = |lo: f64, hi: f64| (lo - hi).max(0.0);
            away(b[0], name[2]).max(away(name[0], b[2])).hypot(away(b[1], name[3]).max(away(name[1], b[3])))
        };
        let mine = gap(self.view_named(Some(own))?.bbox());
        self.views.values().filter(|rt| rt.id != own).find(|rt| gap(rt.bbox()) < mine).map(|rt| rt.id.as_str())
    }

    fn sheet_scale(&self) -> f64 {
        let views = &self.sheet.views;
        views.iter().find(|v| matches!(v.kind.as_str(), "standard" | "section")).or(views.first()).map_or(1.0, |v| v.scale)
    }

    fn parent_of(&self, rt: &ViewRT) -> Option<&ViewRT> {
        self.views.get(rt.rec.parent.as_deref()?)
    }

    /// The letter of a view, a size larger than the other text.
    fn letter(&self, rt: &ViewRT) -> TextBlock {
        self.pen.line(rt.rec.label.as_str(), self.style().text_h * 1.3)
    }

    fn label_mark(&self, rt: &ViewRT, sheet_scale: f64) -> Option<Placed> {
        let rec = &rt.rec;
        let name = view_name(rt);
        let h = self.style().text_h * if name.is_some() { 1.15 } else { 1.0 };
        let mut lines: Vec<_> = name.map(text_line).into_iter().collect();
        lines.extend(self.referred.get(&rec.id).map(text_line));
        if ((rec.scale - sheet_scale).abs() > 1e-9 && rec.kind != "isometric") || rec.kind == "detail" {
            lines.push(text_line(format!("SCALE {}", format_scale(rec.scale))));
        }
        if lines.is_empty() {
            return None;
        }
        let block = self.pen.block(&lines, h, BlockStyle { align: Align::Center, ..Default::default() });
        let b = rt.extent();
        let mut placed = Placed::new(format!("{}.label", rec.id), "view_label", Some(&rec.id));
        // Under the part itself, below whatever is drawn over the view.
        let own = rt.bbox();
        placed.texts.push(on_text_layer(block.place([(own[0] + own[2]) / 2.0, b[1] - 6.0], BlockAnchor::Top, 0.0)));
        Some(placed)
    }

    /// The circle on the parent view round what a detail shows, with its letter.
    fn detail_circle(&self, rt: &ViewRT, _: f64) -> Option<Placed> {
        let rec = &rt.rec;
        let (center, radius) = rt.clip.filter(|_| rec.kind == "detail")?;
        let parent = self.parent_of(rt)?;
        let c = parent.to_sheet(center);
        let r = radius * parent.scale;
        let mut mark = Placed::new(format!("{}.circle", rec.id), "detail_circle", rec.parent.as_deref());
        mark.lines.push((g::arc_points(c, r, 0.0, 360.0, 3.0), Role::Phantom));
        let block = self.letter(rt);
        let at = |angle: f64| block.clone().place(g::polar(c, r + 1.2 * block.height, angle), BlockAnchor::Center, 0.0);
        let clear = [45.0, 135.0, 315.0, 225.0, 20.0, 160.0].into_iter().map(at).find(|t| self.text_conflicts(t, &mark.id, None).is_empty());
        mark.texts.push(on_text_layer(clear.unwrap_or_else(|| at(45.0))));
        mark.info.insert("circle_c".into(), json!(c));
        mark.info.insert("circle_r".into(), json!(r));
        Some(mark)
    }

    /// The circle that bounds the detail view itself.
    fn detail_edge(&self, rt: &ViewRT, _: f64) -> Option<Placed> {
        let (_, radius) = rt.clip.filter(|_| rt.rec.kind == "detail")?;
        self.parent_of(rt)?;
        let mut edge = Placed::new(format!("{}.edge", rt.id), "detail_edge", Some(&rt.id));
        edge.lines.push((g::arc_points(rt.center, radius * rt.scale, 0.0, 360.0, 2.0), Role::Phantom));
        Some(edge)
    }

    /// The arrow on the parent view that says from where VIEW A is seen, lettered like the view.
    fn view_arrow(&self, rt: &ViewRT, _: f64) -> Option<Placed> {
        let rec = &rt.rec;
        if rec.kind != "auxiliary" || rec.label.is_empty() {
            return None;
        }
        let parent = self.parent_of(rt)?;
        let along = |axis: [f64; 3]| num::sum((0..3).map(|i| rt.camera.eye[i] * axis[i]));
        let e = [along(parent.camera.right), along(parent.camera.up)];
        let size = hypot(e[0], e[1]);
        if size <= 1e-6 {
            return None;
        }
        let e = g::rotate([e[0] / size, e[1] / size], parent.rotation, [0.0, 0.0]);
        let pb = parent.bbox();
        let middle = [(pb[0] + pb[2]) / 2.0, (pb[1] + pb[3]) / 2.0];
        let reach = ((pb[2] - pb[0]) / 2.0 / e[0].abs().max(1e-9)).min((pb[3] - pb[1]) / 2.0 / e[1].abs().max(1e-9));
        let head = g::add(middle, g::mul(e, reach + 5.0));
        let tail = g::add(middle, g::mul(e, reach + 17.0));
        let mut mark = Placed::new(format!("{}.arrow", rec.id), "view_arrow", rec.parent.as_deref());
        mark.lines.push((vec![tail, head], Role::Dim));
        mark.arrows.push((head, g::mul(e, -1.0)));
        let block = self.letter(rt);
        let at = g::add(tail, g::mul(e, 0.9 * block.height + 0.8));
        mark.texts.push(on_text_layer(block.place(at, BlockAnchor::Center, 0.0)));
        Some(mark)
    }

    /// The two halves of a half section meet on a centre line.
    fn half_line(&self, rt: &ViewRT, _: f64) -> Option<Placed> {
        let (p0, n) = rt.half_divide().filter(|_| rt.clip.is_none())?;
        let along = g::perp(n);
        let (from, to) = span(g::box_poly(rt.geom.bbox()).map(|c| g::dot(g::sub(c, p0), along)));
        let over = 4.0 / rt.scale.max(1e-9);
        let at = |t: f64| rt.to_sheet(g::add(p0, g::mul(along, t)));
        let mut mark = Placed::new(format!("{}.halfline", rt.id), "symmetry", Some(&rt.id));
        mark.lines.push((vec![at(from - over), at(to + over)], Role::Center));
        Some(mark)
    }

    fn half_view_mark(&self, rt: &ViewRT, _: f64) -> Option<Placed> {
        let half = rt.rec.half.as_str();
        if half.is_empty() || rt.clip.is_some() {
            return None;
        }
        let mut mark = Placed::new(format!("{}.symmetry", rt.id), "symmetry", Some(&rt.id));
        symmetry_lines(&mut mark, rt, matches!(half, "left" | "right"), [0.0, 0.0]);
        Some(mark)
    }

    /// The cutting line of a section, on its parent view.
    fn cut_line(&self, rt: &ViewRT, _: f64) -> Option<Placed> {
        const REACH: f64 = 7.0;
        let rec = &rt.rec;
        if rec.kind != "section" || cut_has(rt, "revolved") || rec.repeats.is_some() {
            return None;
        }
        let parent = self.parent_of(rt)?;
        let record = rt.cut.as_ref()?;
        let cut = &record.cut;
        let cam = &parent.camera;
        let on_view = |v| [dot(v, cam.right), dot(v, cam.up)];
        // The plane shows as a line in the parent view; arrows show which way the viewer looks.
        let p = parent.model_to_sheet(cut.point);
        let look = parent.sheet_dir(g::unit(on_view(cut.normal).map(|c| -c)));
        let along = g::perp(look);
        let corners = g::box_poly(parent.bbox());
        let (from, to) = span(corners.map(|c| g::dot(g::sub(c, p), along)));
        let (from, to) = (from - REACH, to + REACH);
        let at = |t: f64| g::add(p, g::mul(along, t));
        let mut mark = Placed::new(format!("{}.cut", rec.id), "cut_line", Some(&parent.id));
        // The ends that get an arrow, each with the point its stroke runs away from.
        let mut ends = vec![(at(from), p), (at(to), p)];
        let path = if let Some(along3) = cut.along.filter(|_| !cut.steps.is_empty()) {
            // Offset section: the line steps sideways from one plane to the next. The steps are kept in order along the
            // model direction `along3`; on the sheet that may run either way along the line.
            let sense = if g::dot(parent.sheet_dir(on_view(along3)), along) >= 0.0 { 1.0 } else { -1.0 };
            let mut runs: Vec<(f64, f64, f64)> = Vec::new();
            for step in &cut.steps {
                let q = g::sub(parent.model_to_sheet(step.point), p);
                let here = g::dot(q, along);
                let own = dot(step.point, along3);
                let end = |t: f64| ((t - own) * parent.scale * sense + here).max(from).min(to);
                let (a, b) = (end(step.lo), end(step.hi));
                if (b - a).abs() > 1e-9 {
                    runs.push((a.min(b), a.max(b), g::dot(q, look)));
                }
            }
            runs.sort_by(num::order);
            runs.iter().flat_map(|&(a, b, off)| [a, b].map(|t| g::add(at(t), g::mul(look, off)))).collect()
        } else if let Some(swing) = record.aligned {
            // Aligned section: one arm of the cutting line is swung round to pass through an off-centre feature.
            let way = |v| parent.sheet_dir(g::unit(on_view(v)));
            let far = corners.iter().map(|&c| g::dist(p, c)).fold(f64::NEG_INFINITY, f64::max) + REACH;
            let straight = if g::dot(g::sub(at(to), p), way(swing.keep)) > 0.0 { at(to) } else { at(from) };
            let longest = (from + REACH).abs().max((to - REACH).abs()) + REACH;
            let bent = g::add(p, g::mul(way(swing.arm.unwrap_or(swing.keep)), far.min(longest)));
            ends = vec![(straight, p), (bent, p)];
            vec![straight, p, bent]
        } else if let Some(side) = cut.side {
            // Half section: the cutting line runs from the centre out through the half that is cut.
            if g::dot(parent.sheet_dir(on_view(side)), along) >= 0.0 {
                ends.remove(0);
                vec![p, at(to)]
            } else {
                ends.pop();
                vec![at(from), p]
            }
        } else {
            vec![at(from), at(to)]
        };
        if let ([a, a_next, ..], [.., b_next, b]) = (&path[..], &path[..])
            && !cut.steps.is_empty()
        {
            ends = vec![(*a, *a_next), (*b, *b_next)]; // each end stroke lies along its own stretch of the line
        }
        mark.lines.push((path, Role::Cut));
        let block = self.letter(rt);
        for (end, from) in ends {
            let outward = g::unit(g::sub(end, from));
            let tip = g::add(end, g::mul(look, 8.0));
            mark.lines.push((vec![end, g::add(end, g::mul(outward, -6.0))], Role::Thick));
            mark.lines.push((vec![end, tip], Role::Thick));
            mark.arrows.push((tip, look));
            let beside = g::add(g::add(end, g::mul(outward, 2.0 + block.width / 2.0 + 1.0)), g::mul(look, 4.0));
            mark.texts.push(on_text_layer(block.clone().place(beside, BlockAnchor::Center, 0.0)));
        }
        Some(mark)
    }

    /// The letter at a detail circle is lettered before the dimensions (they keep clear of the circle), so an extension
    /// line or a leader placed since may run through it: it then moves round its circle to a clear place.
    pub(super) fn settle_letters(&mut self) {
        self.settle_cut_letters();
        self.settle_detail_letters();
    }

    /// The letters of a cutting line stand beside its ends; one that something runs through now moves to the nearest clear
    /// place, never away from its end.
    fn settle_cut_letters(&mut self) {
        const FARTHEST: f64 = 9.0;
        for index in 0..self.placed.len() {
            let mark = &self.placed[index];
            if mark.kind != "cut_line" {
                continue;
            }
            let own: Vec<(Pt, Pt)> = mark.segments(None).map(|(a, b, _)| (a, b)).collect();
            let free = |t: &PlacedText| {
                let shape = t.polygon(0.0);
                own.iter().all(|&(a, b)| (0..4).all(|i| g::seg_seg_dist(a, b, shape[i], shape[(i + 1) % 4]) >= 1.0) && !g::seg_poly_hit(a, b, &shape))
            };
            let clean = |t: &PlacedText| self.text_conflicts(t, &mark.id, None).is_empty() && self.near_parts(&mark.id, &mark.kind, &[t.polygon(0.0)], &[], &[]).is_empty();
            let mut texts = mark.texts.clone();
            for text in &mut texts {
                if clean(text) {
                    continue;
                }
                let steps = || (-12..=12).map(|n| 1.5 * f64::from(n));
                let mut spots: Vec<Pt> = steps().flat_map(|x| steps().map(move |y| [x, y])).filter(|by| g::length(*by) <= 2.0 * FARTHEST).collect();
                spots.sort_by(|a, b| g::length(*a).total_cmp(&g::length(*b)));
                let near_end = |t: &PlacedText| own.iter().any(|&(a, b)| g::point_seg_dist(t.center(), a, b) <= FARTHEST);
                let moved = spots.into_iter().map(|by| PlacedText { origin: g::add(text.origin, by), ..text.clone() }).find(|t| near_end(t) && free(t) && clean(t));
                if let Some(moved) = moved {
                    *text = moved;
                }
            }
            let id = mark.id.clone();
            if let Some(mut mark) = self.unregister(&id) {
                mark.texts = texts;
                self.register(mark);
                if let Some(mark) = self.placed.pop() {
                    self.placed.insert(index, mark);
                }
            }
        }
    }

    fn settle_detail_letters(&mut self) {
        const FIRST: [f64; 16] = [45.0, 135.0, 315.0, 225.0, 20.0, 160.0, 70.0, 110.0, 340.0, 200.0, 290.0, 250.0, 0.0, 180.0, 90.0, 270.0];
        let circle = |info: &Map| -> Option<(Pt, f64)> { Some((from_value(info.get("circle_c")?.clone()).ok()?, info.get("circle_r")?.as_f64()?)) };
        for index in 0..self.placed.len() {
            let mark = &self.placed[index];
            let Some((c, r)) = circle(&mark.info).filter(|_| mark.kind == "detail_circle" && !mark.texts.is_empty()) else { continue };
            let clean = |t: &PlacedText| self.text_conflicts(t, &mark.id, None).is_empty() && self.near_parts(&mark.id, &mark.kind, &[t.polygon(0.0)], &[], &[]).is_empty();
            if clean(&mark.texts[0]) {
                continue;
            }
            let block = &mark.texts[0].block;
            let round = [1.2, 2.0].into_iter().flat_map(|off| (5..360).step_by(10).map(move |angle| (angle as f64, off)));
            let spots = FIRST.into_iter().map(|angle| (angle, 1.2)).chain(round);
            let clear = spots
                .map(|(angle, off)| block.clone().place(g::polar(c, r + off * block.height, angle), BlockAnchor::Center, 0.0))
                .find(clean);
            let id = mark.id.clone();
            if let Some(text) = clear
                && let Some(mut mark) = self.unregister(&id)
            {
                mark.texts[0] = on_text_layer(text);
                self.register(mark);
                if let Some(mark) = self.placed.pop() {
                    self.placed.insert(index, mark);
                }
            }
        }
    }
}

fn span(values: [f64; 4]) -> (f64, f64) {
    (values.into_iter().fold(f64::INFINITY, f64::min), values.into_iter().fold(f64::NEG_INFINITY, f64::max))
}

/// A centre line across the view with the two short parallel strokes at each end that mark a line of symmetry.
pub(super) fn symmetry_lines(placed: &mut Placed, rt: &ViewRT, vertical: bool, through: Pt) {
    const OVER: f64 = 4.0;
    let c = rt.to_sheet(through);
    let b = rt.bbox();
    let (from, to) = if vertical { ([c[0], b[1] - OVER], [c[0], b[3] + OVER]) } else { ([b[0] - OVER, c[1]], [b[2] + OVER, c[1]]) };
    let d = g::unit(g::sub(to, from));
    let n = g::perp(d);
    placed.lines.push((vec![from, to], Role::Center));
    for (end, inward) in [(from, 1.0), (to, -1.0)] {
        for k in [1.2, 2.4] {
            let p = g::add(end, g::mul(d, inward * k));
            placed.lines.push((vec![g::add(p, g::mul(n, -1.8)), g::add(p, g::mul(n, 1.8))], Role::Symbol));
        }
    }
}
