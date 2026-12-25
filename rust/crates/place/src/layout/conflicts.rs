//! What stands in the way of a text or a line.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::textblock::PlacedText;

use super::{AnnTag, Layout};
use crate::view::ViewRT;

/// How a line is checked against what is already on the sheet.
#[derive(Debug, Clone, Copy)]
pub struct SegCheck<'a> {
    /// Count part lines too.
    pub part: bool,
    /// The annotation lines that count.
    pub roles: &'a [Role],
    /// Crossings this close to either end do not count.
    pub skip_ends: f64,
    /// A point other leaders may start from too (two callouts on one edge): meeting them there is no crossing.
    pub shared: Option<Pt>,
}

pub(super) const USUAL: &[Role] = &[Role::Dim, Role::Leader, Role::Frame];

impl<'a> SegCheck<'a> {
    /// Against part lines, dimension lines, leaders and frames.
    pub fn all(skip_ends: f64) -> Self {
        SegCheck { part: true, roles: USUAL, skip_ends, shared: None }
    }

    /// Against annotation lines of these roles only.
    pub fn annotations(roles: &'a [Role], skip_ends: f64) -> Self {
        SegCheck { part: false, roles, skip_ends, shared: None }
    }
}

impl Layout {
    /// Reasons this text placement is bad; empty when it is clean. `own` is the item the text belongs to.
    pub fn text_conflicts(&self, text: &PlacedText, own: &str, view_id: Option<&str>) -> Vec<&'static str> {
        self.text_conflicts_within(text, own, view_id, self.style().text_gap * 0.6)
    }

    /// The same with other room round the text.
    pub fn text_conflicts_within(&self, text: &PlacedText, own: &str, view_id: Option<&str>, pad: f64) -> Vec<&'static str> {
        let outline = text.polygon(pad);
        let bounds = g::box_of(&outline);
        let mut out = Vec::new();
        if !g::box_inside(bounds, self.border, 1.0) {
            out.push("border");
        }
        if g::box_overlap(bounds, self.title, 1.0) {
            out.push("title");
        }
        if !self.part.poly_hits(&outline).is_empty() {
            out.push("part");
        } else if self.views.values().any(|rt| Some(rt.id.as_str()) != view_id && g::box_overlap(bounds, rt.bbox(), 0.0) && rt.on_material(text.center())) {
            out.push("view");
        }
        if self.ann.poly_hits(&outline).iter().any(|s| *s.tag.item != *own) {
            out.push("line");
        }
        if self.texts.iter().any(|t| *t.item != *own && g::box_overlap(bounds, t.bounds, 0.0) && g::poly_poly_hit(&outline, &t.outline)) {
            out.push("text");
        }
        out
    }

    /// Does the line a-b run on top of a part line, or so near that the two read as one?
    pub fn runs_along_part(&self, a: Pt, b: Pt) -> bool {
        const BESIDE: f64 = 0.8;
        let (u, long) = (g::unit(g::sub(b, a)), g::dist(a, b));
        let along = |p: Pt| g::dot(g::sub(p, a), u);
        long > 1e-6
            && self.part.near_box(g::box_grow(g::box_of(&[a, b]), BESIDE)).into_iter().any(|s| {
                let shared = along(s.a).max(along(s.b)).min(long) - along(s.a).min(along(s.b)).max(0.0);
                shared > 1.0 && g::cross(u, g::unit(g::sub(s.b, s.a))).abs() < 0.05 && g::cross(u, g::sub(s.a, a)).abs() < BESIDE
            })
    }

    /// How many things the line a-b crosses.
    pub fn seg_conflicts(&self, a: Pt, b: Pt, own: &str, check: SegCheck) -> usize {
        let SegCheck { part, roles, skip_ends, shared } = check;
        let of_part = if part { self.part.crossings(a, b, skip_ends).len() } else { 0 };
        let counts = |hit: Pt, tag: &AnnTag| {
            let meets_at_start = tag.role == Role::Leader && shared.is_some_and(|p| g::dist(hit, p) < 0.8);
            *tag.item != *own && roles.contains(&tag.role) && !meets_at_start
        };
        let of_lines = self.ann.crossings(a, b, skip_ends).iter().filter(|c| counts(c.hit, &c.seg.tag)).count();
        let of_texts = self.texts.iter().filter(|t| *t.item != *own && g::seg_box_hit(a, b, t.bounds) && g::seg_poly_hit(a, b, &t.outline)).count();
        of_part + of_lines + of_texts
    }

    /// Inside the border by `pad` and as far from the title block.
    pub fn in_sheet(&self, p: Pt, pad: f64) -> bool {
        g::box_contains(self.border, p, -pad) && !g::box_contains(self.title, p, pad)
    }

    /// Part lines of other views that the line a-b crosses.
    pub(super) fn foreign_crossings(&self, a: Pt, b: Pt, view: Option<&str>) -> usize {
        self.part.crossings(a, b, 0.05).iter().filter(|c| Some(&*c.seg.tag.view) != view).count()
    }

    /// How many things are wrong with a placed dimension.
    pub(super) fn conflicts(&self, placed: &Placed) -> usize {
        const NEAR_DIM: &[Role] = &[Role::Dim, Role::Leader, Role::Frame, Role::Ext];
        let own = placed.id.as_str();
        let view = placed.view.as_deref();
        let rt = self.view_named(view);
        let mut n = 0;
        for text in &placed.texts {
            n += self.text_conflicts(text, own, view).len();
            n += usize::from(rt.is_some_and(|rt| on_part(rt, text, 0.2)));
        }
        for (a, b, role) in placed.segments(None) {
            match role {
                Role::Dim => {
                    n += self.seg_conflicts(a, b, own, SegCheck { roles: NEAR_DIM, ..SegCheck::all(0.3) });
                    n += usize::from(!self.in_sheet(a, 1.0) || !self.in_sheet(b, 1.0));
                }
                Role::Ext => {
                    n += self.seg_conflicts(a, b, own, SegCheck::annotations(&[Role::Dim, Role::Leader], 0.05));
                    // An extension line may cross its own view, never a neighbouring one.
                    n += self.foreign_crossings(a, b, view);
                }
                _ => {}
            }
        }
        n + self.too_near(placed).len() + placed.arrows.iter().filter(|(tip, _)| !self.in_sheet(*tip, 1.0)).count()
    }
}

/// Does any corner of the text, or its middle, lie on the part as this view shows it?
pub(super) fn on_part(rt: &ViewRT, text: &PlacedText, grow: f64) -> bool {
    text.polygon(grow).into_iter().chain([text.center()]).any(|p| rt.on_material(p))
}
