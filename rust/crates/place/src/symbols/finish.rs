//! Surface texture symbols, laid out as ASME Y14.36 Figure 4-2.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::textblock::{BlockAnchor, BlockStyle, PlacedText, TextBlock, plain_lines};
use dimension_sheet::value::text;
use dimension_sheet::{Map, Result};

use super::{Decor, symbol_lines};
use crate::item::{groups, list, on, said};
use crate::pen::{Pen, lower_ends};

/// Lean of the legs of the symbol: 30 degrees from upright.
pub(crate) fn lean() -> f64 {
    30f64.to_radians().tan()
}

/// The requirement rows lettered under the line of the symbol (ASME Y14.36 Figure 4-2, positions a/b/c/d).
pub fn finish_rows(item: &Map) -> Vec<String> {
    let rows: Vec<String> = list(item, "requirements").iter().map(text).filter(|r| !r.trim().is_empty()).collect();
    if !rows.is_empty() {
        return rows;
    }
    if let Some(own) = said(item, "text") {
        return own.split('\n').map(Into::into).collect();
    }
    let Some(ra) = item.get("ra").filter(|v| !v.is_null()).map(text).filter(|ra| !ra.is_empty()) else { return Vec::new() };
    let parts: Vec<String> = said(item, "band").into_iter().chain([format!("Ra {ra}")]).chain(said(item, "evaluation")).collect();
    vec![parts.join(" / ")]
}

/// The requirement written out the text way of ASME Y14.36 para. 4.6: rows // lay / removal / process.
pub fn finish_text(item: &Map) -> String {
    let rows = finish_rows(item).join(" // ");
    let tail: Vec<String> = said(item, "lay").into_iter().chain(said(item, "process")).collect();
    [rows, tail.join(" / ")].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" // ")
}

fn applies_round(item: &Map) -> bool {
    on(item, "all_around") || on(item, "all_over")
}

/// Does the symbol carry values, so that it must read from the bottom of the sheet or from the right?
pub(crate) fn carries_values(item: &Map) -> bool {
    !finish_rows(item).is_empty() || on(item, "process") || on(item, "lay") || on(item, "label") || applies_round(item)
}

/// Blocks and sizes of a symbol.
pub(crate) struct Parts {
    pub rows: Option<TextBlock>,
    pub process: Option<TextBlock>,
    pub lay: Option<TextBlock>,
    /// Height of the long leg.
    pub tall: f64,
    /// Where the rows start.
    pub x0: f64,
    /// Length of the line at the top of the long leg; 0 for the bare symbol.
    pub line: f64,
}

impl Parts {
    pub fn new(item: &Map, h: f64, pen: &Pen) -> Parts {
        let k = lean();
        let set = |t: String| pen.block(&plain_lines(&t), h, BlockStyle::default());
        let rows = finish_rows(item);
        let rows = (!rows.is_empty()).then(|| set(rows.join("\n")));
        let (process, lay) = (said(item, "process").map(set), said(item, "lay").map(set));
        let (over, round) = (on(item, "all_over"), applies_round(item));
        let tall = (2.9 * h).max(rows.as_ref().map_or(0.0, |b| b.height + 0.6 + 0.45 * h));
        let mut x0 = tall * k + 1.0 + if over { 0.7 * h } else if round { 0.45 * h } else { 0.0 };
        if let (Some(lay), Some(rows)) = (&lay, &rows)
            && tall - 0.6 - rows.height < 1.25 * h
        {
            // The bottom row comes down beside the lay symbol: the rows start to the right of it.
            x0 = x0.max(1.1 * h * k + 0.9 + lay.width + 0.8);
        }
        let mut line = 0.0;
        if rows.is_some() || process.is_some() || round {
            let noted = process.as_ref().map_or(0.0, |p| p.width + if round { 2.6 } else { 0.0 });
            let reach = rows.as_ref().map_or(0.0, |b| b.width).max(noted).max(2.0 * h);
            line = (x0 - tall * k) + reach + 1.0;
        }
        Parts { rows, process, lay, tall, x0, line }
    }

    /// Width from the short leg to the end of the line or of the rows.
    fn width(&self, h: f64) -> f64 {
        let k = lean();
        1.4 * h * k + 0.5 + (self.tall * k + self.line).max(self.x0 + self.rows.as_ref().map_or(0.0, |b| b.width)) + 1.0
    }
}

/// A symbol standing on a point: its lines and its lettering.
pub(crate) struct Shapes {
    pub lines: Vec<Vec<Pt>>,
    pub texts: Vec<PlacedText>,
}

impl Shapes {
    pub fn add_to(self, placed: &mut Placed) {
        symbol_lines(placed, self.lines);
        placed.texts.extend(self.texts);
    }

    /// Every corner of its lines, and of its lettering with some room round it.
    pub fn points(&self, grow: f64) -> impl Iterator<Item = Pt> + '_ {
        self.lines.iter().flatten().copied().chain(self.texts.iter().flat_map(move |t| t.polygon(grow)))
    }

    pub fn segments(&self) -> impl Iterator<Item = (Pt, Pt)> + '_ {
        self.lines.iter().flat_map(|line| line.windows(2)).map(|w| (w[0], w[1]))
    }
}

