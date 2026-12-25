//! Faults that the program itself does not draw any more, made by hand: the rules have to see them all the same.

use std::path::Path;

use dimension_document::{Document, Kit};
use dimension_geom::geom2d as g;
use dimension_place::Layout;
use dimension_sheet::DataFolder;
use dimension_sheet::placed::Role;

use super::SheetCheck;

/// What the rules for lines and features say of a drawing after its layout has been changed.
fn said_after(change: impl Fn(&mut Layout)) -> Vec<&'static str> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let kit = Kit::load(DataFolder::at(root.join("../../../data")).unwrap(), None).unwrap();
    let mut doc = Document::new(kit.clone());
    doc.open(&root.join("tests/data/pedestal_faults.dsd")).unwrap();
    let mut layout = Layout::new(&doc.drawing, &doc.drawing.sheets[0], doc.model.as_ref(), &kit.resources).unwrap();
    change(&mut layout);
    let mut check = SheetCheck::new(&doc.drawing, &doc.drawing.sheets[0], doc.model.as_deref(), &layout);
    check.lines();
    check.leaders();
    check.spacing();
    check.hidden_by_others();
    check.too_close();
    check.shown_features().unwrap();
    check.finish().iter().map(|f| f.code).collect()
}

#[test]
fn the_program_draws_gaps_threads_and_clear_centre_lines() {
    let said = said_after(|_| ());
    for code in ["EXT_NO_GAP", "LINES_COINCIDE", "THREAD_NOT_SHOWN"] {
        assert!(!said.contains(&code), "{said:?}");
    }
}

#[test]
fn an_extension_line_without_a_gap_is_seen() {
    let said = said_after(|layout| {
        for (line, _) in layout.placed.iter_mut().filter(|p| p.kind == "linear").flat_map(|p| &mut p.lines).filter(|(line, role)| *role == Role::Ext && line.len() == 2) {
            line[0] = g::add(line[0], g::mul(g::unit(g::sub(line[0], line[1])), 4.0));
        }
    });
    assert!(said.contains(&"EXT_NO_GAP"), "{said:?}");
}

#[test]
fn a_line_on_top_of_a_centre_line_is_seen() {
    let said = said_after(|layout| {
        let center = layout.placed.iter().find(|p| p.kind == "centerline").and_then(|p| p.lines.first()).unwrap().0.clone();
        layout.placed.iter_mut().find(|p| p.kind == "linear").unwrap().lines.push((center, Role::Ext));
    });
    assert!(said.contains(&"LINES_COINCIDE"), "{said:?}");
}

#[test]
fn a_thread_drawn_as_a_plain_hole_is_seen() {
    let said = said_after(|layout| layout.placed.retain(|p| p.kind != "thread_mark"));
    assert!(said.contains(&"THREAD_NOT_SHOWN"), "{said:?}");
}

#[test]
fn an_arrow_in_the_air_is_seen() {
    let before = said_after(|_| ()).iter().filter(|c| **c == "ARROW_ON_NOTHING").count();
    let said = said_after(|layout| {
        let leader = layout.placed.iter_mut().find(|p| p.kind == "hole_callout" && p.lines.first().is_some_and(|(l, _)| l.len() > 1)).unwrap();
        leader.lines[0].0[0] = g::add(leader.lines[0].0[0], [2.5, 1.5]);
    });
    assert!(said.iter().filter(|c| **c == "ARROW_ON_NOTHING").count() > before, "{said:?}");
}

#[test]
fn lettering_that_crowds_other_lettering_is_seen() {
    let count = |said: Vec<&str>| said.iter().filter(|c| **c == "TOO_CLOSE").count();
    let before = count(said_after(|_| ()));
    let after = count(said_after(|layout| {
        let mut lettered = layout.placed.iter_mut().filter(|p| p.kind == "linear" && !p.texts.is_empty());
        let (one, two) = (lettered.next().unwrap(), lettered.next().unwrap());
        two.texts[0].origin = g::add(one.texts[0].origin, [0.0, 1.8 * one.texts[0].block.h]);
    }));
    assert!(after > before, "{before} {after}");
}

#[test]
fn an_arc_along_the_outline_is_seen() {
    let said = said_after(|layout| {
        let rt = layout.views.get("V1").unwrap();
        let long = |e: &&dimension_geom::project::Ent2| g::dist(e.p0, e.p1);
        let lines = rt.geom.entities().by_id.values().filter(|e| e.kind == dimension_geom::project::EntKind::Line && e.visible == dimension_geom::project::Seen::Visible);
        let edge = lines.max_by(|a, b| long(a).total_cmp(&long(b))).unwrap();
        let (a, b) = (rt.to_sheet(edge.p0), rt.to_sheet(edge.p1));
        let beside = g::mul(g::perp(g::unit(g::sub(b, a))), 1.5);
        let arc = layout.placed.iter_mut().find(|p| p.kind == "linear").unwrap();
        arc.kind = "angular".into();
        arc.lines = vec![([0.3, 0.5, 0.7].map(|t| g::add(g::lerp(a, b, t), beside)).into(), Role::Dim)];
        arc.info.shift_remove("near");
    });
    assert!(said.contains(&"SPACING_FIRST"), "{said:?}");
}

#[test]
fn a_value_against_the_outline_is_seen() {
    let count = |said: Vec<&str>| said.iter().filter(|c| **c == "TOO_CLOSE").count();
    let before = count(said_after(|_| ()));
    let after = count(said_after(|layout| {
        let left = layout.views.get("V1").unwrap().bbox();
        let value = layout.placed.iter_mut().find(|p| p.kind == "linear" && !p.texts.is_empty() && p.info.get("view").is_none_or(|v| v == "V1")).unwrap();
        let text = &mut value.texts[0];
        let bounds = text.bounds(0.0);
        // (its lowest left corner a third of a millimetre from the lowest left corner of the part)
        text.origin = g::add(text.origin, [left[0] - 0.3 - bounds[2], left[1] + 0.5 - bounds[1]]);
    }));
    assert!(after > before, "{before} {after}");
}
