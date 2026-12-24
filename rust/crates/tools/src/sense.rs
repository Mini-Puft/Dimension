//! Refuses arguments that are the right type but make no sense, before anything is changed.

use std::collections::HashSet;

use dimension_document::{Map, Result};
use dimension_geom::num::hypot;
use dimension_sheet::value::{float, g, repr, text};
use dimension_sheet::drawing::Drawing;
use serde_json::Value;

use crate::args::Args;
use crate::session::Session;
use crate::tool::{Tool, refuse};

/// Goes on when the condition holds, else leaves with the message.
macro_rules! need {
    ($holds:expr, $($message:tt)*) => {
        // A comparison with a number that is none does not hold either.
        if !std::convert::identity::<bool>($holds) {
            refuse!($($message)*);
        }
    };
}

/// A number, and not a truth value.
fn number(value: &Value) -> Option<f64> {
    value.as_f64()
}

fn is_id(drawing: &Drawing, id: &str) -> bool {
    drawing.sheets.iter().any(|sheet| sheet.view(id).is_some() || sheet.items.iter().any(|item| item.get("id").is_some_and(|i| i == id)))
}

/// Those of the names that nothing on the sheets has.
fn unknown(drawing: &Drawing, ids: Vec<String>) -> String {
    ids.into_iter().filter(|id| !is_id(drawing, id)).collect::<Vec<_>>().join(", ")
}

fn items<'a>(drawing: &'a Drawing, kind: &str) -> impl Iterator<Item = &'a Map> {
    let of_kind = move |item: &&Map| item.get("type").is_some_and(|t| t == kind);
    drawing.sheets.iter().flat_map(|sheet| &sheet.items).filter(of_kind)
}

fn entry(item: &Map, key: &str) -> String {
    item.get(key).map(text).unwrap_or_default()
}

/// Digits with at most one point and one comma among them.
fn is_plain_number(written: &str, comma: bool) -> bool {
    let bare = written.replacen('.', "", 1);
    let bare = if comma { bare.replacen(',', "", 1) } else { bare };
    !bare.is_empty() && bare.chars().all(|c| c.is_ascii_digit())
}

pub fn check(session: &Session, tool: &Tool, a: &mut Args) -> Result<()> {
    by_name_of_parameter(tool, a)?;
    if tool.name == "add_angular_dimension" {
        need!(a.number("radius").is_none_or(|r| r > 0.0), "radius is where the dimension arc is drawn, in mm, greater than zero.");
    }
    if a.has("between") {
        need!(matches!(a.list("between"), [one, other] if one != other), "between names the two points the tolerance or dimension applies between, for example ['C', 'D'].");
    }
    if let Some(tolerance) = a.group("tolerance").filter(|t| t.get("type").is_some_and(|kind| kind == "fit")) {
        let show = tolerance.get("show").filter(|show| !show.is_null());
        let known = show.is_none_or(|show| ["symbol", "deviation", "limits"].iter().any(|word| show == word));
        need!(known, "show is 'symbol' (H7 alone), 'deviation' (H7 with its deviations) or 'limits' (the two limit sizes).");
    }
    scale(session, tool.name, a)?;
    by_tool(session, tool.name, a)
}

/// Rules that hold for every tool, by the name of the parameter and its schema.
fn by_name_of_parameter(tool: &Tool, a: &mut Args) -> Result<()> {
    for (key, value) in a.entries().clone() {
        let schema = &tool.properties[&key];
        let key = key.as_str();
        if schema["type"] == "array" && schema["items"]["type"] == "string" {
            let entries = value.as_array().map_or(&[][..], Vec::as_slice);
            need!(entries.iter().all(|v| v.is_string() || v.is_number()), "Every entry of {key} is a piece of text; got {}.", repr(&value));
            a.set(key, entries.iter().map(text).collect());
        }
        if ["count", "spaces", "limit"].contains(&key) {
            need!(number(&value).is_none_or(|n| n >= 1.0), "{key} must be 1 or more.");
        }
        if ["thread_depth", "max_width", "size", "length", "depth"].contains(&key) {
            need!(number(&value).is_none_or(|n| n > 0.0), "{key} must be greater than zero.");
        }
        if ["thread", "rev", "letter"].contains(&key) {
            need!(value.as_str().is_none_or(|w| !w.trim().is_empty()), "{key} is empty.");
        }
    }
    Ok(())
}

