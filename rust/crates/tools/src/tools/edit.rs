//! Changing what is on the sheet, and taking changes back.

use dimension_document::{Map, Move};

use crate::schema::{flag, group, item_sheet, number, text as word};
use crate::tool::{Tool, map};

#[allow(clippy::too_many_lines)] // a table
pub fn tools() -> Vec<Tool> {
    vec![
        Tool::new(
            "move_item",
            "Edit",
            "Move a dimension, callout or note: another side or offset for a dimension line, another angle and length for a leader, x and y for a note.",
            "move_item(item='d3', side='top')",
            |s, a| {
                let to = Move {
                    side: a.word("side"),
                    offset: a.number("offset"),
                    text_shift: a.number("text_shift"),
                    angle: a.number("angle"),
                    length: a.number("length"),
                    x: a.number("x"),
                    y: a.number("y"),
                    auto: a.yes("auto"),
                    through: a.yes("through"),
                };
                let moved = s.doc.move_item(a.must("item"), &to, a.word("sheet"))?;
                s.done(moved)
            },
        )
        .takes([
            ("item", word("Item id from list_items.")),
            ("side", word("Linear dimension: top, bottom, left or right of its view.")),
            ("offset", number("Linear dimension: mm from the view outline to the dimension line.")),
            ("text_shift", number("Linear dimension: slide the text along the line by this many mm.")),
            ("angle", number("Leader: direction in degrees (0 right, 90 up). For a circle it is the point of the circle the arrow touches.")),
            ("length", number("Leader: length in mm from the arrow to the shoulder. Angular dimension: arc radius.")),
            ("x", number("")),
            ("y", number("")),
            ("auto", flag("Forget manual placement and let the program place the item again.")),
            ("through", flag("For a radius: bring the leader from the open side of the arc through its centre to the arc, so the radius of an inside corner can be lettered clear of the part. angle is then where the text stands; without angle and length the leader keeps its length.")),
            ("sheet", item_sheet()),
        ])
        .needs(&["item"]),
        Tool::new(
            "edit_item",
            "Edit",
            "Change the text, prefix, suffix, count, decimals, tolerance or other settings of an existing item.",
            "edit_item(item='d5', changes={'suffix': ' TYP'})",
            |s, a| {
                let edited = s.doc.edit_item(a.must("item"), a.group("changes").unwrap_or(&Map::new()), a.word("sheet"))?;
                s.done(edited)
            },
        )
        .takes([
            ("item", word("")),
            ("changes", group("Setting to new value, for example {suffix: ' TYP'} or {text: 'M8x1.25 - 6H'}. null removes a setting.")),
            ("sheet", item_sheet()),
        ])
        .needs(&["item", "changes"]),
        Tool::new(
            "delete_item",
            "Edit",
            "Delete a dimension, callout, note or symbol.",
            "delete_item(item='d7')",
            |s, a| Ok(map! {"removed": s.doc.delete_item(a.must("item"), a.word("sheet"))?}.into()),
        )
        .takes([("item", word("")), ("sheet", item_sheet())])
        .needs(&["item"]),
        Tool::new(
            "tidy_drawing",
            "Edit",
            "Put right by itself what check_drawing finds, as far as nothing has to be decided about the part: centre lines, the notes that name unit and standard, even spacing, a smaller scale for the views where a sheet is cramped (the sheet size stays), a second drawing of a view that carries too many dimensions, a better place for every item that crosses or crowds another, and the removal of sizes given twice. Each change is checked with all the rules and kept only when it helps. Use it when everything is on the drawing; 'left' lists what still needs a decision.",
            "tidy_drawing()",
            |s, _| Ok(crate::tidy::tidy(&mut s.doc)?.into()),
        ),
        Tool::new(
            "lay_out_drawing",
            "Edit",
            "Give every dimension, callout and note a new place. The places of everything on a sheet are planned together: first the sides, the order and which way each leader runs, then the distances. The result is compared with that of tidy_drawing, and the better one is kept for each sheet, so nothing gets worse than with tidy_drawing. Fewer lines cross than when items are placed one after another. Places chosen by hand may be lost; undo brings them back. A full drawing can take a minute or two. Use it once, when everything is on the drawing; after a small change or a person's review use tidy_drawing, which leaves alone what is right. 'planned_together' names the sheets that were planned, 'left' lists what still needs a decision.",
            "lay_out_drawing()",
            |s, _| Ok(crate::both::lay_out(&mut s.doc)?.into()),
        ),
        Tool::new(
            "undo",
            "Edit",
            "Undo the last change.",
            "undo()",
            |s, _| Ok(map! {"undone": s.doc.undo()?}.into()),
        ),
        Tool::new(
            "redo",
            "Edit",
            "Redo the change that was just undone.",
            "redo()",
            |s, _| Ok(map! {"redone": s.doc.redo()?}.into()),
        ),
    ]
}
