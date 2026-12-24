//! Notes, tables and symbols.

use dimension_document::{AxisSymbol, DatumTarget, DraftError, Finish, Frame, FramePlace, Map, NoteLook, Origin, Result, TableLook, Weld};
use dimension_sheet::value::{text, truthy};
use serde_json::{Value, json};

use crate::args::Args;
use crate::schema::{feature, flag, group, list, number, numbers, one_of, sheet, text as word, texts, view, whole};
use crate::tool::{Tool, map, refuse};

#[allow(clippy::too_many_lines)] // a table
pub fn tools() -> Vec<Tool> {
    vec![
        Tool::new(
            "add_leader_note",
            "Notes and symbols",
            "Attach a text note to a feature with a leader (arrow on an edge, or dot on a surface).",
            "add_leader_note(view='V1', target='E14.mid', text='KNURL THIS SURFACE')",
            |s, a| {
                let made = s.doc.add_leader_note(a.must("view"), a.value("target"), a.must("text"), a.word_or("end", "arrow"), a.yes("box"), a.yes("all_around"))?;
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("target", feature("")),
            ("text", word("Use \\n between lines.")),
            ("end", one_of(&["arrow", "dot"], "")),
            ("box", flag("")),
            ("all_around", flag("Draw the all-around circle at the bend of the leader: the note applies all around the outline.")),
        ])
        .needs(&["view", "target", "text"]),
        Tool::new(
            "add_note",
            "Notes and symbols",
            "Put free text on the sheet at a position.",
            "add_note(text='ALL DIMENSIONS AFTER PLATING', x=20, y=40)",
            |s, a| {
                let look = NoteLook { height: a.number("height"), anchor: Some(a.word_or("anchor", "top_left")), boxed: a.yes("box"), max_width: a.number("max_width") };
                let made = s.doc.add_note(a.word("sheet"), a.must("text"), a.size("x"), a.size("y"), &look)?;
                s.done(made)
            },
        )
        .takes([
            ("text", word("")),
            ("x", number("Sheet mm from the left.")),
            ("y", number("Sheet mm from the bottom.")),
            ("sheet", sheet()),
            ("height", number("Text height in mm.")),
            ("anchor", one_of(&["top_left", "bottom_left", "center", "left", "right", "top", "bottom"], "")),
            ("box", flag("")),
            ("max_width", number("Wrap lines longer than this many mm.")),
        ])
        .needs(&["text", "x", "y"]),
        Tool::new(
            "add_table",
            "Notes and symbols",
            "Put a table on the sheet: the first row is the heading.",
            "add_table(rows=[['MODEL', 'QTY'], ['PMP-100', '75']], x=40, y=200)",
            |s, a| {
                let look = TableLook {
                    title: a.word("title"),
                    height: a.number("height"),
                    col_widths: a.numbers("col_widths")?,
                    grid: Some(a.word_or("grid", "full")),
                    align: a.words("align"),
                    spans: a.get("spans"),
                    header_rows: a.whole("header_rows"),
                };
                let made = s.doc.add_table(a.word("sheet"), a.value("rows"), [a.size("x"), a.size("y")], &look)?;
                s.done(made)
            },
        )
        .takes([
            ("rows", list(texts(""), "Rows of cell texts, heading row first. A line break (\\n) in a cell starts a new line; the row grows to fit.")),
            ("x", number("Sheet mm from the left to the table's left edge.")),
            ("y", number("Sheet mm from the bottom to the table's top edge.")),
            ("title", word("")),
            ("sheet", sheet()),
            ("height", number("Text height in mm.")),
            ("col_widths", numbers("Column widths in mm. Leave out to fit the text.")),
            ("grid", one_of(&["full", "rows", "outline"], "full: every cell boxed. rows: lines between rows only. outline: top, heading and bottom lines.")),
            ("align", list(one_of(&["left", "center", "right"], ""), "Alignment per column.")),
            ("spans", list(list(whole(""), ""), "Cells that cover several columns, each [row, first column, number of columns], counted from 0. For a group heading over columns 1 to 3 of the first row: [[0, 1, 3]] (leave the covered cells empty).")),
            ("header_rows", whole("How many rows at the top are headings. Default 1.")),
        ])
        .needs(&["rows", "x", "y"]),
        Tool::new(
            "set_general_notes",
            "Notes and symbols",
            "Write the numbered general notes of a sheet (material spec, deburr, finish, general tolerance). Replaces the previous list.",
            "set_general_notes(lines=['DEBURR AND BREAK SHARP EDGES 0.2 MAX', 'FINISH: BLACK OXIDE'])",
            |s, a| {
                let made = s.doc.set_general_notes(a.word("sheet"), &a.words("lines"), a.at(), a.number("max_width"))?;
                s.done(made)
            },
        )
        .takes([
            ("lines", texts("One note per entry, without numbers. An empty list removes the notes.")),
            ("sheet", sheet()),
            ("x", number("")),
            ("y", number("")),
            ("max_width", number("Wrap notes longer than this many mm. Default: the free width up to the title block or border.")),
        ])
        .needs(&["lines"]),
        Tool::new(
            "add_gdt_frame",
            "Notes and symbols",
            "Add a geometric tolerance frame (position, flatness, perpendicularity, runout ...) under a dimension, or on a leader to a feature.",
            "add_gdt_frame(characteristic='position', tolerance='0.1', diameter_zone=True, modifiers=['M'], datums=['A', 'B'], on='c1')",
            |s, a| {
                let frame = Frame {
                    characteristic: a.must("characteristic"),
                    tolerance: a.must("tolerance"),
                    datums: a.words("datums"),
                    diameter_zone: a.yes("diameter_zone"),
                    modifiers: a.words("modifiers"),
                    lower: a.group("lower"),
                    all_around: a.yes("all_around"),
                };
                let place = match (a.filled("on"), a.get("target")) {
                    (Some(on), _) => FramePlace::On(on),
                    (None, Some(target)) => FramePlace::Leader { view: a.word("view"), target },
                    (None, None) => FramePlace::Free { sheet: None, at: a.at() },
                };
                let mut made = s.doc.add_gdt(&frame, &place)?;
                let id = made.get("id").map(text).unwrap_or_default();
                if a.yes("all_over") && a.yes("target") {
                    made = s.doc.edit_item(&id, &map! {"all_over": true}, None)?;
                }
                let more = beside_the_frame(a)?;
                if !more.is_empty() {
                    made = s.doc.edit_item(&id, &more, None)?;
                }
                s.done(made)
            },
        )
        .takes([
            ("characteristic", one_of(&["position", "flatness", "straightness", "circularity", "cylindricity", "perpendicularity", "parallelism", "angularity", "concentricity", "symmetry", "circular_runout", "total_runout", "profile_line", "profile_surface"], "")),
            ("tolerance", word("The tolerance value as text, for example '0.05'.")),
            ("datums", texts("Datum letters in order, for example ['A', 'B']. Write 'B(M)' for a modifier.")),
            ("diameter_zone", flag("Put ⌀ before the value (cylindrical tolerance zone).")),
            ("modifiers", texts("M maximum material, L least material, P projected zone, F free state, T tangent plane, U unequally disposed profile, S regardless of feature size (older drawings), E envelope, I independency, A median feature (ISO), and the ISO 1101 letters CZ common zone, UZ unequally disposed zone (write 'UZ+0.05'), LD minor / MD major / PD pitch diameter, ST statistical tolerance, CF continuous feature, TRANSLATION (after a datum letter, write 'B(TRANSLATION)'), DYNAMIC dynamic profile. Other text, such as a projected height, is shown as written.")),
            ("lower", group("Composite frame: a second row under the first sharing the symbol, for the tighter tolerance within the pattern or profile. Example {tolerance: '0.05', datums: ['A']}. Takes tolerance, datums, diameter_zone, modifiers. For three segments, set 'more' inside it to a further {tolerance, datums}.")),
            ("datum", word("The toleranced feature is itself a datum: this letter hangs in a box from the frame (combined feature control frame and datum feature symbol).")),
            ("between", texts("The tolerance applies between two labelled points, for example ['C', 'D']: shown under the frame with the between symbol. Label the points with add_note.")),
            ("from_to", flag("With between: use the from-to arrow instead (a tolerance that changes from the first point to the second).")),
            ("note", word("A word lettered under the frame, such as BOUNDARY, 'SEP REQT', or the ISO 1101 indications LE (line element), NC (not convex), ACS (any cross-section).")),
            ("above", word("Text lettered above the frame, for example '6x' or '2x ⌀10 H7'.")),
            ("indicators", list(group(""), "ISO 1101 indicators drawn against the right end of the frame, each {type, symbol, datum}: type is 'intersection_plane' (pointed left end), 'orientation_plane' (pointed both ends), 'direction_feature' (arrow) or 'collection_plane' (circle); symbol is parallelism, perpendicularity, angularity, symmetry or circular_runout; datum is the letter. Example [{type: 'intersection_plane', symbol: 'parallelism', datum: 'B'}].")),
            ("all_around", flag("With a leader to a feature: the all-around circle at the bend of the leader (profile all around).")),
            ("all_over", flag("With a leader to a feature: two circles at the bend, meaning the tolerance applies all over the part.")),
            ("on", word("Id of the dimension or hole callout to hang the frame under.")),
            ("view", view()),
            ("target", feature("Or: a feature to point at with a leader. ")),
            ("x", number("")),
            ("y", number("")),
        ])
        .needs(&["characteristic", "tolerance"]),
        Tool::new(
            "add_datum",
            "Notes and symbols",
            "Mark a datum feature with a letter in a box and a filled triangle on an edge, or on a dimension for a width or diameter.",
            "add_datum(letter='A', view='V1', target='E5')",
            |s, a| {
                let made = match a.filled("on") {
                    Some(on) => s.doc.add_datum_on(a.must("letter"), on)?,
                    None => s.doc.add_datum(a.must("letter"), a.word("view"), a.get("target"), a.yes("leader"))?,
                };
                s.done(made)
            },
        )
        .takes([
            ("letter", word("")),
            ("view", view()),
            ("target", feature("The edge that is the datum surface. ")),
            ("on", word("Or: a linear dimension id, to make the centre plane or axis of that size the datum.")),
            ("leader", flag("Put the symbol on a leader to the surface, with its triangle on the surface, where there is no room on the outline.")),
        ])
        .needs(&["letter"]),
        Tool::new(
            "add_datum_target",
            "Notes and symbols",
            "Mark a datum target: a point on the part with a divided circle holding its label (A1) and, optionally, the size of the contact area.",
            "add_datum_target(view='V2', target='@10,5', label='A1', size='⌀6')",
            |s, a| {
                let mark = DatumTarget { label: a.must("label"), form: a.word_or("form", "point"), size: a.word("size"), to: a.get("to"), movable: a.yes("movable") };
                let made = s.doc.add_datum_target(a.must("view"), a.value("target"), &mark)?;
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("target", feature("Where the target is. ")),
            ("label", word("Datum letter and number, for example A1.")),
            ("size", word("Contact area shown in the top half, for example '⌀6' or '10 X 10'. Leave out for a point.")),
            ("form", one_of(&["point", "line", "area"], "point: a cross (default). line: a phantom line from target to 'to'. area: a hatched phantom circle of the stated size.")),
            ("to", feature("For form 'line': the other end. ")),
            ("movable", flag("Movable datum target (the symbol gets a pointed beak).")),
        ])
        .needs(&["view", "target", "label"]),
        Tool::new(
            "add_outline_table",
            "Dimensions",
            "Define an irregular outline by coordinates: number points along a curved edge and list their X and Y in a table.",
            "add_outline_table(view='V1', feature='E40', stations=10)",
            |s, a| Ok(s.doc.add_outline_table(a.must("view"), a.must("feature"), a.whole("stations").unwrap_or(8), &origin(a, None))?.into()),
        )
        .takes([
            ("view", view()),
            ("feature", word("The curved edge (a curve, arc or line id from list_features).")),
            ("stations", whole("How many points along the edge, ends included. Default 8.")),
            ("origin_x", feature("Where X is measured from. Default 'left'. ")),
            ("origin_y", word("Where Y is measured from. Default 'bottom'.")),
            ("x", number("")),
            ("y", number("")),
        ])
        .needs(&["view", "feature"]),
        Tool::new(
            "add_hole_table",
            "Dimensions",
            "Tag every hole in a view (A1, A2, B1 ...) and put a table of their X and Y positions and sizes on the sheet, instead of dimensioning each hole.",
            "add_hole_table(view='V2')",
            |s, a| {
                let decimals = a.whole("decimals");
                if decimals.is_some_and(|d| !(0..=6).contains(&d)) {
                    refuse!("decimals runs from 0 to 6.");
                }
                Ok(s.doc.add_hole_table(a.must("view"), &origin(a, a.word("title")), decimals)?.into())
            },
        )
        .takes([
            ("view", word("A view that shows the holes as circles.")),
            ("origin_x", feature("Where X is measured from. Default 'left' (the left edge of the view). ")),
            ("origin_y", word("Where Y is measured from. Default 'bottom'.")),
            ("x", number("Sheet mm to the table's left edge. Default: top left of the sheet.")),
            ("y", number("Sheet mm to the table's top edge.")),
            ("decimals", whole("Decimal places of the X and Y positions, shown in full. Default: the drawing's usual places.")),
            ("title", word("Your own heading for the table, in place of the automatic one.")),
        ])
        .needs(&["view"]),
        Tool::new(
            "add_weld_symbol",
            "Notes and symbols",
            "Put a welding symbol on a joint: arrow to the joint, the weld type on the reference line, size, length and tail note (AWS A2.4 layout, as ASME drawings use).",
            "add_weld_symbol(view='V1', target='E22', weld='fillet', size='6', side='both')",
            |s, a| {
                let weld = Weld {
                    weld: a.word_or("weld", "fillet"),
                    size: a.word("size"),
                    length: a.word("length"),
                    side: a.word_or("side", "arrow"),
                    all_around: a.yes("all_around"),
                    field: a.yes("field"),
                    tail: a.word("tail"),
                    contour: a.word("contour"),
                    finish_method: a.word("finish_method"),
                    supplementary: a.words("supplementary"),
                    groove_angle: a.word("groove_angle"),
                    root_opening: a.word("root_opening"),
                    method: a.word("method"),
                    count: a.whole("count"),
                    more_lines: a.list("more_lines").to_vec(),
                };
                let made = s.doc.add_weld_symbol(a.must("view"), a.value("target"), &weld)?;
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("target", feature("The joint line. ")),
            ("weld", one_of(&["fillet", "edge", "scarf", "examine", "square", "v", "bevel", "u", "j", "flare_v", "flare_bevel", "plug", "spot", "seam", "backing", "surfacing", "stud"], "Weld type. Default fillet.")),
            ("contour", one_of(&["flush", "convex", "concave"], "Finished shape of the weld face, drawn beyond the symbol.")),
            ("finish_method", word("How the weld face is finished, lettered beyond the contour: G grind, M machine, C chip, H hammer, R roll, U unspecified.")),
            ("groove_angle", word("Groove angle, lettered beyond the symbol, for example '60°'.")),
            ("root_opening", word("Root opening (or depth of filling for a plug weld), lettered inside the symbol, for example '3'.")),
            ("count", whole("Number of spot, seam, stud, plug or slot welds, shown in parentheses.")),
            ("more_lines", list(group(""), "Further reference lines for a sequence of operations, in the order they are made after the first: each {weld, side, size, length}.")),
            ("method", word("With weld 'examine': the nondestructive examination method letters in place of a weld symbol, for example VT, PT, MT, RT, UT.")),
            ("supplementary", list(one_of(&["melt_through", "consumable_insert", "backing_bar", "spacer"], ""), "Supplementary symbols (AWS A2.4 Figure 4.2), drawn on the side of the reference line away from the weld symbol; the spacer sits on the line.")),
            ("size", word("Leg size or depth of preparation, shown left of the symbol, for example '6'.")),
            ("length", word("Length, or length-pitch for an intermittent weld, shown right of the symbol, for example '50-150'.")),
            ("side", one_of(&["arrow", "other", "both"], "arrow: weld on the side the arrow touches (symbol below the line). other: the far side (symbol above). both: both sides.")),
            ("all_around", flag("Weld all around the joint (circle at the bend of the leader).")),
            ("field", flag("Field weld, made at site (flag at the bend).")),
            ("tail", word("Process or specification in the tail, for example 'GTAW' or 'WPS-12'.")),
        ])
        .needs(&["view", "target"]),
        Tool::new(
            "add_balloon",
            "Notes and symbols",
            "Put an item balloon (a circle with a number) on a part of an assembly view, on a leader.",
            "add_balloon(view='V1', target='@20,15', number='3', end='dot')",
            |s, a| {
                let made = s.doc.add_balloon(a.must("view"), a.value("target"), a.must("number"), a.word_or("end", "arrow"))?;
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("target", feature("A feature or point on the part. ")),
            ("number", word("Item number, matching the parts list.")),
            ("end", one_of(&["arrow", "dot"], "arrow on an edge (default) or dot on a surface.")),
        ])
        .needs(&["view", "target", "number"]),
        Tool::new(
            "add_parts_list",
            "Notes and symbols",
            "Put a parts list on the sheet, standing on the title block. Replaces the previous list.",
            "add_parts_list(rows=[['1', 'PMP-101', 'SHAFT', '1', '4140'], ['2', 'PMP-102', 'FRONT COVER', '1', '6061-T6']])",
            |s, a| {
                let made = s.doc.add_parts_list(a.word("sheet"), a.get("rows"), &a.words("columns"))?;
                s.done(made)
            },
        )
        .takes([
            ("rows", list(texts(""), "One row per part, in column order: item, part number, description, quantity, material. Leave out to fill the list from the part names and quantities in the STEP assembly file (describe_model lists them under 'parts').")),
            ("columns", texts("Column headings. Default: ITEM, PART NO, DESCRIPTION, QTY, MATERIAL.")),
            ("sheet", sheet()),
        ]),
        Tool::new(
            "add_symmetry_marks",
            "Notes and symbols",
            "Draw a line of symmetry across a view: a centre line with two short parallel strokes at each end.",
            "add_symmetry_marks(view='V1', axis='vertical')",
            |s, a| {
                let made = s.doc.add_symmetry_marks(a.must("view"), a.word_or("axis", "vertical"), a.get("through"))?;
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("axis", one_of(&["vertical", "horizontal"], "Direction of the line of symmetry in the view. Default vertical.")),
            ("through", feature("A point the line passes through. Default: the centre of the part. ")),
        ])
        .needs(&["view"]),
        Tool::new(
            "add_axis_symbol",
            "Notes and symbols",
            "Show the datum reference frame's X, Y and Z axes on a view, as arrows from a point (an axis toward the viewer is a dot in a circle).",
            "add_axis_symbol(view='V1', at='H1')",
            |s, a| {
                let symbol = AxisSymbol { labels: a.words("labels"), length: a.number("length"), x_axis: a.get("x_axis"), y_axis: a.get("y_axis") };
                let made = s.doc.add_axis_symbol(a.must("view"), a.value("at"), &symbol)?;
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("at", feature("Where the axes start, usually the datum origin. ")),
            ("labels", texts("Names for the model X, Y and Z axes. Default X, Y, Z.")),
            ("length", number("Arrow length in sheet mm. Default 10.")),
            ("x_axis", numbers("For a frame not lined up with the model: the model direction [x, y, z] of the frame's X axis. Give y_axis too.")),
            ("y_axis", numbers("The model direction of the frame's Y axis; Z follows.")),
        ])
        .needs(&["view", "at"]),
        Tool::new(
            "add_level",
            "Notes and symbols",
            "Mark a level (ISO 129-1): an open arrowhead on a horizontal surface with its height lettered beside it.",
            "add_level(view='V1', target='top', zero='bottom')",
            |s, a| {
                let made = s.doc.add_level(a.must("view"), a.value("target"), a.word("text"), a.get("zero"), a.word_or("form", "elevation"))?;
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("target", feature("A point on the surface. ")),
            ("text", word("The level to show. Leave out to show the height in this view, measured from 'zero'.")),
            ("zero", feature("The feature whose height counts as zero. Default: the centre of the part. ")),
            ("form", one_of(&["elevation", "plan"], "elevation: on a side view or section (default). plan: on a view from above, where the point is marked with a cross and the level is given as text.")),
        ])
        .needs(&["view", "target"]),
        Tool::new(
            "add_projected_zone",
            "Notes and symbols",
            "Show the projected tolerance zone of a hole beside a view: a thick chain line of the projected height with its dimension marked Ⓟ.",
            "add_projected_zone(view='V1', start='@20,6', height=14)",
            |s, a| {
                let made = s.doc.add_projected_zone(a.must("view"), a.value("start"), a.size("height"), a.word_or("direction", "up"))?;
                s.done_all(made)
            },
        )
        .takes([
            ("view", word("A view that shows the hole from the side.")),
            ("start", feature("Where the hole axis meets the surface the zone projects from. ")),
            ("height", number("Projected height in model mm.")),
            ("direction", one_of(&["up", "down", "left", "right"], "Which way the zone projects in this view. Default up.")),
        ])
        .needs(&["view", "start", "height"]),
        Tool::new(
            "add_chain_line",
            "Notes and symbols",
            "Mark a limited length of a surface with a thick chain line beside it, for a treatment or tolerance that applies only there. Dimension its ends as usual.",
            "add_chain_line(view='V1', from='E12.start', to='@20,15')",
            |s, a| {
                let made = s.doc.add_chain_line(a.must("view"), a.value("from"), a.value("to"), a.number("offset").unwrap_or(1.5))?;
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("from", feature("Where the length starts. ")),
            ("to", feature("Where it ends. ")),
            ("offset", number("Distance from the surface in sheet mm. Default 1.5.")),
        ])
        .needs(&["view", "from", "to"]),
        Tool::new(
            "add_surface_finish",
            "Notes and symbols",
            "Put a surface texture symbol on an edge, laid out to ASME Y14.36: requirement rows under the line, process note above, lay symbol, removal mark, all-around circle. It moves to a leader when it could not be read from the bottom of the sheet.",
            "add_surface_finish(view='V1', target='E14', ra='0.8')",
            |s, a| {
                let finish = Finish {
                    ra: a.word("ra"),
                    text: a.word("text"),
                    machining: a.word_or("machining", "required"),
                    leader: a.yes("leader"),
                    all_around: a.yes("all_around"),
                    all_over: a.yes("all_over"),
                    lay: a.word("lay"),
                    process: a.word("process"),
                    requirements: a.words("requirements"),
                    band: a.word("band"),
                    evaluation: a.word("evaluation"),
                    label: a.word("label"),
                    operations: a.list("operations").to_vec(),
                };
                let made = match a.get("target").filter(|t| truthy(t)) {
                    Some(target) => match a.word("view") {
                        Some(view) => s.doc.add_finish(view, target, &finish)?,
                        // Refused for the view that is not named.
                        None => s.doc.add_finish("None", target, &finish).map_err(|e| DraftError(e.0.replacen("'None'", "None", 1)))?,
                    },
                    None => s.doc.add_free_finish(a.word("sheet"), a.at(), &finish)?,
                };
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("target", word("The edge that shows the surface: an edge id such as E14 from list_features.")),
            ("ra", word("Roughness, for example '1.6' (shown as Ra 1.6).")),
            ("text", word("Or the full text, for example 'Rz 6.3'.")),
            ("machining", one_of(&["required", "prohibited", "any"], "required: bar across the symbol. prohibited: circle. any: plain tick.")),
            ("leader", flag("")),
            ("requirements", texts("Full requirement rows, one per line under the symbol's line, each written 'transmission band / parameter and limit / evaluation length / calculation type' with the parts you need, for example ['0.8 / Ra 3.2', '2.5 / Wt 0.8'] or ['0.0025(G) - 0.8(G) / Ra 0.1 - 0.4 / 4'].")),
            ("band", word("With ra: transmission band or cutoff written before it, for example '0.8' gives '0.8 / Ra 1.6'.")),
            ("evaluation", word("With ra: evaluation length written after it, as a number of samples or a length.")),
            ("all_around", flag("The requirement applies all around the outline: one circle where the long leg meets the line.")),
            ("all_over", flag("The requirement applies all over the part: two circles.")),
            ("operations", list(json!({}), "Earlier operations that share this symbol's leader, first operation first (ASME Y14.36 Figure 6-2 b): each a process word such as 'MILL', or {process, ra, requirements, lay, machining}. The symbol itself is the last operation. Example: operations=['MILL', 'GRIND'], process='LAP'.")),
            ("label", word("A letter over the symbol, for a requirement spelled out against the same letter in a note.")),
            ("x", number("Without view and target: stand the symbol free on the sheet at x, y (its point), for example after a general note 'UOS ALL SURFACES' or in a note that defines a lettered symbol.")),
            ("y", number("")),
            ("sheet", word("")),
            ("process", word("Production method or coating lettered with the symbol, for example 'GRIND' or 'LAP'.")),
            ("lay", one_of(&["parallel", "perpendicular", "crossed", "multidirectional", "circular", "radial", "particulate"], "Direction of the surface pattern, shown by its lay symbol beside the value.")),
        ]),
        Tool::new(
            "add_center_marks",
            "Notes and symbols",
            "Add centre marks to holes seen as circles and centrelines to holes and cylinders seen from the side.",
            "add_center_marks(view='V2')",
            |s, a| {
                let rows = s.doc.add_center_marks(a.must("view"), &a.words("features"))?;
                Ok(map! {"added": rows.iter().map(|r| r.get("id")).collect::<Vec<_>>(), "count": rows.len()}.into())
            },
        )
        .takes([
            ("view", view()),
            ("features", texts("Hole ids (H1), diameters (D2) or 'axis' for the main axis of a turned part. Leave out for all.")),
        ])
        .needs(&["view"]),
        Tool::new(
            "add_bolt_circle",
            "Notes and symbols",
            "Draw the centreline circle through the holes of a circular pattern.",
            "add_bolt_circle(view='V2', pattern='P1')",
            |s, a| {
                let made = s.doc.add_bolt_circle(a.must("view"), a.must("pattern"))?;
                s.done(made)
            },
        )
        .takes([("view", view()), ("pattern", word("Pattern id from describe_model, for example P1."))])
        .needs(&["view", "pattern"]),
    ]
}

