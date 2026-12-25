//! The size of a hole given twice, on whatever sheets.

use std::sync::LazyLock;

use dimension_document::{Document, Map, Result};
use dimension_geom::features::{FeatureSet, Hole};
use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::vec::{cross, dot, mul, norm, sub};
use dimension_place::ViewRT;
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::Placed;
use regex::Regex;

use crate::Finding;
use crate::values::{group, is_set, kind, said, word};

static SIZE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:\d+\s*[Xx]\s*)?((?:⌀|M)\d+(?:[.,]\d+)?(?:\s*[Xx]\s*\d+(?:[.,]\d+)?)?)").expect("the pattern is fixed"));

/// The holes of the part a diameter is measured across in a side view: the middle of its line lies on their axis. (A cut
/// through the axis leaves half of a hole, which the view no longer knows as one.)
fn across(rt: &ViewRT, part: &FeatureSet, value: f64, line: [Pt; 2]) -> Vec<[f64; 3]> {
    let middle = g::lerp(line[0], line[1], 0.5);
    let u = g::unit(g::sub(line[1], line[0]));
    let on = |hole: &&Hole| {
        let (entry, way) = rt.swung(hole.entry, hole.direction);
        let [a, b] = [entry, [0, 1, 2].map(|k| entry[k] + 10.0 * way[k])].map(|p| rt.model_to_sheet(p));
        (hole.diameter - value).abs() < 0.011 && g::dist(a, b) > 1.0 && g::dot(g::unit(g::sub(b, a)), u).abs() < 0.01 && g::cross(g::unit(g::sub(b, a)), g::sub(middle, a)).abs() < 0.05
    };
    part.holes.iter().filter(on).map(|h| h.entry).collect()
}

/// The entries of the holes a feature or an edge of a view stands for.
fn entries(set: &FeatureSet, id: &str) -> Vec<[f64; 3]> {
    let id = id.split_once(".s").map_or(id, |(face, _)| face);
    let pattern = set.pattern(id).or_else(|| set.hole(id).and_then(|h| set.pattern(h.pattern.as_deref()?)));
    match pattern {
        Some(p) => p.holes.iter().filter_map(|h| set.hole(h)).map(|h| h.entry).collect(),
        None => set.holes.iter().filter(|h| h.id == id || h.faces.iter().any(|f| f == id)).map(|h| h.entry).collect(),
    }
}

/// The two arrows of a dimension.
fn ends(placed: &Placed) -> [Pt; 2] {
    match placed.arrows[..] {
        [(a, _), (b, _), ..] => [a, b],
        _ => [[0.0; 2]; 2],
    }
}

fn near(a: &[f64; 3], b: &[f64; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-3)
}

fn says_more(item: &Map) -> usize {
    let count = item.get("count").and_then(|c| c.as_f64()).unwrap_or(1.0);
    let tolerance = group(item, "tolerance").is_some_and(|t| !["", "none", "reference"].contains(&word(t, "type")));
    4 * usize::from(tolerance) + 2 * usize::from(count > 1.0) + usize::from(["hole_callout", "thread"].contains(&kind(item)))
}

/// The size at the start of a callout: `⌀14`, `M10X1.5`.
fn size_of(text: &str) -> Option<String> {
    let plain = text.trim().to_uppercase().replace(',', ".");
    SIZE.captures(&plain).map(|c| c[1].replace(' ', ""))
}

