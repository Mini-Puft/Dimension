//! Dimensions, and the callouts that size holes, threads, chamfers and tapers.

use dimension_document::{HoleCallout, Map, Result, Run, SetKind, Wording};
use dimension_library::handoff;
use dimension_sheet::value::{float, truthy};

use crate::args::Args;
use crate::schema::{SIDE, dimension_set as set_of_features, feature, flag, group, lettering, number, one_of, text as word, texts, tolerance, view, whole};
use crate::session::Session;
use crate::tool::{Answer, Tool, map, refuse};

#[allow(clippy::too_many_lines)] // a table
pub fn tools() -> Vec<Tool> {
    vec![
        Tool::new(
            "add_linear_dimension",
            "Dimensions",
            "Dimension the distance between two features, horizontally, vertically or along the line joining them.",
            "add_linear_dimension(view='V1', from='left', to='right', direction='horizontal')",
            |s, a| {
                let mut wording = a.marked(map! {"origin": a.yes("origin"), "spaces": a.whole("spaces"), "lines": between(a).map(|line| [line])});
                if a.yes("square") {
                    wording.prefix = Some(format!("□{}", a.must("prefix")));
                }
                let run = Run { direction: a.word("direction"), side: a.word("side"), offset: a.number("offset"), near: a.yes("near_feature") };
                let made = s.doc.add_linear(a.must("view"), a.value("from"), a.value("to"), &run, &wording)?;
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("from", feature("")),
            ("to", feature("")),
            ("direction", word("'horizontal', 'vertical', 'aligned' (true distance between the two points), 'perpendicular' (the gap between two parallel edges, measured square to the first), or an angle in degrees. Default: the gap between the two edges when both are parallel edges, otherwise horizontal.")),
            ("near_feature", flag("For aligned or perpendicular dimensions of a width inside the part: put the dimension line beside the feature instead of outside the whole view.")),
            ("side", word(SIDE)),
            ("offset", number("Distance in mm from the view outline to the dimension line. Leave out for automatic stacking.")),
            ("origin", flag("Dimension origin: a small circle replaces the arrowhead at the 'from' end, to show the dimension is measured from that feature.")),
            ("square", flag("Put the square symbol □ before the value (the size of a square section given once).")),
            ("between", texts("The dimension applies between two labelled points, for example ['A', 'B']: lettered under the value with the between symbol (ISO 129-1, 7.5).")),
            ("spaces", whole("Equal spaces: the dimension covers this many equal pitches and is lettered count, pitch and total, such as '5X 18 (=90)'.")),
        ])
        .takes(lettering())
        .needs(&["view", "from", "to"]),
        Tool::new(
            "add_baseline_dimensions",
            "Dimensions",
            "Dimension several features from one common datum; the dimensions stack outward, shortest nearest the part.",
            "add_baseline_dimensions(view='V2', features=['left', 'H4', 'H1', 'H6'], direction='horizontal')",
            |s, a| dimension_set(s, a, SetKind::Baseline),
        )
        .takes(set_of_features())
        .needs(&["view", "features"]),
        Tool::new(
            "add_chain_dimensions",
            "Dimensions",
            "Dimension several features end to end in one line (each from the one before).",
            "add_chain_dimensions(view='V1', features=['left', 'E12', 'E20', 'right'], direction='horizontal')",
            |s, a| dimension_set(s, a, SetKind::Chain),
        )
        .takes(set_of_features())
        .needs(&["view", "features"]),
        Tool::new(
            "add_ordinate_dimensions",
            "Dimensions",
            "Give positions as plain numbers measured from a zero point, without dimension lines. Good for many holes.",
            "add_ordinate_dimensions(view='V2', origin='left', features=['H4', 'H1', 'H6', 'right'], direction='horizontal')",
            |s, a| {
                let made = s.doc.add_ordinate(a.must("view"), a.value("origin"), a.list("features"), a.word_or("direction", "horizontal"), a.word("side"), a.whole("decimals"))?;
                if a.whole("decimals").is_some_and(|n| n < 0) {
                    refuse!("The change could not be drawn: Format specifier missing precision"); // Python's own words
                }
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("origin", feature("The zero point: ")),
            ("features", texts("Features to locate.")),
            ("direction", one_of(&["horizontal", "vertical"], "horizontal measures along X (numbers run along the top or bottom).")),
            ("side", word(SIDE)),
            ("decimals", whole("")),
        ])
        .needs(&["view", "origin", "features"]),
        Tool::new(
            "add_diameter_dimension",
            "Dimensions",
            "Dimension a diameter. On a circle it becomes a leader through the centre; on a cylinder seen from the side it becomes a ⌀ dimension across it.",
            "add_diameter_dimension(view='V1', feature='D2', tolerance={'type': 'fit', 'fit': 'h6'})",
            |s, a| {
                let wording = a.marked(map! {"spherical": a.yes("spherical")});
                let made = s.doc.add_diameter(a.must("view"), a.must("feature"), a.word("side"), a.word_or("style", "auto"), &wording)?;
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("feature", word("A circle or arc id (E27), a hole (H3), an outside diameter (D2), or a cylinder outline (F7.s1).")),
            ("side", word(&format!("For a cylinder seen from the side, or with style 'linear': {SIDE}"))),
            ("spherical", flag("Spherical diameter: shows S⌀.")),
            ("style", one_of(&["auto", "leader", "linear"], "'linear' puts a ⌀ dimension across the full circle outside the view, even when the circle is broken into separate arcs (an interrupted ring). Default: a leader on a circle.")),
            ("count", whole("Number of identical features, shown as '4X'.")),
        ])
        .takes(lettering())
        .needs(&["view", "feature"]),
        Tool::new(
            "add_envelope_diameter",
            "Dimensions",
            "Dimension the diameter over a ring of fins, gear teeth or splines: the circle that just encloses them (tip) or runs along their base (root), drawn in phantom line with a ⌀ leader.",
            "add_envelope_diameter(view='V1', which='tip', suffix=' OVER FINS', tolerance={'type': 'reference'})",
            |s, a| {
                let made = s.doc.add_envelope_diameter(a.must("view"), a.word_or("which", "tip"), a.get("center"), a.number("within"), &a.marked(Map::new()))?;
                s.done(made)
            },
        )
        .takes([
            ("view", word("A view that looks along the axis of the ring.")),
            ("which", one_of(&["tip", "root"], "tip: over the outermost points (default). root: the largest circle that stays inside the part's outline all the way round, as this view shows it (a flange behind the fins counts as outline).")),
            ("center", feature("Centre of the ring. Default: the centre most circles in the view share, else the middle of the view. ")),
            ("within", number("A diameter in mm: outline beyond it (mounting feet, lugs) is left out, so the circle goes over the fins only.")),
        ])
        .takes(lettering())
        .needs(&["view"]),
        Tool::new(
            "add_radius_dimension",
            "Dimensions",
            "Dimension a radius with a leader that points through the arc centre and touches the arc.",
            "add_radius_dimension(view='V2', feature='E56', count=4)",
            |s, a| {
                let symbol = a.word("kind").filter(|kind| *kind != "R");
                let wording = a.marked(map! {"symbol": symbol, "foreshortened": a.yes("foreshortened"), "full_radius": a.yes("full_radius")});
                let made = s.doc.add_radius(a.must("view"), a.must("feature"), &wording)?;
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("feature", word("An arc id (E56) or a fillet (R1).")),
            ("kind", one_of(&["R", "CR", "SR", "TRUE R"], "R plain radius (default). CR controlled radius (a fair curve with no flats or reversals). SR spherical radius. TRUE R: the true radius of an arc that the view shows foreshortened.")),
            ("full_radius", flag("A full radius (the rounded end of a slot or tab): shows 'R' with the count and no value, because the width already fixes it.")),
            ("foreshortened", flag("Foreshortened radius: the leader jogs, for a large radius whose true centre is off the sheet or in the way.")),
            ("count", whole("Number of identical radii, shown as '4X'.")),
        ])
        .takes(lettering())
        .needs(&["view", "feature"]),
        Tool::new(
            "add_arc_length_dimension",
            "Dimensions",
            "Dimension the length measured along an arc (shown with the arc symbol), on a curved dimension line outside the part.",
            "add_arc_length_dimension(view='V1', feature='E33')",
            |s, a| {
                let own = a.filled("symbol").map_or_else(Map::new, |symbol| map! {"symbol_over": symbol == "over"});
                let made = s.doc.add_arc_length(a.must("view"), a.must("feature"), &a.marked(own))?;
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("feature", word("An arc id from list_features.")),
            ("symbol", one_of(&["before", "over"], "Where the arc symbol goes: 'over' the value (ASME Y14.5, the default on an ASME drawing) or 'before' it (ISO 129-1, the default on an ISO drawing).")),
        ])
        .takes(lettering())
        .needs(&["view", "feature"]),
        Tool::new(
            "add_taper_callout",
            "Dimensions",
            "Call out a conical taper or a flat slope with its symbol and ratio, such as 1:10, on a leader.",
            "add_taper_callout(view='V1', target='T1')",
            |s, a| {
                let made = s.doc.add_taper_callout(a.must("view"), a.value("target"), a.word_or("kind", "conical"), a.word("ratio"))?;
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("target", feature("A taper from describe_model (T1), or a sloping straight edge. ")),
            ("kind", one_of(&["conical", "slope"], "conical: change of diameter per length on a round part. slope: rise per length of an inclined flat. Default conical.")),
            ("ratio", word("The ratio text, for example '1:10'. Leave out to work it out from the model.")),
        ])
        .needs(&["view", "target"]),
        Tool::new(
            "add_angular_dimension",
            "Dimensions",
            "Dimension the angle between two straight edges, or the angle at a point between two other points, with an arc and arrows.",
            "add_angular_dimension(view='V1', line_a='E3', line_b='E7')",
            |s, a| {
                let (view, radius, wording) = (a.must("view"), a.number("radius"), a.wording(Map::new()));
                let made = if a.yes("vertex") {
                    if !a.yes("from") || !a.yes("to") {
                        refuse!("With vertex, also give from and to (the two points the angle runs between).");
                    }
                    s.doc.add_angular_points(view, a.value("vertex"), a.value("from"), a.value("to"), radius, &wording)?
                } else {
                    if !a.yes("line_a") || !a.yes("line_b") {
                        refuse!("Give line_a and line_b (two straight edges), or vertex with from and to (three points).");
                    }
                    s.doc.add_angular(view, [a.value("line_a"), a.value("line_b")], [a.yes("flip_a"), a.yes("flip_b")], radius, &wording)?
                };
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("line_a", word("First straight edge id.")),
            ("line_b", word("Second straight edge id.")),
            ("vertex", word("Instead of two edges: the corner point of the angle, for example a centre hole or '@0,0'. Use with from and to.")),
            ("from", word("With vertex: the point the angle starts at.")),
            ("to", word("With vertex: the point the angle ends at.")),
            ("flip_a", flag("Measure from the other side of the first edge (gives 180° minus the angle).")),
            ("flip_b", flag("")),
            ("radius", number("Arc radius on paper in mm. Leave out for automatic.")),
        ])
        .takes(lettering())
        .needs(&["view"]),
        Tool::new(
            "add_hole_callout",
            "Dimensions",
            "Call out a hole or hole pattern with one leader: count, diameter, depth or THRU, counterbore and countersink are read from the model.",
            "add_hole_callout(view='V2', hole='H4')",
            |s, a| {
                let callout = HoleCallout {
                    count: a.whole("count"),
                    lines: a.words("lines"),
                    plain_cbore: a.maybe("spotface") == Some(false),
                    finish: a.get("finish").filter(|f| truthy(f)),
                    ..HoleCallout::default()
                };
                let wording = Wording {
                    tolerance: a.group("tolerance").filter(|t| !t.is_empty()).cloned(),
                    text: a.filled("text").map(Into::into),
                    extra: map! {"spotface": a.yes("spotface")},
                    ..Wording::default()
                };
                let made = s.doc.add_hole_callout(a.must("view"), a.must("hole"), &callout, &wording)?;
                s.done(made)
            },
        )
        .takes([
            ("view", word("A view that shows the hole as a circle.")),
            ("hole", word("Hole id (H3) or pattern id (P1) from describe_model.")),
            ("count", whole("Default: the number of holes in the pattern.")),
            ("lines", texts("Extra text lines, for example 'EQ SP ON ⌀70 BC'.")),
            ("finish", group("Surface texture symbol at the end of a line of the callout, by line number: {'1': '1.6'} puts Ra 1.6 after the first line (the hole), {'2': {ra: '0.8', machining: 'required'}} after the counterbore line.")),
            ("spotface", flag("Call the recognised counterbore a spotface (⌴SF ⌀): a shallow clean-up cut whose depth is not given.")),
            ("tolerance", tolerance()),
            ("text", word("Replace the whole callout text (use \\n between lines).")),
        ])
        .needs(&["view", "hole"]),
        Tool::new(
            "add_thread_callout",
            "Dimensions",
            "Call out a tapped hole: thread size and class, depth or THRU. The model has no thread data, so state the thread.",
            "add_thread_callout(view='V2', hole='H3', thread='M6x1 - 6H', thread_depth=7)",
            |s, a| {
                let given = s.doc.handoff_thread(&a.must("hole").trim().to_uppercase());
                let (mut thread, mut depth) = (a.filled("thread").map(str::to_owned), a.number("thread_depth"));
                if let (None, Some(row)) = (&thread, given) {
                    // The thread came across from the CAD program with the model: no need to type it again.
                    thread = Some(handoff::thread_text(&row.entries)).filter(|t| !t.is_empty());
                    if let Some(given) = row.entries.get("depth").filter(|d| truthy(d) && depth.is_none()) {
                        depth = Some(float(given)?);
                    }
                }
                let Some(thread) = thread else {
                    refuse!("Give the thread, for example thread='M6x1 - 6H'. (A model handed over from Fusion with its details brings its threads along: see get_guide(topic='fusion').)");
                };
                let callout = HoleCallout { count: a.whole("count"), thread: Some(&thread), thread_depth: depth, show_drill: a.yes("show_drill"), lines: a.words("lines"), ..HoleCallout::default() };
                let made = s.doc.add_hole_callout(a.must("view"), a.must("hole"), &callout, &Wording::default())?;
                s.done(made)
            },
        )
        .takes([
            ("view", word("A view that shows the hole as a circle.")),
            ("hole", word("Hole id or pattern id. describe_model gives a thread_hint when the hole matches a tap drill size.")),
            ("thread", word("For example 'M6x1 - 6H' or '1/4-20 UNC - 2B'. May be left out when the model was handed over with its thread data (handoff_details lists them).")),
            ("thread_depth", number("Full thread depth in model mm. Leave out to use the hole depth.")),
            ("show_drill", flag("Add a line with the tap drill diameter and depth.")),
            ("count", whole("")),
            ("lines", texts("Extra text lines, for example 'EQ SP ON ⌀70 BC'.")),
        ])
        .needs(&["view", "hole"]),
        Tool::new(
            "handoff_details",
            "Look",
            "List what the CAD program handed over with the model beyond its shape: name, number, material, the thread of each tapped hole, fits, finishes, datums and notes, each with the tool call that draws it.",
            "handoff_details()",
            |s, _| {
                s.doc.need_model()?;
                let mut out = handoff::summary(s.doc.handoff.as_ref(), s.doc.handoff_tied.as_ref());
                if let Some(problem) = s.doc.handoff_problem.as_ref().filter(|p| !p.is_empty()) {
                    out.insert("problem".into(), problem.as_str().into());
                }
                Ok(out.into())
            },
        )
        .only_looks(),
        Tool::new(
            "add_chamfer_callout",
            "Dimensions",
            "Call out a chamfer with a leader, such as '2 X 45°'. Size and angle are read from the model when the edge is on a recognised chamfer.",
            "add_chamfer_callout(view='V1', edge='E9')",
            |s, a| {
                let made = s.doc.add_chamfer_callout(a.must("view"), a.value("edge"), a.number("size"), a.number("angle"), a.word("text"))?;
                s.done(made)
            },
        )
        .takes([
            ("view", view()),
            ("edge", word("An edge of the chamfer.")),
            ("size", number("")),
            ("angle", number("")),
            ("text", word("")),
        ])
        .needs(&["view", "edge"]),
        Tool::new(
            "set_tolerance",
            "Dimensions",
            "Set or change the tolerance of an existing dimension.",
            "set_tolerance(item='d3', tolerance={'type': 'symmetric', 'value': 0.02})",
            |s, a| {
                let made = s.doc.edit_item(a.must("item"), &map! {"tolerance": a.value("tolerance")}, None)?;
                s.done(made)
            },
        )
        .takes([("item", word("Dimension id, for example d3.")), ("tolerance", tolerance())])
        .needs(&["item", "tolerance"]),
    ]
}

fn dimension_set(s: &mut Session, a: &Args, kind: SetKind) -> Result<Answer> {
    let made = s.doc.add_dimension_set(a.must("view"), kind, a.list("features"), a.word_or("direction", "horizontal"), a.word("side"), &a.wording(Map::new()))?;
    s.done_all(made)
}

/// The line under the value that names the two points a dimension applies between.
fn between(a: &Args) -> Option<String> {
    let names = a.words("between");
    Some(format!("{} ↔ {}", names.first()?, names.last()?))
}
