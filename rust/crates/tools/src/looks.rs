//! How a sheet looks to a person where no rule is broken: for choosing between two drawings of the same part.

use dimension_document::{Document, Result};
use dimension_geom::geom2d::{self as g, Pt};
use dimension_place::{Layout, emptiest, revision_box};
use dimension_sheet::placed::{Placed, Role};

/// What a person sees on a sheet at a glance.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Looks {
    /// How often a dimension line, an extension line or a leader crosses one of another item.
    pub crossings: usize,
    /// All leaders together in mm.
    pub leaders: f64,
    /// How far extension lines and leaders run over the part, in mm.
    pub over: f64,
    /// How often a leader crosses a visible line of the part before it arrives.
    pub met: usize,
    /// Values that do not stand in the middle of their dimension line.
    pub shifted: usize,
    /// Names of views that stand over their view on a sheet where others stand under theirs.
    pub names: usize,
    /// Views that are drawn twice: a reader has to look at both.
    pub repeated: usize,
    /// The part of the sheet that the largest empty rectangle takes.
    pub empty: f64,
}

impl Looks {
    /// The less, the better.
    pub fn cost(&self) -> f64 {
        4.0 * self.crossings as f64 + 0.05 * self.leaders + 0.1 * self.over + 2.0 * self.met as f64 + 2.0 * self.shifted as f64 + 3.0 * self.names as f64 + 12.0 * self.repeated as f64 + 60.0 * self.empty
    }

    pub fn of(doc: &mut Document, sheet: &str) -> Result<Looks> {
        let layout = doc.layout(Some(sheet))?;
        let on = doc.drawing.sheet(Some(sheet))?;
        let mut looks = Looks { crossings: crossings(&layout.placed), empty: emptiest(&layout, revision_box(&doc.drawing, on)?), ..Looks::default() };
        for placed in &layout.placed {
            let rt = placed.view.as_ref().and_then(|v| layout.views.get(v));
            for (a, b, role) in placed.segments(Some(&[Role::Leader, Role::Ext])) {
                if role == Role::Leader {
                    looks.leaders += g::dist(a, b);
                    looks.met += lines_met(&layout, a, b);
                }
                looks.over += rt.map_or(0.0, |rt| rt.length_over(a, b));
            }
        }
        looks.repeated = on.views.iter().filter(|v| v.repeats.is_some()).count();
        let shift = |i: &dimension_document::Map| i.get("text_shift").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
        looks.shifted = on.items.iter().filter(|i| shift(i).abs() > 0.5).count();
        let over: Vec<bool> = layout.views.iter().filter_map(|(id, rt)| Some(layout.find(&format!("{id}.label"))?.bounds()?[1] > g::box_center(rt.bbox())[1])).collect();
        let above = over.iter().filter(|over| **over).count();
        looks.names = above.min(over.len() - above);
        Ok(looks)
    }
}

/// How many visible lines of the part a leader crosses, apart from the one it points at.
pub fn lines_met(layout: &Layout, a: Pt, b: Pt) -> usize {
    layout.part.crossings(a, b, 0.35).iter().filter(|c| !c.seg.tag.hidden).count()
}

/// How often lines of different items cross.
pub fn crossings(placed: &[Placed]) -> usize {
    let lines: Vec<(usize, Pt, Pt)> = placed.iter().enumerate().flat_map(|(n, p)| p.segments(Some(&[Role::Leader, Role::Dim, Role::Ext])).map(move |(a, b, _)| (n, a, b))).collect();
    let side = |a: Pt, b: Pt, p: Pt| g::cross(g::sub(b, a), g::sub(p, a));
    let apart = |a: f64, b: f64| a > 1e-6 && b < -1e-6 || a < -1e-6 && b > 1e-6;
    let cross = |&(m, a, b): &(usize, Pt, Pt), &(n, c, d): &(usize, Pt, Pt)| m != n && apart(side(a, b, c), side(a, b, d)) && apart(side(c, d, a), side(c, d, b));
    (0..lines.len()).map(|i| lines[i + 1..].iter().filter(|l| cross(&lines[i], l)).count()).sum()
}
