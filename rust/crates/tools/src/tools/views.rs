//! Views: standard, section, detail, auxiliary and broken ones, and what is laid over them.

use std::path::Path;

use dimension_document::{Map, OverlayLook, Section, ViewChange, ViewLook};
use dimension_geom::num::round_nd;
use indexmap::IndexMap;
use serde_json::{Value, json};

use super::is_model;
use crate::schema::{FEATURE, feature, flag, list, number, numbers, one_of, sheet, text as word, view, whole};
use crate::session::Session;
use crate::sets::file_name;
use crate::tool::{Tool, map, refuse};

#[allow(clippy::too_many_lines)] // a table
pub fn tools() -> Vec<Tool> {
    vec![
        Tool::new(
            "add_standard_views",
            "Views",
            "Place front, top, right (and other) views lined up by the projection rules, at the largest standard scale that fits.",
            "add_standard_views(views=['front', 'top', 'right', 'iso'])",
            |s, a| {
                let given = a.words("views");
                let names = if given.is_empty() { vec!["front", "top", "right", "iso"] } else { given.iter().map(String::as_str).collect() };
                let views = s.doc.add_standard_views(a.word("sheet"), &names, a.number("scale"), true, a.number("gap"))?;
                Ok(map! {"views": views, "next": "Call list_features(view=...) on a view to get the feature ids to dimension."}.into())
            },
        )
        .takes([
            ("views", list(one_of(&DIRECTIONS, ""), "Default: front, top, right, iso.")),
            ("sheet", sheet()),
            ("scale", number("1 is full size, 0.5 is 1:2, 2 is 2:1. Leave out to choose automatically.")),
            ("gap", number("Space between views in mm, for the dimensions that go there. Default 45; use 60 to 80 when a view will carry a tall stack of dimensions.")),
        ]),
        Tool::new(
            "add_view",
            "Views",
            "Place one view at a chosen position and scale.",
            "add_view(direction='iso', x=330, y=220, scale=0.5)",
            |s, a| {
                let look = ViewLook { scale: a.number("scale").or(Some(1.0)), show_hidden: a.maybe("show_hidden"), shaded: a.yes("shaded"), eye: a.get("eye"), up: a.get("up") };
                let id = s.doc.add_view(a.word("sheet"), a.must("direction"), [a.size("x"), a.size("y")], &look)?;
                Ok(s.with_view_warnings(map! {"id": id}, &[id]))
            },
        )
        .takes([
            ("direction", one_of(&DIRECTIONS, "")),
            ("x", number("Sheet mm from the left edge to the view centre.")),
            ("y", number("Sheet mm from the bottom edge to the view centre.")),
            ("scale", number("")),
            ("sheet", sheet()),
            ("show_hidden", flag("")),
            ("shaded", flag("")),
            ("eye", numbers("For a pictorial view from any direction: the model direction [x, y, z] from the part to the viewer. Use with up.")),
            ("up", numbers("With eye: the model direction [x, y, z] that points up on the sheet.")),
        ])
        .needs(&["direction", "x", "y"]),
        Tool::new(
            "add_section_view",
            "Views",
            "Cut the part along a line in a view and place the hatched section view beside it.",
            "add_section_view(view='V1', through='H7', cut='vertical', look='right')",
            |s, a| {
                let section = Section {
                    cut: a.word_or("cut", "vertical"),
                    look: a.word("look"),
                    label: a.word("label"),
                    at: a.at(),
                    scale: a.number("scale"),
                    half: a.word("half"),
                    kind: a.word_or("kind", "full"),
                    aligned_through: a.get("aligned_through"),
                    angle: a.number("angle"),
                };
                Ok(s.doc.add_section_view(a.must("view"), &cutting_points(a.must("through")), &section)?.into())
            },
        )
        .takes([
            ("view", view()),
            ("through", word(&format!("Where the cutting line passes: {FEATURE} For an OFFSET section, give several features separated by commas (for example 'H1, H4, H7'): the cutting plane steps sideways to pass through each."))),
            ("cut", one_of(&["vertical", "horizontal", "inclined"], "Direction of the cutting line in the parent view. 'inclined' with angle gives an auxiliary section looking square at a sloping cut.")),
            ("angle", number("For cut 'inclined': the direction of the cutting line in degrees from horizontal in the parent view.")),
            ("kind", one_of(&["full", "removed", "revolved"], "full: the usual section view. removed: only the cut face, placed anywhere on the sheet. revolved: only the cut face, drawn in thin line on the parent view where it is cut.")),
            ("aligned_through", feature("ALIGNED section: an off-centre feature (a hole on a bolt circle, a spoke) that the cutting line bends to pass through; that half of the part is swung into line so the feature shows at its true distance. 'through' is then the centre. ")),
            ("look", one_of(&["left", "right", "up", "down"], "Way the arrows point (the viewing direction).")),
            ("label", word("Section letter. Default: next free letter.")),
            ("half", one_of(&["top", "bottom", "left", "right"], "Half section of a symmetrical part: only this half (as seen in the parent view, along the cutting line) is shown cut open, the other half stays an outside view. top/bottom for a vertical cut, left/right for a horizontal cut. The cut must pass through the centre.")),
            ("x", number("")),
            ("y", number("")),
            ("scale", number("")),
        ])
        .needs(&["view", "through"]),
        Tool::new(
            "set_unhatched",
            "Views",
            "Leave a rib, web, spoke or shaft that a section cuts along its length without section lining, as drafting convention asks.",
            "set_unhatched(view='V3', around='@0,12', width=6, height=20)",
            |s, a| {
                let view = a.must("view");
                let left_out = if a.yes("clear") {
                    s.doc.clear_unhatched(view)?;
                    vec![]
                } else {
                    s.doc.add_unhatched(view, a.get("around"), a.size("width"), a.size("height"))?
                };
                Ok(map! {"view": view, "unhatched": left_out}.into())
            },
        )
        .takes([
            ("view", word("A section view.")),
            ("around", feature("The middle of the region to leave unhatched. ")),
            ("width", number("Width of the region in model mm.")),
            ("height", number("Height of the region in model mm.")),
            ("clear", flag("Hatch everything again.")),
        ])
        .needs(&["view"]),
        Tool::new(
            "add_broken_out_section",
            "Views",
            "Cut a rectangular window into a view, down to a depth, and hatch it: shows an internal feature without a separate section view.",
            "add_broken_out_section(view='V1', center='H3', width=20, height=14, depth=6)",
            |s, a| Ok(s.doc.add_broken_out_section(a.must("view"), a.value("center"), a.size("width"), a.size("height"), a.size("depth"))?.into()),
        )
        .takes([
            ("view", view()),
            ("center", feature("Centre of the window: ")),
            ("width", number("Window width in model mm.")),
            ("height", number("Window height in model mm.")),
            ("depth", number("How deep to cut, in model mm, from the point of the part nearest the viewer.")),
        ])
        .needs(&["view", "center", "width", "height", "depth"]),
        Tool::new(
            "break_view",
            "Views",
            "Shorten a long part by leaving out a stretch of it (a broken view with break lines). Dimensions across the break still show the true length.",
            "break_view(view='V1', axis='horizontal', start=-40, end=60)",
            |s, a| {
                let view = a.must("view");
                if a.yes("remove") {
                    s.doc.unbreak_view(view)?;
                    return Ok(map! {"view": view, "breaks": []}.into());
                }
                Ok(s.doc.break_view(view, a.word_or("axis", "horizontal"), a.pair("start", "end"))?.into())
            },
        )
        .takes([
            ("view", view()),
            ("axis", one_of(&["horizontal", "vertical"], "horizontal: leave out the stretch between two positions across the view (a long shaft lying sideways). vertical: between two heights.")),
            ("start", number("Where the left-out stretch begins, in view mm (list_features shows view coordinates).")),
            ("end", number("Where it ends.")),
            ("remove", flag("Remove all breaks from the view.")),
        ])
        .needs(&["view"]),
        Tool::new(
            "add_detail_view",
            "Views",
            "Enlarge a circled region of a view as a detail view.",
            "add_detail_view(view='V1', center='E14.mid', radius=6, scale=4)",
            |s, a| {
                let mut made = s.doc.add_detail_view(a.must("view"), a.value("center"), a.size("radius"), a.size("scale"), a.at(), a.word("label"))?;
                // The place is told as it was given: 345, not 345.0.
                if let (Some(center), true) = (made.get_mut("center").and_then(Value::as_array_mut), a.at().is_some()) {
                    for (at, key) in center.iter_mut().zip(["x", "y"]).filter(|(_, key)| a.value(key).is_i64()) {
                        *at = a.value(key).clone();
                    }
                }
                Ok(made.into())
            },
        )
        .takes([
            ("view", view()),
            ("center", feature("Centre of the detail circle: ")),
            ("radius", number("Circle radius in model mm.")),
            ("scale", number("Scale of the detail, for example 2 or 5.")),
            ("x", number("")),
            ("y", number("")),
            ("label", word("")),
        ])
        .needs(&["view", "center", "radius", "scale"]),
        Tool::new(
            "add_auxiliary_view",
            "Views",
            "Add a view looking square at an inclined face, projected from a view where that face shows as a sloping edge.",
            "add_auxiliary_view(view='V1', edge='E12')",
            |s, a| Ok(s.doc.add_auxiliary_view(a.must("view"), a.value("edge"), a.at(), a.word("label"))?.into()),
        )
        .takes([
            ("view", view()),
            ("edge", word("The sloping straight edge in that view, for example E12.")),
            ("x", number("")),
            ("y", number("")),
            ("label", word("")),
        ])
        .needs(&["view", "edge"]),
        Tool::new(
            "repeat_view",
            "Views",
            "Draw a view once more and hand some of its dimensions over to it, when one view carries so many that their lines run across each other. Without 'items' the angles go and the lengths stay. The new view stands on the same sheet, or on the one named; its name says that it is a repeated view and what for. It always keeps the scale of the first.",
            "repeat_view(view='V1')",
            |s, a| {
                let items = Some(a.words("items")).filter(|ids| !ids.is_empty());
                let id = s.doc.repeat_view(a.must("view"), a.word("what"), items.as_deref(), a.word("sheet"))?;
                Ok(s.with_view_warnings(map! {"id": id}, std::slice::from_ref(&id)))
            },
        )
        .takes([
            ("view", view()),
            ("items", list(json!({"type": "string"}), "Ids of the dimensions that go to the new view. Leave out for all angles.")),
            ("what", word("What the new view is for, as lettered under it. Default ANGLES.")),
            ("sheet", word("Sheet the new view goes on. Leave out for the same sheet.")),
        ])
        .needs(&["view"]),
        Tool::new(
            "move_view",
            "Views",
            "Move a view. Moving the front view takes the views projected from it along, so they stay lined up. Everything on a view goes with it, loose letters beside it too.",
            "move_view(view='V1', dy=15)",
            |s, a| {
                let moved = s.doc.move_view(a.must("view"), a.number("x"), a.number("y"), [a.size("dx"), a.size("dy")], true)?;
                Ok(s.with_view_warnings(map! {"moved": moved}, &moved))
            },
        )
        .takes([
            ("view", view()),
            ("x", number("")),
            ("y", number("")),
            ("dx", number("Shift right by this many mm.")),
            ("dy", number("Shift up by this many mm.")),
        ])
        .needs(&["view"]),
        Tool::new(
            "space_views",
            "Views",
            "Space the views evenly: equal distances to the border, the title block and each other, dimensions and labels counted. Views in projection stay lined up. Use it when the dimensions are on and after every move.",
            "space_views()",
            |s, a| {
                let sheet = s.doc.drawing.sheet(a.word("sheet"))?.id.clone();
                let moved = s.doc.space_views(Some(&sheet))?;
                let room = s.doc.standings(Some(&sheet))?.into_iter().map(|(view, stands)| {
                    let [left, right] = stands.sideways.map(|mm| round_nd(mm, 1));
                    let [below, above] = stands.upright.map(|mm| round_nd(mm, 1));
                    (view, json!({"left": left, "right": right, "below": below, "above": above}))
                });
                let room: Map = room.collect();
                let views: Vec<String> = room.keys().cloned().collect();
                Ok(s.with_view_warnings(map! {"sheet": sheet, "moved": moved, "room_mm": room}, &views))
            },
        )
        .takes([("sheet", sheet())]),
        Tool::new(
            "set_view",
            "Views",
            "Change a view's scale, hidden lines, shading, tangent edges, label, line weight, or show only its outline.",
            "set_view(view='V3', lines='outline')",
            |s, a| {
                let view = a.must("view");
                let before = measured(s, view);
                let change = ViewChange {
                    scale: a.number("scale"),
                    show_hidden: a.maybe("show_hidden"),
                    shaded: a.maybe("shaded"),
                    tangent_edges: a.maybe("tangent_edges"),
                    label: a.word("label"),
                    lines: a.word("lines"),
                    line_weight: a.number("line_weight"),
                    half: a.word("half"),
                };
                s.doc.set_view(view, &change)?;
                let after = measured(s, view);
                let mut out = map! {"ok": true};
                let (mut moved, mut gone) = (vec![], vec![]);
                for (id, (was, text)) in &before {
                    match after.get(id) {
                        Some((now, reads)) if (was - now).abs() > 1e-3 => moved.push(json!({"id": id, "was": text, "now": reads})),
                        Some(_) => {}
                        None => gone.push(id),
                    }
                }
                gone.sort();
                if !moved.is_empty() || !gone.is_empty() {
                    // Cutting a view to a half, or to its outline, can take away the edge a dimension was measuring to.
                    out.insert("warning".into(), "This change altered what some dimensions of the view measure. Check each one: re-attach it to a feature that is still drawn, or delete it.".into());
                    out.insert("changed_dimensions".into(), json!(moved));
                    if !gone.is_empty() {
                        out.insert("no_longer_drawn".into(), json!(gone));
                    }
                }
                Ok(s.with_view_warnings(out, &[view.into()]))
            },
        )
        .takes([
            ("view", view()),
            ("scale", number("")),
            ("show_hidden", flag("")),
            ("shaded", flag("")),
            ("tangent_edges", flag("")),
            ("label", word("A name lettered under the view ('B' letters VIEW B). '' takes the name off again.")),
            ("lines", one_of(&["all", "outline"], "'outline' draws only the outside shape and through openings. Use it where many close edges would print as a black band (a lamination stack, a knurl, a thread).")),
            ("line_weight", number("Visible line width in mm for this view only. 0 returns to the drawing's standard width.")),
            ("half", one_of(&["left", "right", "top", "bottom", "none"], "Half view of a symmetrical part: show only this half, ended at the centre line, which gets its symmetry marks. 'none' shows the whole view again.")),
        ])
        .needs(&["view"]),
        Tool::new(
            "add_overlay",
            "Views",
            "Draw a second model over a view in phantom line (mating parts, the neighbouring assembly). It is drawn in the same coordinates unless moved with offset, turned with axis and angle, or repeated with count and pitch.",
            "add_overlay(view='V1', path='D:/parts/tooth.step', offset=[10, 0, 0], count=12, pitch=[15.61, 0, 0])",
            |s, a| {
                let path = a.file("path");
                if !is_model(&path) {
                    refuse!("{} is not a STEP or IGES file.", file_name(&path));
                }
                let look = OverlayLook {
                    line: Some(a.word_or("line", "phantom")),
                    lines: Some(a.word_or("lines", "all")),
                    weight: a.number("weight"),
                    offset: a.get("offset"),
                    axis: a.get("axis"),
                    angle: a.number("angle"),
                    count: a.whole("count"),
                    pitch: a.get("pitch"),
                };
                Ok(s.doc.add_overlay(a.must("view"), &path, &look)?.into())
            },
        )
        .takes([
            ("view", view()),
            ("path", word("Full path of the other .step or .iges file.")),
            ("line", one_of(&["phantom", "solid", "hidden", "center"], "Line type. Default phantom.")),
            ("lines", one_of(&["all", "outline"], "'outline' draws only the other model's outside shape.")),
            ("weight", number("Line width in mm. Default thin.")),
            ("offset", numbers("Move the other model by [x, y, z] model mm before drawing it.")),
            ("axis", numbers("With angle: the model direction [x, y, z] through the origin to turn the other model about, before the offset.")),
            ("angle", number("Degrees to turn about axis.")),
            ("count", whole("Draw this many copies in a row, each moved on by pitch.")),
            ("pitch", numbers("With count: the step [dx, dy, dz] in model mm from one copy to the next.")),
        ])
        .needs(&["view", "path"]),
        Tool::new(
            "remove_overlay",
            "Views",
            "Remove the overlaid models from a view (all of them, or the one with the given file name).",
            "remove_overlay(view='V1')",
            |s, a| Ok(map! {"removed": s.doc.remove_overlay(a.must("view"), a.word("path").map(Path::new))?}.into()),
        )
        .takes([("view", view()), ("path", word(""))])
        .needs(&["view"]),
        Tool::new(
            "delete_view",
            "Views",
            "Remove a view, the detail or section views taken from it, and everything attached to them.",
            "delete_view(view='V4')",
            |s, a| Ok(map! {"removed": s.doc.delete_view(a.must("view"))?}.into()),
        )
        .takes([("view", view())])
        .needs(&["view"]),
    ]
}