fn scale(session: &Session, tool: &str, a: &Args) -> Result<()> {
    let Some(scale) = a.number("scale") else { return Ok(()) };
    if let (Some(model), Some(sheet)) = (&session.doc.model, session.doc.drawing.sheets.first())
        && ["add_view", "set_view", "add_standard_views", "add_section_view"].contains(&tool)
    {
        // A view many times larger than the paper cannot be drawn on it, and placing dimensions around it takes minutes.
        let [x0, y0, z0, x1, y1, z1] = model.bbox();
        let reach = hypot(hypot(x1 - x0, y1 - y0), z1 - z0) * scale;
        let (width, height) = sheet.spec.size_mm()?;
        let paper = width.max(height);
        need!(
            reach <= 12.0 * paper,
            "At scale {} the part would be about {:.1} m across on a {} mm sheet. Use a smaller scale, or a detail view for the small features.",
            g(scale),
            reach / 1000.0,
            g(paper)
        );
    }
    if ["add_section_view", "add_detail_view", "add_view", "set_view", "add_standard_views"].contains(&tool) {
        need!((0.001..=1000.0).contains(&scale), "scale runs from 0.001 to 1000 (1 is full size, 0.5 half size, 2 double).");
    }
    Ok(())
}

/// None, or a number that holds.
fn fits(value: Option<f64>, holds: impl Fn(f64) -> bool) -> bool {
    value.is_none_or(holds)
}

