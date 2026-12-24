//! The standard, the sheets, the title block and the revisions.

use dimension_document::{Map, Revision};
use serde_json::json;

use crate::schema::{flag, group, one_of, paper, sheet, text as word};
use crate::tool::{Tool, map};

#[allow(clippy::too_many_lines)] // a table
pub fn tools() -> Vec<Tool> {
    vec![
        Tool::new(
            "set_standard",
            "Sheet",
            "Change the drafting standard, units or a style setting (text height, arrow size, decimal marker, spacing).",
            "set_standard(standard='ISO')",
            |s, a| Ok(map! {"style": s.doc.set_style(a.word("standard"), a.word("units"), a.group("settings").unwrap_or(&Map::new()))?}.into()),
        )
        .takes([
            ("standard", one_of(&["ASME", "ISO"], "")),
            ("units", one_of(&["mm", "inch"], "")),
            ("settings", group("Style settings in paper mm, for example {text_h: 3.5, arrow_len: 3, first_offset: 10, stack_gap: 7, decimal_marker: ','}. Also dual: true (every length also shown in the other unit in brackets), dual_decimals, fraction: 16 (inch drawings in common fractions to that denominator; 0 for decimals), angle_format: 'dms' (degrees, minutes, seconds) or 'decimal', and terminator: 'filled', 'open', 'oblique' or 'dot' (the ends of dimension lines; ISO 129-1 allows all four, ASME uses filled arrows).")),
        ]),
        Tool::new(
            "add_sheet",
            "Sheet",
            "Add another sheet to the drawing.",
            "add_sheet(size='A3')",
            |s, a| Ok(map! {"id": s.doc.add_sheet(&a.paper("size"))?}.into()),
        )
        .takes(paper()),
        Tool::new(
            "set_sheet_size",
            "Sheet",
            "Change the size or orientation of a sheet.",
            "set_sheet_size(size='A2')",
            |s, a| {
                s.doc.set_sheet(a.word("sheet"), &a.paper("size"))?;
                Ok(map! {"ok": true, "note": "Views keep their positions. Check that they still fit with render_preview."}.into())
            },
        )
        .takes([("sheet", sheet())])
        .takes(paper())
        .needs(&["size"]),
        Tool::new(
            "delete_sheet",
            "Sheet",
            "Remove a sheet and everything on it.",
            "delete_sheet(sheet='S2')",
            |s, a| {
                s.doc.delete_sheet(a.must("sheet"))?;
                Ok(map! {"ok": true}.into())
            },
        )
        .takes([("sheet", sheet())])
        .needs(&["sheet"]),
        Tool::new(
            "set_title_block",
            "Sheet",
            "Fill in title block fields: title, drawing_no, rev, material, finish, drawn_by, drawn_date, checked_by, approved_by, mass, scale, tolerances and more.",
            "set_title_block(fields={'title': 'PUMP SHAFT', 'drawing_no': 'PMP-1021'})",
            |s, a| {
                let fields = s.doc.set_title(a.group("fields").unwrap_or(&Map::new()))?;
                let mut out = map! {"fields_available": fields};
                if a.yes("keep") {
                    out.insert("kept_for_new_drawings".into(), s.doc.keep_title_entries()?.into());
                }
                if !s.doc.not_shown.is_empty() {
                    out.insert("kept_but_not_shown".into(), json!(s.doc.not_shown));
                    out.insert("note".into(), "This title block design has no box for those fields: they are kept with the drawing and show again with a design that has them (set_title_design).".into());
                }
                Ok(out.into())
            },
        )
        .takes([
            ("fields", group("Field name to text, for example {title: 'PUMP SHAFT', drawing_no: 'PMP-1021', material: '4140 STEEL', drawn_date: '2026-12-12'}. An empty text blanks a field, including one the template fills in (such as drawn_by). Scale, size, sheet and units fill themselves in unless set. 'logo' takes the full path of a picture (.png, .jpg, .bmp, .gif) that is drawn in place of the company name; an empty text removes it.")),
            ("keep", flag("Also start this person's new drawings with the company, drawn_by and tolerances this block now has. Only when they ask for it or agree.")),
        ])
        .needs(&["fields"]),
        Tool::new(
            "set_title_design",
            "Sheet",
            "Change the title block's layout: one of the built-in designs (standard, iso7200, compact) or a design of your own from a .yaml file. What is already filled in is kept.",
            "set_title_design(design='iso7200')",
            |s, a| Ok(s.doc.set_title_design(a.word("design"), a.word("file"), a.word("placement"))?.into()),
        )
        .takes([
            ("design", one_of(&["standard", "iso7200", "compact"], "standard: the full block with tolerance box and signatures, 190 x 56 mm. iso7200: 180 x 36 mm after ISO 7200, no tolerance box. compact: 120 x 30 mm for small sheets.")),
            ("file", word("Full path of a .yaml title block design of your own, instead of design. It lists the block's width_mm and height_mm and its fields, each with id, label, x, y, w, h (mm from the block's lower-left corner) and font_size_mm.")),
            ("placement", one_of(&["bottom_right", "bottom_left", "top_right", "top_left"], "The corner of the sheet the title block sits in. Default bottom_right, the usual place. With the block at the top right, the revision table moves to the top left.")),
        ]),
        Tool::new(
            "add_revision",
            "Sheet",
            "Add a line to the revision table (top right of each sheet); the REV box shows the latest.",
            "add_revision(rev='B', description='SHAFT LENGTHENED 5', date='2026-12-12', by='EW')",
            |s, a| {
                s.doc.add_revision(&Revision { rev: a.must("rev"), description: a.must("description"), date: a.must("date"), by: a.must("by") })?;
                Ok(map! {"revisions": s.doc.drawing.revisions}.into())
            },
        )
        .takes([("rev", word("")), ("description", word("")), ("date", word("")), ("by", word(""))])
        .needs(&["rev", "description"]),
        Tool::new(
            "remove_revision",
            "Sheet",
            "Take one line out of the revision table.",
            "remove_revision(rev='A')",
            |s, a| {
                s.doc.remove_revision(a.must("rev"))?;
                Ok(map! {"revisions": s.doc.drawing.revisions}.into())
            },
        )
        .takes([("rev", word("The revision letter or number of the line to remove."))])
        .needs(&["rev"]),
    ]
}