/// The symbol standing on `tip`, turned by `rot` degrees.
pub(crate) fn finish_shapes(item: &Map, h: f64, tip: Pt, rot: f64, pen: &Pen) -> Shapes {
    let short = 1.4 * h;
    let k = lean();
    let parts = Parts::new(item, h, pen);
    let Parts { tall, x0, line, .. } = parts;
    let top = [tall * k, tall];
    let mut legs = vec![[-short * k, short], [0.0, 0.0], top];
    if line != 0.0 {
        legs.push([top[0] + line, tall]);
    }
    let mut local = vec![legs];
    match item.get("machining").map_or("required".into(), text).as_str() {
        "required" => local.push(vec![[-short * k, short], [short * k, short]]),
        "prohibited" => local.push(g::arc_points([0.0, short * 0.62], short * 0.36, 0.0, 360.0, 15.0)),
        _ => {}
    }
    if applies_round(item) {
        // Surface application modifier at the meeting of the long leg and the line (Figures 5-2 and 5-3).
        local.push(g::arc_points(top, 0.4 * h, 0.0, 360.0, 20.0));
        if on(item, "all_over") {
            local.push(g::arc_points(top, 0.65 * h, 0.0, 360.0, 15.0));
        }
    }
    let place = |p: Pt| g::add(tip, g::rotate(p, rot, [0.0, 0.0]));
    let set = |block: TextBlock, p: Pt| block.place(place(p), BlockAnchor::BottomLeft, rot);
    let lines = local.into_iter().map(|line| line.into_iter().map(place).collect()).collect();
    let mut texts = Vec::new();
    if let Some(rows) = parts.rows {
        let y = tall - 0.6 - rows.height;
        texts.push(set(rows, [x0, y]));
    }
    if let Some(process) = parts.process {
        let lift = if applies_round(item) { 0.75 * h } else { 0.0 };
        texts.push(set(process, [top[0] + 1.0 + lift, tall + 0.5]));
    }
    if let Some(lay) = parts.lay {
        // (lifted so the letter stands clear of the line that shows the surface: it must not read as touching it)
        texts.push(set(lay, [1.1 * h * k + 0.9, 0.1 + 0.3 * h]));
    }
    if let Some(label) = said(item, "label") {
        // A letter over the vee: the requirement is spelled out against the same letter in a note (Figure 4-4).
        let tag = pen.block(&plain_lines(&label), h * 0.9, BlockStyle::default());
        let x = -tag.width / 2.0;
        texts.push(set(tag, [x, short + 0.5]));
    }
    if texts.is_empty() {
        texts.push(set(pen.line(" ", h), [top[0] + 1.0, tall - 0.6 - h]));
    }
    Shapes { lines, texts }
}

/// Room for a texture symbol on a leader, and what draws it where the leader text would go.
pub(crate) fn finish_block<'a>(item: &'a Map, pen: &'a Pen) -> Result<(TextBlock, Decor<'a>)> {
    let h = pen.height(item)?;
    let k = lean();
    let parts = Parts::new(item, h, pen);
    let noted = |p: &Parts| p.process.as_ref().map_or(0.0, |b| b.height + 0.5);
    let own_h = parts.tall + noted(&parts) + if groups(item, "operations").next().is_some() { 1.8 } else { 0.5 };
    // Earlier operations with the room each takes along the leader and its width. The last operation is nearest the
    // surface, the first one farthest along the leader.
    let mut steps: Vec<(&Map, f64, f64)> = groups(item, "operations")
        .map(|op| {
            let p = Parts::new(op, h, pen);
            (op, p.tall + noted(&p) + 2.0, p.width(h))
        })
        .collect();
    steps.reverse();
    let width = steps.iter().map(|(_, _, w)| *w).fold(parts.width(h), f64::max);
    let height = own_h + num::sum(steps.iter().map(|(_, step, _)| *step));
    let room = TextBlock::spacer(width, height, h, &format!("finish {}", finish_text(item)), &pen.lettering);
    let decor = move |placed: &mut Placed| {
        let base = placed.texts[0].at([1.4 * h * k + 0.5, 0.0]);
        let (left, right) = lower_ends(&placed.texts[0]);
        // Carry the shoulder under the symbol so the symbol stands on a line.
        let run = placed.lines[0].0.clone();
        let end = run[run.len() - 1];
        let far = if g::dist(end, left) < g::dist(end, right) { right } else { left };
        placed.lines[0].0.push([far[0], end[1]]);
        finish_shapes(item, h, [base[0], base[1] + (end[1] - left[1])], 0.0, pen).add_to(placed);
        if steps.is_empty() {
            return;
        }
        // Successive operations share the one leader (ASME Y14.36 Figure 6-2 b): the leader runs on past the bend and each
        // earlier operation stands on its own short line off it.
        let (tip, elbow) = (run[0], if run.len() > 2 { run[1] } else { end });
        let mut u = g::unit(g::sub(elbow, tip));
        if u[1].abs() < 0.35 {
            u = g::unit([u[0] * 0.5, if u[1] >= 0.0 { 1.0 } else { -1.0 }]);
        }
        let sign = if far[0] >= end[0] { 1.0 } else { -1.0 };
        let (mut at, mut rise) = (elbow, own_h);
        for &(op, step, wide) in &steps {
            at = g::add(at, g::mul(u, rise / u[1].abs()));
            rise = step;
            let reach = [at[0] + sign * wide, at[1]];
            symbol_lines(placed, [vec![at, reach]]);
            finish_shapes(op, h, [at[0].min(reach[0]) + 1.4 * h * k + 0.5, at[1]], 0.0, pen).add_to(placed);
        }
        placed.lines.push((vec![elbow, at], Role::Symbol));
    };
    Ok((room, Box::new(decor)))
}
