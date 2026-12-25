//! Lengths along one direction of the part, on whatever sheets and in whatever views they are given: the same length given
//! twice, and a length that is only given for information.

use dimension_document::{Document, Map, Result};
use dimension_geom::features::Feature;
use dimension_geom::project::EntKind;
use dimension_geom::vec::{Vec3, cross, dot, mul, unit};
use dimension_place::ViewRT;
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::Placed;

use crate::Finding;
use crate::coverage::Given;
use crate::values::{group, is_set, kind, said, tolerance_is, word};

/// Two places on the part this close are one.
const SAME: f64 = 2e-3;

/// A place along a direction of the part; at the middle of something round, with the way its axis runs. The middle of a hole
/// from above and of another from the side are two features, though they lie at the same height.
#[derive(Clone, Copy)]
struct Place {
    at: f64,
    axis: Option<Vec3>,
}

impl Place {
    fn is(self, other: Place) -> bool {
        (self.at - other.at).abs() < SAME && match (self.axis, other.axis) {
            (Some(a), Some(b)) => along(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

/// A length measured from one place to another along a direction of the part.
struct Step {
    sheet: String,
    id: String,
    view: String,
    way: Vec3,
    ends: [Place; 2],
    value: f64,
    shown: String,
    for_information: bool,
    /// A tolerance: it says more than the bare size.
    says_more: bool,
    /// Equal steps in one dimension (`2 x 80 (= 160)`).
    counted: bool,
}

/// The points on the sheet a dimension was measured between.
fn points(placed: &Placed) -> Option<[[f64; 2]; 2]> {
    let list = placed.info.get("points")?.as_array()?;
    let at = |n: usize| Some([list.get(n)?.get(0)?.as_f64()?, list.get(n)?.get(1)?.as_f64()?]);
    Some([at(0)?, at(1)?])
}

/// The way the axis runs that this end of a dimension is taken to, if it is taken to the middle of something round.
fn axis_at(rt: &ViewRT, anchor: &Map) -> Option<Vec3> {
    let id = word(anchor, "ref");
    if let Some(Feature::Hole(hole)) = rt.features().find(id) {
        return Some(unit(hole.direction));
    }
    rt.entity(id).is_some_and(|e| matches!(e.kind, EntKind::Circle | EntKind::Arc) && ["", "auto", "center"].contains(&word(anchor, "at"))).then_some(rt.camera.eye)
}

fn step(rt: &ViewRT, item: &Map, placed: &Placed) -> Option<Step> {
    let axis = match word(item, "dir") {
        "h" => rt.camera.right,
        "v" => rt.camera.up,
        _ => return None,
    };
    // The direction as an axis of the part, whichever way the view looks along it.
    let first = axis.into_iter().find(|c| c.abs() > 1e-6)?;
    let way = unit(if first < 0.0 { mul(axis, -1.0) } else { axis });
    let ends = points(placed)?.map(|p| dot(rt.geom.whole().unproject(rt.from_sheet(p)), way));
    let axes = [group(item, "a")?, group(item, "b")?].map(|anchor| axis_at(rt, anchor));
    let [a, b] = [0, 1].map(|k| Place { at: ends[k], axis: axes[k] });
    let ends = if a.at <= b.at { [a, b] } else { [b, a] };
    let shown = placed.text();
    let for_information = tolerance_is(item, "reference");
    let says_more = !for_information && group(item, "tolerance").is_some_and(|t| !["", "none"].contains(&word(t, "type")));
    Some(Step { sheet: String::new(), id: item_id(item).into(), view: rt.id.clone(), way, ends, value: placed.value?, shown, for_information, says_more, counted: item.get("spaces").and_then(|s| s.as_f64()).is_some_and(|s| s > 1.0) })
}

/// The circle a diameter is measured across from the side: through its middle and with its size, if the view shows one.
fn circle_across(rt: &ViewRT, placed: &Placed) -> Option<Vec<Tie>> {
    let [a, b] = points(placed)?.map(|p| rt.from_sheet(p));
    let radius = placed.value? / 2.0;
    let k = usize::from((b[0] - a[0]).abs() < (b[1] - a[1]).abs());
    let middle = (a[k] + b[k]) / 2.0;
    let on = |e: &&dimension_geom::project::Ent2| e.radius.is_some_and(|r| (r - radius).abs() < SAME) && e.center.is_some_and(|c| (c[k] - middle).abs() < SAME);
    let center = rt.geom.entities().by_id.values().find(on)?.center?;
    let at = rt.geom.whole().unproject(center);
    Some([rt.camera.right, rt.camera.up].map(|way| Tie { by: placed.id.clone(), way, places: across(dot(at, way), radius, rt.camera.eye) }).into())
}

/// The two sides and the middle of something round.
fn across(middle: f64, radius: f64, axis: Vec3) -> Vec<Place> {
    vec![Place { at: middle - radius, axis: None }, Place { at: middle, axis: Some(axis) }, Place { at: middle + radius, axis: None }]
}

fn along(a: Vec3, b: Vec3) -> bool {
    (dot(a, b).abs() - 1.0).abs() < 1e-6
}

/// Places along a direction that one given size ties to each other: the ends of a length, or the two sides and the middle of
/// a diameter.
#[derive(Clone)]
struct Tie {
    /// The item that gives it.
    by: String,
    way: Vec3,
    places: Vec<Place>,
}

/// What a diameter or a radius on a circle of the view ties, along the two directions of the view.
fn round_ties(rt: &ViewRT, item: &Map, by: String) -> Vec<Tie> {
    let on = said(group(item, "target").unwrap_or(item), "ref");
    let Some((center, radius)) = rt.entity(&on).and_then(|e| e.center.zip(e.radius)) else { return vec![] };
    let at = rt.geom.whole().unproject(center);
    [rt.camera.right, rt.camera.up].map(|way| Tie { by: by.clone(), way, places: across(dot(at, way), radius, rt.camera.eye) }).into()
}

/// Is a length from one place to the other known when these are given? `at_all`: also over the middles of two features whose
/// axes run different ways, as where the axes of a body cross.
fn tied(ends: [Place; 2], way: Vec3, given: &[Tie], at_all: bool) -> bool {
    let same = |a: Place, b: Place| a.is(b) || at_all && (a.at - b.at).abs() < SAME;
    // A view from the other side measures the same direction backwards.
    let given: Vec<Vec<Place>> = given.iter().filter(|t| along(t.way, way)).map(|t| t.places.iter().map(|p| Place { at: p.at * dot(t.way, way).signum(), ..*p }).collect()).collect();
    let mut reached = vec![ends[0]];
    let mut next = 0;
    while next < reached.len() {
        let from = reached[next];
        next += 1;
        if same(from, ends[1]) {
            return true;
        }
        for places in given.iter().filter(|places| places.iter().any(|p| same(*p, from))) {
            for far in places {
                if !reached.iter().any(|r| r.is(*far)) {
                    reached.push(*far);
                }
            }
        }
    }
    false
}

pub(super) fn lengths(document: &mut Document) -> Result<Vec<(String, Finding)>> {
    let Some(model) = document.model.clone() else { return Ok(vec![]) };
    let mut all: Vec<Step> = vec![];
    let mut ties: Vec<Tie> = vec![];
    for sheet in document.drawing.sheets.clone() {
        let layout = document.layout(Some(&sheet.id))?;
        for item in sheet.items.iter().filter(|i| ["linear", "diameter", "radius"].contains(&kind(i)) && !is_set(i, "lost")) {
            let Some((rt, placed)) = layout.views.get(word(item, "view")).zip(layout.find(item_id(item))) else { continue };
            if kind(item) != "linear" {
                // A bare "R" on a rounded end says that it runs into the sides: the width between them gives its size.
                let lettered = placed.text().contains(|c: char| c.is_ascii_digit());
                let width = |i: &&Map| kind(i) == "linear" && word(i, "view") == word(item, "view") && layout.find(item_id(i)).and_then(|p| p.value).zip(placed.value).is_some_and(|(w, r)| (w - 2.0 * r).abs() < SAME);
                let by = if lettered { Some(item) } else { sheet.items.iter().find(width) };
                if let Some(by) = by.filter(|by| !tolerance_is(by, "reference")) {
                    ties.extend(round_ties(rt, item, item_id(by).into()));
                }
                continue;
            }
            let Some(step) = step(rt, item, placed) else { continue };
            let round = said(item, "prefix").contains('⌀');
            if round && !step.for_information {
                ties.extend(circle_across(rt, placed).unwrap_or_default());
            }
            if !step.for_information {
                let [a, b] = step.ends;
                ties.push(Tie { by: step.id.clone(), way: step.way, places: if round { across((a.at + b.at) / 2.0, (b.at - a.at) / 2.0, cross(rt.camera.eye, step.way)) } else { vec![a, b] } });
            }
            if !round {
                all.push(Step { sheet: sheet.id.clone(), ..step });
            }
        }
    }
    let mut found = vec![];
    for (n, one) in all.iter().enumerate().filter(|(_, s)| !s.for_information) {
        let same = |other: &Step| along(one.way, other.way) && (0..2).all(|k| one.ends[k].is(other.ends[k]));
        let rank = |s: &Step| (s.says_more, s.counted);
        let first = |m: usize, other: &Step| rank(other) > rank(one) || rank(other) == rank(one) && m < n;
        let better = all.iter().enumerate().find(|(m, other)| *m != n && !other.for_information && first(*m, other) && same(other));
        if let Some((_, other)) = better {
            let (id, shown) = (&one.id, &one.shown);
            if (&other.sheet, &other.view) == (&one.sheet, &one.view) {
                // In one view it stands right beside the other: nobody needs it there, not even in parentheses.
                let message = format!("{id} gives the length {shown} once more; {} gives it already in the same view. A size appears once on a drawing.", other.id);
                found.push((one.sheet.clone(), Finding::error("DUPLICATE_DIMENSION", message).item(id).view(Some(&one.view)).other(&other.id).fix(format!("delete_item('{id}')"))));
                continue;
            }
            let message = format!("{id} gives the length {shown} once more; {} on sheet {} gives it already. A size appears once on a drawing, and anywhere else in parentheses, for information.", other.id, other.sheet);
            let fix = format!("set_tolerance(item='{id}', tolerance={{'type': 'reference'}})");
            found.push((one.sheet.clone(), Finding::error("DUPLICATE_DIMENSION", message).item(id).view(Some(&one.view)).other(&other.id).fix(fix)));
        }
    }
    // A length the others give already when they are put together, the longest first: with all of them toleranced it would be
    // held twice.
    let mut open: Vec<&Step> = all.iter().filter(|s| !s.for_information && !s.says_more && !found.iter().any(|(_, f)| f.item.as_ref() == Some(&s.id))).collect();
    open.sort_by(|a, b| b.value.total_cmp(&a.value));
    for one in open {
        let of_others: Vec<Tie> = ties.iter().filter(|t| t.by != one.id && !found.iter().any(|(_, f)| f.item.as_ref() == Some(&t.by))).cloned().collect();
        if tied(one.ends, one.way, &of_others, false) {
            let (id, shown) = (&one.id, &one.shown);
            let message = format!("{id} gives {shown}, which the other dimensions give already when they are added up. Held by its own tolerance as well, the size would be stated twice; it stands in parentheses, for information.");
            let fix = format!("set_tolerance(item='{id}', tolerance={{'type': 'reference'}})");
            found.push((one.sheet.clone(), Finding::error("CLOSED_CHAIN", message).item(id).view(Some(&one.view)).fix(fix)));
        }
    }
    if all.iter().any(|s| s.for_information) {
        let given = Given::read(document, &model);
        let exact: Vec<&Step> = all.iter().filter(|s| !s.for_information).collect();
        let written = |value: f64| given.round.iter().chain(&given.ordinates).chain(&given.note_numbers).any(|v| (v - value).abs() < 0.006);
        let mut told: Vec<&Step> = vec![];
        for one in all.iter().filter(|s| s.for_information) {
            let alike = |s: &&&Step| along(s.way, one.way) && (s.value - one.value).abs() < SAME;
            if tied(one.ends, one.way, &ties, true) || exact.iter().any(|s| alike(&s)) || written(one.value) || told.iter().any(|t| along(t.way, one.way) && (t.value - one.value).abs() < SAME) {
                continue;
            }
            told.push(one);
            let (id, shown) = (&one.id, &one.shown);
            let message = format!("{id} gives {shown} in parentheses, for information, but nothing else on the drawing gives this size or lets it be worked out. The part cannot be made without it.");
            let fix = format!("set_tolerance(item='{id}', tolerance={{'type': 'none'}})");
            found.push((one.sheet.clone(), Finding::error("ONLY_FOR_INFORMATION", message).item(id).view(Some(&one.view)).fix(fix)));
        }
    }
    Ok(found)
}