/// Callouts and diameters that give a size another one gives already. The one that says the most counts; the others are
/// there for information and stand in parentheses.
pub(super) fn sizes(document: &mut Document) -> Result<Vec<(String, Finding)>> {
    struct Said {
        sheet: String,
        id: String,
        view: String,
        rank: usize,
        holes: Vec<[f64; 3]>,
        size: Option<String>,
        typed: bool,
        value: Option<f64>,
    }
    let Some(part) = document.model.as_ref().map(|m| m.features.clone()) else { return Ok(vec![]) };
    let mut all: Vec<Said> = vec![];
    for sheet in document.drawing.sheets.clone() {
        let layout = document.layout(Some(&sheet.id))?;
        for item in sheet.items.iter().filter(|i| !is_set(i, "lost")) {
            let typed = kind(item) == "leader_note";
            let measured = kind(item) == "linear" && said(item, "prefix") == "⌀";
            if !typed && !measured && !["hole_callout", "thread", "diameter", "envelope"].contains(&kind(item)) || group(item, "tolerance").is_some_and(|t| word(t, "type") == "reference") {
                continue;
            }
            let Some((rt, placed)) = layout.views.get(word(item, "view")).zip(layout.find(item_id(item))) else { continue };
            let lettered = if typed { said(item, "text") } else { placed.text() };
            let on = said(group(item, "target").unwrap_or(item), "ref");
            let holes = if typed { vec![] } else if measured { across(rt, &part, placed.value.unwrap_or(0.0), ends(placed)) } else { entries(rt.features(), &on) };
            let mut holes = holes;
            if kind(item) == "envelope"
                && let Some([x, y]) = item.get("center").and_then(|c| Some([c.get(0)?.as_f64()?, c.get(1)?.as_f64()?]))
            {
                // Round a ring of teeth: the place of its axis, seen along it.
                let (at, eye) = (rt.geom.whole().unproject([x, y]), rt.camera.eye);
                holes = vec![sub(at, mul(eye, dot(at, eye)))];
            }
            // "BOTH FLANGES ALIKE": the holes in line with these as well.
            if !holes.is_empty() && ["ALIKE", "BOTH"].iter().any(|w| lettered.to_uppercase().contains(w)) {
                let first: Vec<Hole> = part.holes.iter().filter(|h| holes.iter().any(|e| near(e, &h.entry))).cloned().collect();
                let in_line = |h: &&Hole| first.iter().any(|f| (f.diameter - h.diameter).abs() < 0.011 && norm(cross(sub(h.entry, f.entry), f.direction)) < 1e-3);
                holes.extend(part.holes.iter().filter(in_line).map(|h| h.entry));
            }
            if holes.is_empty() && !typed {
                continue;
            }
            all.push(Said { sheet: sheet.id.clone(), id: item_id(item).into(), view: word(item, "view").into(), rank: if typed { 0 } else { says_more(item) }, holes, size: size_of(&lettered), typed, value: placed.value });
        }
    }
    let mut found = vec![];
    for (n, one) in all.iter().enumerate() {
        let better = all.iter().enumerate().find(|(m, other)| {
            let first = other.rank > one.rank || other.rank == one.rank && *m < n;
            let same_size = one.size.is_some() && one.size == other.size;
            let same_value = one.value.zip(other.value).is_none_or(|(a, b)| (a - b).abs() < 0.011);
            let same_holes = same_value && !one.holes.is_empty() && one.holes.iter().all(|h| other.holes.iter().any(|o| near(h, o)));
            *m != n && first && !other.typed && if one.typed { same_size } else { same_holes }
        });
        if let Some((_, other)) = better {
            let (id, said) = (&one.id, one.size.as_deref().unwrap_or("the size"));
            let message = format!("{id} gives {said} once more; {} gives it already. A size appears once on a drawing, and anywhere else in parentheses, for information.", other.id);
            let fix = if one.typed { format!("edit_item('{id}', changes={{'text': '(<the text>)'}})") } else { format!("set_tolerance(item='{id}', tolerance={{'type': 'reference'}})") };
            found.push((one.sheet.clone(), Finding::error("DUPLICATE_DIMENSION", message).item(id).view(Some(&one.view)).other(&other.id).fix(fix)));
        }
    }
    found.extend(chamfers(document)?);
    Ok(found)
}

/// The chamfer of a turned part that two views call out: it stands at the same place along the axis and has the same size.
fn chamfers(document: &mut Document) -> Result<Vec<(String, Finding)>> {
    /// So near along the axis, in mm of the part, two arrows point at one chamfer.
    const SAME: f64 = 0.6;
    let Some(axis) = document.model.as_ref().and_then(|m| m.features.turned_axis) else { return Ok(vec![]) };
    let mut all: Vec<(String, String, String, String, f64)> = vec![];
    for sheet in document.drawing.sheets.clone() {
        let layout = document.layout(Some(&sheet.id))?;
        for item in sheet.items.iter().filter(|i| kind(i) == "chamfer" && !is_set(i, "lost")) {
            let Some((rt, placed)) = layout.views.get(word(item, "view")).zip(layout.find(item_id(item))) else { continue };
            let Some((tip, _)) = placed.arrows.first().filter(|_| dot(rt.camera.eye, axis).abs() < 1e-3) else { continue };
            let along = dot(rt.geom.whole().unproject(rt.from_sheet(*tip)), axis);
            all.push((sheet.id.clone(), item_id(item).to_owned(), word(item, "view").to_owned(), placed.text(), along));
        }
    }
    let mut found = vec![];
    for (n, (sheet, id, view, text, at)) in all.iter().enumerate() {
        if let Some((_, first, ..)) = all[..n].iter().find(|(_, _, v, t, a)| v != view && t == text && (a - at).abs() < SAME) {
            let message = format!("{id} calls out the chamfer {text} once more; {first} does so already. A size appears once on a drawing.");
            found.push((sheet.clone(), Finding::error("DUPLICATE_DIMENSION", message).item(id).view(Some(view)).other(first).fix(format!("delete_item('{id}')"))));
        }
    }
    Ok(found)
}
