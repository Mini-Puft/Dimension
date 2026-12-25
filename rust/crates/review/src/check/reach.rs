//! Leaders that run further than they need to, and why.

use dimension_document::Result;
use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::min_by;
use dimension_place::ViewRT;
use dimension_sheet::placed::{Placed, Role};

use super::{SheetCheck, first_line, is_on_leader, leader_of};
use crate::Finding;

/// The strip beside a view that is too narrow for a callout.
struct Tight {
    side: &'static str,
    /// Which axis a move away from that side runs along.
    upright: bool,
    free: f64,
    wanted: f64,
}

impl SheetCheck<'_> {
    pub(super) fn long_leaders(&mut self) -> Result<()> {
        for placed in self.layout.placed.iter().filter(|p| is_on_leader(&p.kind)) {
            let Some(line @ [tip, _, ..]) = leader_of(placed).map(Vec::as_slice) else { continue };
            let rt = self.view_of(placed);
            // A feature in the middle of a part needs a leader long enough to reach the outline: that much is not "too long".
            let need = rt.map_or(0.0, |rt| {
                let b = rt.bbox();
                (tip[0] - b[0]).min(b[2] - tip[0]).min(tip[1] - b[1]).min(b[3] - tip[1]).max(0.0)
            });
            let reach = g::polyline_length(&line[..2]);
            let longest = dimension_place::longest_leader(need, self.drawing.style.text_h);
            if reach <= longest {
                continue;
            }
            let id = &placed.id;
            // One that goes round what stands nearer is as long as it has to be.
            if reach <= 1.5 * longest && self.sheet.item(id).is_some_and(|item| !self.layout.clear_way_within(item, longest)) {
                continue;
            }
            let view = placed.view.as_deref().filter(|v| !v.is_empty()).map(|v| self.drawing.find_view(v)).transpose()?.map(|(_, view)| view);
            let parent = view.filter(|v| v.kind == "detail").and_then(|v| v.parent.as_deref()).filter(|p| !p.is_empty());
            let better = parent.map_or(String::new(), |p| format!(" The same feature may read better in view {p}, where it is not cut off by the detail circle."));
            let mut room = String::new();
            let mut fix = format!("move_item(item='{id}', angle=<toward the nearest clear space>, length=<shorter>), or put this callout on a view where the feature lies nearer the edge");
            if let Some(Tight { side, upright, free, wanted }) = rt.and_then(|rt| self.no_room_beside(placed, rt, *tip)) {
                let edge = if free < 0.0 { "title block" } else { "border" };
                room = format!(" There is no room for it between the view and the {edge} on the {side} side, nearest its feature: {:.0} mm are free beyond what already stands there and the callout needs about {wanted:.0} mm. Move the view away from that edge with move_view, or draw the views at a smaller scale.", free.max(0.0));
                let (axis, sign) = (if upright { "dy" } else { "dx" }, if ["bottom", "left"].contains(&side) { '+' } else { '-' });
                let by = (wanted - free.max(0.0)).max(5.0);
                fix = format!("move_view(view='{}', {axis}=<{sign}{by:.0} or more>) to make room on the {side} side, or set_view with a smaller scale; then the callout is placed again by itself", placed.view.as_deref().unwrap_or("None"));
            }
            let message = format!("The leader of {id} ({}) runs {reach:.0} mm to its text.{better}{room}", first_line(placed));
            self.found.push(Finding::warning("LEADER_LONG", message).on(placed).fix(fix));
        }
        Ok(())
    }

    /// Why a callout stands far from its feature: on the side of the view nearest the feature, the strip between what
    /// already stands there (stacked dimensions and other lettering of that view) and the border is too narrow for it.
    /// None when there is room (the long leader then has another cause).
    fn no_room_beside(&self, placed: &Placed, rt: &ViewRT, tip: Pt) -> Option<Tight> {
        let corners: Vec<Pt> = placed.texts.iter().flat_map(|t| t.polygon(0.0)).collect();
        if corners.is_empty() {
            return None;
        }
        let (b, border) = (rt.bbox(), self.layout.border);
        // Each side with the way out from the view, the axis it runs along, and the edges of the view and of the sheet.
        let sides = [("bottom", -1.0, 1, b[1], border[1]), ("top", 1.0, 1, b[3], border[3]), ("left", -1.0, 0, b[0], border[0]), ("right", 1.0, 0, b[2], border[2])];
        let (side, out, across, edge, limit) = min_by(sides, |&(_, out, axis, edge, _)| (edge - tip[axis]) * out)?;
        let along = 1 - across;
        let text = g::box_of(&corners);
        let wanted = text[across + 2] - text[across] + 12.0; // the lettering, a short leader and clearances
        let (lo, hi) = (tip[along] - 40.0, tip[along] + 40.0);
        let mut taken = edge;
        for other in self.layout.placed.iter().filter(|o| o.id != placed.id && o.view == placed.view) {
            for (a, c, _) in other.segments(Some(&[Role::Dim])) {
                let beside = a[along].max(c[along]) < lo || a[along].min(c[along]) > hi || (a[across] - c[across]).abs() > 0.5;
                if !beside && (a[across] - edge) * out > 0.0 && (a[across] - taken) * out > 0.0 {
                    taken = a[across];
                }
            }
        }
        let free = (limit - taken) * out;
        let has_room = (limit - edge) * out >= wanted + 45.0 || free >= wanted;
        (!has_room).then_some(Tight { side, upright: across == 1, free, wanted })
    }
}
