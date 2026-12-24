//! Holes that no sheet gives a size.

use std::collections::HashSet;

use dimension_document::{Document, Result};
use dimension_geom::features::Hole;
use dimension_geom::vec::dot;
use dimension_sheet::drawing::item_id;
use dimension_sheet::value::g;

use crate::values::{group, hole_table_view, kind, said, word};
use crate::{Finding, coverage};

/// One finding for each pattern of holes without a callout, a diameter or a place in a hole table on any sheet.
pub(super) fn not_called_out(document: &mut Document) -> Result<Vec<Finding>> {
    let Some(model) = document.model.clone().filter(|m| !m.is_assembly()) else { return Ok(vec![]) };
    let features = &model.features;
    let items = || document.drawing.sheets.iter().flat_map(|s| &s.items);
    let called: HashSet<&str> = items().filter(|i| ["hole_callout", "thread"].contains(&kind(i))).map(|i| word(i, "ref")).collect();
    let mut sized: HashSet<&str> = HashSet::new();
    for item in items() {
        let end = |key: &str| group(item, key).map_or("", |anchor| word(anchor, "ref"));
        if ["diameter", "radius"].contains(&kind(item)) {
            sized.insert(end("target"));
        }
        if kind(item) == "linear" && word(item, "prefix") == "⌀" {
            sized.extend([end("a"), end("b")].map(|id| id.rsplit_once('.').map_or(id, |(id, _)| id)));
        }
    }
    let is_sized = |hole: &Hole| {
        let edges = hole.faces.iter().filter_map(|f| model.body.faces.get(f)).flat_map(|f| &f.edges);
        edges.chain(&hole.faces).any(|id| sized.contains(id.as_str()))
    };
    let mut open = vec![];
    for pattern in &features.patterns {
        let holes: Vec<&Hole> = pattern.holes.iter().filter_map(|id| features.hole(id)).collect();
        if let Some(&first) = holes.first()
            && !holes.iter().any(|h| called.contains(h.id.as_str()) || is_sized(h))
        {
            open.push((pattern, first));
        }
    }
    if open.is_empty() || document.drawing.sheets.iter().all(|s| s.views.is_empty()) {
        return Ok(vec![]);
    }

    // Also sized: a ⌀ dimension of the same diameter (for instance across the hole in a section), or a hole table.
    for sheet in document.drawing.sheets.clone() {
        let layout = document.layout(Some(&sheet.id))?;
        for item in &sheet.items {
            let across = (kind(item) == "linear" && said(item, "prefix").contains('⌀')).then(|| layout.find(item_id(item))?.value).flatten();
            let table = hole_table_view(item).and_then(|view| layout.views.get(view));
            open.retain(|(_, hole)| {
                let same = across.is_some_and(|value| (value - hole.diameter).abs() < 0.011);
                let listed = table.is_some_and(|rt| (dot(hole.direction, rt.camera.eye).abs() - 1.0).abs() < 1e-6);
                !same && !listed
            });
        }
    }
    if open.is_empty() {
        return Ok(vec![]);
    }
    // The coverage check knows more ways a hole is sized (one callout with the count of like holes, holes in line through
    // two flanges): it has the last word.
    if let Ok(cover) = coverage(document) {
        let lacking = |name: String| cover.missing.iter().any(|gap| gap.missing == "size" && gap.feature.starts_with(&name));
        open.retain(|(pattern, hole)| lacking(format!("hole pattern {} (", pattern.id)) || lacking(format!("hole {} (", hole.id)));
    }
    let say = |(pattern, hole): (&dimension_geom::features::Pattern, &Hole)| {
        let count = if pattern.count > 1 { format!("{}X ", pattern.count) } else { String::new() };
        let message = format!("Hole pattern {} ({count}⌀{}) has no callout or diameter on any sheet.", pattern.id, g(hole.diameter));
        let fix = format!("add_hole_callout(view=<a view that shows it as a circle>, hole='{}')", hole.id);
        Finding::warning("HOLE_NOT_CALLED_OUT", message).item(&hole.id).fix(fix)
    };
    Ok(open.into_iter().map(say).collect())
}
