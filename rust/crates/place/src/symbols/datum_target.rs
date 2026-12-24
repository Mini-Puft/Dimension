//! Datum targets.

use std::sync::LazyLock;

use dimension_geom::geom2d::{self as g, Pt};
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::textblock::{BlockAnchor, TextBlock};
use dimension_sheet::{Map, Result};
use regex::Regex;

use super::{Decor, cross_at, end_leader_at, symbol_lines, upright};
use crate::item::{on, said, word};
use crate::pen::{Pen, lower_ends};

/// Room for the datum target circle, and what draws it at the end of the leader. `to_point` is the other end of a target
/// line; `scale` that of the view, for a target area.
pub(crate) fn datum_target_block<'a>(item: &'a Map, pen: &'a Pen, scale: f64, to_point: Option<Pt>) -> Result<(TextBlock, Decor<'a>)> {
    let h = pen.height(item)?;
    let label = pen.line(word(item, "label", "A1"), h);
    let size = pen.line(said(item, "size").unwrap_or(" ".into()), h * 0.85);
    let r = (1.9 * h).max(label.width / 2.0 + 0.8 * h).max(size.width / 2.0 + 0.8 * h);
    // The circle is centred on the leader's shoulder: the room kept for it is too.
    let room = pen.room(2.0 * r, 2.0 * r, r, h, &format!("datum target {}", word(item, "label", "")));
    let decor = move |placed: &mut Placed| {
        let line = &placed.lines[0].0;
        let (tip, end) = (line[0], line[line.len() - 1]);
        let (left, right) = lower_ends(&placed.texts[0]);
        // Towards the middle of the circle from the end the leader meets.
        let (near, sx) = if g::dist(end, left) < g::dist(end, right) { (left, 1.0) } else { (right, -1.0) };
        let c = [near[0] + sx * r, end[1]];
        end_leader_at(placed, [c[0] - sx * r, end[1]]);
        symbol_lines(placed, [g::arc_points(c, r, 0.0, 360.0, 4.0), vec![[c[0] - r, c[1]], [c[0] + r, c[1]]]]);
        placed.texts.push(upright(&label, [c[0], c[1] - r * 0.48], BlockAnchor::Center));
        if on(item, "size") {
            placed.texts.push(upright(&size, [c[0], c[1] + r * 0.45], BlockAnchor::Center));
        }
        placed.arrows.clear();
        if on(item, "movable") {
            // Movable datum target: a pointed beak on the circle, toward the leader.
            symbol_lines(placed, [vec![[c[0], c[1] + r], [c[0] - sx * 1.9 * r, c[1]], [c[0], c[1] - r]]]);
        }
        const CROSS: f64 = 1.2;
        match (word(item, "form", "point").as_str(), to_point) {
            ("line", Some(to)) => {
                // A target line: a phantom line on the surface, a cross at each end.
                placed.lines.push((vec![tip, to], Role::Phantom));
                symbol_lines(placed, [tip, to].into_iter().flat_map(|q| cross_at(q, CROSS)));
            }
            ("area", _) => target_area(item, placed, tip, scale),
            // The target point is marked with a cross, not an arrowhead.
            _ => symbol_lines(placed, cross_at(tip, CROSS)),
        }
    };
    Ok((room, Box::new(decor)))
}

/// A target area: a phantom circle of the stated size, hatched.
fn target_area(item: &Map, placed: &mut Placed, tip: Pt, scale: f64) {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+(?:[.,]\d+)?").expect("fixed pattern"));
    let size = said(item, "size").unwrap_or_default();
    let diameter = NUMBER.find(&size).and_then(|m| m.as_str().replace(',', ".").parse().ok()).unwrap_or(6.0);
    let r = (diameter / 2.0 * scale).max(1.0);
    placed.lines.push((g::arc_points(tip, r, 0.0, 360.0, 6.0), Role::Phantom));
    let step = (r / 3.0).max(1.0);
    let n = (r / step) as i32;
    #[expect(clippy::approx_constant, reason = "the slope of the hatching to four places, as drawn since the first version")]
    const D: f64 = 0.7071;
    let hatch = (-n..=n).map(|i| {
        let off = i as f64 * step;
        let half = (r * r - off * off).max(0.0).sqrt();
        vec![[tip[0] - D * off - D * half, tip[1] + D * off - D * half], [tip[0] - D * off + D * half, tip[1] + D * off + D * half]]
    });
    symbol_lines(placed, hatch);
}
