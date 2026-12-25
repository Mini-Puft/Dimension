//! Welding symbols. Shapes follow AWS A2.4:2020 Figure 4.1 (weld symbols) and Figure 4.2 (supplementary symbols).

use dimension_geom::geom2d::{self as g, Pt};
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::style::Standard;
use dimension_sheet::textblock::{BlockAnchor, TextBlock};
use dimension_sheet::{Map, Result, Value};

use super::{Decor, end_leader_at, symbol_lines, upright};
use crate::item::{groups, list, on, said, word};
use crate::pen::Pen;

pub const WELD_EXTRAS: [&str; 4] = ["melt_through", "consumable_insert", "backing_bar", "spacer"];
pub const WELDS: [&str; 19] = [
    "examine", "scarf", "melt_through", "consumable_insert", "edge", "fillet", "square", "v", "bevel", "u", "j", "flare_v", "flare_bevel", "plug", "spot", "seam", "backing", "surfacing", "stud",
];

/// Room between the parts of a symbol stacked over one another, and the height of a root opening, in letter heights.
const GAP: f64 = 0.4;
const SMALL: f64 = 0.75;
/// How high the arc of a convex or concave contour is, in letter heights.
const ARC: f64 = 0.3;

/// Size of the weld symbols: larger where a root opening is lettered inside, so that it stays off the strokes.
fn symbol_size(item: &Map, pen: &Pen, h: f64) -> f64 {
    said(item, "root_opening").map_or(1.5 * h, |t| (2.0 * h).max((pen.line(t, h * SMALL).width + 0.4 * h) / 0.44))
}

/// Strokes of one weld symbol standing on the reference line (sign +1 above, -1 below).
fn weld_shape(kind: &str, xm: f64, y: f64, s: f64, sign: f64) -> Vec<Vec<Pt>> {
    let x0 = xm - s / 2.0;
    let up = |dx: f64, dy: f64| [xm + dx, y + sign * dy];
    let above = sign > 0.0;
    let path = |points: &[(f64, f64)]| points.iter().map(|&(dx, dy)| up(dx * s, dy * s)).collect::<Vec<Pt>>();
    // Half a circle away from the reference line.
    let half_round = |c: Pt, r: f64| if above { g::arc_points(c, r, 0.0, 180.0, 15.0) } else { g::arc_points(c, r, 180.0, 360.0, 15.0) };
    let flare_right = || g::arc_points(up(0.75 * s, 0.55 * s), 0.6 * s, 118.0, 242.0, 15.0);
    let circle = || g::arc_points(up(0.0, 0.5 * s), 0.45 * s, 0.0, 360.0, 15.0);
    match kind {
        "fillet" => vec![vec![[x0, y], [x0, y + sign * s], [x0 + s, y]]],
        // A box standing on the line, divided down the middle.
        "edge" => vec![path(&[(-0.32, 0.0), (-0.32, 0.85), (0.32, 0.85), (0.32, 0.0)]), path(&[(0.0, 0.0), (0.0, 0.85)])],
        // Two sloping strokes (brazed joints). They run straight through the reference line, so the lower half leans the same way.
        "scarf" => [-0.55, -0.15].iter().map(|from| vec![up(from * s * sign, 0.0), up((from * s + 0.7 * s) * sign, s)]).collect(),
        "examine" => Vec::new(), // lettered, not drawn: see `Weld::examination`
        "backing_bar" => vec![path(&[(-0.7, 0.0), (-0.7, 0.5), (0.7, 0.5), (0.7, 0.0)])],
        "square" => vec![path(&[(-0.22, 0.0), (-0.22, 1.0)]), path(&[(0.22, 0.0), (0.22, 1.0)])],
        "v" => vec![path(&[(-0.5, 1.0), (0.0, 0.0), (0.5, 1.0)])],
        "bevel" => vec![vec![[x0, y], [x0, y + sign * s]], vec![[x0, y], [x0 + 0.85 * s, y + sign * s]]],
        "u" => {
            let (from, to) = if above { (180.0, 360.0) } else { (0.0, 180.0) };
            vec![path(&[(0.0, 0.0), (0.0, 0.45)]), g::arc_points(up(0.0, s), 0.55 * s, from, to, 20.0)]
        }
        "j" => {
            let (from, to) = if above { (270.0, 360.0) } else { (0.0, 90.0) };
            vec![vec![[x0, y], [x0, y + sign * s]], g::arc_points([x0, y + sign * s], 0.6 * s, from, to, 20.0)]
        }
        "flare_v" => vec![g::arc_points(up(-0.75 * s, 0.55 * s), 0.6 * s, -62.0, 62.0, 15.0), flare_right()],
        "flare_bevel" => vec![path(&[(-0.15, 0.0), (-0.15, 1.0)]), flare_right()],
        "plug" => vec![path(&[(-0.6, 0.0), (-0.6, 0.6), (0.6, 0.6), (0.6, 0.0)])],
        "melt_through" => {
            let outline = crate::view::closed(&half_round(up(0.0, 0.0), 0.5 * s));
            let filled = (1..8).map(|k| {
                let k = k as f64;
                let x = -0.5 * s + 0.12 * s * k;
                let rise = 0.12 * k - 0.5;
                vec![up(x, 0.0), up(x, (0.25 - rise * rise).max(0.0).sqrt() * s)]
            });
            std::iter::once(outline).chain(filled).collect()
        }
        "consumable_insert" => vec![path(&[(-0.4, 0.0), (-0.4, 0.8), (0.4, 0.8), (0.4, 0.0), (-0.4, 0.0)])],
        "backing" => vec![half_round(up(0.0, 0.0), 0.5 * s)],
        "surfacing" => vec![half_round(up(-0.45 * s, 0.0), 0.45 * s), half_round(up(0.45 * s, 0.0), 0.45 * s)],
        "stud" => {
            let k = 0.32 * s;
            vec![circle(), vec![up(-k, 0.5 * s - k), up(k, 0.5 * s + k)], vec![up(-k, 0.5 * s + k), up(k, 0.5 * s - k)]]
        }
        "seam" => vec![circle(), path(&[(-0.7, 0.33), (0.7, 0.33)]), path(&[(-0.7, 0.67), (0.7, 0.67)])],
        _ => vec![circle()], // spot
    }
}

