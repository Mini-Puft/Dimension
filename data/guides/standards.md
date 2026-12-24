# Standards quick reference

This page is the short version. Dimension's manual, with its figures, and any standards the
person has added are in the library: `search_standards`, `read_standard`, `show_standard_page`
(Help > Standards library in the window). Where they differ, a standard the person added wins.

A working summary of drafting practice under ASME Y14.5 (United States) and the ISO
family (ISO 129, ISO 1101, ISO 286 and others), in plain words, with the Dimension tool
for each item. It is a reference, not the standards themselves: for a contract drawing,
the cited edition of the standard governs. Where the two families differ, both are given.

## Which standard

| | ASME | ISO |
| --- | --- | --- |
| Dimensioning and tolerancing | Y14.5 (2018; 2009 and 1994 still cited) | ISO 129-1, ISO 1101, ISO 8015 |
| Drawing practice, lines, views | Y14.100, Y14.2, Y14.3 | ISO 128, ISO 5455 (scales), ISO 7200 (title block) |
| Fits | B4.2 (metric), B4.1 (inch) | ISO 286 |
| General tolerances | company note in the title block | ISO 2768 (still widely cited), ISO 22081 |
| Surface texture | Y14.36, B46.1 | ISO 21920 (replaces ISO 1302) |
| Threads | B1.1 (inch), B1.13M (metric) | ISO 965, ISO 6410 |

`new_drawing(standard='ASME' | 'ISO')` sets the look. US work, and US defence work in
particular, is ASME Y14.5 with third-angle projection. State the standard and edition in
the notes, for example "INTERPRET DRAWING PER ASME Y14.5-2018".

## How the two look different

