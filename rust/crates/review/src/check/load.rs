//! How much one view carries: its dimensions, and how often their lines run across each other.

use std::collections::BTreeSet;

use dimension_place::Layout;
use dimension_sheet::Map;
use dimension_sheet::drawing::{Drawing, View, format_scale};
use dimension_sheet::placed::{Placed, Role};

/// What stands on one view.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Load {
    pub view: String,
    /// Lengths and heights.
    pub lengths: usize,
    /// Angles and lengths of arcs.
    pub angles: usize,
    /// What stands on a leader or on its feature.
    pub others: usize,
    /// Pairs of dimensions whose lines cross.
    pub crossings: usize,
    /// And those of an angle and a length.
    pub mixed: usize,
    /// How much of the outline of the view, in mm on the sheet, there is for each thing that stands on it.
    pub room: f64,
}

impl Load {
    /// One angle and one length that cross can be read. When three pairs do, the view is better drawn twice: once with the
    /// lengths and once with the angles. (Measured on 54 views of drawn parts: all but one had one such pair at the most,
    /// however many dimensions they carried; the one that was hard to read had eight.)
    pub fn crossed(&self) -> bool {
        const PAIRS: usize = 3;
        self.angles > 1 && self.lengths > 1 && self.mixed >= PAIRS
    }

    /// Too much for the size of the view, however it is arranged. (On the same views what could be read had 15 mm of
    /// outline and more for each dimension and note; the one that could not had 10.)
    pub fn dense(&self) -> bool {
        const ROOM: f64 = 12.0;
        self.room < ROOM && self.lengths + self.angles + self.others > 8
    }
}

impl super::SheetCheck<'_> {
    /// A view drawn a second time is the same view, so it has the same scale.
    pub(super) fn repeated_scale(&mut self) {
        for view in &self.sheet.views {
            let Some(first) = view.repeated().and_then(|(of, _)| self.drawing.find_view(of).ok()).map(|(_, v)| v) else { continue };
            if (first.scale - view.scale).abs() > 1e-9 {
                let message = format!("View {} repeats view {} but is drawn at {} and not at {}. The same view has the same scale.", view.id, first.id, format_scale(view.scale), format_scale(first.scale));
                self.found.push(super::Finding::error("REPEATED_VIEW_SCALE", message).view(Some(&view.id)).fix(format!("set_view(view='{}', scale={})", view.id, first.scale)));
            }
        }
    }

    pub(super) fn overloaded(&mut self) {
        for load in loads(self.layout).into_iter().filter(Load::crossed) {
            let view = &load.view;
            let message = format!("View {view} carries {} lengths and {} angles, and {} times the lines of an angle and a length cross. That is hard to read.", load.lengths, load.angles, load.mixed);
            self.found.push(super::Finding::warning("VIEW_OVERLOADED", message).view(Some(view)).fix(format!("repeat_view(view='{view}') draws the view once more and gives the angles to that one")));
        }
        for load in loads(self.layout).into_iter().filter(|l| l.dense() && !l.crossed()) {
            let view = &load.view;
            let Some((group, what)) = half_of(self.drawing, view) else { continue };
            let message = format!("View {view} carries {} dimensions and notes, one for every {:.0} mm of its outline. That is hard to read at this size.", load.lengths + load.angles + load.others, load.room);
            self.found.push(super::Finding::warning("VIEW_OVERLOADED", message).view(Some(view)).fix(format!("repeat_view(view='{view}', items={group:?}, what='{what}') draws the view once more and gives its {} to that one", what.to_lowercase())));
        }
    }
}

/// The sizes of a view that a second drawing of it can carry on their own, and what they are: its diameters, or else those
/// that lie upright; none when either half would be too
/// small to be worth a view, or the view is drawn twice already.
pub fn half_of(drawing: &Drawing, view: &str) -> Option<(Vec<String>, &'static str)> {
    let twins = |v: &View| v.id == view && v.repeats.is_some() || v.repeated().is_some_and(|(of, _)| of == view);
    if drawing.sheets.iter().flat_map(|s| &s.views).any(twins) {
        return None;
    }
    let (sheet, whole) = drawing.find_view(view).ok()?;
    if !["standard", "section", "auxiliary"].contains(&whole.kind.as_str()) {
        return None;
    }
    const LEAST: usize = 3;
    let word = |i: &Map, key: &str| i.get(key).and_then(serde_json::Value::as_str).unwrap_or("").to_owned();
    let own: Vec<&Map> = sheet.items.iter().filter(|i| word(i, "view") == view && word(i, "type") == "linear").collect();
    let round = |i: &Map| word(i, "prefix").contains('⌀');
    let upright = |i: &Map| word(i, "dir") == "v";
    type Way<'a> = (&'a dyn Fn(&Map) -> bool, &'static str);
    let ways: [Way; 2] = [(&round, "DIAMETERS"), (&upright, "HEIGHTS")];
    let (goes, what) = ways.into_iter().find(|(goes, _)| {
        let count = own.iter().filter(|i| goes(i)).count();
        count >= LEAST && own.len() - count >= LEAST
    })?;
    let mut ids: Vec<String> = own.into_iter().filter(|i| goes(i)).map(|i| word(i, "id")).collect::<Vec<_>>();
    // What hangs on one of them goes with it.
    let hung: Vec<String> = sheet.items.iter().filter(|i| ids.contains(&word(i, "on"))).map(|i| word(i, "id")).collect();
    ids.extend(hung);
    Some((ids, what))
}

/// Does it measure round a corner or along an arc?
fn turns(placed: &Placed) -> bool {
    placed.kind == "angular"
}

fn is_length(placed: &Placed) -> bool {
    ["linear", "ordinate"].contains(&placed.kind.as_str())
}

/// What every view of a sheet carries.
pub fn loads(layout: &Layout) -> Vec<Load> {
    let of = |view: &str| -> Load {
        let own: Vec<&Placed> = layout.placed.iter().filter(|p| p.view.as_deref() == Some(view) && super::is_annotation(&p.kind)).collect();
        let mut pairs: BTreeSet<[&str; 2]> = BTreeSet::new();
        for placed in own.iter().filter(|p| turns(p) || is_length(p)) {
            for (line, _) in placed.lines.iter().filter(|(_, role)| [Role::Dim, Role::Ext].contains(role)) {
                for met in layout.ann.crossings_along(line, 0.3) {
                    let tag = &met.seg.tag;
                    if ![Role::Dim, Role::Ext].contains(&tag.role) || *tag.item == *placed.id {
                        continue;
                    }
                    if let Some(other) = own.iter().find(|p| *p.id == *tag.item).filter(|p| turns(p) || is_length(p)) {
                        let mut pair = [placed.id.as_str(), other.id.as_str()];
                        pair.sort_unstable();
                        pairs.insert(pair);
                    }
                }
            }
        }
        let turning = |id: &str| own.iter().any(|p| p.id == id && turns(p));
        Load {
            view: view.to_owned(),
            lengths: own.iter().filter(|p| is_length(p)).count(),
            angles: own.iter().filter(|p| turns(p)).count(),
            others: own.iter().filter(|p| !turns(p) && !is_length(p)).count(),
            crossings: pairs.len(),
            mixed: pairs.iter().filter(|[a, b]| turning(a) != turning(b)).count(),
            room: layout.views.get(view).map_or(f64::INFINITY, |rt| {
                let b = rt.bbox();
                2.0 * (b[2] - b[0] + b[3] - b[1]) / own.len().max(1) as f64
            }),
        }
    };
    layout.views.keys().map(|view| of(view)).collect()
}