#[allow(clippy::too_many_lines)] // one arm for each tool
fn by_tool(session: &Session, tool: &str, a: &Args) -> Result<()> {
    let drawing = &session.doc.drawing;
    let says = |key: &str| !a.must(key).trim().is_empty();
    match tool {
        "add_chamfer_callout" => need!(fits(a.number("angle"), |x| 0.0 < x && x < 90.0), "The chamfer angle lies between 0 and 90 degrees."),
        "set_sheet_size" => need!(says("size"), "Give the sheet size, for example 'A3' or 'ANSI B'."),
        "delete_sheet" => need!(says("sheet"), "Give the sheet to delete, for example 'S2'."),
        "add_revision" => need!(says("description"), "A revision line says what changed: give a description."),
        "add_surface_finish" => {
            let asks = ["ra", "text", "requirements", "label", "machining", "operations", "all_over"].iter().any(|k| a.yes(k));
            need!(asks, "A surface texture symbol needs something to say: ra, requirements, machining or text.");
            need!(!(a.yes("all_around") && a.yes("all_over")), "all_around (the outline of this view) and all_over (every surface) cannot both apply.");
            need!(a.word("ra").is_none_or(|ra| is_plain_number(ra, true)), "ra is the roughness value as a number, for example '1.6'. Use text for anything else.");
        }
        "add_detail_view" => {
            need!(a.size("radius") >= 0.05, "radius is the size of the detail circle in model mm, at least 0.05.");
            free_letter(drawing, a)?;
        }
        "add_section_view" => free_letter(drawing, a)?,
        "set_unhatched" => {
            need!(fits(a.number("width"), |x| x > 0.0), "width must be greater than zero.");
            need!(fits(a.number("height"), |x| x > 0.0), "height must be greater than zero.");
        }
        "add_broken_out_section" => need!(["width", "height", "depth"].iter().all(|k| a.size(k) > 0.0), "width, height and depth must be greater than zero."),
        "add_overlay" => need!(fits(a.number("weight"), |x| (0.05..=2.0).contains(&x)), "weight is a line width in mm, from 0.05 to 2."),
        "add_note" => {
            need!(says("text"), "The note has no text.");
            need!(fits(a.number("height"), |x| (0.5..=100.0).contains(&x)), "height is the letter height in mm, from 0.5 to 100.");
        }
        "add_leader_note" => need!(says("text"), "The note has no text."),
        "add_table" => table(a)?,
        "set_general_notes" => need!(fits(a.number("max_width"), |x| x >= 15.0), "max_width is the widest a line may be in mm before it wraps; at least 15."),
        "set_title_block" => {
            let one_text = |v: &Value| v.is_null() || v.is_string() || v.is_number();
            need!(a.group("fields").is_none_or(|fields| fields.values().all(one_text)), "Each title block field takes one text.");
        }
        "set_standard" => {
            if let Some(settings) = a.group("settings") {
                settings_of_style(settings)?;
            }
        }
        "lookup_fit" => fit(a.must("fit"))?,
        "tolerance_stack" => {
            need!(fits(a.number("general"), |x| x >= 0.0), "general is the plus-and-minus general tolerance in mm; zero or more.");
            let id = |d: &String| !d.starts_with("--") && !d.trim_matches(['+', '-']).is_empty();
            need!(a.words("dimensions").iter().all(id), "Each entry is a dimension id, with one '-' in front for a dimension that subtracts: 'd1', '-d2'.");
        }
        "search_standards" => need!(a.whole("limit").is_none_or(|n| (1..=20).contains(&n)), "limit is the number of passages to return, from 1 to 20."),
        "render_preview" => {
            need!(fits(a.number("margin"), |x| x >= 0.0), "margin is the space kept around the view in mm and cannot be negative.");
            if a.has("region") {
                let region: Vec<_> = a.list("region").iter().filter_map(number).collect();
                let ok = a.list("region").len() == 4 && matches!(region[..], [x0, y0, x1, y1] if x1 > x0 && y1 > y0);
                need!(ok, "region is [x0, y0, x1, y1] in sheet mm, with x1 greater than x0 and y1 greater than y0.");
            }
            need!(fits(a.number("dpi"), |x| (20.0..=1200.0).contains(&x)), "dpi runs from 20 to 1200.");
            let unknown = unknown(drawing, a.words("highlight"));
            need!(unknown.is_empty(), "There is no item or view {unknown} to highlight.");
        }
        "list_items" => {
            if let Some(view) = a.filled("view") {
                need!(drawing.sheets.iter().any(|sheet| sheet.view(view).is_some()), "There is no view {view}.");
            }
        }
        "check_drawing" => {
            let unknown = unknown(drawing, a.words("items"));
            need!(unknown.is_empty(), "There is no item {unknown}.");
        }
        "edit_item" => need!(a.yes("changes"), "changes is empty: name at least one setting to change."),
        "add_linear_dimension" => need!(fits(a.number("offset"), |x| x > 0.0), "offset is the distance from the outline out to the dimension line, greater than zero."),
        "add_gdt_frame" => frame(a)?,
        "add_datum_target" => {
            let label = a.must("label").to_uppercase();
            need!(!items(drawing, "datum_target").any(|i| entry(i, "label").to_uppercase() == label), "Datum target {label} already exists. Each target has its own number.");
        }
        "add_bolt_circle" => {
            let (pattern, view) = (a.must("pattern").to_uppercase(), a.must("view"));
            let drawn = items(drawing, "bolt_circle").any(|i| i.get("view").is_some_and(|v| v == view) && entry(i, "ref").to_uppercase() == pattern);
            need!(!drawn, "The bolt circle of {pattern} is already drawn in view {view}.");
        }
        _ => {}
    }
    Ok(())
}

fn free_letter(drawing: &Drawing, a: &Args) -> Result<()> {
    if let Some(letter) = a.filled("label").map(str::to_uppercase) {
        let taken = drawing.sheets.iter().flat_map(|sheet| &sheet.views).any(|view| view.label == letter);
        need!(!taken, "The letter {letter} already names another view. Each section and detail has its own letter.");
    }
    Ok(())
}