/// Where the positions of a table are measured from, and where the table stands.
fn origin(a: &Args, title: Option<&str>) -> Origin {
    Origin { at: a.at(), x: a.word_or("origin_x", "left").into(), y: a.word_or("origin_y", "bottom").into(), title: title.map(Into::into) }
}

/// What is lettered round a tolerance frame: notes, indicators, a datum, the points it applies between.
fn beside_the_frame(a: &Args) -> Result<Map> {
    let mut more = Map::new();
    for key in ["note", "above"] {
        if let Some(words) = a.filled(key) {
            more.insert(key.into(), words.into());
        }
    }
    if a.yes("indicators") {
        more.insert("indicators".into(), a.list("indicators").iter().map(indicator).collect::<Result<Vec<_>>>()?.into());
    }
    if let Some(letter) = a.filled("datum") {
        more.insert("datum".into(), letter.to_uppercase().into());
    }
    if a.yes("between") {
        more.insert("between".into(), a.words("between").into());
        if a.yes("from_to") {
            more.insert("from_to".into(), true.into());
        }
    }
    Ok(more)
}

/// An ISO 1101 indicator: its type, the symbol in it and the datum it refers to.
fn indicator(one: &Value) -> Result<Value> {
    let kinds = ["collection_plane", "direction_feature", "intersection_plane", "orientation_plane"];
    let symbols = ["angularity", "circular_runout", "parallelism", "perpendicularity", "symmetry"];
    let Some(kind) = one.get("type").filter(|kind| kinds.iter().any(|k| kind == k)) else {
        refuse!("An indicator's type is one of: {}.", kinds.join(", "));
    };
    let usual = Value::from("parallelism");
    let symbol = one.get("symbol").unwrap_or(&usual);
    if !symbols.iter().any(|s| symbol == s) {
        refuse!("An indicator's symbol is one of: {}.", symbols.join(", "));
    }
    let datum = one.get("datum").map(text).unwrap_or_default();
    if datum.trim().is_empty() {
        refuse!("An indicator needs the datum letter it refers to, for example datum='B'.");
    }
    Ok(json!({"type": kind, "symbol": symbol, "datum": datum.to_uppercase()}))
}
