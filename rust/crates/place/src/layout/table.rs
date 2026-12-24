//! Tables.

use std::collections::HashSet;

use dimension_geom::num::sum;
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::textblock::{Align, BlockAnchor, BlockStyle, PlacedText, TextBlock, plain_lines, wrap_text};
use dimension_sheet::value::{Fault, float, int, text};
use dimension_sheet::{Map, Result, Value};
use indexmap::IndexMap;

use super::Layout;
use super::fixed::number_or;
use crate::item::{list, number, said, word};

/// Row and column.
type Cell = (usize, usize);

/// Cells that run over several columns, with how many, and the cells they swallow.
fn spans_of(item: &Map, rows: usize, columns: usize) -> Result<(IndexMap<Cell, usize>, HashSet<Cell>)> {
    let (mut spans, mut covered) = (IndexMap::new(), HashSet::new());
    for span in list(item, "spans") {
        let part = |n: usize| span.get(n).map_or(Err(Fault::Shape), int);
        let (r, c, n) = (part(0)?, part(1)?, part(2)?);
        if (0..rows as i64).contains(&r) && (0..columns as i64).contains(&c) && n > 1 {
            let (r, c) = (r as usize, c as usize);
            let n = (n as usize).min(columns - c);
            spans.insert((r, c), n);
            covered.extend((c + 1..c + n).map(|k| (r, k)));
        }
    }
    Ok((spans, covered))
}

fn on_text_layer(mut text: PlacedText) -> PlacedText {
    text.layer = "TEXT".into();
    text
}

impl Layout {
    pub(super) fn place_table(&self, item: &Map) -> Result<Option<Placed>> {
        let h = number(item, "height")?.unwrap_or(self.style().text_h);
        let mut rows: Vec<Vec<String>> = list(item, "rows").iter().filter_map(Value::as_array).map(|row| row.iter().map(text).collect()).collect();
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return Ok(None);
        }
        rows.iter_mut().for_each(|row| row.resize(columns, String::new()));
        // A cell may span columns: spans holds [row, first column, number of columns], counted from 0.
        let (spans, covered) = spans_of(item, rows.len(), columns)?;
        let set = |cell: &str, align| self.pen.block(&plain_lines(cell), h, BlockStyle { align, boxed: false, line_gap: 0.5 });
        let first_align = |cell: &Cell| if spans.contains_key(cell) { Align::Center } else { Align::Left };
        let mut blocks: IndexMap<Cell, TextBlock> = IndexMap::new();
        for (r, row) in rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate().filter(|(c, cell)| !cell.is_empty() && !covered.contains(&(r, *c))) {
                blocks.insert((r, c), set(cell, first_align(&(r, c))));
            }
        }
        let pad = 1.2 * h;
        let mut widths = list(item, "col_widths").iter().map(float).collect::<std::result::Result<Vec<f64>, Fault>>()?;
        if widths.is_empty() {
            let widest = |c: usize| (0..rows.len()).filter(|&r| !spans.contains_key(&(r, c))).filter_map(|r| blocks.get(&(r, c))).map(|b| b.width).fold(h, f64::max);
            widths = (0..columns).map(|c| widest(c) + 2.0 * pad).collect();
            for (&(r, c), &n) in &spans {
                let Some(block) = blocks.get(&(r, c)) else { continue };
                let short = block.width + 2.0 * pad - sum(widths[c..c + n].iter().copied());
                if short > 0.0 {
                    widths[c..c + n].iter_mut().for_each(|w| *w += short / n as f64);
                }
            }
        }
        let last = widths[widths.len() - 1];
        widths.resize(widths.len().max(columns), last);
        let base_h = number(item, "row_height")?.unwrap_or(2.4 * h);
        let tallest = |r: usize| (0..columns).filter_map(|c| blocks.get(&(r, c))).map(|b| b.height + 1.2 * h).fold(base_h, f64::max);
        let (x0, top) = (number_or(item, "x", 20.0)?, number_or(item, "y", 200.0)?);
        let total = sum(widths.iter().copied());
        let running = |start: f64, steps: Vec<f64>| {
            let mut at = start;
            std::iter::once(start).chain(steps.into_iter().map(move |step| { at += step; at })).collect::<Vec<f64>>()
        };
        let xs = running(x0, widths);
        let ys = running(top, (0..rows.len()).map(|r| -tallest(r)).collect());

        let mut placed = Placed::new(item_id(item), "table", None);
        if let Some(title) = said(item, "title") {
            // The heading keeps to the width of its table: lettered a size larger where it fits, else at the table's own
            // size and broken into lines.
            let mut block = self.pen.line(title.as_str(), h * 1.3);
            if block.width > total + 1e-6 {
                block = set(&wrap_text(&title, h, total.max(12.0 * h), &self.pen.lettering), Align::Left);
            }
            placed.texts.push(on_text_layer(block.place([x0, top + 0.8 * h], BlockAnchor::BottomLeft, 0.0)));
        }
        let head = dimension_sheet::value::filled(item, "header_rows").map(int).transpose()?.unwrap_or(1).max(1) as usize;
        let grid = word(item, "grid", "full");
        for (r, &y) in ys.iter().enumerate() {
            if matches!(grid.as_str(), "full" | "rows") || r == 0 || r == head || r == rows.len() {
                placed.lines.push((vec![[x0, y], [x0 + total, y]], Role::Frame));
            }
        }
        if grid == "full" {
            for (c, &x) in xs.iter().enumerate().take(columns + 1) {
                // A boundary is broken where a spanning cell swallows it.
                let mut from = None;
                for r in 0..rows.len() {
                    let inside = covered.contains(&(r, c));
                    if !inside {
                        from.get_or_insert(r);
                    }
                    if inside || r == rows.len() - 1 {
                        let to = if inside { r } else { r + 1 };
                        placed.lines.extend(from.take().map(|from: usize| (vec![[x, ys[from]], [x, ys[to]]], Role::Frame)));
                    }
                }
            }
        }
        let align = list(item, "align");
        for ((r, c), mut block) in blocks {
            let n = spans.get(&(r, c)).copied().unwrap_or(1);
            let how = if n > 1 || (r < head && block.rows.len() > 1) {
                Align::Center
            } else if align.is_empty() {
                if c == 0 { Align::Left } else { Align::Right }
            } else {
                Align::from_word(align.get(c).and_then(Value::as_str).unwrap_or("left"))
            };
            if how != first_align(&(r, c)) {
                block = set(&rows[r][c], how);
            }
            let (left, right) = (xs[c], xs[c + n]);
            let mid = (ys[r] + ys[r + 1]) / 2.0;
            let text = match how {
                Align::Right => block.place([right - pad, mid], BlockAnchor::Right, 0.0),
                Align::Center => block.place([(left + right) / 2.0, mid], BlockAnchor::Center, 0.0),
                Align::Left => block.place([left + pad, mid], BlockAnchor::Left, 0.0),
            };
            placed.texts.push(on_text_layer(text));
        }
        Ok(Some(placed))
    }
}