fn table(a: &Args) -> Result<()> {
    let rows = a.list("rows");
    let cells = |row: &Value| row.as_array().map_or(0, Vec::len);
    need!(!rows.is_empty() && rows.iter().all(|r| cells(r) > 0), "rows is a list of rows, each a list of cell texts.");
    let cols = rows.iter().map(cells).max().unwrap_or(0);
    need!(fits(a.number("height"), |x| (0.5..=50.0).contains(&x)), "height is the letter height in mm, from 0.5 to 50.");
    if a.has("align") {
        let align = a.words("align");
        let ok = align.len() == cols && align.iter().all(|x| ["left", "center", "right"].contains(&x.as_str()));
        need!(ok, "align is one of left, center, right for each of the {cols} columns.");
    }
    if a.has("col_widths") {
        let widths = a.list("col_widths");
        need!(widths.len() == cols && widths.iter().all(|w| number(w).is_some_and(|w| w > 0.0)), "col_widths is one positive width in mm for each of the {cols} columns.");
    }
    if let Some(heading) = a.whole("header_rows") {
        need!((0..=rows.len() as i64).contains(&heading), "header_rows runs from 0 to the number of rows ({}).", rows.len());
    }
    let mut covered = HashSet::new();
    for span in a.list("spans") {
        // Each span is [row, first column, number of columns], counted from 0.
        let numbers: Vec<_> = span.as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
        let whole = span.as_array().is_some_and(|s| s.len() == numbers.len());
        let ([row, col, wide], true) = (numbers[..].try_into().unwrap_or([0; 3]), whole && numbers.len() == 3) else {
            refuse!("Each span is [row, first column, number of columns], counted from 0.");
        };
        let (last_row, cols) = (rows.len() as i64 - 1, cols as i64);
        let inside = (0..=last_row).contains(&row) && (0..cols).contains(&col) && wide >= 1 && col + wide <= cols;
        need!(inside, "A span must stay inside the table: row 0 to {last_row}, columns 0 to {}.", cols - 1);
        for c in col..col + wide {
            need!(covered.insert((row, c)), "Two spans cover the same cell.");
        }
    }
    Ok(())
}

fn settings_of_style(settings: &Map) -> Result<()> {
    need!(!settings.contains_key("standard") && !settings.contains_key("units"), "standard and units are arguments of their own: set_standard(standard='ISO', units='mm').");
    let given = |key: &str| settings.get(key).filter(|v| !v.is_null());
    let height = given("text_h").is_none_or(|h| h.as_f64().is_some_and(|h| (1.0..=50.0).contains(&h)));
    need!(height, "text_h is the letter height in mm, from 1 to 50.");
    // A truth value counts as the number it is in Python.
    let denominator = |f: &Value| !f.is_string() && float(f).is_ok_and(|f| [0.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0].contains(&f));
    need!(given("fraction").is_none_or(denominator), "fraction is 0 (decimals) or a denominator: 2, 4, 8, 16, 32 or 64.");
    Ok(())
}

fn fit(given: &str) -> Result<()> {
    need!(given.matches('/').count() <= 1, "A fit is one hole class and one shaft class, for example 'H7/g6'.");
    let fit = given.trim();
    need!(!fit.is_empty() && !fit.starts_with('/') && !fit.ends_with('/'), "Give a class such as 'H7', or a hole and shaft pair such as 'H7/g6'.");
    if let Some((hole, shaft)) = fit.split_once('/') {
        let capital = hole.trim().chars().next().is_some_and(char::is_uppercase);
        let small = shaft.trim().chars().next().is_some_and(char::is_lowercase);
        need!(capital && small, "A pair is written hole first, then shaft: capital letters for the hole, small letters for the shaft, as in 'H7/g6'.");
    }
    Ok(())
}

fn frame(a: &Args) -> Result<()> {
    let kind = a.must("characteristic").to_lowercase();
    need!(is_plain_number(&a.must("tolerance").trim().replace(',', "."), false), "tolerance is the value in the frame, a number such as '0.05'.");
    need!(!(a.yes("all_around") && a.yes("all_over")), "Give all_around or all_over, not both.");
    let round = ["position", "straightness", "perpendicularity", "parallelism", "angularity", "concentricity"];
    need!(!a.yes("diameter_zone") || round.contains(&kind.as_str()), "A diameter (cylindrical) zone does not apply to {kind}.");
    let material = a.words("modifiers").iter().any(|m| ["M", "L"].contains(&m.to_uppercase().as_str()));
    let sized = round.contains(&kind.as_str()) || ["flatness", "symmetry"].contains(&kind.as_str());
    need!(!material || sized, "The material condition modifiers M and L do not apply to {kind}.");
    for datum in a.words("datums") {
        for letter in datum.split('(').next().unwrap_or("").split('-') {
            need!(!["I", "O", "Q"].contains(&letter.trim().to_uppercase().as_str()), "Datum letters I, O and Q are not used (they read as 1 and 0).");
        }
    }
    Ok(())
}
