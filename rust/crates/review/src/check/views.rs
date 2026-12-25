//! Where the views stand: inside the border, clear of each other, in line with the view they are projected from.

use dimension_document::Result;
use dimension_geom::geom2d::{self as g, Box2};
use dimension_geom::vec::dot;
use dimension_place::revision_box;
use dimension_sheet::placed::Placed;
use serde_json::Value;

use super::{SheetCheck, move_it};
use crate::Finding;
use crate::values::is_set;

/// Sums of mm are not exact: a hundredth of a millimetre of slack.
const SLACK: f64 = -0.01;

impl SheetCheck<'_> {
    pub(super) fn views(&mut self) -> Result<()> {
        let layout = self.layout;
        if layout.views.is_empty() {
            let message = format!("Sheet {} has no views.", self.sheet.id);
            self.found.push(Finding::warning("NO_VIEWS", message).fix("add_standard_views(views=['front','top','right','iso'])"));
        }
        let revisions = revision_box(self.drawing, self.sheet)?;
        for (id, rt) in &layout.views {
            self.view_limits(id, rt.bbox(), revisions);
            let missing = rt.geom.whole().body.left_out;
            if missing > 0 {
                let message = format!("{missing} of the bodies that the cutting plane of view {id} passes through could not be cut and {} missing.", if missing == 1 { "is" } else { "are" });
                self.found.push(Finding::warning("SECTION_INCOMPLETE", message).view(Some(id)).fix("delete_view and add_section_view again with the cutting plane a little to one side"));
            }
        }
        let revolved = |id: &str| self.sheet.view(id).and_then(|v| v.cut.as_ref()).and_then(Value::as_object).is_some_and(|cut| is_set(cut, "revolved"));
        let ids: Vec<&String> = layout.views.keys().collect();
        for (i, a) in ids.iter().enumerate() {
            for b in &ids[i + 1..] {
                if self.reaches(a, layout.views[*b].bbox()) && self.reaches(b, layout.views[*a].bbox()) && !revolved(a) && !revolved(b) {
                    let message = format!("Views {a} and {b} overlap.");
                    self.found.push(Finding::error("VIEW_OVERLAP", message).view(Some(a)).fix(format!("move_view('{b}', ...)")));
                }
            }
        }
        self.alignment();
        Ok(())
    }

    /// Does a view reach into this box? A detail is round: the corners round its circle are empty.
    fn reaches(&self, id: &str, other: Box2) -> bool {
        let rt = &self.layout.views[id];
        let own = rt.bbox();
        let (center, radius) = (g::box_center(own), (own[2] - own[0]).max(own[3] - own[1]) / 2.0);
        let nearest = [center[0].clamp(other[0], other[2]), center[1].clamp(other[1], other[3])];
        g::box_overlap(own, other, 0.0) && (rt.rec.detail.is_none() || g::dist(center, nearest) < radius)
    }

    fn view_limits(&mut self, id: &str, bounds: Box2, revisions: Option<Box2>) {
        let (border, title) = (self.layout.border, self.layout.title);
        let (on_title, on_revisions) = (self.reaches(id, title), revisions.is_some_and(|r| self.reaches(id, r)));
        let mut say = |code, message: String, fix: String| self.found.push(Finding::error(code, message).view(Some(id)).fix(fix));
        if !g::box_inside(bounds, border, 0.0) {
            say("OFF_SHEET", format!("View {id} extends outside the border."), format!("move_view('{id}', ...) or set_view('{id}', scale=<smaller>)"));
        }
        if on_title {
            say("TITLE_OVERLAP", format!("View {id} overlaps the title block."), format!("move_view('{id}', ...)"));
        }
        let Some(revisions) = revisions else { return };
        if on_revisions {
            let fix = format!("move_view('{id}', ...) away from the top right corner, or remove_revision for lines no longer needed");
            say("TITLE_OVERLAP", format!("View {id} lies under the revision table."), fix);
        }
        if g::box_overlap(revisions, title, 0.0) && !self.found.iter().any(|f| f.code == "OFF_SHEET" && f.message.contains("revision")) {
            let message = format!("The revision table has {} lines and runs down into the title block.", self.drawing.revisions.len());
            self.found.push(Finding::error("OFF_SHEET", message).fix("remove_revision for old lines, or keep the history in a separate document"));
        }
    }

    fn alignment(&mut self) {
        const APART: f64 = 0.05;
        let sheet = self.sheet;
        let front = sheet.views.iter().find(|v| v.kind == "standard" && v.direction == "front" && v.repeats.is_none());
        for view in sheet.views.iter().filter(|v| v.repeats.is_none()) {
            let id = &view.id;
            if let Some(front) = front.filter(|front| view.kind == "standard" && front.id != *id) {
                let direction = view.direction.as_str();
                let off = |axis: usize| (view.center[axis] - front.center[axis]).abs() > APART;
                if ["top", "bottom"].contains(&direction) && off(0) {
                    let message = format!("The {direction} view {id} is not directly above or below the front view.");
                    let fix = format!("move_view('{id}', x={:.2})", front.center[0]);
                    self.found.push(Finding::error("VIEW_MISALIGNED", message).view(Some(id)).fix(fix));
                }
                if ["left", "right", "back"].contains(&direction) && off(1) {
                    let message = format!("The {direction} view {id} is not level with the front view.");
                    let fix = format!("move_view('{id}', y={:.2})", front.center[1]);
                    self.found.push(Finding::error("VIEW_MISALIGNED", message).view(Some(id)).fix(fix));
                }
            }
            if view.kind != "section" {
                continue;
            }
            let (parent_id, label) = (view.parent.as_deref().unwrap_or(""), &view.label);
            // A removed or revolved section shows only the cut face and may stand anywhere on the sheet.
            let (Some(parent), Some(child)) = (self.view(parent_id), self.view(id).filter(|rt| !rt.is_slice())) else { continue };
            // One that stands somewhere else altogether is a removed section: its letters name it.
            let (here, there) = (child.bbox(), parent.bbox());
            let beside = |k: usize| here[k] < there[k + 2] && here[k + 2] > there[k];
            let across = dot(child.camera.eye, parent.camera.right).abs();
            let up = dot(child.camera.eye, parent.camera.up).abs();
            let off = |axis: usize| (view.center[axis] - parent.center[axis]).abs() > APART;
            if across > up && off(1) && beside(1) {
                let message = format!("Section {label}-{label} is not level with its parent view {parent_id}.");
                let fix = format!("move_view('{id}', y={:.2})", parent.center[1]);
                self.found.push(Finding::warning("VIEW_MISALIGNED", message).view(Some(id)).fix(fix));
            }
            if up > across && off(0) && beside(0) {
                let message = format!("Section {label}-{label} is not in line with its parent view {parent_id}.");
                let fix = format!("move_view('{id}', x={:.2})", parent.center[0]);
                self.found.push(Finding::warning("VIEW_MISALIGNED", message).view(Some(id)).fix(fix));
            }
        }
    }

    /// Everything drawn stays inside the border and off the title block.
    pub(super) fn limits(&mut self) -> Result<()> {
        let (border, title) = (self.layout.border, self.layout.title);
        let revisions = revision_box(self.drawing, self.sheet)?;
        let on = |placed: &Placed, table: Box2| {
            placed.texts.iter().any(|t| g::box_overlap(g::box_of(&t.polygon(0.0)), table, 0.0)) || placed.segments(None).any(|(a, b, _)| g::seg_box_hit(a, b, table))
        };
        for placed in &self.layout.placed {
            let Some(bounds) = placed.bounds() else { continue };
            if !g::box_inside(bounds, border, SLACK) {
                let message = format!("{} extends outside the border.", placed.id);
                self.found.push(Finding::error("OFF_SHEET", message).on(placed).fix(move_it(placed)));
            } else if g::box_overlap(bounds, title, 0.0) && on(placed, title) {
                let message = format!("{} overlaps the title block.", placed.id);
                self.found.push(Finding::error("TITLE_OVERLAP", message).on(placed).fix(move_it(placed)));
            } else if revisions.is_some_and(|r| g::box_overlap(bounds, r, 0.0) && on(placed, r)) {
                let message = format!("{} lies on the revision table.", placed.id);
                self.found.push(Finding::error("TITLE_OVERLAP", message).on(placed).fix(move_it(placed)));
            }
        }
        Ok(())
    }
}
