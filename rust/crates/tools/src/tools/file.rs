//! Starting, opening, saving and exporting drawings, templates, models and sets.

use std::path::Path;

use dimension_document::marks::{self, Status};
use dimension_document::{Document, DraftError, ImportOptions, Map, Result, paths};
use dimension_output::pdf::to_pdf;
use dimension_review::Severity;
use dimension_sheet::templates;
use dimension_sheet::value::{g, text, truthy};
use serde_json::{Value, json};

use super::{counted, is_model, save};
use crate::schema::{flag, number, one_of, text as word, texts};
use crate::session::Session;
use crate::sets::{Set, file_name, make_folder};
use crate::tool::{Tool, map, refuse};

#[allow(clippy::too_many_lines)] // a table
pub fn tools() -> Vec<Tool> {
    vec![
        Tool::new(
            "new_drawing",
            "File",
            "Start a new empty drawing: choose the standard, units and sheet size.",
            "new_drawing(standard='ASME', units='mm', sheet_size='A3')",
            |s, a| {
                let dropped = s.unsaved_work();
                let template = a.filled("template").map(str::to_owned);
                if let Some(name) = &template {
                    let own = ["standard", "units", "sheet_size", "orientation", "projection", "width_mm", "height_mm"];
                    let clash: Vec<_> = own.into_iter().filter(|k| a.has(k)).collect();
                    if !clash.is_empty() {
                        refuse!("A template brings its own {}. Give the template alone, then change what you want with set_standard or set_sheet_size.", clash.join(", "));
                    }
                    s.doc.start_from(s.templates()?.load(name)?);
                } else {
                    s.doc.start(a.word_or("standard", "ASME"), a.word_or("units", "mm"), &a.paper("sheet_size"), a.word("projection"))?;
                }
                let mut out = status(s)?;
                if let Some(name) = template {
                    let mut from = map! {"template": name};
                    from.extend(templates::describe(&s.doc.drawing)?);
                    out.insert("from_template".into(), from.into());
                }
                let mut notes = vec![];
                if dropped {
                    notes.push("The drawing that was open had unsaved changes; they are gone unless you call undo now.");
                }
                if s.doc.model.is_some() {
                    notes.push("The model stays loaded, so views can be added straight away. Call import_model for a different part.");
                }
                out.insert("notes".into(), json!(notes));
                Ok(out.into())
            },
        )
        .takes([
            ("standard", one_of(&["ASME", "ISO"], "ASME Y14.5 (text reads horizontally, in a break in the dimension line) or ISO 129 (text above the line). Default ASME.")),
            ("units", one_of(&["mm", "inch"], "Units shown on the drawing. The model is always read in millimetres. Default mm.")),
            ("sheet_size", word("A4, A3, A2, A1, A0 (ISO) or A, B, C, D, E (ANSI), or CUSTOM. Default A3.")),
            ("orientation", one_of(&["landscape", "portrait"], "")),
            ("projection", one_of(&["third_angle", "first_angle"], "Default: third angle for ASME, first angle for ISO.")),
            ("width_mm", number("")),
            ("height_mm", number("")),
            ("template", word("Start from a saved template instead: its sheets, standard, units, lettering, title block and standing notes (list_templates names them; a full path to a .dsdt file also works). The other settings are then left out.")),
        ]),
        Tool::new(
            "save_template",
            "File",
            "Keep the open drawing's sheet set-up as a template for later drawings: paper sizes, standard, units, lettering, title block design, corner and standing entries, standing notes. No model, views or dimensions.",
            "save_template(name='A3 ISO company sheet')",
            |s, a| {
                let mut out = s.templates()?.save(&s.doc.drawing, a.must("name"), a.yes("keep_fields"), a.yes("overwrite"))?;
                let next = format!("new_drawing(template='{}') starts a drawing from it.", out.get("template").map(text).unwrap_or_default());
                out.insert("next".into(), next.into());
                Ok(out.into())
            },
        )
        .takes([
            ("name", word("A name for the template, for example 'A3 ISO company sheet'.")),
            ("keep_fields", flag("Also keep the entries that normally belong to one drawing (title, drawing number, revision, dates, mass). Default false.")),
            ("overwrite", flag("Replace a template of the same name. Default false.")),
        ])
        .needs(&["name"]),
        Tool::new(
            "list_templates",
            "File",
            "List the saved drawing templates with what each holds, and the folder they are kept in.",
            "list_templates()",
            |s, _| {
                let folder = s.templates()?;
                let found = folder.names();
                let next = if found.is_empty() {
                    "None saved yet. Set up a drawing the way you like it (sheet, standard, title block, notes), then save_template(name=...)."
                } else {
                    "new_drawing(template='<name>') starts from one; save_template(name=...) keeps the open drawing's set-up."
                };
                Ok(map! {"templates": found, "folder": paths::shown(folder.path()), "next": next}.into())
            },
        )
        .only_looks(),
        Tool::new(
            "delete_template",
            "File",
            "Delete a saved drawing template.",
            "delete_template(name='A3 ISO company sheet')",
            |s, a| Ok(map! {"deleted": s.templates()?.delete(a.must("name"))?}.into()),
        )
        .takes([("name", word("The template's name, from list_templates."))])
        .needs(&["name"]),
        Tool::new(
            "import_model",
            "File",
            "Load a STEP or IGES part to draw. If the drawing already has views of an older model, dimensions are re-attached to the same features.",
            "import_model(path='D:/parts/shaft.step')",
            |s, a| {
                if a.must("path").trim().is_empty() {
                    refuse!("Give the path of a STEP or IGES file.");
                }
                let path = a.file("path");
                if !is_model(&path) {
                    refuse!("{} is not a STEP or IGES file. Export the part from Fusion as STEP (.step).", file_name(&path));
                }
                let options = ImportOptions { front: a.word("front"), up: a.word("up"), projection: a.word("projection"), features: a.word("features") };
                let mut result = s.doc.import_model(&path, &options)?;
                let mut out = s.doc.describe_model()?;
                for key in ["reattached", "handed_over", "handoff_problem", "title_block_filled_from_file"] {
                    if let Some(value) = result.shift_remove(key).filter(|v| truthy(v) && (key == "reattached" || !out.contains_key(key))) {
                        out.insert(key.into(), value);
                    }
                }
                if let Some(Value::Array(more)) = result.shift_remove("notes") {
                    let notes = out.entry("notes").or_insert_with(|| json!([]));
                    notes.as_array_mut().into_iter().for_each(|n| n.extend(more.clone()));
                }
                out.insert("next".into(), "Call add_standard_views to place views, then list_features on a view to get feature ids for dimensions.".into());
                Ok(out.into())
            },
        )
        .takes([
            ("path", word("Full path of a .step, .stp, .iges or .igs file.")),
            ("front", one_of(&AXES, "Where the viewer stands for the front view. Default -Y (Fusion's front with Z up).")),
            ("up", one_of(&AXES, "Which model axis points up in the front view. Default +Z.")),
            ("projection", one_of(&["auto", "exact", "fast"], "How view lines are computed. 'exact' is true geometry (best for single parts, slow on big models). 'fast' works from a fine mesh and handles assemblies of thousands of bodies in seconds. Default auto: fast for assemblies and very detailed parts.")),
            ("features", one_of(&["auto", "on", "off"], "Recognise holes, diameters, fillets and so on. Default auto: on, except for very large assemblies.")),
        ])
        .needs(&["path"]),
        Tool::new(
            "reimport_model",
            "File",
            "Read the model file again after the part was revised. Dimensions stay on the same features; any that lost their feature are reported.",
            "reimport_model()",
            |s, a| {
                let path = a.filled("path").map(paths::from_home);
                if let Some(path) = path.as_ref().filter(|p| !is_model(p)) {
                    refuse!("{} is not a STEP or IGES file.", file_name(path));
                }
                let mut report = s.doc.reimport(path.as_deref())?.to_map();
                report.insert("next".into(), "Items with status 'lost' are not drawn: delete them or add them again on a feature that exists. Then call check_drawing.".into());
                Ok(report.into())
            },
        )
        .takes([("path", word("Path of the revised file. Leave out to re-read the same file."))]),
        Tool::new(
            "describe_model",
            "Look",
            "Summarise the loaded part: overall size, holes and hole patterns, diameters, fillets, chamfers, slots, bends.",
            "describe_model()",
            |s, _| Ok(s.doc.describe_model()?.into()),
        )
        .only_looks(),
        Tool::new(
            "open_drawing",
            "File",
            "Open a saved .dsd drawing. Its model is loaded from the path stored in the file.",
            "open_drawing(path='D:/drawings/shaft.dsd')",
            |s, a| {
                let path = a.file("path");
                if paths::ending(&path) != "dsd" {
                    refuse!("A Dimension drawing file ends in .dsd.");
                }
                let dropped = s.unsaved_work();
                let mut notes = s.doc.open(&path)?;
                if dropped {
                    notes.insert(0, "The drawing that was open before had unsaved changes; they were discarded.".into());
                }
                let mut out = status(s)?;
                out.insert("notes".into(), json!(notes));
                Ok(out.into())
            },
        )
        .takes([("path", word(""))])
        .needs(&["path"]),
        Tool::new(
            "save_drawing",
            "File",
            "Save the drawing as a .dsd file (readable text). Leave the path out to save over the open file.",
            "save_drawing(path='D:/drawings/shaft.dsd')",
            |s, a| {
                let target = a.filled("path").map(|p| s.writable(p, &["dsd"])).transpose()?;
                if s.doc.drawing.sheets.is_empty() {
                    refuse!("There is no drawing to save yet. Start with new_drawing and import_model.");
                }
                Ok(save(s, target.as_deref())?.into())
            },
        )
        .takes([("path", word(""))]),
        Tool::new(
            "export_drawing",
            "File",
            "Export the sheets as PDF (all sheets in one file), DXF, SVG or PNG.",
            "export_drawing(path='D:/drawings/shaft.pdf')",
            |s, a| {
                let target = s.writable(a.must("path"), &["pdf", "png", "svg", "dxf"])?;
                let dpi = a.number("dpi").unwrap_or(200.0);
                if !(20.0..=1200.0).contains(&dpi) {
                    refuse!("dpi is the picture resolution, from 20 to 1200.");
                }
                if s.doc.drawing.sheets.is_empty() {
                    refuse!("There is no drawing to export yet. Start with new_drawing and import_model.");
                }
                let written = s.doc.export(&target, None, a.word("sheet"), dpi, a.yes("markups"))?;
                let mut out = map! {"written": written.iter().map(|p| paths::shown(p)).collect::<Vec<_>>()};
                if a.yes("markups") {
                    out.insert("proof".into(), "This is a marked-up proof: the review marks are drawn on it. Export again without markups for the finished drawing.".into());
                } else if s.doc.marks()?.iter().any(|m| m.status != Status::Done) {
                    let waiting = marks::summary(&s.doc.marks()?);
                    out.insert("review_notes".into(), format!("{waiting}. The export does not show them. Finish the review (list_markups) before sending this out, unless the person asked for it now.").into());
                }
                // What is sent out should have passed every rule: said here too, for whoever did not ask.
                let open = dimension_review::check_finished(&mut s.doc, a.word("sheet")).unwrap_or_default().iter().filter(|f| f.severity == Severity::Error).count();
                if open > 0 && !a.yes("markups") {
                    out.insert("not_finished".into(), format!("check_drawing still finds {open} error{}: fix them and export again.", if open == 1 { "" } else { "s" }).into());
                }
                if paths::ending(&target) == "png"
                    && let Some(width) = written.first().and_then(|p| png_width(p))
                {
                    let (sheet_width, _) = s.doc.drawing.sheet(a.word("sheet"))?.spec.size_mm()?;
                    let got = f64::from(width) / sheet_width * 25.4;
                    if got < dpi - 1.0 {
                        out.insert("note".into(), format!("Written at {got:.0} dpi, not {}: a picture is limited in pixels, and this sheet is large. Use PDF or SVG for full sharpness at any size.", g(dpi)).into());
                    }
                }
                Ok(out.into())
            },
        )
        .takes([
            ("path", word("Output file. The ending picks the format: .pdf .dxf .svg .png")),
            ("sheet", word("One sheet id, for example S2. Leave out for all sheets: a PDF holds them all as pages; PNG, SVG and DXF write one file per sheet, named with -sheet1, -sheet2 when there are several.")),
            ("dpi", number("PNG resolution. Default 200.")),
            ("markups", flag("Draw the review marks with their numbers on it: a marked-up proof, not the finished drawing. Default false: an export never shows them.")),
        ])
        .needs(&["path"]),
        Tool::new(
            "save_set",
            "File",
            "Write a set file (.dset) that lists the drawings of one job in page order, so the whole set can be exported or checked by naming one file.",
            "save_set(path='D:/set/pump.dset', drawings=['D:/set/ga.dsd', 'D:/set/shaft.dsd'], title='Pump drawing set')",
            |s, a| {
                let target = s.writable(a.must("path"), &["dset"])?;
                let files: Vec<_> = a.words("drawings").iter().map(|p| paths::resolved(&paths::from_home(p))).collect();
                if files.is_empty() {
                    refuse!("Give at least one .dsd drawing.");
                }
                for file in &files {
                    need_drawing_name(file)?;
                    if !file.is_file() {
                        refuse!("Drawing file not found: {}", file.display());
                    }
                }
                let count = files.len();
                Set { title: a.must("title").into(), drawings: files }.write(&target)?;
                let next = format!("export_set(set='{}', path='<output>.pdf')", paths::shown(&target).replace('\\', "/"));
                Ok(map! {"written": paths::shown(&target), "drawings": count, "next": next}.into())
            },
        )
        .takes([
            ("path", word("The set file to write, ending in .dset.")),
            ("drawings", texts("Paths of the .dsd files, first page first. Stored relative to the set file.")),
            ("title", word("Title of the set, used for the PDF.")),
        ])
        .needs(&["path", "drawings"]),
        Tool::new(
            "export_set",
            "File",
            "Combine several saved drawings into one PDF, one page per sheet, in the order given (a drawing set).",
            "export_set(drawings=['D:/set/ga.dsd', 'D:/set/shaft.dsd'], path='D:/set/pump-set.pdf')",
            |s, a| {
                let target = s.writable(a.must("path"), &["pdf"])?;
                let set = match (a.filled("set"), a.yes("drawings")) {
                    (Some(_), true) => refuse!("Give drawings or set, not both."),
                    (Some(set), false) => Set::read(&paths::from_home(set))?,
                    (None, _) => Set { title: String::new(), drawings: a.words("drawings").iter().map(|p| paths::from_home(p)).collect() },
                };
                if set.drawings.is_empty() {
                    refuse!("Give drawings (a list of .dsd files) or set (a .dset file).");
                }
                let title = a.filled("title").unwrap_or(&set.title);
                let mut docs = vec![];
                for file in &set.drawings {
                    need_drawing_name(file)?;
                    let mut doc = Document::new(s.doc.kit().clone());
                    let notes = doc.open(file)?;
                    if doc.model.is_none() && doc.drawing.sheets.iter().any(|sheet| !sheet.views.is_empty()) {
                        refuse!("{}: {}", file_name(file), notes.last().map_or("its model could not be loaded.", String::as_str));
                    }
                    docs.push((file_name(file), doc));
                }
                let total: usize = docs.iter().map(|(_, doc)| doc.drawing.sheets.len()).sum();
                let numbered = a.maybe("number_pages").unwrap_or(true);
                let (mut scenes, mut pages) = (vec![], vec![]);
                for (name, doc) in &mut docs {
                    let ids: Vec<_> = doc.drawing.sheets.iter().map(|sheet| sheet.id.clone()).collect();
                    for id in ids {
                        let page = scenes.len() + 1;
                        if numbered && !doc.drawing.title.contains_key("sheet") {
                            doc.drawing.template.defaults.insert("sheet".into(), format!("{page} OF {total}").into());
                        }
                        scenes.push(doc.scene(Some(&id), false)?);
                        let errors = dimension_review::check_finished(doc, Some(&id))?.iter().filter(|f| f.severity == Severity::Error).count();
                        pages.push(json!({"page": page, "drawing": name, "sheet": id, "errors": errors}));
                    }
                }
                make_folder(target.parent().unwrap_or(&target))?;
                std::fs::write(&target, to_pdf(&scenes, title)).map_err(|e| DraftError(paths::unwritten(&e, &target)))?;
                Ok(map! {"written": paths::shown(&target), "pages": pages}.into())
            },
        )
        .takes([
            ("drawings", texts("Paths of the .dsd files, first page first.")),
            ("set", word("Or: a set file (.dset) written by save_set, which lists the drawings and the title.")),
            ("path", word("Output .pdf file.")),
            ("title", word("Title stored in the PDF.")),
            ("number_pages", flag("Fill each title block's SHEET box as 'n OF total' across the whole set (unless the drawing sets its own). Default true.")),
        ])
        .needs(&["path"]),
        Tool::new(
            "get_status",
            "Look",
            "What is open now: file, model, standard, sheets, views and item counts.",
            "get_status()",
            |s, _| Ok(status(s)?.into()),
        )
        .only_looks(),
    ]
}

