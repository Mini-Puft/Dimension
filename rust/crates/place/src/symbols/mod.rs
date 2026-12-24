//! Symbols that hang on a leader: each gives a block of the room it needs, and what draws it once the leader is placed.

pub mod balloon;
pub mod datum_target;
pub mod finish;
pub mod weld;

use dimension_geom::geom2d::Pt;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::textblock::{BlockAnchor, PlacedText, TextBlock};

/// Draws a symbol where the leader has left room for it.
pub(crate) type Decor<'a> = Box<dyn Fn(&mut Placed) + 'a>;

/// Moves the end of the leader's own line, its first line.
fn end_leader_at(placed: &mut Placed, end: Pt) {
    if let Some(last) = placed.lines[0].0.last_mut() {
        *last = end;
    }
}

fn symbol_lines(placed: &mut Placed, lines: impl IntoIterator<Item = Vec<Pt>>) {
    placed.lines.extend(lines.into_iter().map(|line| (line, Role::Symbol)));
}

/// A cross standing on its corners, half as wide as `k` says.
fn cross_at(p: Pt, k: f64) -> [Vec<Pt>; 2] {
    [vec![[p[0] - k, p[1] - k], [p[0] + k, p[1] + k]], vec![[p[0] - k, p[1] + k], [p[0] + k, p[1] - k]]]
}

/// A block set upright with its middle, or the middle of one end, at a point.
fn upright(block: &TextBlock, p: Pt, anchor: BlockAnchor) -> PlacedText {
    block.clone().place(p, anchor, 0.0)
}
