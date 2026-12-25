# The .dsd drawing file (format 2)

A `.dsd` file is plain YAML text. You can read it, compare two versions of it, and
keep it in git. It stores **what the drawing is**, not pictures: which views
exist, where they sit, and which features each dimension is attached to. The
lines on the sheet are rebuilt from the STEP file every time the drawing is
opened, so a revised part updates the drawing.

Lengths are millimetres. Sheet positions are measured from the lower-left corner
of the sheet, x to the right, y up.

```yaml
dimension: 2                    # format number
style:                          # drafting standard and sizes on paper
  standard: ASME                # ASME or ISO
  units: mm                     # mm or inch (what is printed; the model is always mm)
  text_h: 3.0                   # text height
  arrow_len: 3.0
  arrow_w: 1.0
  ext_gap: 1.5                  # gap between feature and extension line
  ext_over: 2.5                 # extension line past the dimension line
  first_offset: 10.0            # outline to first dimension line
  stack_gap: 7.0                # between stacked dimension lines
  thick: 0.6                    # visible line weight
  thin: 0.3                     # all other lines
  text_mode: inline             # inline (ASME) or above (ISO)
  decimal_marker: '.'
projection: third_angle         # or first_angle
orientation: {front: -Y, up: +Z}   # where the viewer stands for the front view
model:
  path: ../models/shaft.step    # relative to this file when on the same drive
  digest: 3f9a...               # fingerprint of the STEP file when last saved
title_block:
  values: {title: PUMP SHAFT, drawing_no: PMP-1021, material: 4140 STEEL}
  revisions:
    - {rev: A, description: FIRST ISSUE, date: '2026-12-12', by: AB}
  template: {...}               # the title block layout, kept with the drawing
sheets:
  - id: S1
    size: {standard: ISO, size: A3, orientation: landscape}
    views:
      - {id: V1, kind: standard, direction: front, center: [118.0, 111.0], scale: 1.0}
      - id: V3                  # a section view
        kind: section
        parent: V1
        label: A
        eye: [1.0, 0.0, 0.0]    # camera: direction from the part to the viewer
        up: [0.0, 0.0, 1.0]
        cut: {point: [70, 0, 0], normal: [1, 0, 0]}
        center: [260.0, 111.0]
        scale: 1.0
      - id: V4                  # a detail view
        kind: detail
        parent: V1
        label: B
        detail: {center: [12.0, 5.0], radius: 6.0}   # in parent-view mm
        center: [330.0, 220.0]
        scale: 4.0
    items:
      - id: d1
        type: linear
        view: V1
        dir: h                  # h, v, aligned, or an angle in degrees
        a: {extent: left}       # an anchor (see below)
        b: {ref: E15, at: auto, sig: {...}}
        side: bottom            # only when placed by hand
        offset: 24.0            # only when placed by hand
        tolerance: {type: symmetric, value: 0.05}
counters: {V: 4, d: 12}         # last id number used per prefix
```

## Views

| kind | extra keys |
| --- | --- |
| `standard` | `direction`: front, back, top, bottom, left, right |
| `isometric` | `direction`: iso, iso_left, iso_back, iso_bottom; `shaded` |
| `section` | `parent`, `label`, `eye`, `up`, `cut` (point and normal of the cutting plane) |
| `detail` | `parent`, `label`, `detail` (centre and radius in the parent view) |
| `auxiliary` | `parent`, `label`, `eye`, `up`, `rotation` (degrees on the sheet) |

All views may have `show_hidden`, `tangent_edges` and `rotation`, and:

- `lines: outline` draws only the outside shape and through openings (default `all`).
- `line_weight: 0.18` is the visible line width in mm for that view only.
- `overlays:` a list of other models drawn over the view in the same model coordinates,
  each `{path: D:/parts/teeth.step, line: phantom, lines: outline, weight: 0.25}`
  (`lines` and `weight` are optional).

Newer item keys: a radius may carry `symbol: CR` or `SR`; a diameter `spherical: true`;
a linear dimension `origin: true` (origin circle at its first end); a hole callout
`spotface: true`; leader items `all_around: true`; a `gdt` item `lower: {tolerance, datums,
...}` for a composite frame; an `angular` item `arc_length: true` (it is lettered with the
length along the arc); and items of type `datum_target` with `label`, optional `size` and a
`target` anchor.

Sections: a view's `cut` may also hold `side: [x, y, z]` (half section: only the quarter
on that side of the point is removed) or `box: {right: [x, y, z], u: half width, v: half
height}` (broken-out section: a window cut into a standard view). A view may hold
`breaks: [{axis: h, from: -7.0, to: 28.0}]` (a broken view; positions in true view mm).
A view drawn a second time to carry some of the dimensions holds `repeats: {view: V1, for: ANGLES}`;
its scale stays that of the view it repeats.
Items of type `weld` hold `weld`, `side`, and optional `size`, `length`, `tail`, `field`,
`all_around`; items of type `balloon` hold `number`. The parts list is a `table` item with
the id `parts_list`.

More item keys: `dual: true` (dual dimension), `foreshortened: true` (radius), and on a
`datum_target` `form: line | area`, `to` (the other end of a target line) and `movable: true`.
Style settings `dual`, `dual_decimals`, `fraction` and `angle_format` are stored under
`style:`. A hole table is a `table` item with the id `ht_<view>` plus one small `note` per
hole with ids `ht_<view>_<tag>`.

