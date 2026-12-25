//! The drafting rule checker.
//!
//! It does not trust the placement engine: every rule is tested again on the finished geometry (the actual lines, arrows
//! and text boxes on the sheet against the actual part lines). Each finding names the item, says what is wrong, and
//! suggests the tool call that fixes it.

mod content;
mod holes;
mod leaders;
mod lines;
mod load;
mod reach;
mod rules;
mod sheet;
mod spacing;
mod statements;
mod steps;
#[cfg(test)]
mod tests;
mod text;
mod twice;
mod views;

use std::collections::HashMap;

use dimension_document::{Document, Result};
use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_geom::model::Model;
use dimension_place::{Layout, ViewRT};
use dimension_sheet::drawing::{Drawing, Sheet};
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::textblock::PlacedText;

pub use load::{Load, half_of, loads};
pub use rules::RULES;
pub use sheet::led_up_to;
pub use statements::note_for;

use crate::Finding;

const DIMENSIONS: [&str; 5] = ["linear", "angular", "diameter", "radius", "ordinate"];
const ON_LEADERS: [&str; 12] =
    ["envelope", "diameter", "radius", "hole_callout", "thread", "leader_note", "chamfer", "gdt", "finish", "datum_target", "weld", "balloon"];

fn is_dimension(kind: &str) -> bool {
    DIMENSIONS.contains(&kind)
}

fn is_on_leader(kind: &str) -> bool {
    ON_LEADERS.contains(&kind)
}

/// Dimensions, everything on a leader, and datum symbols: what belongs outside the outline.
fn is_annotation(kind: &str) -> bool {
    is_dimension(kind) || is_on_leader(kind) || kind == "datum"
}

/// Tests one sheet, or all of them, against every rule. Errors stand before warnings on each sheet.
pub fn check(document: &mut Document, sheet: Option<&str>) -> Result<Vec<Finding>> {
    let sheets = match sheet {
        Some(id) => vec![document.drawing.locate_sheet(Some(id))?],
        None => (0..document.drawing.sheets.len()).collect(),
    };
    let mut found = vec![];
    for at in sheets {
        found.extend(check_sheet(document, at)?);
    }
    if sheet.is_none() {
        for (on, mut finding) in twice::sizes(document)?.into_iter().chain(steps::lengths(document)?) {
            finding.sheet = on;
            if !found.iter().any(|f| f.code == finding.code && f.item == finding.item) {
                found.push(finding);
            }
        }
    }
    Ok(found)
}

/// Every rule, and with them whether the part is fully dimensioned: what a finished drawing has to pass.
pub fn check_finished(document: &mut Document, sheet: Option<&str>) -> Result<Vec<Finding>> {
    let mut found = check(document, sheet)?;
    let first = document.drawing.sheets.first().map(|s| s.id.clone());
    let whole = sheet.is_none() || document.drawing.locate_sheet(sheet)? == 0;
    if whole && document.model.is_some() && document.drawing.sheets.iter().any(|s| !s.views.is_empty()) {
        for gap in crate::coverage(document)?.missing {
            // A hole without a size is found by the rules already.
            if gap.missing == "size" && found.iter().any(|f| f.code == "HOLE_NOT_CALLED_OUT" && gap.feature.contains(f.message.split(' ').nth(1).unwrap_or("-"))) {
                continue;
            }
            let mut finding = Finding::error("NOT_FULLY_DIMENSIONED", format!("{}: {}.", gap.feature, gap.missing)).fix(gap.fix);
            finding.sheet = first.clone().unwrap_or_default();
            found.push(finding);
        }
        found.sort_by_key(|f| f.severity);
    }
    Ok(found)
}

fn check_sheet(document: &mut Document, at: usize) -> Result<Vec<Finding>> {
    let id = document.drawing.sheets[at].id.clone();
    let layout = document.layout(Some(&id))?;
    // What concerns the whole drawing is said once, with the first sheet.
    let first = at == 0;
    let uncalled = if first { holes::not_called_out(document)? } else { vec![] };

    let drawing = &document.drawing;
    let mut check = SheetCheck::new(drawing, &drawing.sheets[at], document.model.as_deref(), &layout);
    check.problems();
    check.views()?;
    check.limits()?;
    check.text()?;
    check.lines();
    check.leaders();
    check.spacing();
    check.long_leaders()?;
    check.finish_symbols();
    check.half_views();
    check.duplicates();
    check.needless();
    check.found.extend(uncalled);
    if first && check.model.is_some() {
        check.content();
    }
    check.center_marks();
    if !check.layout.views.is_empty() {
        check.standing()?;
        check.tables();
        check.hidden_by_others();
        check.too_close();
        check.named_views();
        check.symbol_notes();
        check.letters();
        check.symbols_on_lines();
        check.wrong_lines();
        check.shown_features()?;
        check.overloaded();
        check.repeated_scale();
        check.openings();
        check.datum_arrows();
        check.arc_symbols();
    }
    Ok(check.finish())
}

/// A text on the sheet with its outline.
struct Lettered<'a> {
    placed: &'a Placed,
    text: &'a PlacedText,
    poly: [Pt; 4],
    bounds: Box2,
}

