//! Distances of dimension lines from the outline and from each other.

use dimension_sheet::placed::Placed;
use dimension_sheet::value::{float, g};
use serde_json::Value;

use super::SheetCheck;
use crate::Finding;
use crate::values::word;

/// A straight dimension that stands on one side of its view.
struct Stacked<'a> {
    placed: &'a Placed,
    side: &'a str,
    offset: Option<f64>,
    /// How far it reaches along its side; None when that is not known.
    span: Option<(f64, f64)>,
}

impl<'a> Stacked<'a> {
    fn of(placed: &'a Placed) -> Option<Self> {
        let side = word(&placed.info, "side");
        if placed.kind != "linear" || !["top", "bottom", "left", "right"].contains(&side) {
            return None;
        }
        let axis = usize::from(!["top", "bottom"].contains(&side));
        let end = |key: &str| placed.dxf.as_ref()?.get(key)?.get(axis).and_then(Value::as_f64);
        let span = end("p1").zip(end("p2")).map(|(a, b)| (a.min(b), a.max(b)));
        Some(Stacked { placed, side, offset: placed.info.get("offset").and_then(|v| float(v).ok()), span })
    }
}

impl SheetCheck<'_> {
    pub(super) fn spacing(&mut self) {
        let style = &self.drawing.style;
        let first = style.first_offset;
        let stacked: Vec<Stacked> = self.layout.placed.iter().filter_map(Stacked::of).collect();
        for s in &stacked {
            if let Some(offset) = s.offset.filter(|o| *o < first - 0.3 && *o >= 0.0) {
                let id = &s.placed.id;
                let message = format!("The dimension line of {id} is {offset:.1} mm from the outline; the minimum is {} mm.", g(first));
                self.found.push(Finding::error("SPACING_FIRST", message).on(s.placed).fix(format!("move_item('{id}', offset={})", g(first))));
            }
        }
        let minimum = style.stack_gap.min(6.0) - 0.3;
        for (i, a) in stacked.iter().enumerate() {
            for b in &stacked[i + 1..] {
                if a.placed.view != b.placed.view || a.side != b.side {
                    continue;
                }
                let (Some((a_lo, a_hi)), Some((b_lo, b_hi))) = (a.span, b.span) else { continue };
                let gap = (a.offset.unwrap_or(0.0) - b.offset.unwrap_or(0.0)).abs();
                if gap < minimum && a_lo < b_hi - 0.05 && b_lo < a_hi - 0.05 {
                    let (one, two) = (&a.placed.id, &b.placed.id);
                    let message = format!("The dimension lines of {one} and {two} are {gap:.1} mm apart; the minimum is {} mm.", g(minimum + 0.3));
                    let fix = format!("move_item('{two}', side=None) to let it be placed automatically");
                    self.found.push(Finding::error("SPACING_STACK", message).on(b.placed).fix(fix).other(one));
                }
            }
        }
    }
}
