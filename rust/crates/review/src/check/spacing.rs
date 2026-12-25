//! Distances of dimension lines from the outline and from each other.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::value::{float, g as short};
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

/// So much empty space between a dimension line and the next thing towards its part is more than it needs in any case.
const FAR: f64 = 20.0;

impl SheetCheck<'_> {
    /// A dimension stands near what it measures: with nothing at all on a wide strip on its inner side it could stand nearer.
    fn stands_far(&mut self, s: &Stacked) {
        let Some(bounds) = s.placed.bounds().filter(|_| s.offset.is_some_and(|o| o > FAR)) else { return };
        let axis = usize::from(["top", "bottom"].contains(&s.side));
        let outwards = ["top", "right"].contains(&s.side);
        let line: Vec<Pt> = s.placed.segments(Some(&[Role::Dim])).flat_map(|(a, b, _)| [a, b]).collect();
        let Some((at, span)) = line.first().map(|p| p[axis]).zip(s.span) else { return };
        // As wide as the dimension with its value, and from its line inwards.
        let mut strip = [bounds[0], bounds[1], bounds[2], bounds[3]];
        (strip[1 - axis], strip[3 - axis]) = (strip[1 - axis].min(span.0), strip[3 - axis].max(span.1));
        (strip[axis], strip[axis + 2]) = if outwards { (at - FAR, at) } else { (at, at + FAR) };
        let own = |id: &str| id == s.placed.id;
        let passes = |role: Role| [Role::Ext, Role::Center, Role::CenterSolid].contains(&role);
        let layout = self.layout;
        // (the grid hands over what is near the strip: whether it reaches into it is looked at here)
        let within = |a: Pt, b: Pt| g::box_overlap(g::box_of(&[a, b]), strip, 0.0);
        let taken = layout.part.near_box(strip).into_iter().any(|p| within(p.a, p.b))
            || layout.ann.near_box(strip).into_iter().any(|a| !own(&a.tag.item) && !passes(a.tag.role) && within(a.a, a.b))
            || self.lettered.iter().any(|t| !own(&t.placed.id) && g::box_overlap(t.bounds, strip, 0.0));
        if !taken {
            let id = &s.placed.id;
            let message = format!("The dimension line of {id} stands {:.0} mm from the outline, and the {FAR:.0} mm inside it are empty. A dimension stands near what it measures.", s.offset.unwrap_or(0.0));
            self.found.push(Finding::warning("DIM_FAR", message).on(s.placed).fix(format!("move_item('{id}', offset={})", short(self.drawing.style.first_offset))));
        }
    }

    pub(super) fn spacing(&mut self) {
        let style = &self.drawing.style;
        let first = style.first_offset;
        let stacked: Vec<Stacked> = self.layout.placed.iter().filter_map(Stacked::of).collect();
        for s in &stacked {
            if let Some(offset) = s.offset.filter(|o| *o < first - 0.3 && *o >= 0.0) {
                let id = &s.placed.id;
                let message = format!("The dimension line of {id} is {offset:.1} mm from the outline; the minimum is {} mm.", short(first));
                self.found.push(Finding::error("SPACING_FIRST", message).on(s.placed).fix(format!("move_item('{id}', offset={})", short(first))));
            }
        }
        for s in &stacked {
            self.stands_far(s);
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
                    let message = format!("The dimension lines of {one} and {two} are {gap:.1} mm apart; the minimum is {} mm.", short(minimum + 0.3));
                    let fix = format!("move_item('{two}', side=None) to let it be placed automatically");
                    self.found.push(Finding::error("SPACING_STACK", message).on(b.placed).fix(fix).other(one));
                }
            }
        }
    }
}