struct SheetCheck<'a> {
    drawing: &'a Drawing,
    sheet: &'a Sheet,
    model: Option<&'a Model>,
    layout: &'a Layout,
    by_id: HashMap<&'a str, &'a Placed>,
    lettered: Vec<Lettered<'a>>,
    found: Vec<Finding>,
}

impl<'a> SheetCheck<'a> {
    fn new(drawing: &'a Drawing, sheet: &'a Sheet, model: Option<&'a Model>, layout: &'a Layout) -> Self {
        let lettered = layout.placed.iter().flat_map(|placed| {
            placed.texts.iter().map(move |text| {
                let poly = text.polygon(0.15);
                Lettered { placed, text, poly, bounds: g::box_of(&poly) }
            })
        });
        let by_id = layout.placed.iter().map(|p| (p.id.as_str(), p)).collect();
        SheetCheck { drawing, sheet, model, layout, by_id, lettered: lettered.collect(), found: vec![] }
    }

    fn view_of(&self, placed: &Placed) -> Option<&'a ViewRT> {
        self.view(placed.view.as_deref().unwrap_or(""))
    }

    fn view(&self, id: &str) -> Option<&'a ViewRT> {
        self.layout.views.get(id)
    }

    fn is_assembly(&self) -> bool {
        self.model.is_some_and(Model::is_assembly)
    }

    /// Items that lost their feature or view.
    fn problems(&mut self) {
        for problem in &self.layout.problems {
            let fix = format!("delete_item('{}') and add it again on a feature that exists (list_features shows the ids)", problem.id);
            self.found.push(Finding::error("NOT_DRAWN", problem.message.clone()).item(&problem.id).fix(fix));
        }
    }

    fn finish(mut self) -> Vec<Finding> {
        for finding in &mut self.found {
            finding.sheet.clone_from(&self.sheet.id);
            let (Some(item), Some(fix)) = (&finding.item, &mut finding.fix) else { continue };
            // An id every sheet has of its own (the general notes, the parts list): the fix names the sheet meant.
            if self.drawing.sheets.iter().any(|other| other.id != self.sheet.id && other.item(item).is_some()) {
                for lead in [format!("_item('{item}'"), format!("_item(item='{item}'")] {
                    *fix = fix.replace(&lead, &format!("{lead}, sheet='{}'", self.sheet.id));
                }
            }
        }
        self.found.sort_by_key(|f| f.severity);
        self.found
    }
}

/// The call that moves an item out of the way.
fn move_it(placed: &Placed) -> String {
    let id = &placed.id;
    match placed.kind.as_str() {
        "linear" => format!("move_item('{id}', side=<other side>), or make room with move_view on the neighbouring view, or move_item('{id}', offset=<mm>)"),
        kind if is_on_leader(kind) => {
            format!("move_item('{id}', angle=<degrees>, length=<mm>) to choose another leader direction, or delete and place it on another view")
        }
        "note" => format!("move_item('{id}', x=<mm>, y=<mm>)"),
        "angular" => format!("edit_item('{id}', radius=<mm>)"),
        "view_label" | "detail_circle" | "cut_line" | "detail_edge" => {
            format!("move_view('{}', ...) to make room", placed.view.as_deref().unwrap_or("None"))
        }
        _ => format!("move_item('{id}', ...)"),
    }
}

/// The first line of an item that is drawn as a leader.
fn leader_of(placed: &Placed) -> Option<&Vec<Pt>> {
    placed.lines.iter().find(|(_, role)| *role == Role::Leader).map(|(line, _)| line)
}

/// Placed beside its feature on purpose.
fn is_near(placed: &Placed) -> bool {
    crate::values::is_set(&placed.info, "near")
}

/// The first line of the text of an item, quoted.
fn first_line(placed: &Placed) -> String {
    dimension_sheet::value::quoted(placed.text().lines().next().unwrap_or(""))
}

/// An "s" unless there is one.
fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// Is the sheet point on a cut face (the section lining) of this section view? None when the view is no section, or a
/// removed section, which shows the cut face only (`on_material` is the cut face there already).
fn on_cut_face(rt: &ViewRT, q: Pt) -> Option<bool> {
    let faces = rt.loops();
    if faces.is_empty() || rt.is_slice() {
        return None;
    }
    let v = rt.from_sheet(q);
    Some(faces.iter().any(|face| g::point_in_poly(v, &face[0]) && !face[1..].iter().any(|hole| g::point_in_poly(v, hole))))
}

/// In a section view: does the cut face lie ahead of the sheet point `p`, looking along `n`? None when the point is not
/// on the boundary of a cut face or the view is no section.
fn cut_ahead(rt: &ViewRT, p: Pt, n: Pt) -> Option<bool> {
    const STEP: f64 = 0.7;
    let lined = |way: f64| on_cut_face(rt, g::add(p, g::mul(n, way)));
    let (ahead, behind) = (lined(STEP)?, lined(-STEP)?);
    (ahead != behind).then_some(ahead)
}

/// Does a leader that leaves its tip along `u` run into the material there?
fn into_material(rt: &ViewRT, tip: Pt, u: Pt) -> bool {
    let on = |way: f64| rt.on_material(g::add(tip, g::mul(u, way)));
    on(0.8) && !on(-0.8)
}