/// How far a weld symbol of size 1 stands off the reference line.
fn tall(kind: &str) -> f64 {
    match kind {
        "plug" => 0.6,
        "surfacing" => 0.45,
        "backing" | "melt_through" => 0.5,
        "consumable_insert" => 0.8,
        "edge" => 0.85,
        _ => 1.0,
    }
}

/// The sides of the reference line a weld is on: -1 below it for the arrow side, 1 above it for the other side.
fn sides_of(item: &Map) -> &'static [f64] {
    match word(item, "side", "arrow").as_str() {
        "other" => &[1.0],
        "both" => &[-1.0, 1.0],
        _ => &[-1.0],
    }
}

/// Room for a welding symbol, and what draws it on the leader's reference line.
///
/// The layout is the AWS A2.4 one that ASME drawings use: the symbol hangs below the reference line for a weld on the
/// arrow side and stands above it for the other side, size to its left, length (and pitch) to its right, process or
/// specification in the tail.
pub(crate) fn weld_block<'a>(item: &'a Map, pen: &'a Pen) -> Result<(TextBlock, Decor<'a>)> {
    let h = pen.height(item)?;
    let s = symbol_size(item, pen, h);
    let lettered = |key: &str| said(item, key).map(|t| pen.line(t, h));
    let (size, length, tail) = (lettered("size"), lettered("weld_length"), lettered("tail"));
    let room_for = |block: &Option<TextBlock>| block.as_ref().map_or(0.0, |b| b.width + 0.8);
    // Further reference lines carry sizes and lengths of their own, under and over those of the first.
    let widest = |own: f64, key: &str| groups(item, "more_lines").filter_map(|extra| said(extra, key)).map(|t| pen.line(t, h).width + 0.8).fold(own, f64::max);
    let size_w = widest(room_for(&size), "size");
    let ref_w = (size_w + 1.6 * s + widest(room_for(&length), "length") + 4.0).max(16.0);
    let tail_w = tail.as_ref().map_or(0.0, |t| 2.5 + 1.0 + t.width);
    // Room above and below the reference line: the weld symbol, and beyond it the groove angle, the contour, the letter of
    // the finishing method and the count, as `draw` stacks them. The room is what the placement keeps clear of part lines
    // and other lettering.
    let sides = sides_of(item);
    let apart = GAP * h;
    let mut reach = s * tall(&word(item, "weld", "fillet")) + apart;
    if on(item, "groove_angle") {
        reach += 0.85 * h + apart;
    }
    if let Some(contour) = said(item, "contour") {
        reach += if contour == "flush" { apart } else { ARC * h + apart };
    }
    if on(item, "finish_method") {
        reach += 0.8 * h + apart;
    }
    let need = |sign: f64| if sides.contains(&sign) { reach } else { s + 0.5 };
    let (mut below, mut above) = (need(-1.0), need(1.0));
    if on(item, "count") {
        *(if sides[0] < 0.0 { &mut below } else { &mut above }) += apart + 0.85 * h;
    }
    above = above.max(list(item, "more_lines").len() as f64 * (2.6 * s + 1.0) + s + 0.5);
    let label = format!("weld {} {}", word(item, "weld", ""), word(item, "size", ""));
    let room = pen.room(ref_w + tail_w, below + above, below, h, label.trim());
    let weld = Weld { item, pen, h, s, sides, size, length, tail, size_w, ref_w };
    Ok((room, Box::new(move |placed| weld.draw(placed))))
}

