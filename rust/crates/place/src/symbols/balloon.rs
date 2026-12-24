//! Item balloons.

use dimension_geom::geom2d as g;
use dimension_sheet::placed::Placed;
use dimension_sheet::textblock::{BlockAnchor, TextBlock};
use dimension_sheet::{Map, Result};

use super::{Decor, end_leader_at, symbol_lines, upright};
use crate::item::word;
use crate::pen::Pen;

/// Room for an item balloon, and what draws the circle and its number.
pub(crate) fn balloon_block<'a>(item: &'a Map, pen: &'a Pen) -> Result<(TextBlock, Decor<'a>)> {
    let h = pen.height(item)?;
    let number = pen.line(word(item, "number", "1"), h * 1.15);
    let r = (1.7 * h).max(number.width / 2.0 + 0.7 * h);
    let room = pen.room(2.0 * r, 2.0 * r, r, h, &format!("balloon {}", word(item, "number", "")));
    let gap = pen.style.text_gap;
    let decor = move |placed: &mut Placed| {
        let [.., elbow, end] = placed.lines[0].0[..] else { return };
        let sx = if end[0] >= elbow[0] { 1.0 } else { -1.0 };
        let c = [end[0] + sx * (gap + r), end[1]];
        end_leader_at(placed, [c[0] - sx * r, end[1]]);
        symbol_lines(placed, [g::arc_points(c, r, 0.0, 360.0, 4.0)]);
        placed.texts.push(upright(&number, c, BlockAnchor::Center));
    };
    Ok((room, Box::new(decor)))
}
