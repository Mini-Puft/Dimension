# Dimensioning guide: what to dimension and how

This guide is written for whoever is making the drawing, person or AI. It says which
dimensions a part needs, in what order to add them, and which Dimension tool makes each
one. It is general practice in plain words, not a copy of any standard; the companion
guide `standards` holds the reference tables.

## The goal

A drawing is finished when someone who has never seen the model could make and inspect
the part from the sheet alone, and could do it only one way. That means:

- every feature has a **size** and a **position**, each given exactly once;
- every dimension has a **tolerance**, its own or the general one in the title block;
- the dimensions run from the surfaces that matter for how the part fits and works;
- nothing has to be added, subtracted or measured off the paper.

## Order of work

1. `describe_model` to see overall size, holes, patterns, diameters, fillets, chamfers,
   slots, tapers and bends. Decide what kind of part it is (see "By kind of part").
2. Choose the views. The front view is the one that shows the most shape with the fewest
   hidden lines. Add only the views needed to show every feature once in true shape:
   `add_standard_views`, then `add_section_view` for internal features (a half section
   for a symmetrical part, `add_broken_out_section` for one local feature) and
   `add_detail_view` for anything too small to dimension clearly.
3. Choose the datums: the surfaces the part locates on in its assembly (see "Choosing
   datums"). Dimension positions from them.
4. Add centre marks and centrelines: `add_center_marks`.
5. Positions of features, from the datums: `add_baseline_dimensions`,
   `add_ordinate_dimensions` or `add_linear_dimension`.
6. Sizes of features: `add_hole_callout`, `add_thread_callout`, `add_diameter_dimension`,
   `add_radius_dimension`, `add_chamfer_callout`, `add_taper_callout`.
7. Overall sizes: one length, one width, one height (or length and largest diameter).
8. Tolerances where the general tolerance is not good enough: `set_tolerance`, fits on
   mating diameters, `add_gdt_frame` and `add_datum` where form or position matters.
9. Surface finish where it matters: `add_surface_finish`. General notes: material,
   deburr, finish, general tolerance: `set_general_notes`. Title block: `set_title_block`.
10. `tidy_drawing`, when everything is on the sheets. It spaces the views evenly, moves what is
    too close to a freer place, makes the views smaller where a sheet is cramped, and draws a
    view twice when it carries too much. `left` lists what it could not decide by itself.
    On a new drawing where no place was chosen by hand, use `lay_out_drawing` instead. It also
    plans the places of everything on a sheet together, and keeps the better result.
11. `check_drawing` until it is clean. It tests the drafting rules and whether every feature
    has a size and a position. Then look at `render_preview` yourself.

## Rules of placement

- Dimensions sit **outside** the part outline. Shortest nearest the part, longest
  furthest out, so extension lines never cross dimension lines.
- First dimension line about 10 mm from the outline, each next one about 6 to 7 mm
  further out. The program does this stacking; leave `side` and `offset` out unless you
  have a reason.
- Put a dimension in the view where the feature shows in **true shape**: hole positions
  where the holes are circles, depths in a section, a diameter where the cylinder is
  seen from the side (preferred) or as a circle.
- Dimension to **visible** edges. If the only place to dimension something is a hidden
  line, add a section view instead.
- Keep dimensions of one feature together in one view (a hole's position and its
  callout; a slot's width, length and position).
- Do not dimension to a centreline of a part that is not symmetrical, and do not
  dimension inside the outline unless there is no clear alternative (a width in a
  crowded detail: `near_feature=true`).
- Leaders run at roughly 30° to 60°, end in a short horizontal shoulder, never cross
  each other, and a radius or diameter leader points through the centre.
- One size, one place. A dimension that could be worked out from others is left off, or
  shown as reference in brackets: `tolerance={'type': 'reference'}`.
- Repeated features take a count: `4X ⌀6.6`, `2X R3`. Features that are obviously the
  same need the size only once.

## Choosing datums

- **Primary datum (A):** the largest surface the part seats on in its assembly. For a
  plate, its mounting face. For a shaft, its axis (the bearing journals). For a flange,
  the mating face.
- **Secondary (B):** what stops it rotating or sliding next: a locating edge, a bore, a
  pilot diameter, a dowel hole.
- **Tertiary (C):** what fixes the last freedom: a second edge, a slot, a second dowel.
- Dimension positions from these features, not from whichever edge is nearest.
- A drawing with only plus/minus tolerances still has datums in effect: the edges the
  baseline dimensions start from. Pick them deliberately.

## By kind of part

### Plate or block (prismatic)
- Views: the face with the holes (as circles), plus one edge view for thickness. A
  section if there are counterbores or blind features whose depth is not in a callout.
- Baseline or ordinate dimensions from two datum edges to every hole centre, in X and Y.
- Hole callouts for size. Corner radii once with a count. Chamfers once.
- Overall length, width, thickness.
- Slots: width, length (or centre to centre), and position of one end or the centre.

### Shaft or turned part
- One view with the axis horizontal is usually enough; the ⌀ symbol makes an end view
  unnecessary. Add a section for internal bores, a detail for grooves and reliefs.
- Each diameter once, as a ⌀ dimension across the profile: `add_diameter_dimension`
  on the outside diameter (D1, D2 ...) or `style='linear'`.
- Lengths from **one** datum shoulder or end face (baseline), not as a chain, unless the
  function depends on a particular step length. Leave one length out of a chain or mark
  the overall as reference.
- Fits on bearing and seal diameters (k6, h6, g6 ...), runout or concentricity to the
  bearing axis, surface finish on journals and seal lands.
- Chamfers, undercuts, centre holes, keyways (width, depth from the far side of the
  shaft, length, position), threads with length and relief.

### Flange or disc with a bolt circle
- Face view for the pattern, section through the axis for thicknesses and bores.
- Bolt circle diameter and count in the hole callout (the program adds
  `EQ SP ON ⌀x BC`), plus the angular position of the first hole if it is not on a
  centreline: `add_angular_dimension(vertex=..., from=..., to=...)`.
- Pilot diameter and bore with fits; position tolerance on the pattern relative to the
  mating face (A) and the pilot (B).

### Sheet metal part
- Formed views, with thickness in a note or one dimension. For a flat pattern, unfold the
  part in Fusion (it applies the bend rules and K-factor), export the flat pattern as STEP
  and dimension it as its own drawing.
- Bend inside radius and bend angle once ("ALL BENDS R1 UNLESS NOTED").
- Dimension to the outside of bends, or state inside. Hole positions from an edge that
  exists after forming. Hidden lines are off by default in edge views.

### Stamped or laser-cut flat part
- One face view at a scale that shows the detail, one edge view for thickness, and a
  detail view of one repeating feature.
- Dimension one instance of a repeated feature and give the count and spacing (pitch
  angle or pitch distance). State "PROFILE PER <file>" if the cut is driven by a DXF and
  the drawing gives only controlling and inspection dimensions.
- Radii of the controlling arcs from the part centre; widths with
  `direction='perpendicular'` and `near_feature=true`.

### Casting or moulding
- Separate machined dimensions (tight, from machined datums) from cast ones (loose,
  from datum targets on the raw surfaces: `add_datum_target`).
- Draft angles and unspecified radii in notes.

### Assembly (general arrangement)
- Views without hidden lines, overall envelope dimensions marked as reference,
  mounting-interface dimensions (bolt pattern, pilot, shaft end), notes on what is not
  shown. No part-level detail: that belongs on the part drawings.
- A balloon on each part (`add_balloon`) and a parts list on the title block
  (`add_parts_list`), numbered alike.

### Weldment
- Show the welded assembly; each joint gets one welding symbol: `add_weld_symbol`.
- Dimension the assembled sizes and the positions of the pieces; piece-part sizes go on
  their own drawings or in the parts list. Machining after welding is dimensioned from
  datums that exist after welding.

### Long uniform part (bar, tube, extrusion, long shaft)
- Break the view (`break_view`) so the ends can be drawn at a readable scale. Give the
  overall length across the break; it still reads the true length.

## By feature

| Feature | Size | Position | Tool |
| --- | --- | --- | --- |
| Plain hole | ⌀, depth or THRU | centre in X and Y from datums | `add_hole_callout` + baseline/ordinate |
| Many holes on one face | sizes by group | X and Y of each in a table | `add_hole_table` |
| Counterbore / spotface / countersink | in the same callout | same as the hole | `add_hole_callout` (`spotface=true`) |
| Tapped hole | thread, depth, drill depth | centre | `add_thread_callout` |
| Hole pattern on a circle | count, ⌀, bolt circle | centre of circle, angle of first hole | `add_hole_callout`, `add_bolt_circle`, `add_angular_dimension` |
| Outside diameter | ⌀ (with fit if it mates) | along the axis: shoulder positions | `add_diameter_dimension` |
| Fillet / round | R with count, or in a note | none (it follows its edges) | `add_radius_dimension` |
| Controlled or spherical radius | CR, SR | centre if not implied | `add_radius_dimension(kind=...)` |
| Chamfer | size X angle | none | `add_chamfer_callout` |
| Slot | width, length | one end or centre, from datums | `add_linear_dimension` |
| Taper | ratio or angle, one diameter, length | along the axis | `add_taper_callout`, `add_diameter_dimension` |
| Flat slope | ratio or angle | one end | `add_taper_callout(kind='slope')`, `add_angular_dimension` |
| Arc that must be a length | arc length | ends | `add_arc_length_dimension` |
| Square section | □ size | centre | `add_linear_dimension(square=true)` |
| Groove / undercut | width, diameter or depth | from a shoulder | detail view + linear and diameter |
| Keyway | width, depth, length | from shaft end | section + linear |
| Bend | inside radius, angle | bend line from an edge | note + `add_angular_dimension` |

## Tolerances: where to tighten

- Start from the general tolerance in the title block. Tighten only what function needs;
  every tight tolerance costs money.
- **Mating diameters:** a fit (see `standards`, "Fits"). Bearing bores H7, bearing
  journals k6 or as the bearing maker says, sliding fits H7/g6, press fits H7/p6 or s6.
- **Hole patterns that must line up with another part:** basic dimensions plus a
  position tolerance: `set_tolerance(type='basic')` on the locating dimensions, then
  `add_gdt_frame(characteristic='position', ..., on=<hole callout>)`.
- **Seating faces:** flatness; perpendicularity or parallelism to the primary datum.
- **Rotating parts:** circular or total runout to the bearing axis.
- **Free profiles:** profile of a surface, all around if it applies to the whole outline.
- Surface finish on sealing, bearing and sliding surfaces.

## Common mistakes the checker cannot see

- Chain dimensions where tolerance stack-up matters; use a baseline.
- Dimensioning from a convenient edge instead of the functional datum.
- A fully dimensioned view with nothing giving thickness or depth.
- The same size given in two views.
- A thread or fit assumed from a hole size: a STEP file carries no threads or fits.
  State them only when the designer has, and say on the sheet when one is an assumption.
- A reference to a standard, material or process that has not been confirmed.
