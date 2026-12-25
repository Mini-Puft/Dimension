---
title: Dimension's manual of dimensioning practice
family: Dimension
license: Copyright 2026 Mini-Puft (https://github.com/Mini-Puft). Creative Commons Attribution 4.0 International, https://creativecommons.org/licenses/by/4.0/
---
# Dimension's manual of dimensioning practice

## 1 What a drawing has to do

### 1.1 The test of a finished drawing

A dimensioned drawing is finished when a stranger could make the part and inspect it from the sheet alone, and could do so in only one way. Four questions settle it:

- Has every feature a **size** and a **position**?
- Is each of them given **once**, and only once?
- Has every size and position a **tolerance**, its own or the general one?
- Do the dimensions start from the surfaces that **matter in use**?

If any answer is no, the drawing is not finished, however neat it looks. If something has to be added up, subtracted, or measured off the paper, the answer to the first question is no.

### 1.2 Say what, not how

State the finished shape, not the way to make it. "⌀8" is a requirement; "drill ⌀8" also orders a process, and stops the shop from using a better one. Name a process only when the result depends on it, as with a heat treatment, a ground finish that must run in one direction, or a hole drilled at assembly through both parts.

A drawing describes the part at 20 °C, clean, and free of clamping forces unless it says otherwise. If the part is plated or coated, always write whether the sizes hold before or after it. On ISO drawings the finished state is meant when nothing is said; ASME has no such default.

### 1.3 Whose rules: ASME or ISO

Two families of standards are in use. A drawing follows one of them, says which, and does not mix them.

| | ASME (United States) | ISO (most other countries) |
| --- | --- | --- |
| Dimensions and geometric tolerances | Y14.5 | ISO 129-1 for dimensions, ISO 1101 and ISO 5459 for geometric tolerances and datums |
| Views, sections, lines | Y14.3, Y14.2 | ISO 128 |
| Surface texture | Y14.36 | ISO 21920-1, before it ISO 1302 |
| Welds | AWS A2.4 | ISO 2553 |
| Metric fits | B4.2, taken from ISO 286 | ISO 286 |
| Inch fits | B4.1 | not used |
| Usual projection | third angle | first angle |
| Dimension text | upright, in a gap in the line | above the line, turned with it |
| Decimal sign | point | comma; a point is seen too |
| Repeats | `4X` | `4×` |
| Size also limits form? | yes, the envelope rule (section 8.6) | no, unless the drawing asks for it (section 8.6) |

The last line is the one that changes parts. The same ⌀20 ±0.1 pin may be bent by more under ISO than under ASME. So the standard is stated on the sheet: "DIMENSIONS AND TOLERANCES PER ASME Y14.5-2018", with its year, or "TOLERANCING ISO 8015", which calls up the ISO family as a whole.

In Dimension: `new_drawing(standard='ASME')` or `'ISO'`; `set_standard` changes it.

### 1.4 How to use this manual

This manual is Dimension's own. It states common drafting practice in plain words, with drawings made by Dimension. It names the standards a rule belongs to so that you can look the rule up in your own copy; it does not quote them.

It covers what an ordinary machine part, sheet-metal part, weldment or small assembly needs. Where it says **see your own copy**, the case is rare or the standard's exact wording decides, and guessing would be wrong.

If you have standards or company rules of your own, add them to the library (Help > Add your standards). Where one of them and this manual differ, **yours is right**, and the drawing should follow it.

### 1.5 Order of work

1. Look at the part. Decide what kind it is, what it does, and which surfaces touch other parts.
2. Choose the views (chapter 3).
3. Choose the datums, the surfaces everything is measured from (section 10.4, and section 4.7 for plain dimensions).
4. Put on centre marks and centre lines.
5. Give positions from the datums, then sizes of features, then overall sizes.
6. Tighten the tolerances that function needs, and only those (chapters 8 to 10).
7. Add surface texture, welds, notes and the title block.
8. Check: section 15.1 has the list.

In Dimension: `check_drawing` tests the drafting rules, `check_coverage` lists features that still have no size or position.

## 2 The sheet

### 2.1 Sheet sizes

| ISO sheet | Size, mm | ANSI sheet | Size, in | Size, mm |
| --- | --- | --- | --- | --- |
| A4 | 210 × 297 | A | 8.5 × 11 | 216 × 279 |
| A3 | 297 × 420 | B | 11 × 17 | 279 × 432 |
| A2 | 420 × 594 | C | 17 × 22 | 432 × 559 |
| A1 | 594 × 841 | D | 22 × 34 | 559 × 864 |
| A0 | 841 × 1189 | E | 34 × 44 | 864 × 1118 |

Choose the smallest sheet that holds the views at a readable scale with room for their dimensions. Views, notes and tables stay inside the border and clear of the title block.

Space the views evenly. The distance from the border to a view, between two views, and from a view to the title block should look the same, counting the dimensions and labels as part of each view. In Dimension: `space_views` does this. If the sheet is cramped, use a smaller scale before a larger sheet (section 4.11).

![Figure 2-1. A whole sheet: views with room for their dimensions, general notes together in one place, the title block filled in, and the revision table](figures/notes.png)

### 2.2 Scale

Use a scale people have a ruler for: 1:1, 1:2, 1:5, 1:10, 1:20, 1:50, 1:100 to reduce; 2:1, 5:1, 10:1, 20:1, 50:1 to enlarge. American inch work also uses 1:4 and 4:1. The first number is the paper, the second the part, so 2:1 is twice full size.

The main scale stands in the title block. A view at another scale has its own scale written under its name. Dimensions always give the **true size of the part**, whatever the scale.

Nobody should measure the paper. A dimension that is deliberately not to scale gets a straight line under its value: heavy in ASME, thin in ISO.

### 2.3 Lines

Two thicknesses carry the whole drawing: thick for what you can see, thin for everything else. Thin is half of thick. Common pairs are 0.6 and 0.3 mm (ASME), 0.5 and 0.25 mm or 0.7 and 0.35 mm (ISO).

| Line | Drawn as | Thickness | Used for |
| --- | --- | --- | --- |
| Visible | solid | thick | edges and outlines you can see |
| Hidden | short dashes | thin | edges behind material |
| Centre | long dash, short dash | thin | axes, centres, bolt circles, planes of symmetry |
| Dimension, extension, leader | solid | thin | dimensions and notes |
| Section lining (hatching) | solid, evenly spaced, at 45° | thin | cut material |
| Cutting plane | dashes, or a centre line with thick ends | thick | where a section is taken |
| Phantom | long dash, two short dashes | thin | neighbouring parts, other positions, repeated detail |
| Break | freehand, or straight with zigzags | thick freehand (ASME short break), otherwise thin | where something is left out |
| Chain, thick | long dash, short dash | thick | a limited area with a requirement of its own |

Where two lines fall on each other, the visible outline is drawn first, then hidden, then cutting plane, then centre line.

![Figure 2-2. Thick visible outlines, thin dashed hidden lines for the bore and the cross holes, a thin long-short centre line on the axis](figures/hidden-lines.png)

### 2.4 Lettering

Upright capitals, all of one height on a sheet. 3 mm is the least for dimensions and notes on ASME sheets; 3.5 mm is usual on ISO sheets, 2.5 mm the least on small ones. Titles and the letters that name views are larger, commonly 5 to 7 mm. Text reads from the bottom of the sheet; turned dimension text on ISO drawings reads from the bottom or from the right.

Abbreviations save little and cost questions. Use those in section 16.2 and spell out the rest.

### 2.5 Title block

Every sheet carries: company, title, drawing number, revision, sheet number and count, scale, units, projection symbol, material, finish, general tolerances, and the names and dates of who drew, checked and approved it. The title starts with the noun: "BRACKET, MOTOR", not "MOTOR BRACKET".

Do not fill a field with a guess. An unknown material is left open and asked about; a wrong one is built.

In Dimension: `set_title_block`; `list_templates` and `save_template` keep a company set-up.

### 2.6 General notes

Notes that hold for the whole part are numbered and stand together, clear of the views. A note about one feature goes on a leader to that feature. Write notes as short orders, one matter to a note. A usual set:

1. The standard and year the drawing is read by.
2. Units, when the title block does not say.
3. General tolerance, when the title block does not say.
4. Material specification and condition.
5. Edges: "BREAK SHARP EDGES 0.2 MAX" or "DEBURR; EDGES 0.1 TO 0.3".
6. Radii and drafts not shown: "UNSPECIFIED RADII R3".
7. Surface texture unless noted.
8. Heat treatment, then finish or coating, with whether sizes hold before or after it.
9. Marking, cleaning, packing, inspection, as needed.

Do not repeat in a note what a dimension already says. "UNLESS OTHERWISE SPECIFIED" stands once at the head of the notes and need not be repeated in each.

### 2.7 Revisions

Once a drawing is released it changes only by revision: a new letter, what changed in a few words, the date and who approved it. The letters I, O, Q, S, X and Z are left out because they are misread. A change to one dimension is marked at the dimension with the revision letter in a small triangle or circle, so that the reader finds it.

In Dimension: `add_revision`.

## 3 Views

### 3.1 How many views

Draw as few views as describe the part completely. Every view must show something the others do not.

- A **turned part** needs one view from the side. The ⌀ sign says it is round, so an end view adds nothing unless there are flats, keyways or cross holes.
- A **plate** needs its face and either an edge view or its thickness in a note.
- A **block** with features on three sides needs three views. Few parts need more.

![Figure 3-1. A turned part: the side view shows every length and diameter](figures/views-needed.png)

The **front view** is the one that shows most of the shape with the fewest hidden lines. Draw the part as it is used, or as it lies in the machine that makes it: a turned part with its axis across the sheet, and the end that gets most of the turning to the right.

### 3.2 Third angle and first angle

The views are arranged round the front view in one of two ways.

| | Third angle (USA, Canada, Japan) | First angle (Europe, most of Asia) |
| --- | --- | --- |
| View from above | **above** the front view | **below** it |
| View from the right | to the **right** | to the **left** |
| Idea | the view stands on the side you look from | the view falls on the far side, like a shadow |

The projection symbol in the title block says which is used: a cone cut short, seen from the side and from its end. In the third-angle symbol the circles are drawn on the side of the cone's small end; in the first-angle symbol on the side of its large end.

Views stay exactly in line with each other. A view that has to stand somewhere else is a **removed view**. ASME: a viewing line with an arrow and the same letter at each end, and the title VIEW A-A. ISO: one arrow with a letter, and that letter alone above the view.

![Figure 3-2. Third-angle arrangement: the top view above the front view, the right view to its right, each lined up with it](figures/view-alignment.png)

### 3.3 Hidden lines

Draw hidden lines where they make the shape clearer, and leave them out where they do not. They are normally left out of sections, pictorial views and assemblies. Do not dimension to a hidden line; cut a section and dimension the visible edge instead. If leaving hidden lines out would leave a feature undrawn in every view, show it somewhere or say it in a note.

### 3.4 Sections

A section shows the inside as if part of the material had been taken away.

- The **cutting-plane line** on the parent view shows where the cut is. Arrows at its ends point the way you look. The same capital letter stands at both ends.
- The section is named by those letters, with its scale if that differs: SECTION A-A below it in ASME, plain A-A above it in ISO. The letters I, O, Q, S, X and Z are not used.
- The cut face is **hatched** with thin lines at 45°. The same part has the same hatching in every section. Neighbouring parts are hatched the other way or at another spacing. If 45° would run along the outline, use another angle.
- What lies behind the cut is drawn; what is hidden behind it is normally not. In a half section that goes for both halves.
- A cut through the main centre line of a symmetrical part needs no cutting-plane line if nobody can doubt where it is. A plane that steps or bends, and a section that is not symmetrical, always need one.

![Figure 3-3. A full section: the cutting-plane line with arrows and letters on the parent view, the cut face hatched, the section named by its letters](figures/section-full.png)

| Kind | What it does | Use it for |
| --- | --- | --- |
| Full | cuts right through | insides of housings, bores |
| Half | cuts a quarter away; one half shows the inside, the other the outside, with a centre line between | symmetrical parts |
| Offset | the plane steps sideways; the steps are not drawn in the section | features that are not in line |
| Aligned | the plane bends at the centre, and the bent piece is swung into line | flanges with ribs or holes at odd angles |
| Broken-out | opens a small window, edged with a break line | one local feature |
| Removed | shows only the cut, away from the view | arms, blades, changing sections |
| Revolved | shows only the cut, turned on the spot in the view | bars, spokes, ribs |

![Figure 3-4. A half section of a symmetrical housing: one half cut to show the inside, the other left as an outside view](figures/section-kinds.png)

### 3.5 What is not hatched

A few things are drawn whole although the plane runs through them lengthwise, because hatching would make them look solid or hide what they are: **ribs, webs and spokes**; **shafts, bolts, screws, nuts, washers, rivets, pins and keys**; **balls and rollers**; and **gear teeth**. Cut across, they are hatched like anything else.

![Figure 3-5. A section along two ribs of a flange: the ribs are drawn but not hatched, so the flange does not read as solid metal](figures/section-not-cut.png)

In Dimension: `add_section_view`, `add_broken_out_section`; `set_unhatched` leaves a body out of the hatching.

### 3.6 Detail views

Anything too small to dimension clearly is drawn again, larger. Ring it with a thin circle on the parent view, give it a letter, and write DETAIL A and the scale under the enlarged view (ISO: A (5:1) above it). Put the small dimensions on the detail, not on the crowded view.

![Figure 3-6. A detail view: the region ringed and lettered on the parent view, drawn larger with its letter and scale underneath](figures/detail-view.png)

### 3.7 Sloping faces

A face that slopes in every ordinary view never shows its true shape there. Draw an **auxiliary view** looking square at it, in line with the edge it is projected from. Dimension the holes and outline of the face in that view. It may show the face only, cut off with a break line.

![Figure 3-7. An auxiliary view looking square at a sloping face, in line with the edge it is projected from](figures/auxiliary-view.png)

### 3.8 Long parts and symmetrical parts

A long part of one cross-section may be shortened with **break lines**, so that its ends can be drawn at a useful scale. A dimension across the break gives the true length.

![Figure 3-8. A long bar with stretches left out between break lines; the dimension across the breaks still gives the true length](figures/broken-view.png)

A symmetrical part may be drawn as a half, up to its centre line. Two short parallel strokes across each end of that centre line say so. Dimension across the centre with the whole size, not the half.

### 3.9 Accepted liberties

A true projection is sometimes harder to read than a simple one. It is accepted practice to:

- swing a rib, hole or lug of a round part into the plane of the view, so that it shows at its **true distance** from the axis;
- leave out the small curve where two cylinders of very different size meet, or draw it straight;
- draw one or two of many equal features and show the rest by centre lines or phantom outline, with the count in the callout;
- draw screw threads as symbols, not as helices (section 7.1).

### 3.10 Pictorial views

An isometric view helps the reader see the part. It carries no hidden lines and normally no dimensions.

![Figure 3-9. A pictorial view helps the reader see the part; it carries no dimensions](figures/pictorial.png)

## 4 Placing dimensions

### 4.1 The parts of a dimension

A **dimension line** with an arrow at each end carries the value. Thin **extension lines** bring the feature out to it. A **leader** joins a note to a feature.

| Distance | ASME | ISO |
| --- | --- | --- |
| Gap between outline and extension line | visible, about 1.5 mm | may be left out |
| Extension line past the dimension line | about 3 mm | about 8 times the line thickness, 2 to 3 mm |
| First dimension line from the outline | at least 10 mm | far enough to read easily; 10 mm serves |
| Between parallel dimension lines | at least 6 mm | all alike; 7 mm serves |

Farther out than needed is no better: a dimension line stands at the first free place, and its extension lines go to the nearer side of the view.

Dimension spaces the lines for you. Leave `side` and `offset` out unless there is a reason.

![Figure 4-1. Dimensions from one corner: all outside the outline, the shortest nearest the part, evenly spaced](figures/chain-baseline.png)

### 4.2 Where dimensions go

- **Outside the outline**, and between two views when both use them. Inside only when there is no clear space outside or the feature lies far from any edge.
- **Shortest nearest the part**, longest outside, so that no extension line crosses a dimension line.
- In the view that shows the feature in its **true shape**: hole positions where the holes are circles, depths in a section, slopes where they show as an angle.
- To **visible** edges, not hidden ones.
- **Together**: the width, length and position of a slot in one view; a hole's callout in the view that locates it.
- In line with their neighbours where several run in a row.

### 4.3 What may cross what

Extension lines may cross each other and may cross the outline; they are not broken for it. Dimension lines should cross nothing. Leaders do not cross each other. Values never have a line through them. If an extension line has to pass through an arrowhead, it is broken there.

A centre line may serve as an extension line. An outline, a centre line or an extension line may never serve as a dimension line. In ISO, but not in ASME, an outline may serve as an extension line.

### 4.4 Leaders

A leader runs at a slant, between about 30° and 60°, and ends in a short level stroke at the first or the last line of the note. It is never level or upright itself, and it does not fold back at a sharp angle.

- It ends in an **arrow on a line**, or in a **dot inside an outline** when it points at a face.
- A leader to a circle or an arc points **at the centre**, whether or not it reaches it.
- Keep it short, but long enough that a line is seen behind the arrowhead. Give each leader one job.
- The arrow touches the edge it speaks of. It does not end in the air, in the corner between two faces, or at the open mouth of a hole in a section.
- It does not run along the line it points at.

### 4.5 Values and units

| | Metric, ASME | Metric, ISO | Inch, ASME |
| --- | --- | --- | --- |
| Less than one | 0.5 | 0,5 | .500 |
| Whole number | 25 | 25 | 25.000 or as the tolerance |
| Zeros at the end | none: 12.5 | usually none: 12,5 | same number of places as the tolerance |

Where one limit of a size has decimals, the other gets as many, in metric too: 25.45 over 25.00. An angle below one degree has a zero in front, and the same number of places as its tolerance.

A sheet or wire is given by its thickness or diameter; a gauge number may only follow in brackets.

One unit serves the whole drawing and is named once, in the title block. A value in another unit has its unit written: "1.500 IN" on a metric drawing. Angles are in degrees with decimals (30.5°) or in degrees and minutes (30°30′).

**Dual dimensions** give the other unit in square brackets: 25.4 [1.000]. One of the two is the requirement; a note says which.

### 4.6 Once, and complete

Give each size and position **once**. The same size in two views will one day be changed in one of them only.

Leave out what follows from the rest. If a length is made of three steps, give two steps and the whole, or three steps and the whole as a **reference** in brackets: (158). A reference dimension carries no tolerance and is not inspected.

Brackets say that the size is given somewhere else. If it is not, it is a requirement and stands without them. A row of positions already gives the distance from hole to hole.

Lines drawn square are 90° and take the general tolerance on angles; 90° is not dimensioned. Features drawn on one centre line are meant to be in line, but nothing limits the error: give runout or position if it matters. State equal spacing, with EQL SP or an angle.

![Figure 4-2. Steps along a shaft, with the overall length outside them as a reference in brackets](figures/reference-dim.png)

### 4.7 Chain, baseline, ordinate

| Layout | How | Tolerances | Use |
| --- | --- | --- | --- |
| Chain | each from the last | add up along the chain | where only the space between neighbours matters |
| Baseline | all from one surface | two features differ by at most two tolerances | where position from a surface matters |
| Ordinate | from a zero edge, values at the ends of extension lines, no dimension lines (ISO running dimensions normally keep one, which starts at a small circle) | as baseline | plates with many holes |
| Table | holes lettered, X and Y in a table | as baseline | more holes than fit on the view |

Example with ±0.1 on each: between the first and fourth of four holes a chain may be out by 3 × 0.1 = 0.3; baseline dimensions by 2 × 0.1 = 0.2; one direct dimension by 0.1. If one distance matters, **dimension that distance**.

![Figure 4-3. Ordinate dimensions: every value is measured from the zero edge](figures/extra-ordinate.png)

In Dimension: `add_chain_dimensions`, `add_baseline_dimensions`, `add_ordinate_dimensions`, `add_hole_table`.

### 4.8 Repeated features

Features that repeat, in a row, a grid or a circle, get their size once with a count: `4X ⌀6.6`, `2X R3`. Equal steps, such as equally spaced holes in a row, may be given together: `5X 18 (=90)`. The count is that of the **spaces**, not of the holes; where that could be misread, give one space as a reference as well. "TYP" is not used, because it leaves the reader to decide what is typical.

### 4.9 Special marks on a dimension

| Mark | Meaning |
| --- | --- |
| (25) | reference: for information, not inspected |
| 25 in a box | basic, or theoretically exact: the tolerance is in a geometric tolerance frame |
| 25 with a line under it, heavy in ASME, thin in ISO | not to scale |
| 25 MIN, 25 MAX | one limit only; the other is set by something else |
| small circle at one end of the dimension line | ASME: measure from this side. ISO: only the zero of running dimensions |
| thick chain line beside a surface | the requirement holds for this stretch only |
| R25 TRUE | a true radius: one given in a view that does not show its real shape |

In a half view of a symmetrical part, the dimension line runs a little past the axis and has no second arrow.

### 4.10 Room around every item

A drawing is easy to read when nothing crowds its neighbour. "Note" here means whatever stands at the end of a leader. Distances are in letter heights, so they grow with the lettering.

| Between | Letter heights |
| --- | --- |
| Lettering of two dimensions | 1.5 |
| A note and other lettering | 2 |
| Two notes | 2.5 |
| The name of a view and other lettering | 2.5 |
| A leader and a dimension line beside it | 2 |

What stands closer moves to a free place, even when its leader gets longer. In Dimension: `check_drawing` measures the distances and `tidy_drawing` finds the free places.

### 4.11 A view that is too full

When a sheet looks cramped, first draw the views at a **smaller scale**. The sheet size is the choice of the person who ordered the drawing; Dimension never changes it by itself.

If one view still carries too much, draw it **twice**, so that one carries the angles or diameters and the other the lengths. Dimension calls a view too full in two cases:

- Dimension lines of angles and lengths cross each other at three places or more.
- The view carries more than eight items and has less than 12 mm of outline for each.

The copy keeps the **same scale** as the first view. It stands on the same sheet if there is room, otherwise on another, and its name says which view it repeats and what for. No dimension stands in both. In Dimension: `repeat_view`; `tidy_drawing` does it when it is needed.

Ordinate dimensions or a hole table can save the second view when most of the lines are hole positions.

## 5 Dimensioning each feature

### 5.1 Diameters

Give a full circle, and any arc of more than half a turn, by its **diameter**, with ⌀ in front. On a round part seen from the side, put the diameter across the profile; that is clearer than a leader to a circle in an end view. A diameter whose two sides are not both shown still has ⌀ and one arrow, with the line running a little past the axis.

![Figure 5-1. Diameters of a turned part seen from the side, with a fit class or limits where the size matters](figures/diameter.png)

### 5.2 Radii

Give an arc of half a turn or less by its **radius**, with R in front: R8. The dimension line or leader lies on a line through the centre, with one arrow, on the arc.

- The centre is not located when the arc simply runs into its neighbours. If its position matters, mark the centre with a small cross and dimension it.
- A centre that falls off the sheet is drawn nearer, and the dimension line gets a **zigzag** (a foreshortened radius).
- Equal radii are given once with a count, or in a note: "UNSPECIFIED RADII R3".
- **R** allows small flats and steps as long as the surface stays between the smallest and the largest arc. **CR**, controlled radius (ASME), asks for a smooth curve without reversals. Use it where a stress raiser matters.
- A half-round end that joins two parallel sides follows from the width. Show **R** without a value, or `2X R`.

![Figure 5-2. A corner radius: R in front, the count for equal corners, the leader on a line through the arc centre](figures/radius.png)

### 5.3 Spheres, squares, arc lengths

- Sphere: `S⌀20` for a whole one, `SR10` for part of one.
- Square section seen from the side: `□12`. Two thin crossing diagonals on the face say that it is flat.
- Length along an arc: ⌒ over the value (ASME) or before it (ISO). The dimension line is an arc with the same centre. Without the sign, the value would be read as the straight distance.

### 5.4 Angles

The dimension line is an arc about the point where the two sides meet. Give the angle, or give the two ends of the slope by distances, but not both. A small angle on a long face is better given by distances: at 200 mm, 0.5° is 1.7 mm.

![Figure 5-3. An angle on an arc about the meeting point of the two sides, with the sizes that fix the sloping face](figures/angles.png)

### 5.5 Chamfers

- 45°: `1 X 45°`, or as two sizes, `1 X 1`. The short form with X is for 45° only, because for other angles nobody can tell which side the size belongs to.
- Any other angle: the length along the axis and the angle, each as a dimension of its own.
- At the mouth of a hole a 45° chamfer may be called out the same way. Give the **diameter** and the full angle, `⌀12 X 90°`, when the diameter matters.
- Edges that only have to be broken go in a general note.

![Figure 5-4. A chamfer called out as size and angle on a leader to the sloping edge](figures/chamfers.png)

### 5.6 Slots

A slot has a **width**, a **length**, a **depth** if it does not go through, and a **position**. There are three ways to give the length. Choose the one that matches its use:

1. Overall length, with the width: for clearance.
2. Distance between the centres of the ends, with the width: where it adjusts a bolt.
3. As a callout on a leader: `10 X 30`, width first, overall length second.

In each, the round ends are marked `2X R` without a value. Locate the slot by its middle plane across, and by one end centre or its middle along.

![Figure 5-5. A slot by its width, its length and its position; the round ends follow from the width](figures/extra-slot.png)

### 5.7 Keyways

Give the width with its tolerance (P9 for a tight key, N9 for a normal one in the shaft, JS9 in the hub), the length, the position along the shaft, and the depth. Give the **depth right across**: from the keyway floor to the far side of the shaft (d − t₁) or of the bore (d + t₂). That can be measured; a depth from the missing top of the circle cannot. Show the depth in a section across the shaft. Sizes of keys: section 17.6.

### 5.8 Grooves and undercuts

A groove in a shaft has a width, a diameter at the bottom and a position from a shoulder. Draw a detail view if it is narrow. An undercut for a thread or a grinding wheel may be a callout: `3 X ⌀8`, width first. Grooves for retaining rings and O-rings take their sizes from the ring maker's table, with its tolerances; do not round them.

### 5.9 Tapers and slopes

- **Conical taper**: change of diameter divided by length, (D − d) / L, with the taper sign: ⌲ 1:20. In ASME the upright stroke of this sign is always on the left; in ISO the sign is turned to match the part.
- **Slope** of a flat: rise divided by length, (H − h) / L, with the slope sign: ⌳ 1:50.

Give the taper with **one** diameter and the length, or with two diameters and the length, but not all four. If the taper has to fit another, give it as basic, with the diameter at a stated place, and control the surface with a profile tolerance or a gauge.

![Figure 5-6. A conical taper called out with the taper sign and its ratio: change of diameter per length along the axis](figures/tapers.png)

### 5.10 Outlines and curves

- An outline made of arcs: radii, with the position of those centres that do not follow from their neighbours.
- A free curve: points at even steps, each located from the datums, in a table if there are many. State whether the curve is smooth through them.
- Complicated outlines cut from a file: "PROFILE PER CAD FILE ‹name, revision›", a profile tolerance, and the few sizes that are inspected.

### 5.11 Bent sheet metal

Give the thickness once, the **inside** bend radius, the angle of each bend, and the flange lengths to the **outside** of the bends. Locate a hole from an edge or a bend on the same flange, not across a bend: each bend adds about ±0.2 to ±0.5 mm. Say with an arrow or a note which side is up if the finish or grain matters. The flat pattern belongs to the CAD program that knows the bend rule; Dimension dimensions the flat it exports, as a drawing of its own.

### 5.12 Centre holes, knurls, flats

- Centre holes: by type and size, such as "ISO 6411-A 4/8.5", and whether they may stay on the part.
- Knurls: type (diamond or straight), pitch, diameter before, least diameter after, and length. Where the knurl must grip a press fit, put the tolerance on the diameter **before** knurling and give a least diameter after it.
- Flats on a round part: the distance from the flat to the far side, or across two flats, and the length.

### 5.13 Gears and splines

The view gives the blank: outside diameter, width, bore, keyway. The teeth go in a **table** beside it: number of teeth, module or diametral pitch, pressure angle, helix angle and hand, profile shift, pitch diameter for reference, accuracy class, and a size that can be measured, such as the span over a number of teeth or the distance over pins. Teeth are not drawn one by one: a thin centre line marks the pitch circle, and a thick solid line (ISO) or a phantom line (usual in America) the outside. Splines have the same kind of table, with the standard and class of fit.

In Dimension: `add_table`.

## 6 Holes

### 6.1 The callout

One note on one leader, in the view that shows the hole as a circle. Write it in the order the hole is made:

1. how many, with X;
2. diameter, with a tolerance if it needs one;
3. depth, or THRU;
4. counterbore, spotface or countersink, on the next line;
5. thread, if there is one, with class and depth;
6. how the pattern is spaced, if a circle locates it.

```
4X ⌀6.6 THRU
⌴ ⌀11 ↧ 6.5
EQ SP ON ⌀70 BC
```

![Figure 6-1. Hole callouts: count, diameter and depth, then the counterbore; a tapped hole by its thread and class](figures/holes.png)

THRU may be left out where the views leave no doubt. "THRU ALL" says that a hole goes through every wall in its way.

### 6.2 Kinds of hole

| Hole | Sign | Write | Watch for |
| --- | --- | --- | --- |
| Through | | ⌀8 THRU | |
| Blind | ↧ | ⌀8 ↧ 20 | the depth is that of the **full diameter**; the drill point goes deeper, about 0.3 × ⌀ for a 118° point |
| Counterbore | ⌴ | ⌴ ⌀15 ↧ 9 | flat bottom; the depth is from the outer surface; give the corner radius where a head or washer could foul it |
| Spotface | ⌴ SF (ASME) | ⌴ SF ⌀15 | only cleans the seat; the diameter is the flat width, without the fillet; depth may be left out, then the least that cleans up; or give the thickness that remains |
| Countersink | ⌵ | ⌵ ⌀12.6 X 90° | the diameter is measured **at the surface**, and on a curved surface where it is smallest; full angle; 82° for inch screws, 90° for metric |
| Counterdrill | | ⌀8 ↧ 30, then ⌀12 ↧ 10 X 118° | a stepped hole with a conical shoulder; the depth is that of the larger full diameter |
| Tapped | | M8 - 6H ↧ 16 | chapter 7 |
| Reamed or located | | ⌀8 H7 THRU | the class or limits say it is a fit; no need to write REAM |

On a round surface or a slope, say where the depth is measured from, or show it in a section.

![Figure 6-2. A countersunk hole and a blind hole cut open: the depth of the blind hole is that of the full diameter, not of the drill point](figures/extra-hole-section.png)

### 6.3 Locating holes

Locate the **centre** of each hole, in two directions, from the datums. Never to the edge of the hole. Dimension a pattern as a pattern: one hole or the pattern's centre from the datums, and the holes to each other.

Holes that match holes in another part want a **position tolerance** with basic dimensions (section 10.8). Plus-minus dimensions give a square zone and say little about how the pattern sits.

Holes that take a dowel or carry a fit are dimensioned on their own, with tighter tolerance than the clearance holes round them.

### 6.4 Holes on a circle

Give the diameter of the **bolt circle** (BC, or PCD in ISO countries), draw it as a centre line, and say how many holes and that they are equally spaced. Give the angle of the first hole from a centre line unless one lies on it. If the spacing is unequal, give each angle from one line, not from hole to hole.

![Figure 6-3. Holes on a circle: the bolt circle drawn as a centre line, and one callout for the whole pattern](figures/bolt-circle.png)

### 6.5 Many holes

With more holes than the view can hold, letter each size (A, B, C) and number the holes (A1, A2), mark an X and Y zero, and list position, size and depth in a table. The table holds the requirement; the view shows only the letters.

In Dimension: `add_hole_callout` reads diameter, depth, counterbore and countersink from the model; `add_hole_table` makes the table.

### 6.6 Everyday hole sizes

For clearance holes, tap drills and counterbores see sections 17.1 to 17.3.
Keep these distances unless the design has been checked: hole centre to edge at least 1.5 × the screw diameter in steel and 2 × in aluminium; blind hole bottom to the far face at least the hole radius.

## 7 Screw threads

### 7.1 How a thread is drawn

A thread is drawn as a symbol. Outside thread from the side: thick lines at the major diameter and where the full thread ends, and lines for the minor diameter that are thin and solid in ISO, dashed in the simplified ASME form. From the end: a thick outer circle, and inside it a thin one about three quarters round (ISO) or a dashed one (ASME). In a tapped hole it is the other way round: the drill diameter is thick, the major diameter thin (ISO) or dashed (ASME). In a section, hatching runs up to the thick line. Where a screw sits in a tapped hole, the screw is drawn over it.

### 7.2 Metric threads

`M8 X 1.25 - 6H ↧ 16` is: M, major diameter, pitch, class, depth of full thread.

- **Pitch**: ISO drawings leave out the coarse pitch (M8 - 6H). On ASME drawings write it always.
- **Class**: a number and a letter. Capital for the hole, small for the screw. **6H** and **6g** are the ordinary pair. 5H/4h is close, 7H/8g is free. 6g leaves room for thin plating; 6e leaves more.
- Left-hand: LH at the end. Right-hand is not written.
- Fine thread: M8 X 1. Name the pitch in every standard.

### 7.3 Inch threads

`1/4-20 UNC - 2B ↧ .50` is: major diameter, threads per inch, series, class, depth.

- **UNC** coarse, **UNF** fine, **UNEF** extra fine, **UN** constant pitch. UNJ is the aircraft form; its outside thread has a controlled root radius.
- **2A** screw and **2B** hole are the ordinary pair. 1 is loose, 3 is close.
- Left-hand: LH at the end, `3/4-16 UNF - 2B - LH`.
- Numbered sizes: `10-32 UNF - 2B`. The diameter of size n is .060 + .013 n inches, so No. 10 is .190.

### 7.4 Pipe threads

NPT is a tapered sealing thread, 60°, 1 in 16 on the diameter: `1/4-18 NPT`. NPTF seals without compound. ISO tapered threads are R outside and Rc inside; Rp is parallel and seals with R. G is parallel and does **not** seal on the thread; it needs a gasket and a flat seat. The number is a nominal pipe size, not a diameter: 1/4 NPT is about 13.7 mm across.

### 7.5 Depth and drill

Give the depth of **full thread**. For a blind hole give the drill depth as well, if the wall below matters: `⌀6.8 ↧ 21, M8 X 1.25 - 6H ↧ 16`. Drill deeper than the full thread: at least 2 to 3 pitches for a bottoming tap, 4 to 5 for a plug tap, more for a taper tap.

Useful thread length for full strength: 1 × diameter in steel, 1.5 × in cast iron, 2 × in aluminium. More is seldom any use.

The tap drill is the shop's choice. Write it only when it has to be controlled. Usual drills are in section 17.1.

A STEP model normally carries no threads: it shows a plain hole of about the drill size. State a thread only when the designer has, and say on the sheet when it is an assumption.

In Dimension: `add_thread_callout`; `handoff_details` brings threads over from Fusion.

## 8 Tolerances

### 8.1 Every dimension has one

No size can be made exactly. Each dimension gets its tolerance from one of these:

- its own: 25 ±0.05, limits, or a fit class;
- the **general tolerance** in the title block or notes;
- a geometric tolerance, when the dimension is basic;
- a statement: reference, MIN, MAX, or a stock size ("3 mm SHEET" takes the mill's tolerance).

Tight tolerances cost money: each step to half the tolerance can double the cost of the feature. Tighten what function needs, and leave the rest to the general tolerance.

![Figure 8-1. Diameters with different tolerances: a fit where a bearing sits, limits where the size matters, the general tolerance elsewhere](figures/tolerances.png)

### 8.2 Ways to write it

| Form | Looks like | Use |
| --- | --- | --- |
| Symmetric | 25 ±0.05 | most sizes |
| Two deviations; unilateral when one is zero | 25 +0.1 / 0 | when the size may vary to one side only; the nominal is not a target unless the drawing says so |
| Limits | 25.05 over 24.95 | when the inspector should not have to add |
| Fit class | ⌀25 H7 | mating diameters and widths; add the limits in brackets for shops without tables |
| One limit | R0.5 MAX, 12 MIN | when only one side matters |

Stacked, the larger limit stands above. In one line the smaller comes first, with a dash: 24.95-25.05. In metric work both deviations have the same number of places, except that a zero is a plain 0 without a sign. In inch work the dimension and its tolerance have the same number of places and a zero has a sign: .500 +.005 / −.000.

Limits are exact. 12.2 means 12.2000, and a reading is never rounded to make a part pass.

### 8.3 General tolerance

A company block by number of places is usual in the USA. It works in inches, where zeros are kept; in metric ASME work zeros at the end are dropped, so a block by **size range** is safer.

ISO drawings often name **ISO 2768-m** (medium) or -f (fine). These are its linear values in millimetres:

| Size | Fine f | Medium m | Coarse c |
| --- | --- | --- | --- |
| 0.5 to 3 | ±0.05 | ±0.1 | ±0.2 |
| over 3 to 6 | ±0.05 | ±0.1 | ±0.3 |
| over 6 to 30 | ±0.1 | ±0.2 | ±0.5 |
| over 30 to 120 | ±0.15 | ±0.3 | ±0.8 |
| over 120 to 400 | ±0.2 | ±0.5 | ±1.2 |
| over 400 to 1000 | ±0.3 | ±0.8 | ±2 |
| over 1000 to 2000 | ±0.5 | ±1.2 | ±3 |

Outside radii and chamfers have wider values, and angles have their own by length of the shorter side: for m, ±1° up to 10 mm, ±0.5° to 50 mm, ±0.33° to 120 mm. Part 2 of that standard, for geometry, has been withdrawn; ISO 22081 with a general profile tolerance takes its place.

ISO 2768-1 is meant for machined sizes and for formed sheet metal. Do not use it for sizes as cast, as welded or as moulded; name the table for that process.

An angle with a plus-minus tolerance allows a wedge that widens with distance. Use angularity or profile where the width has to stay the same.

### 8.4 What processes can hold

Ordinary shop practice on sizes of about 25 mm. It is a guide to what is reasonable, not a promise.

| Process | Usual tolerance, ± mm | ISO grade |
| --- | --- | --- |
| Sand casting | 0.7 to 1 | IT16 to IT17 |
| Die casting | 0.1 to 0.2 | IT11 to IT13 |
| Laser cutting | 0.1 to 0.25 | IT12 to IT14 |
| Plasma cutting | 0.5 to 1 | IT15 to IT17 |
| Bending, per bend | 0.2 to 0.5 | |
| Drilling | 0.1 | IT11 to IT13 |
| Milling | 0.05 to 0.1 | IT10 to IT12 |
| Turning | 0.02 to 0.05 | IT8 to IT10 |
| Reaming | 0.01 | IT6 to IT8 |
| Precision boring | 0.01 to 0.02 | IT6 to IT8 |
| Grinding | 0.005 to 0.01 | IT5 to IT7 |
| Lapping, honing | 0.002 to 0.005 | IT3 to IT5 |

### 8.5 Adding tolerances up

When several dimensions together decide a gap, add them up before the drawing goes out.

- **Worst case**: add the tolerances. Every assembly will fit. For 0.1, 0.05 and 0.2: ±0.35.
- **Root sum square**: the root of the sum of the squares. For the same three: √(0.01 + 0.0025 + 0.04) = ±0.23. Nearly every assembly fits, provided the sizes are independent, centred, and made in numbers.

If the sum is too large, first dimension the critical distance directly, or from a common datum, and only then tighten tolerances.

In Dimension: `tolerance_stack`.

### 8.6 Does a size limit the form?

- **ASME: yes** (Rule #1, the envelope rule). A pin of ⌀20 0 / −0.1 at its largest size must be perfectly straight and round. As it gets smaller it may be out of form by the difference. A gauge of ⌀20 the length of the pin goes over every good pin. It does not hold for stock such as bar and tube, for parts measured free, when a straightness tolerance is put on the axis, or where Ⓘ is given.
- **ISO: no** (independency, ISO 8015). Each cross-section is measured by itself, and a bent pin may pass. Write **Ⓔ** after the size where parts have to fit together: ⌀20 h7 Ⓔ.

Neither rule controls one feature **against another**. Two diameters of a shaft can each be right and not be in line; two faces that look square need a tolerance if it matters. That is the work of chapter 10.

## 9 Fits

### 9.1 Reading a fit

⌀25 H7/g6 is a hole of class H7 and a shaft of class g6, both 25 nominal. The **letter** is where the tolerance lies: capital for holes, small for shafts. The **number** is how wide it is; smaller is tighter. H starts at the nominal and goes up. h starts there and goes down. Shafts a to g lie below the nominal, j and js lie around it, k to zc start at it or above it.

Keep the **hole at H** and choose the shaft, because holes are made with reamers of fixed size and shafts can be turned to any. Keep the shaft at h only when it is bought ground stock that carries several parts.

![Figure 9-1. A fit class on the diameters that mate, with its limits](figures/fits.png)

### 9.2 Choosing a fit

| Fit | Behaves | Example |
| --- | --- | --- |
| H11/c11 | very loose | dirty or hot places, farm machinery |
| H9/d9 | loose, runs fast | large bearings, pulleys that idle |
| H8/f7 | runs with an oil film | plain bearings at moderate speed |
| H7/g6 | slides, without play you can feel | spigots, sliding gears, dowels that lift out |
| H7/h6 | goes together by hand, no play to speak of | locating spigots, change parts |
| H7/k6 | light tap; may have a little play or a little grip | couplings and gears with a key |
| H7/n6 | press by hand press; seldom any play | bushes, tight dowels |
| H7/p6 | press; grips above 3 mm size, but the least grip is close to zero, so it carries no torque by itself | permanent bushes, dowels |
| H7/s6 | press hard or shrink | rings on hubs, parts not taken apart |
| H7/u6 | shrink | torque carried by grip alone; check stresses |

Clearance and grip depend on the size, so look at the numbers: for ⌀25, H7 is +0.021 / 0 and g6 is −0.007 / −0.020. Clearance runs from 0.007 to 0.041 mm.

In Dimension: `lookup_fit(size_mm=25, fit='H7/g6')` gives the limits for every class and the play or grip; `tolerance={'type': 'fit', 'fit': 'H7'}` puts it on the dimension.

### 9.3 Rolling bearings

The ring that **turns against the load** is the one that must grip.

| Case | Shaft | Housing |
| --- | --- | --- |
| Shaft turns, light load | j5, j6 or js5 | H7 |
| Shaft turns, normal load | k5 or k6 | H7 |
| Shaft turns, heavy load or shock | m5, m6, n6 | H7 |
| Housing turns, normal load | g6 or h6 | N7 |
| End that has to float | the ring with the loose fit slides: g6 when the housing turns | H7 when the shaft turns |

The bearing maker's table has the last word. Beside the size, a bearing seat needs roundness and cylindricity of about a third of the size tolerance, square shoulders, and Ra 0.8 or better on small shafts. The fillet must be smaller than the chamfer of the ring.

### 9.4 Inch fits

ANSI B4.1 names the fit by class: **RC1 to RC9** running and sliding, **LC1 to LC11** located with clearance, **LT1 to LT6** transition, **LN1 to LN3** located with grip, **FN1 to FN5** force and shrink. RC4 is an ordinary close-running fit, LN2 an ordinary dowel press, FN2 a medium drive fit in steel. Give the hole and shaft limits on the drawing, not only the class.

In Dimension: `lookup_fit(size_mm=25.4, fit='RC4')`.

## 10 Geometric tolerances

### 10.1 When they are needed

Plus-minus limits a size. It does not say how flat a face is, how square a bore stands, or how far a hole may be from where it should be. Use a geometric tolerance when the general tolerance on form or position is not enough, or when a pattern has to match another part. Do not put one on because the shape looks important.

### 10.2 Reading the frame

The frame reads left to right: **what** is controlled, **how much**, and **from what**.

```
| ⌖ | ⌀0.2 Ⓜ | A | B | C |
```

"The axis of the hole lies within a cylinder of 0.2, when the hole is at its smallest; the cylinder stands exactly where the basic dimensions put it, from the part seated on A, then against B, then against C."

- ⌀ before the value: the zone is a **cylinder**. Without it, the zone is the space between two planes or lines that far apart.
- The value is the **whole width** of the zone, not plus-minus.
- What the frame is attached to matters. On a **surface** or its extension line, or on a leader to it: the surface. Under a size, or in line with its dimension line: the **axis** or middle plane. Circularity and cylindricity always go on the surface, never on the size.

![Figure 10-1. Datum letters on two edges, and a position tolerance under the hole callout it controls](figures/position.png)

### 10.3 The characteristics

| | Name | Controls | Zone | Datum |
| --- | --- | --- | --- | --- |
| ⏤ | Straightness | lines on a surface, or an axis | two lines, or a cylinder ⌀ | none |
| ⏥ | Flatness | a flat face, or a middle plane | two planes | none |
| ○ | Circularity | each cross-section | two circles, by radius | none |
| ⌭ | Cylindricity | a whole cylinder | two cylinders, by radius | none |
| ⟂ | Perpendicularity | face or axis at 90° | two planes, or a cylinder ⌀ | yes |
| ⫽ | Parallelism | face or axis at 0° | two planes, or a cylinder ⌀ | yes |
| ∠ | Angularity | face or axis at another, basic, angle | two planes, or a cylinder ⌀ | yes |
| ⌖ | Position | axis or middle plane of a hole, pin, slot, tab | cylinder ⌀, or two planes | nearly always |
| ⌒ | Profile of a line | each cross-section of an outline | band along the true outline | often |
| ⌓ | Profile of a surface | a whole surface | band along the true surface | often |
| ↗ | Circular runout | each circle, turned on the axis | the reading of an indicator | yes |
| ⌰ | Total runout | the whole surface, turned on the axis | the reading of an indicator | yes |
| ◎ | Concentricity, coaxiality | axis in line with an axis | cylinder ⌀ | yes; **not in ASME since 2018** |
| ⌯ | Symmetry | middle plane on a middle plane | two planes | yes; **not in ASME since 2018** |

Some controls include others. A position tolerance also limits how far the axis leans; perpendicularity of a face also limits how flat it is; total runout also limits roundness and taper. Do not state a tighter control and then a looser one of the same thing.

### 10.4 Datums

A datum is the exact plane, axis or point that a real surface stands for. Choose the surfaces the part **sits on in its assembly**, that are large and firm enough to rest on, and that can be reached.

- **A, primary**: what it seats on first. It touches at three points at least. A plate: its mounting face. A shaft: its bearing seats.
- **B, secondary**: what it is pushed against next; two points on a plane. Or the bore or pilot that centres it.
- **C, tertiary**: what stops the last movement; one point. Or a slot, or a second dowel.

The **order** in the frame changes the part: A then B is not B then A. Leave out a datum that has nothing to do. A hole square through a plate, for a loose bolt, may need A only.

The datum letter stands in a box, joined to a small filled triangle.

- Triangle on the **outline or its extension line**, clear of any dimension line: the datum is that surface. On the outline of a round part this too means its axis (ASME); on an ISO drawing put it in line with the diameter instead.
- Triangle **in line with a dimension line** or on the size itself: the datum is the axis or middle plane of that feature.
- Never on a centre line: it does not say which feature is meant.
- Triangle on a tolerance frame under a hole callout: the axis of the hole, or of the whole pattern.

The letters I, O and Q are not used. A frame that names a datum does not control it: the datum surfaces need tolerances of their own, and B needs one to A, C to A and B. Two bearing seats that carry the shaft together make one datum: `A-B`.

![Figure 10-2. Datum letters on the two locating edges](figures/datums.png)

### 10.5 Datum targets

A rough casting, forging or bent sheet does not sit the same way twice on a whole surface. Give the places where it is held: **points, lines or small areas**, named A1, A2, A3, B1, B2, C1. The sign is a circle divided across: the name below, the size of the area above. Locate each target with dimensions, normally basic ones. A leader that is solid means the near side; dashed, the far side.

![Figure 10-3. Three datum target areas on a face, each with its name and its size; basic dimensions, left out here, say where they lie](figures/extra-targets.png)

In Dimension: `add_datum`, `add_datum_target`, `add_gdt_frame`.

### 10.6 Material condition

A clearance hole that is larger than its smallest size leaves more room for the bolt, so it may be further out of place without harm. The letters say so.

- **No letter**: the tolerance is the same at every size. This is the rule in both standards. Use it for fits, bearings, balance, and anything that has to be centred.
- **Ⓜ, maximum material**: the tolerance holds when there is most metal, smallest hole or largest pin. It **grows** by as much as the feature departs from that size; this is often called the bonus tolerance. Use it for clearance holes and pins; it allows a fixed gauge.
- **Ⓛ, least material**: the same the other way. Use it to protect a wall or an edge distance.

Example: hole ⌀6.6 +0.2 / 0, position ⌀0.3 Ⓜ. At 6.6 the axis may move in ⌀0.3; at 6.7 in ⌀0.4; at 6.8 in ⌀0.5.

The **virtual condition** is the worst boundary, which the mating part has to clear:

- hole with Ⓜ: smallest size − position tolerance, here 6.6 − 0.3 = 6.3;
- pin with Ⓜ: largest size + position tolerance.

With Ⓛ it is the other way: largest hole plus, smallest pin minus the tolerance.

Ⓜ and Ⓛ go only on features that have a size: never on runout, profile, circularity, cylindricity, or the direction of a face.

### 10.7 Form, orientation, runout

- **Flatness** for seating and sealing faces: 0.05 to 0.1 for a bolted joint with a gasket, 0.01 to 0.02 for a metal seal. In ASME a face's flatness has to be tighter than the thickness tolerance, which already limits it. In ISO the size does not limit it, so state it wherever it matters.
- **Circularity, cylindricity** for bearing seats, seals and pistons.
- **Perpendicularity, parallelism, angularity**: they say how it leans, not where it is. Give the position besides.
- **Runout** for whatever turns: the part is turned on its datum axis and an indicator reads the surface. Circular runout is read at one place at a time; total runout while the indicator also moves along. Use it instead of concentricity: it can be measured directly.

A shoulder that locates a bearing gets runout or perpendicularity to the axis of the seat.

![Figure 10-4. Runout of a diameter to the axis of the bearing seat](figures/extra-runout.png)

### 10.8 Position

Use it for every pattern of holes that has to match another part.

1. Choose the datums.
2. Locate the holes with **basic** dimensions, in boxes, from those datums and from each other. The general tolerance does not apply to them.
3. Put the frame under the hole callout, so that it controls all the holes counted in it.

![Figure 10-5. Basic dimensions in boxes locate the holes exactly; the frame under the callout carries the tolerance](figures/basic-dim.png)

How much tolerance? Let H be the smallest hole and F the largest screw.

- **Floating**: the bolt passes through clearance holes in both parts. Each part gets **T = H − F**. M6 in 6.6 holes: 0.6.
- **Fixed**: the screw goes into a thread or a pressed pin in one part. The two parts share the clearance: **T = (H − F) / 2** each when split evenly. M6 in a 6.6 hole and a tapped hole: 0.3 each.

Give a tapped hole a **projected zone** Ⓟ at least as long as the thickest cover, and a pressed pin or a stud one as long as it will stand out. Written: `⌀0.3 Ⓜ Ⓟ 12`, the height after the sign Ⓟ. A screw that leans in the thread is further out where it passes the cover than it is in the thread itself. Without the projected zone the fixed formula is not safe, and the clearance hole has to be larger.

A position tolerance or a datum on a thread means the axis of the pitch diameter, unless MAJOR DIA or MINOR DIA is written.

Where only assembly counts, **⌀0 Ⓜ** with a smaller least hole size is worth considering: it accepts every part that would go together.

What was measured: a hole found at Δx and Δy from its true place uses up a diameter of **2 × √(Δx² + Δy²)**. Out by 0.1 and 0.1 it uses 0.28.

A pattern often has to be close together but may lie further from the edge. A **composite frame** says both: one position sign, two rows. The upper row places the pattern from the datums. The lower, tighter one holds the holes to each other and to the datums it names, in direction only.

### 10.9 Profile

Profile of a surface is the most general control: it can hold form, direction and place at once, for flat, round and free surfaces. The true shape is given with basic dimensions or by the CAD file. The zone is a band along it, half to each side unless told otherwise.

- All around the outline: a small circle at the bend of the leader. All over the part: two circles.
- Not evenly divided: Ⓤ and the part that lies outside the material (ASME), UZ (ISO).
- Between two points: ↔ and their letters.
- Two or more flat faces that have to lie in one plane: one profile tolerance with the count, `2X`. On an ISO drawing write CZ after the value; without it each face stands alone.

"All around" covers the outline seen in that view, not the front and back faces.

### 10.10 Where ASME and ISO differ

| Matter | ASME Y14.5-2018 | ISO 1101 and its family |
| --- | --- | --- |
| Size and form | size limits form | independent, unless Ⓔ |
| Coaxiality ◎, symmetry ⌯ | withdrawn; use position, runout or profile | in use, for the axis or middle plane |
| Several features as one | holes and profiles that name the same datums, in the same order and with the same letters, count as one pattern | independent unless CZ, or SIM, is given |
| Uneven profile: a zone of 0.3, of which 0.2 lies outside the material | 0.3 Ⓤ 0.2: the part outside | 0.3 UZ+0.05: how far the middle of the zone is moved out; minus when it is moved into the material |
| Letters beside the frame | few | many: ACS, LE, intersection and orientation plane signs |

For these last, and for composite frames in ISO, **see your own copy** of ISO 1101, 5458 and 1660. The two systems must not be mixed in one drawing.

### 10.11 Choosing, in one table

| Need | Use |
| --- | --- |
| A face seals or seats | flatness |
| A bore stands square to its face | perpendicularity to the face |
| Holes match a second part | position, Ⓜ for clearance holes |
| A diameter runs true to a bearing seat | runout |
| A step is in line with a bore | position ⌀ to the bore's axis, or runout |
| An outline matches a cover | profile, all around |
| Two pads carry one part | profile with 2X, no datum; in ISO with CZ |
| A slot is central | position to the middle plane |
| A dowel stands straight | perpendicularity or position, with Ⓟ if it stands out |

## 11 Surface texture

### 11.1 The sign

A tick with its point **on the surface**, from outside the material, or on an extension line or a leader.

- **Plain tick**: any process.
- **Tick with a bar** across the top: material has to be removed, so machine it.
- **Tick with a circle**: material must not be removed. Leave it as cast, forged, rolled or moulded.

The value goes under the long line at the top: `Ra 3.2`, in micrometres (`Ra 125` in microinches on inch drawings). A single value is the most allowed. For a lower limit as well, ASME writes a range, Ra 0.8 - 1.6; ISO writes U and L. The process, if it matters, stands above the line. The lay, the direction of the tool marks, stands beside the point: = along, ⟂ across, X crossed, M all ways, C round the centre, R from the centre. ASME: values are always read from the bottom of the sheet, so use a leader on upright faces. ISO: from the bottom or the right.

For plated parts say whether sizes and roughness hold before or after plating.

![Figure 11-1. A surface texture sign standing with its point on the line of the surface, the roughness value under its line](figures/surface-texture.png)

Give one value for most surfaces in a general note, and mark only those that differ. A fillet or chamfer without a mark takes the rougher value of the two surfaces it joins (ASME).

### 11.2 What to ask for

| Ra, µm | Ra, µin | Feels and looks | Made by | Use |
| --- | --- | --- | --- | --- |
| 12.5 | 500 | coarse marks | sawing, rough turning, sand casting | clearance |
| 6.3 | 250 | marks you can feel | ordinary milling and turning | surfaces that touch nothing |
| 3.2 | 125 | marks you can see | good milling and turning | bolted faces, faces for soft gaskets |
| 1.6 | 63 | marks just visible | fine turning, reaming, boring | locating fits, grooves of O-rings that do not move |
| 0.8 | 32 | smooth | grinding, fine boring | bearing seats, sliding fits |
| 0.4 | 16 | nearly bright | fine grinding, honing | shafts under lip seals, surfaces an O-ring slides on |
| 0.2 | 8 | bright | lapping, polishing | precision seals, gauges |

A tight size needs a fine surface: as a rule of thumb, the roughness Rz is less than about half the size tolerance. A lip seal wants a shaft ground without spiral marks, Ra 0.2 to 0.5 unless its maker says otherwise. Write both limits, since too smooth also leaks, and that it is to be plunge ground, no lead.

Ra and Rz are different measures. Rz is commonly 4 to 7 times Ra. Do not change one into the other on a drawing.

In Dimension: `add_surface_finish`.

## 12 Welds

### 12.1 The sign

A level **reference line**, a leader with an **arrow** to the joint, the sign of the weld on the line, and a **tail** if there is something to say about the process.

| Place | Means (AWS, used with ASME) |
| --- | --- |
| sign **below** the line | weld on the side the arrow touches |
| sign **above** the line | weld on the other side |
| both | both sides |
| number **left** of the sign | size: leg of a fillet, depth of preparation; the weld size of a groove in brackets |
| number **right** of the sign | length; with a dash, length and pitch: `50-150` |
| circle at the bend | all around |
| flag at the bend | weld on site |
| mark over the sign | shape of the face: flat, convex, hollow; with a letter for how, G for grinding |

The upright stroke of a fillet, bevel or J sign is **always on the left**, whichever way the joint lies. For a bevel or J, bend the arrow towards the piece to be prepared when that is not obvious; a straight arrow leaves the choice open.

For fillets on both sides write the size on both sides of the line, even when they are equal. A groove sign with no depth or size at its left asks for full penetration, so give the size where less is enough: `10 (12)` left of a V is 10 of preparation and a weld size of 12.

![Figure 12-1. A welding sign: the arrow touches the joint, a fillet on both sides, the size to its left](figures/weld-symbols.png)

### 12.2 AWS and ISO

ISO 2553 is used in two ways. **System A** draws a second, dashed line. Look only at which line carries the sign: solid means the arrow side, dashed the far side. Which of them is drawn on top does not matter. **System B** places the signs as AWS does, but the numbers still follow ISO. ISO also puts a letter before a fillet's size: **z** for the leg, **a** for the throat. a = 0.7 × z, so a "5" without its letter is ambiguous by 40 %. Interrupted welds differ too: AWS writes length and pitch, from centre to centre; ISO writes number × length and, in brackets, the gap. The same figures give different welds. Say on the drawing which standard the signs follow.

### 12.3 Kinds and sizes

| Weld | Use | Give |
| --- | --- | --- |
| Fillet | corners, laps, tees; the cheapest | leg, length and pitch |
| Square groove | sheet up to about 3 mm from one side | root opening |
| V, bevel | plate, full strength | angle, root opening, depth |
| U, J | thick plate; less filler, more machining | angle, opening, radius |
| Plug, slot | laps from one side | diameter or width, depth of fill, pitch |
| Spot, seam | sheet | diameter or strength, pitch, number |

As a rule of thumb a fillet's leg is 0.7 to 1 × the thinner plate. Along the edge of a lapped plate 6 mm or thicker, keep it about 2 mm less than the plate, so that the edge is not melted away. "CJP" in the tail, with no groove sign, asks for full penetration and leaves the shape of the joint to the fabricator's welding procedure.

### 12.4 Drawing a weldment

Show the parts in place, each with an item number, and the sizes **after welding**. Machined faces are dimensioned from datums that exist after welding, with a note "MACHINE AFTER WELDING" where it matters. Name the general tolerance for welded work, for example ISO 13920-B. State stress relief, inspection and who qualifies the procedure in notes. The strength of a weld is a design matter; do not invent a size.

In Dimension: `add_weld_symbol`.

## 13 Assemblies

### 13.1 What goes on it

The parts in place, in as few views as show how they go together, usually with one section. Hidden lines are left out. Dimensions: overall sizes, what connects to the outside (bolt pattern, shaft end, centre height), and what is set at assembly (gaps, torque). Sizes of parts are on their own drawings. Overall sizes are normally reference.

### 13.2 Balloons and parts list

Each different part has an **item number** in a circle, on a leader that ends with an arrow on its edge or a dot on its face. Balloons stand in rows and columns outside the view; leaders do not cross. A part that occurs many times gets one balloon.

The **parts list** gives item, quantity, part number, description and material. Start it where it has room to grow: up from the title block, or down from the top right corner. Numbers in the list and on the view must match, both ways.

![Figure 13-1. An assembly with a balloon on each part, tied to the parts list by item number, with quantities](figures/assemblies.png)

In Dimension: `add_balloon`, `add_parts_list`.

### 13.3 Assembly notes

Torques, thread locking, grease, press direction, order of assembly, tests. A hole drilled at assembly is marked on both drawings.

## 14 Kinds of parts

### 14.1 Plate or block

- Views: the face with the holes, and an edge. A section if depths are not in callouts.
- Datums: the large face, the long edge, the short edge.
- Holes by baseline, ordinate or table from the two edges, or by basic dimensions with position.
- Then sizes, slots, corner radii, overall length, width and thickness.

### 14.2 Shaft

- One view, axis level. Sections for keyways, details for grooves.
- Datum: the axis of the two bearing seats together, A-B.
- Lengths from **one** face, normally the shoulder that locates the shaft. Leave one length out, or give it as reference.
- Diameters across the profile; fits on seats, h6 or so on couplings.
- Runout of couplings, gears and seals to A-B; runout of the shoulders.
- Chamfers, undercuts, centres, threads with their run-out, keyways, surface texture on seats and seals.

### 14.3 Flange, disc, hub

- Section through the axis, and a face view if there is a pattern.
- Datums: the mating face A, the pilot diameter or bore B.
- Bolt circle basic, holes with position to A and B, and a third datum only if the angle matters.
- Bore and pilot with fits, faces with flatness and runout.

### 14.4 Laser-cut or stamped sheet

- One view, thickness in the material note, state which side is up if it matters.
- Overall size, holes, and the few sizes that are inspected; the rest by file and a profile tolerance.
- Burr side and largest burr. Grain direction for bends, springs and magnetic sheet.

### 14.5 Bent sheet metal

- The views that show each bend as a line and each flange in true shape. Section 5.11.
- Datums on the largest flat, held as it is mounted. In ASME sizes apply to the part unclamped. If it is to be measured clamped, say so in a note with the clamping force, and mark with Ⓕ what still applies unclamped.

### 14.6 Casting, forging, moulding

- Datum targets on raw surfaces for the first operation; machined datums from there on.
- One dimension links raw to machined surfaces in each direction, not more.
- Draft, unspecified radii, wall thickness, parting line, gates and marks in notes.
- Tolerances of the process, for example ISO 8062-3, for raw surfaces.

### 14.7 Spring

View of the free spring, and a table: wire, mean or outside diameter, coils in all and active, hand, ends, free length, loads at stated lengths, material, treatment. Loads and free length are not both toleranced tightly; one of them has to give.

### 14.8 Rotor and stator laminations

- One face view, one detail of a slot or tooth, thickness and grade of the sheet.
- One slot dimensioned, the count, and the angle between slots as basic.
- Bore and outside diameter with limits, runout or position of the slots to the bore.
- Coating, burr limit, direction of rolling if it matters; for a stack, its length under a stated pressure.

## 15 Checking

### 15.1 Before it goes out

1. Read each feature of the model and find its size and position on the sheet.
2. Look for what can be worked out two ways. Take one out, or make it reference.
3. Look at each fit from the other part's side.
4. Add up the dimensions that decide each gap.
5. Read each geometric tolerance aloud as a sentence. If it makes no sense, it is wrong.
6. Look at each datum: does the part really rest there?
7. Ask how each tight tolerance will be measured.
8. Look for anything assumed: threads, materials, fits, finishes. Mark it or ask.
9. Compare the notes with the views, and the parts list with the balloons.
10. Look at the sheet from arm's length. Crowded places need a detail or another view.

### 15.2 Usual mistakes

| Mistake | Better |
| --- | --- |
| dimensions from the edge that is handiest | from the surface that locates the part |
| a closed chain with every link toleranced | leave one out, or make it reference |
| hole located to its edge | to its centre |
| radius on a full circle, diameter on a small arc | ⌀ for more than half a turn, R for half or less |
| keyway depth from the missing top of the shaft | from the far side |
| depth to the drill point | depth of the full diameter |
| thread taken from the hole size in the model | ask; or state it as an assumption |
| position tolerance with plus-minus dimensions | basic dimensions |
| flatness larger than the size tolerance | smaller, or none |
| concentricity on an ASME 2018 drawing | runout or position |
| datum triangle in line with the size when the face is meant | move it clear of the dimension line |
| "TYP", "ALL HOLES" | a count |
| a tolerance tighter than the process holds | ask what function needs |
| a fit class with no numbers, for a shop without tables | class and limits |

### 15.3 When something is not known

Ask. If there is nobody to ask, put it on the sheet as an assumption, in a note that can be found: "MATERIAL ASSUMED: CONFIRM BEFORE RELEASE". Never state a standard, a material grade, a thread or a fit that nobody has confirmed as if it were known.

## 16 Signs and abbreviations

### 16.1 Signs

| Sign | Meaning | Section |
| --- | --- | --- |
| ⌀, S⌀ | diameter, of a sphere | 5.1, 5.3 |
| R, CR, SR | radius, controlled, of a sphere | 5.2, 5.3 |
| □ | square | 5.3 |
| ⌒ | arc length | 5.3 |
| ⌴, ⌴ SF | counterbore, spotface | 6.2 |
| ⌵ | countersink | 6.2 |
| ↧ | depth | 6.2 |
| ⌲, ⌳ | conical taper, slope | 5.9 |
| 4X | four places | 4.8 |
| ( ) | reference | 4.6 |
| value in a box | basic | 10.8 |
| ↔ | between two points | 10.9 |
| Ⓜ, Ⓛ | at maximum, least material | 10.6 |
| Ⓟ | projected zone | 10.8 |
| Ⓕ | free state | 14.5 |
| Ⓣ | tangent plane: the plane that touches the high points | 10.7 |
| Ⓤ | uneven profile zone | 10.9 |
| Ⓔ | envelope rule holds (ISO) | 8.6 |
| Ⓘ | envelope rule does not hold (ASME) | 8.6 |
| ST | statistical tolerance | 8.5 |
| CF | interrupted feature treated as one | |

### 16.2 Abbreviations

| | | | |
| --- | --- | --- | --- |
| BC, PCD | bolt circle, pitch circle diameter | MIN, MAX | least, greatest |
| CBORE, CSK | counterbore, countersink (signs are better) | NTS | not to scale |
| CL | centre line | REF | reference (brackets are better) |
| DIA | diameter (⌀ is better) | REQD | required |
| DWG | drawing | SF | spotface |
| EQL SP, EQ SP | equally spaced | STD | standard |
| FAO | finish all over | THD | thread |
| HRC, HV, HB | hardness, by three methods | THRU | through |
| LH, RH | left hand, right hand | UOS | unless otherwise specified |
| MATL | material | WT | weight |

## 17 Tables

Common values for everyday work. Where a part depends on one, compare it with the standard or the maker's table.

### 17.1 Tap drills, metric coarse

| Thread | Pitch | Drill | Thread | Pitch | Drill |
| --- | --- | --- | --- | --- | --- |
| M2 | 0.4 | 1.6 | M12 | 1.75 | 10.2 |
| M2.5 | 0.45 | 2.05 | M14 | 2 | 12.0 |
| M3 | 0.5 | 2.5 | M16 | 2 | 14.0 |
| M4 | 0.7 | 3.3 | M18 | 2.5 | 15.5 |
| M5 | 0.8 | 4.2 | M20 | 2.5 | 17.5 |
| M6 | 1 | 5.0 | M22 | 2.5 | 19.5 |
| M8 | 1.25 | 6.8 | M24 | 3 | 21.0 |
| M10 | 1.5 | 8.5 | M30 | 3.5 | 26.5 |

For any metric thread: drill = major diameter − pitch. Forming taps need a larger hole, about diameter − pitch / 2.

Inch: 4-40 .089 (No. 43), 6-32 .1065 (No. 36), 8-32 .136 (No. 29), 10-24 .1495 (No. 25), 10-32 .159 (No. 21), 1/4-20 .201 (No. 7), 1/4-28 .213 (No. 3), 5/16-18 .257 (F), 3/8-16 .3125 (5/16), 1/2-13 .4219 (27/64), 5/8-11 .5312 (17/32), 3/4-10 .6562 (21/32), 1-8 .875 (7/8).

### 17.2 Clearance holes, metric

| Screw | Close | Medium | Free | Screw | Close | Medium | Free |
| --- | --- | --- | --- | --- | --- | --- | --- |
| M3 | 3.2 | 3.4 | 3.6 | M10 | 10.5 | 11 | 12 |
| M4 | 4.3 | 4.5 | 4.8 | M12 | 13 | 13.5 | 14.5 |
| M5 | 5.3 | 5.5 | 5.8 | M16 | 17 | 17.5 | 18.5 |
| M6 | 6.4 | 6.6 | 7 | M20 | 21 | 22 | 24 |
| M8 | 8.4 | 9 | 10 | M24 | 25 | 26 | 28 |

Medium is the ordinary choice.

### 17.3 Counterbores for socket head cap screws, metric

| Screw | Head ⌀ × height | Counterbore ⌀ | Depth, head flush or just below |
| --- | --- | --- | --- |
| M3 | 5.5 × 3 | 6 to 6.5 | 3.4 |
| M4 | 7 × 4 | 8 | 4.6 |
| M5 | 8.5 × 5 | 10 | 5.7 |
| M6 | 10 × 6 | 11 | 6.8 |
| M8 | 13 × 8 | 15 | 9 |
| M10 | 16 × 10 | 18 | 11 |
| M12 | 18 × 12 | 20 | 13 |
| M16 | 24 × 16 | 26 | 17.5 |
| M20 | 30 × 20 | 33 | 21.5 |

### 17.4 Standard tolerances, µm

| Size, mm | IT5 | IT6 | IT7 | IT8 | IT9 | IT10 | IT11 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| over 3 to 6 | 5 | 8 | 12 | 18 | 30 | 48 | 75 |
| over 6 to 10 | 6 | 9 | 15 | 22 | 36 | 58 | 90 |
| over 10 to 18 | 8 | 11 | 18 | 27 | 43 | 70 | 110 |
| over 18 to 30 | 9 | 13 | 21 | 33 | 52 | 84 | 130 |
| over 30 to 50 | 11 | 16 | 25 | 39 | 62 | 100 | 160 |
| over 50 to 80 | 13 | 19 | 30 | 46 | 74 | 120 | 190 |
| over 80 to 120 | 15 | 22 | 35 | 54 | 87 | 140 | 220 |
| over 120 to 180 | 18 | 25 | 40 | 63 | 100 | 160 | 250 |

`lookup_fit` gives every class exactly.

### 17.5 Inch and millimetre

1 in = 25.4 mm exactly. To change a tolerance, multiply by 25.4 and round **inward**, so that nothing that was bad becomes good. .001 in = 0.0254 mm; 0.01 mm = .00039 in; 0.1 mm = .0039 in.

### 17.6 Parallel keys, metric

Depth t₁ is in the shaft, t₂ in the hub; h is the height of the key.

| Shaft ⌀ | Key b × h | t₁ | t₂ |
| --- | --- | --- | --- |
| over 6 to 8 | 2 × 2 | 1.2 | 1.0 |
| over 8 to 10 | 3 × 3 | 1.8 | 1.4 |
| over 10 to 12 | 4 × 4 | 2.5 | 1.8 |
| over 12 to 17 | 5 × 5 | 3.0 | 2.3 |
| over 17 to 22 | 6 × 6 | 3.5 | 2.8 |
| over 22 to 30 | 8 × 7 | 4.0 | 3.3 |
| over 30 to 38 | 10 × 8 | 5.0 | 3.3 |
| over 38 to 44 | 12 × 8 | 5.0 | 3.3 |
| over 44 to 50 | 14 × 9 | 5.5 | 3.8 |
| over 50 to 58 | 16 × 10 | 6.0 | 4.3 |
| over 58 to 65 | 18 × 11 | 7.0 | 4.4 |
| over 65 to 75 | 20 × 12 | 7.5 | 4.9 |
| over 75 to 85 | 22 × 14 | 9.0 | 5.4 |

Tolerance on t₁ and t₂: +0.1 / 0 up to 6 × 6, +0.2 / 0 above. Width of the keyway: N9 in the shaft and JS9 in the hub for an ordinary key, P9 in both for a tight one.