const DIRECTIONS: [&str; 10] = ["front", "top", "right", "left", "bottom", "back", "iso", "iso_left", "iso_back", "iso_bottom"];

/// Where a cutting line passes: one place, or several in one text, divided by commas or each a free point with its `@`.
fn cutting_points(through: &str) -> Value {
    if through.contains(',') && !through.trim().starts_with('@') {
        through.split(',').map(str::trim).filter(|t| !t.is_empty()).collect()
    } else if through.matches('@').count() > 1 {
        let points = through.split('@').filter(|t| !t.trim().is_empty());
        points.map(|t| format!("@{}", t.trim().trim_end_matches(',').trim())).collect()
    } else {
        through.into()
    }
}

/// What the dimensions of a view measure, and how they read; none when it cannot be drawn.
fn measured(s: &mut Session, view: &str) -> IndexMap<String, (f64, String)> {
    let sheet = s.doc.drawing.find_view(view).map(|(sheet, _)| sheet.id.clone());
    let Some(layout) = sheet.ok().and_then(|sheet| s.doc.layout(Some(&sheet)).ok()) else { return IndexMap::new() };
    let of_view = layout.placed.iter().filter(|p| p.view.as_deref() == Some(view));
    of_view.filter_map(|p| Some((p.id.clone(), (round_nd(p.value?, 4), p.text())))).collect()
}
