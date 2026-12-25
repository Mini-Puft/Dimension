//! Lays a drawing out in two ways and keeps the better one, sheet by sheet: once with every item put right where it stands
//! (`tidy`), and once with the places of all items on a sheet planned together first (`plan`).

use dimension_document::{Document, Map, Result};
use dimension_review::{Severity, check};
use dimension_sheet::drawing::Drawing;

use crate::looks::Looks;
use crate::plan::{forget_places, plan};
use crate::tidy::{left_after, tidy};

/// What speaks against a sheet: errors, warnings, and how it looks.
type Against = (usize, usize, f64);

fn against(doc: &mut Document, sheet: &str) -> Result<Against> {
    let found = check(doc, Some(sheet))?;
    let errors = found.iter().filter(|f| f.severity == Severity::Error).count();
    Ok((errors, found.len() - errors, Looks::of(doc, sheet)?.cost()))
}

fn better(a: &Against, b: &Against) -> bool {
    (a.0, a.1) < (b.0, b.1) || (a.0, a.1) == (b.0, b.1) && a.2 < b.2
}

/// All sheets of a drawing together.
fn whole(doc: &mut Document) -> Result<Against> {
    let found = check(doc, None)?;
    let errors = found.iter().filter(|f| f.severity == Severity::Error).count();
    let mut cost = 0.0;
    for sheet in sheets(&doc.drawing) {
        cost += Looks::of(doc, &sheet)?.cost();
    }
    Ok((errors, found.len() - errors, cost))
}

fn sheets(drawing: &Drawing) -> Vec<String> {
    drawing.sheets.iter().map(|s| s.id.clone()).collect()
}

/// Do two drawings hold the same views on the same sheets, so that a sheet of one can stand for that of the other?
fn alike(a: &Drawing, b: &Drawing) -> bool {
    let of = |d: &Drawing| d.sheets.iter().map(|s| (s.id.clone(), s.views.iter().map(|v| (v.id.clone(), v.scale.to_bits(), v.detail.clone())).collect::<Vec<_>>())).collect::<Vec<_>>();
    of(a) == of(b)
}

/// Every item gets its place anew. Places given by hand are given up as well.
pub fn lay_out(doc: &mut Document) -> Result<Map> {
    dimension_geom::progress::report("Laying out the drawing");
    let (mut one, mut two) = (doc.scratch(), doc.scratch());
    let planned = |doc: &mut Document| -> Result<Map> {
        forget_places(doc);
        let mut unplanned = vec![];
        // The sheets do not touch each other's places: each is planned on a copy of its own, all at the same time.
        let mut copies: Vec<(String, Document)> = sheets(&doc.drawing).into_iter().map(|sheet| (sheet, doc.scratch())).collect();
        std::thread::scope(|threads| {
            let started: Vec<_> = copies.iter_mut().map(|(sheet, copy)| threads.spawn(move || plan(copy, sheet).is_ok())).collect();
            for (n, plan) in started.into_iter().enumerate() {
                // (a sheet that cannot be planned goes on as it was)
                if !plan.join().unwrap_or(false) {
                    unplanned.push(n);
                }
            }
        });
        for (n, (_, copy)) in copies.iter().enumerate().filter(|(n, _)| !unplanned.contains(n)) {
            doc.drawing.sheets[n] = copy.drawing.sheets[n].clone();
        }
        doc.changed();
        tidy(doc)
    };
    let (first, second) = std::thread::scope(|threads| {
        let other = threads.spawn(|| planned(&mut two));
        (tidy(&mut one), other.join())
    });
    let first = first?;
    // The planner is the newer of the two: when it fails, the other result stands.
    let Ok(Ok(second)) = second else {
        doc.as_one_step(|doc| {
            doc.put_back(one.drawing.clone());
            Ok(())
        })?;
        return Ok(first);
    };
    let (of_one, of_two) = (whole(&mut one)?, whole(&mut two)?);
    let planned_wins = better(&of_two, &of_one);
    let (mut best, mut said, least) = if planned_wins { (two.scratch(), second, of_two) } else { (one.scratch(), first, of_one) };
    let mut chosen: Vec<String> = sheets(&best.drawing).into_iter().filter(|_| planned_wins).collect();
    if alike(&one.drawing, &two.drawing) {
        let mut mixed = one.scratch();
        let mut from_plan = vec![];
        for (n, sheet) in sheets(&one.drawing).into_iter().enumerate() {
            if better(&against(&mut two, &sheet)?, &against(&mut one, &sheet)?) {
                mixed.drawing.sheets[n] = two.drawing.sheets[n].clone();
                from_plan.push(sheet);
            }
        }
        mixed.changed();
        // (some rules look at all sheets together)
        if better(&whole(&mut mixed)?, &least) {
            (best, chosen) = (mixed, from_plan);
        }
    }
    let done = said.get("done").cloned();
    said = left_after(&mut best)?;
    said.insert("done".into(), done.unwrap_or_default());
    said.insert("planned_together".into(), chosen.into());
    doc.as_one_step(|doc| {
        doc.put_back(best.drawing);
        Ok(())
    })?;
    Ok(said)
}