const AXES: [&str; 6] = ["+X", "-X", "+Y", "-Y", "+Z", "-Z"];

fn status(s: &Session) -> Result<Map> {
    let d = &s.doc.drawing;
    let mut sheets = vec![];
    for sheet in &d.sheets {
        let views: Vec<_> = sheet.views.iter().map(|v| &v.id).collect();
        sheets.push(json!({"id": sheet.id, "size": sheet.spec.label()?, "orientation": sheet.spec.orientation, "views": views, "items": sheet.items.len()}));
    }
    let mut out = map! {
        "drawing_file": s.doc.path.as_deref().map(paths::shown),
        "unsaved_changes": s.doc.dirty,
        "model": s.doc.model.as_ref().and_then(|m| m.path.as_deref()).map(paths::shown),
        "standard": d.style.standard.word(),
        "units": d.style.units.word(),
        "projection": d.projection,
        "sheets": sheets,
        "may_write_to": s.roots().iter().map(|p| paths::shown(p)).collect::<Vec<_>>(),
    };
    if !d.markups.is_empty() {
        let mut notes = counted(s)?;
        notes.insert("next".into(), "list_markups reads them; get_guide(topic='review') says how they are handled.".into());
        out.insert("review_notes".into(), notes.into());
    }
    Ok(out)
}

fn need_drawing_name(file: &Path) -> Result<()> {
    if paths::ending(file) != "dsd" {
        refuse!("{} is not a .dsd drawing.", file_name(file));
    }
    Ok(())
}

/// The width of a PNG picture in pixels: it stands at the start of the file.
fn png_width(file: &Path) -> Option<u32> {
    let mut start = [0; 24];
    std::io::Read::read_exact(&mut std::fs::File::open(file).ok()?, &mut start).ok()?;
    Some(u32::from_be_bytes(start[16..20].try_into().ok()?))
}