struct Weld<'a> {
    item: &'a Map,
    pen: &'a Pen,
    h: f64,
    /// Size of the symbols.
    s: f64,
    sides: &'static [f64],
    size: Option<TextBlock>,
    length: Option<TextBlock>,
    tail: Option<TextBlock>,
    size_w: f64,
    /// Length of the reference line.
    ref_w: f64,
}

impl Weld<'_> {
    fn draw(&self, placed: &mut Placed) {
        let Weld { item, pen, h, s, sides, .. } = *self;
        let [.., elbow, end] = placed.lines[0].0[..] else { return };
        let sx = if end[0] >= elbow[0] { 1.0 } else { -1.0 };
        let y = end[1];
        let gap = pen.style.text_gap;
        let start = end[0] + sx * gap;
        let far = start + sx * self.ref_w;
        end_leader_at(placed, [far, y]);
        let (left, right) = (start.min(far), start.max(far));
        let xm = left + 2.0 + self.size_w + 0.8 * s;
        self.symbols(placed, xm, y);
        let beyond = self.beyond(placed, xm, y);
        if pen.style.standard == Standard::Iso && sides.len() == 1 {
            // ISO 2553: a dashed identification line on the side of the reference line away from the symbol.
            let off = -sides[0] * 1.2;
            placed.lines.push((vec![[left, y + off], [right, y + off]], Role::HiddenThin));
        }
        let sized = |placed: &mut Placed, size: Option<&TextBlock>, length: Option<&TextBlock>, y: f64, sign: f64| {
            let y = y + sign * (0.5 * s + 0.2);
            placed.texts.extend(size.map(|b| upright(b, [xm - 0.8 * s - 0.4, y], BlockAnchor::Right)));
            placed.texts.extend(length.map(|b| upright(b, [xm + 0.8 * s + 0.4, y], BlockAnchor::Left)));
        };
        for &sign in sides {
            // Welds on both sides are each dimensioned, on their own side of the reference line (AWS A2.4).
            sized(placed, self.size.as_ref(), self.length.as_ref(), y, sign);
        }
        if let Some(count) = said(item, "count") {
            // Number of spot, seam, stud, plug or slot welds: in parentheses on the same side as the symbol.
            let number = pen.line(format!("({count})"), h * 0.85);
            placed.texts.push(upright(&number, [xm, y + sides[0] * (beyond + 0.5 * number.height)], BlockAnchor::Center));
        }
        for (n, extra) in groups(item, "more_lines").enumerate() {
            // Further reference lines: operations done in order, the first on the line nearest the arrow.
            let y2 = y + (n + 1) as f64 * (2.6 * s + 1.0);
            let bend = start - sx * gap;
            symbol_lines(placed, [vec![[left, y2], [right, y2]], vec![[bend, y], [bend, y2], [start, y2]]]);
            let sides = sides_of(extra);
            for &sign in sides {
                if word(extra, "weld", "fillet") == "examine" {
                    let method = pen.line(word(extra, "method", "VT"), h);
                    placed.texts.push(upright(&method, [xm, y2 + sign * (0.5 * s + 0.3)], BlockAnchor::Center));
                    continue;
                }
                symbol_lines(placed, weld_shape(&word(extra, "weld", "fillet"), xm, y2, s, sign));
            }
            let lettered = |key: &str| said(extra, key).map(|t| pen.line(t, h));
            sized(placed, lettered("size").as_ref(), lettered("length").as_ref(), y2, sides[0]);
        }
        if let Some(tail) = &self.tail {
            symbol_lines(placed, [vec![[far + sx * 2.5, y + 2.2], [far, y], [far + sx * 2.5, y - 2.2]]]);
            placed.texts.push(upright(tail, [far + sx * 3.5, y], if sx > 0.0 { BlockAnchor::Left } else { BlockAnchor::Right }));
        }
        if on(item, "field") {
            // Field weld: a flag standing at the bend of the leader.
            symbol_lines(placed, [vec![elbow, [elbow[0], elbow[1] + 5.0]]]);
            placed.fills.push(vec![[elbow[0], elbow[1] + 5.0], [elbow[0] + sx * 3.0, elbow[1] + 4.0], [elbow[0], elbow[1] + 3.0]]);
        }
    }

    /// The weld symbol on each side, and the supplementary symbols.
    fn symbols(&self, placed: &mut Placed, xm: f64, y: f64) {
        let Weld { item, pen, h, s, sides, .. } = *self;
        let weld = word(item, "weld", "fillet");
        // Melt-through is a filled half circle.
        let bump = |sign: f64| if sign > 0.0 { g::arc_points([xm, y], 0.5 * s, 0.0, 180.0, 12.0) } else { g::arc_points([xm, y], 0.5 * s, 180.0, 360.0, 12.0) };
        for &sign in sides {
            if weld == "melt_through" {
                placed.fills.push(bump(sign));
            } else {
                symbol_lines(placed, weld_shape(&weld, xm, y, s, sign));
            }
        }
        // Supplementary symbols sit on the side of the reference line away from the weld symbol.
        let away = -sides[0];
        for extra in list(item, "supplementary").iter().filter_map(Value::as_str) {
            match extra {
                "melt_through" => placed.fills.push(bump(away)),
                "consumable_insert" | "backing_bar" => symbol_lines(placed, weld_shape(extra, xm, y, s, away)),
                "spacer" => {
                    // A rectangle centred on the reference line.
                    let (w, t) = (0.7 * s, 0.25 * s);
                    symbol_lines(placed, [vec![[xm - w, y - t], [xm + w, y - t], [xm + w, y + t], [xm - w, y + t], [xm - w, y - t]]]);
                }
                _ => {}
            }
        }
        let mut letter = |block: TextBlock, x: f64, off: f64| placed.texts.extend(sides.iter().map(|sign| upright(&block, [x, y + sign * off], BlockAnchor::Center)));
        if weld == "examine" {
            // Nondestructive examination symbol (AWS A2.4, Clause 17): the method letters take the place of a weld symbol.
            letter(pen.line(word(item, "method", "VT"), h), xm, 0.5 * s + 0.3);
        }
        if let Some(opening) = said(item, "root_opening") {
            // Inside the symbol, where it is wide enough to keep the figure off its strokes.
            let block = pen.line(opening, h * SMALL);
            let (half, wide) = (0.5 * block.height, block.width + 0.4 * h);
            let spacer = list(item, "supplementary").iter().any(|e| e.as_str() == Some("spacer"));
            let (x, off) = match weld.as_str() {
                "v" => (xm, wide + half),
                "bevel" => (xm - 0.5 * s + 0.5 * wide, wide / 0.85 + half),
                "square" if spacer => (xm, 0.25 * s + 0.2 * h + half),
                "plug" => (xm, 0.3 * s),
                "u" => (xm, 0.45 * s + 0.25 * h + half),
                "j" => (xm - 0.2 * s, 0.45 * s + 0.25 * h + half),
                _ => (xm, 0.5 * s),
            };
            letter(block, x, off);
        }
    }

    /// Beyond the weld symbol, outward from the reference line and each clear of the last: the groove angle, then the
    /// contour of the finished face, then the letter of the finishing method. Returns how far out they reach.
    fn beyond(&self, placed: &mut Placed, xm: f64, y: f64) -> f64 {
        let Weld { item, pen, h, s, sides, .. } = *self;
        let apart = GAP * h;
        let mut at = s * tall(&word(item, "weld", "fillet")) + apart;
        if let Some(angle) = said(item, "groove_angle") {
            let block = pen.line(angle, h * 0.85);
            placed.texts.extend(sides.iter().map(|sign| upright(&block, [xm, y + sign * (at + 0.5 * block.height)], BlockAnchor::Center)));
            at += block.height + apart;
        }
        if let Some(contour) = said(item, "contour") {
            for sign in sides {
                let yc = y + sign * at;
                if contour == "flush" {
                    symbol_lines(placed, [vec![[xm - 0.8 * h, yc], [xm + 0.8 * h, yc]]]);
                } else {
                    // An arc no wider than the symbol, all of it beyond `at`.
                    let bulge = if contour == "convex" { *sign } else { -sign };
                    let r = ARC * h / (1.0 - 35f64.to_radians().cos());
                    let crown = if bulge * sign > 0.0 { at + ARC * h } else { at };
                    let from = if bulge > 0.0 { 55.0 } else { 235.0 };
                    symbol_lines(placed, [g::arc_points([xm, y + sign * crown - bulge * r], r, from, from + 70.0, 10.0)]);
                }
            }
            at += if contour == "flush" { apart } else { ARC * h + apart };
        }
        if let Some(method) = said(item, "finish_method") {
            // How the weld face is finished (G grind, M machine, C chip ...), lettered beyond the contour.
            let block = pen.line(method, h * 0.8);
            placed.texts.extend(sides.iter().map(|sign| upright(&block, [xm, y + sign * (at + 0.5 * block.height)], BlockAnchor::Center)));
            at += block.height + apart;
        }
        at
    }
}