| | ASME | ISO |
| --- | --- | --- |
| Dimension text | horizontal, in a break in the line | above the line, turned with it |
| Projection | third angle | first angle |
| Decimal marker | point | comma (point also accepted) |
| Leading zero (mm) | 0.5 | 0,5 |
| Trailing zeros (mm) | none: 12, 12.5 | none |
| Inch values | no leading zero, same decimals as tolerance: .500 | not used |
| Default rule for size and form | envelope (Rule #1): size limits also limit form | independency (ISO 8015), unless Ⓔ is given |
| Radius | R, CR (controlled), SR (spherical) | R, SR |
| Repeats | 4X | 4x |

## Lines

| Line | Use | Width |
| --- | --- | --- |
| Visible | edges you can see | thick (0.5 to 0.7 mm) |
| Hidden | edges behind material | thin, short dashes |
| Centre | axes, centre marks, bolt circles | thin, long dash, short dash |
| Dimension, extension, leader | annotation | thin, solid |
| Phantom | adjacent parts, alternate positions | thin, long dash, two short dashes |
| Cutting plane | where a section is cut | thick, with arrows and letters |
| Section lining (hatch) | cut material | thin, 45°, evenly spaced |

Thin is about half of thick. Text height is 3 mm minimum for dimensions and notes
(3.5 mm is common on ISO sheets), larger for titles and view labels.

## Symbols

| Symbol | Meaning | Tool |
| --- | --- | --- |
| ⌀ | diameter | `add_diameter_dimension` |
| S⌀ | spherical diameter | `add_diameter_dimension(spherical=true)` |
| R | radius | `add_radius_dimension` |
| CR | controlled radius (ASME): a fair curve, no flats or reversals | `kind='CR'` |
| SR | spherical radius | `kind='SR'` |
| □ | square | `add_linear_dimension(square=true)` |
| ⌒ | arc length: over the value in ASME Y14.5 (para. 6.3.9), before it in ISO 129-1; the program follows the drawing's standard, or `symbol='over' | 'before'` | `add_arc_length_dimension` |
| ↔ | between: the tolerance applies between two labelled points | `add_gdt_frame(between=['C', 'D'])` |
| → | from-to: a tolerance that changes from one point to another | `add_gdt_frame(between=[...], from_to=true)` |
| thick chain line beside a surface | a limited length or area the note or tolerance applies to | `add_chain_line` |
| boxed letter hanging from a frame | the toleranced feature is also a datum | `add_gdt_frame(datum='D')` |
| ( ) | reference: for information, not inspected | `tolerance={'type': 'reference'}` |
| boxed value | basic (theoretically exact); its tolerance is in a feature control frame | `tolerance={'type': 'basic'}` |
| 4X | number of places | `count=4` |
| ⌴ | counterbore | read from the model in `add_hole_callout` |
| ⌴SF | spotface | `add_hole_callout(spotface=true)` |
| ⌵ | countersink | read from the model |
| ↧ | depth | read from the model |
| THRU | through hole | read from the model |
| ⌲ | conical taper, as a ratio of diameter change to length | `add_taper_callout` |
| ⌳ | slope of a flat, as a ratio of rise to length | `add_taper_callout(kind='slope')` |
| small circle on the dimension line | dimension origin: measured from this feature | `add_linear_dimension(origin=true)` |
| circle at the bend of a leader | all around the outline | `all_around=true` |
| two circles at the bend of a leader | all over the part | `add_gdt_frame(all_over=true)` |
| heavy line under a value | not to scale | `not_to_scale=true` |
| value [value] | dual dimension: the other unit in square brackets | `dual=true`, or `set_standard(settings={dual: true})` |
| 1 1/4 | common fractions on an inch drawing | `set_standard(settings={fraction: 16})` |
| 30°15′ | degrees and minutes | `set_standard(settings={angle_format: 'dms'})` |
| R with no value | a full radius (slot end): indicated, not dimensioned | `add_radius_dimension(full_radius=true)` |
| 5X 18 (=90) | equal spaces: count, pitch, total | `add_linear_dimension(spaces=5)` |
| X, Y, Z arrows at a point | the datum reference frame's axes in this view | `add_axis_symbol` |
| open arrowhead with a value | a level (ISO) | `add_level` |
| Ⓟ and a chain line | projected tolerance zone and its height | `add_projected_zone` |
| numbered points with a table | an irregular outline given by coordinates | `add_outline_table` |
| jogged radius leader | foreshortened radius: the true centre is off the sheet | `add_radius_dimension(foreshortened=true)` |
| MIN, MAX | one-sided limit | `tolerance={'type': 'min' | 'max'}` |

## Tolerances on a dimension

| Form | Looks like | `tolerance=` |
| --- | --- | --- |
| Symmetric | 25 ±0.05 | `{type: 'symmetric', value: 0.05}` |
| Deviation | 25 +0.1 / 0 | `{type: 'deviation', upper: 0.1, lower: 0}` |
| Limits | 25.05 over 24.95 | `{type: 'limits', high: 25.05, low: 24.95}` |
| Fit | ⌀25 H7 | `{type: 'fit', fit: 'H7'}` with `show: 'symbol' | 'deviation' | 'limits'` |
| Basic | boxed 25 | `{type: 'basic'}` |
| Reference | (25) | `{type: 'reference'}` |

Angles take the same forms (plus/minus, upper and lower, limits, basic, reference).
A dimension with none of these takes the general tolerance from the title block.
A typical metric general tolerance block (medium class, close to ISO 2768-m):

| Size, mm | Tolerance |
| --- | --- |
| 0.5 to 6 | ±0.1 |
| over 6 to 30 | ±0.2 |
| over 30 to 120 | ±0.3 |
| over 120 to 400 | ±0.5 |
| over 400 to 1000 | ±0.8 |
| angles | ±0.5° (short sides: ±1°) |

## Fits

A fit is a hole class and a shaft class. Capital letters are holes, small letters are
shafts; the number is the tolerance grade (smaller is tighter). The hole-basis system
keeps the hole at H and changes the shaft. `lookup_fit(size_mm, fit)` gives the exact
deviations for every class of ISO 286-1 (grades 1 to 18; letters a to zc and
A to ZC), for sizes up to 3 150 mm.

| Hole / shaft | Kind | Typical use |
| --- | --- | --- |
| H11 / c11 | loose running | wide clearance, dirty conditions, easy assembly |
| H9 / d9 | free running | large temperature swings, high speed, heavy journals |
| H8 / f7 | close running | accurate running at moderate speed |
| H7 / g6 | sliding | parts that locate and slide or turn slowly |
| H7 / h6 | locational clearance | snug, still assembled by hand |
| H7 / k6 | locational transition | accurate location, light tap to assemble |
| H7 / n6 | locational transition | tighter location, pressed lightly |
| H7 / p6 | locational interference | located and held, pressed |
| H7 / s6 | medium drive | permanent, pressed or shrunk |

**Inch fits (ANSI B4.1).** American inch drawings name the fit by class instead:

| Class | Kind | Use |
| --- | --- | --- |
| RC1 to RC9 | running and sliding clearance | RC1 close sliding, RC4 close running on accurate machinery, RC7 free running, RC9 loose running |
| LC1 to LC11 | locational clearance | parts that stay still but come apart freely; LC1 snug to LC11 very loose |
| LT1 to LT6 | locational transition | accurate location; may be slight clearance or slight interference |
| LN1 to LN3 | locational interference | accurate location with rigidity; not meant to carry load by tightness |
| FN1 to FN5 | force and shrink | FN1 light drive, FN2 medium drive (steel), FN3 heavy drive, FN4 and FN5 shrink fits |

`lookup_fit(size_mm, fit='RC4')` gives the hole and shaft limits in inches and millimetres
from Tables 3 to 9 (sizes up to 19.69 in). On a dimension: `tolerance={type: 'fit', fit:
'RC4 hole'}` or `'RC4 shaft'`. 

Rolling bearings: follow the bearing maker's table. As a start, a rotating shaft under
normal load is k5 or k6 (m5/m6 for heavier load) and a stationary housing is H7.

## Hole callouts

One note on one leader, on the view that shows the hole as a circle, in the order the
hole is made:

```
4X ⌀6.6 THRU              count, size, depth
⌴ ⌀11 ↧ 6.5               counterbore, or ⌵ ⌀12.4 X 90° for a countersink
EQ SP ON ⌀70 BC           pattern
```

Threads: `M6x1 - 6H ↧ 12` (ISO metric: size x pitch, class, depth); coarse pitch may be
left out on ISO drawings (M6 - 6H). Inch: `1/4-20 UNC - 2B`. Add the tap drill only when
it must be controlled. `add_thread_callout`.

Chamfers: `2 X 45°` (ASME) or `2 x 45°` (ISO); other angles as a length and an angle, each its own dimension.
`add_chamfer_callout`.

## Geometric tolerances

A feature control frame reads left to right: **symbol | tolerance (⌀ if the zone is
round) and modifiers | primary datum | secondary | tertiary**. `add_gdt_frame`.

| Group | Characteristic | Symbol | Datum? | Typical use |
| --- | --- | --- | --- | --- |
| Form | straightness | ⏤ | no | an axis or a line on a surface |
| Form | flatness | ⏥ | no | seating and sealing faces |
| Form | circularity | ○ | no | round cross-sections |
| Form | cylindricity | ⌭ | no | bearing journals and bores |
| Orientation | perpendicularity | ⟂ | yes | a face or axis square to a datum |
| Orientation | parallelism | ⫽ | yes | opposite faces |
| Orientation | angularity | ∠ | yes | inclined faces (with a basic angle) |
| Location | position | ⌖ | yes | holes, pins, slots, patterns (with basic dimensions) |
| Location | concentricity | ◎ | yes | removed from ASME 2018: use position or runout; still in ISO as coaxiality |
| Location | symmetry | ⌯ | yes | removed from ASME 2018: use position; still in ISO |
| Runout | circular runout | ↗ | yes | each cross-section of a rotating part |
| Runout | total runout | ⌰ | yes | the whole surface of a rotating part |
| Profile | profile of a line | ⌒ | usually | cross-sections of a contour |
| Profile | profile of a surface | ⌓ | usually | free-form and all-around outlines |

Modifiers after the tolerance or a datum letter:

| Mark | Meaning |
| --- | --- |
| Ⓜ | maximum material condition: bonus tolerance as the feature leaves its tightest size (clearance fits) |
| Ⓛ | least material condition (wall thickness, edge distance) |
| Ⓟ | projected tolerance zone (threaded and press-fit holes), with the height |
| Ⓕ | free state (flexible parts) |
| Ⓣ | tangent plane |
| Ⓤ | unequally disposed profile |
| Ⓔ | envelope requirement (ISO) |
| Ⓘ | independency (ASME) |
| ⟨ST⟩ | statistical tolerance (`ST`); the drawing also needs the note the standard gives for it |
| ⟨CF⟩ | continuous feature (`CF`) |
| ▷ | translation, after a datum letter: `datums=['A', 'B(TRANSLATION)']` |
| △ | dynamic profile (`DYNAMIC`) |

ISO 1101 adds letters and indicators that ASME does not use. Inside the frame, after the
value (`modifiers`): `CZ` common zone for several features, `UZ+0.05` unequally disposed
zone, `LD` / `MD` / `PD` minor, major or pitch diameter of a thread or gear, `A` (drawn Ⓐ)
median feature. Beside the frame (`note`): `LE` line element, `NC` not convex, `ACS` any
cross-section. Above it (`above`): the number of features, `6x`. Against its right end
(`indicators`): the intersection plane (box pointed at the left), orientation plane
(pointed at both ends), direction feature (arrow) and collection plane (circle), each
holding parallel, perpendicular, angular or symmetry and a datum letter.

No modifier means regardless of feature size. Position needs **basic** dimensions to
locate the true position from the datums. A **composite frame** (two or three rows sharing one
symbol: `lower={...}`, with `more` inside it for a third) lets a pattern float as a group within the upper tolerance while
the holes hold the tighter lower tolerance to each other.

## Datums

- A datum feature is marked with its letter in a box on a filled triangle:
  `add_datum`. On an edge or its extension line it means that surface; in line with a
  size dimension it means the axis or centre plane of that size (`on=<dimension id>`).
- Letters are used once each; I, O and Q are not used.
- Order in a frame is order of contact: primary takes three points of contact, secondary
  two, tertiary one.
- Datum targets (points, lines or small areas on rough surfaces) are a circle divided in
  two, the label such as A1 in the lower half and the area size in the upper half:
  `add_datum_target`, with `form='point' | 'line' | 'area'` and `movable=true` for a
  movable target.

## Surface texture

The symbol is a tick with its point on the surface (or on an extension line or leader).
A bar across the top means material removal is required, a circle in the vee means it is
not allowed, a plain tick allows either. The value is roughness Ra in micrometres unless
another parameter is written. `add_surface_finish`.

The full symbol (ASME Y14.36-2018, Figure 4-2) has a line running right from the top of
the long leg. Under the line go the requirement rows, each written `transmission band /
parameter and limit / evaluation length / calculation type` with only the parts needed:
`Ra 3.2`, `0.8 / Ra 3.2`, `0.0025 - 0.8 / Rz 5` (`requirements=[...]`, or `ra` with `band`).
Above the line goes the processing note: TURN, GRIND, CHROME PL (`process`). Beside the
point, under the rows, sits the lay symbol (`lay`): = parallel, ⟂ perpendicular, X crossed,
M multidirectional, C circular, R radial, P particulate. A circle where the leg meets the
line means all around the outline, two circles all over the part. A symbol that carries
values always reads from the bottom of the sheet, so on a vertical or downward surface it
goes on a leader; the bare tick may stand at any angle. Successive operations on one surface
(MILL, then GRIND, then LAP) share one leader: `operations=['MILL', 'GRIND'], process='LAP'`.
A symbol can follow a line of a hole callout: `add_hole_callout(finish={'1': '1.6'})`. For a general note ("UOS ALL
SURFACES" followed by the symbol) stand the symbol free with `x`, `y`; a `label` letter over
a bare symbol refers to a note that gives its values.

| Ra, µm | Typical process | Use |
| --- | --- | --- |
| 12.5 | rough turning, sawing | clearance surfaces |
| 6.3 | milling, turning | general machined surfaces |
| 3.2 | good milling, turning | mating faces without movement |
| 1.6 | fine turning, boring, reaming | located fits, seal faces for gaskets |
| 0.8 | grinding, fine boring | bearing seats, sliding fits |
| 0.4 | fine grinding, honing | seal running surfaces, journals |
| 0.2 and finer | lapping, polishing | precision sealing and gauging |

## Views

- Scales: 1:1, 1:2, 1:5, 1:10, 1:20, 1:50 and 2:1, 5:1, 10:1, 20:1. A view at a
  different scale from the title block carries its own scale under its label.
- Sections are labelled SECTION A-A, details DETAIL A with their scale, auxiliary views
  VIEW A. Letters I, O and Q are skipped.
- Hatch at 45°, evenly spaced; adjacent parts in an assembly section hatch in opposite
  directions. Shafts, fasteners, ribs and spokes cut lengthwise are not hatched.
- Hidden lines are left out wherever they do not add information.
- **Full section:** the whole part cut on a plane: `add_section_view`.
- **Offset section:** the cutting plane steps sideways to pass through features that are
  not in line: give several features in `through`.
- **Aligned section:** the cutting line bends to pass through an off-centre feature and that
  part is swung into line, so the feature shows at its true distance: `aligned_through`.
- **Auxiliary section:** a cut along a sloping line, viewed square to it:
  `add_section_view(cut='inclined', angle=...)`.
- **Removed section:** only the cut face, placed clear of the view: `kind='removed'`.
- **Revolved section:** only the cut face, drawn thin on the view where it is cut:
  `kind='revolved'`.
- **Half view of a symmetrical part:** `set_view(half=...)`; the centre line gets its
  symmetry marks. `add_symmetry_marks` puts them on any view.
- **Half section** (symmetrical parts): one half cut open, the other half an outside
  view, a centreline between them: `add_section_view(half=...)`.
- **Broken-out section:** a window cut into a view down to a depth, for one internal
  feature: `add_broken_out_section`.
- **Broken view:** a long uniform stretch left out between break lines so the ends can be
  drawn larger; dimensions across the break give the true length: `break_view`.

## Welding symbols

ASME drawings use the AWS A2.4 welding symbol; ISO 2553 is close but not identical (it
adds a dashed identification line for the other side). `add_weld_symbol` draws the AWS
layout:

- The **arrow** touches the joint. The **reference line** is horizontal.
- The weld symbol **below** the line means the weld is on the arrow side; **above** means
  the other side; both means both sides.
- **Size** (fillet leg, depth of preparation) is left of the symbol; **length**, or
  length-pitch for an intermittent weld (`50-150`), is right of it.
- A **circle at the bend** means weld all around; a **flag** means a field (site) weld.
- The **tail** carries the process or a specification reference, and is left off when
  there is nothing to say.

| Weld | `weld=` |
| --- | --- |
| Fillet | `fillet` |
| Edge | `edge` |
| Square groove | `square` |
| V groove | `v` |
| Bevel groove | `bevel` |
| U groove | `u` |
| J groove | `j` |
| Flare V, flare bevel | `flare_v`, `flare_bevel` |
| Plug or slot | `plug` |
| Spot, seam | `spot`, `seam` |
| Back or backing | `backing` |
| Surfacing | `surfacing` |
| Stud | `stud` |
| Edge | `edge` |
| Scarf (brazed joints) | `scarf` |

Groove angle and root opening: `groove_angle='60°'`, `root_opening='3'`. A nondestructive
examination symbol is `weld='examine'` with `method='RT'` (VT, PT, MT, RT, UT ...).

Supplementary symbols (AWS A2.4 Figure 4.2): `supplementary=['melt_through' |
'consumable_insert' | 'backing_bar' | 'spacer']`, `all_around`, `field`, `contour` and
`finish_method`.

The finished shape of the weld face is `contour='flush' | 'convex' | 'concave'`. On a
drawing set to ISO, a weld on one side also gets the dashed identification line of
ISO 2553 on the opposite side of the reference line.

## Assemblies and parts lists

- Each part in an assembly view carries a **balloon**: a circle with its item number on
  a leader, arrow on an edge or dot on a surface: `add_balloon`. Balloons sit outside the
  outline, in rows or columns where possible, and their leaders do not cross.
- The **parts list** stands on the title block: item, part number, description,
  quantity, material: `add_parts_list`. Item numbers match the balloons.
- Assembly drawings give overall and interface dimensions only, as reference.

## Title block and notes

A released drawing carries: company, title, drawing number, revision, sheet number,
scale, units, projection symbol, material, finish, general tolerances, drawn / checked /
approved names and dates. General notes usually cover: the standard the drawing is read
to, units, edge break ("BREAK SHARP EDGES 0.2 MAX"), unspecified radii, surface finish
unless noted, material specification, finish or coating specification, marking, and
inspection requirements. `set_title_block`, `set_general_notes`, `add_revision`.