Under `model:` an optional `options: {projection: fast, features: off}` records how the model
was imported (`projection` is `exact` or `fast`, `features` is `on` or `off`; left out means
the program chooses). Notes may carry `max_width` (wrap width in mm). Tables may carry `spans`
(`[row, first column, number of columns]`, counted from 0) and `header_rows`.

## Anchors: how an item is attached

An anchor is one of:

| Form | Meaning |
| --- | --- |
| `{ref: E12, at: auto, sig: {...}}` | A feature id and a point on it (`auto`, `start`, `end`, `mid`, `center`, `left`, `right`, `top`, `bottom`). |
| `{extent: left}` | The outermost point of the view on that side. |
| `{xy: [u, v]}` | A free point in view millimetres. |

`sig` is the feature's **signature**: its kind and exact geometry in the model
(end points, centre, radius, axis). Ids such as `E12` are only numbers given in
the order the STEP file is read, so they change when the part changes. After a
re-import the program finds each feature again by its signature: a feature that
kept its size but moved, or kept its place but changed size, is the same
feature. If none is found the item is marked `lost: true` with `lost_reason`,
is not drawn, and is reported by the rule check.

## Item types

| type | main keys |
| --- | --- |
| `linear` | `view`, `a`, `b`, `dir`; optional `side`, `offset`, `text_shift`, `group`, `chain` |
| `ordinate` | `view`, `origin`, `features` (list of anchors), `dir` |
| `diameter`, `radius` | `view`, `target` (a circle or arc); optional `angle`, `length`, `variant` |
| `angular` | `view`, `a`, `b` (two straight edges); optional `flip_a`, `flip_b`, `radius` |
| `hole_callout`, `thread` | `view`, `ref` (hole id), `sig`, `count`; `thread`, `thread_depth`, `show_drill`, `lines` |
| `leader_note`, `chamfer` | `view`, `target`, `text`; optional `end: dot`, `box` |
| `note` | `text`, `x`, `y`, `anchor`; optional `height`, `box`. The general notes are the note with id `notes`. |
| `gdt` | `characteristic`, `tolerance`, `datums`, `modifiers`, `diameter_zone`; attached with `on` (an item id), or `view` + `target`, or `x` + `y` |
| `datum` | `letter`; attached with `view` + `target` (an edge) or `on` (a linear dimension) |
| `finish` | `view`, `target`, `ra` or `text`, `machining`; optional `leader` |
| `centermark`, `centerline` | `view`, `ref` (hole, diameter or `axis`) |
| `bolt_circle` | `view`, `ref` (pattern id) |

Every dimension type also accepts `tolerance`, `prefix`, `suffix`, `text`
(`<>` stands for the measured value), `decimals` and `count`.

Keys that are absent mean "automatic". Removing `side`, `offset`, `angle` and
`length` from an item hands its placement back to the program.

## Review marks

The marks a person makes on the drawing in the window's mark-up mode, with their notes and the agent's
replies, are kept in the same file under `markups`. The key is written only when there are marks, so a
drawing without them is unchanged, and a file without the key (every file saved before marks existed) loads
with none. Marks are not part of the drawing: no export shows them unless it is asked to, and the rule
check does not read them.

```yaml
counters: {V: 4, d: 12, markup: 3}   # 'markup' is the last mark number given out; numbers are never used twice
markups:
  - number: 1                   # 1, 2, 3 ...; what the tag on the sheet says and what the tools take
    sheet: S1
    kind: box                   # box, circle: a shape dragged over one or more items
                                # items: items clicked one by one
                                # area: a dragged shape that took no item (a place on a view or on the paper)
                                # loop: a freehand loop (files of earlier versions; read and shown, not made)
    rule: window                # a dragged shape only. window: it took the items lying entirely inside it
                                # crossing: it took every item it touches. Resizing the mark uses the same rule
    corners: [[118.0, 76.5], [140.2, 91.0]]     # a box: lower left and upper right, sheet mm, origin lower left
    # centre: [129.1, 83.7]                     # a circle has these two in place of corners
    # radius: 12.5
    loop: [[118.0, 76.5], [140.2, 76.5], [140.2, 91.0], [118.0, 91.0]]
                                                # the closed outline in sheet mm; the last point joins the
                                                # first. A box: its four corners. A circle: 48 points on it.
                                                # Always written, so a reader need not know the shapes.
                                                # null for clicked items
    box: [118.0, 76.5, 140.2, 91.0]             # what the shape or the clicked items cover, sheet mm
    items: [d4, hc1]            # ids of the dimensions, callouts, notes, symbols, tables and views it is on
    view: V1                    # the view it lies on, or null
    note: "Move these below the view"            # what the person wrote
    status: open                # open, question (the agent asked back), done
    thread:                     # what was said afterwards, oldest first
      - {who: ai, text: "Both, or only the 45?", time: "2026-12-14 10:31"}
      - {who: user, text: "Both", time: "2026-12-14 10:40"}
```

`rule`, `corners`, `centre` and `radius` are written only for a dragged box or circle (also when it took no
item and its `kind` is `area`). A mark of kind `loop`, as earlier versions wrote for a freehand loop, has
none of them: it loads, is shown as the fixed outline in `loop`, and cannot be resized. When a file is read,
`loop` and `box` of a box or circle are worked out again from its `corners` or `centre` and `radius`.

## Compatibility

Format 1 files (the first version of the program) stored dimensions as model coordinates with no link
to features and cannot be converted; the program says so when asked to open one.
