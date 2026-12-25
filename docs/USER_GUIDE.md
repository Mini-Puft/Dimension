# Dimension user guide

Dimension turns a STEP part into a detail drawing: views, dimensions, tolerances,
notes and a filled-in title block, exported as PDF, DXF, SVG or PNG.

An AI assistant can drive it through MCP, and it has a
window so you can open the same drawing, look at it, drag things and save.
The assistant and the window use exactly the same tools, listed below with the same
names.

## How a drawing is made

1. **Export the part from Fusion as STEP** (File > Export > STEP). One part per file, or a whole assembly for a general-arrangement sheet.
2. **Start a drawing** and choose the standard (ASME or ISO), the units and the sheet size.
3. **Import the STEP file.** The program lists what it found: holes, hole patterns,
   diameters, fillets, chamfers, slots, bends.
4. **Place views.** Front, top, right and an isometric are placed and lined up for you.
   Sections, details and auxiliary views are added from those.
5. **Dimension by naming features.** Every edge, circle and hole in a view has an id
   (for example `E12`, `H3`). A dimension is attached to those ids, not to
   coordinates, so the program can place it properly and keep it attached when the
   part changes.
6. **Check.** The rule check lists everything that breaks a drafting rule, with the
   item and how to fix it. Repeat until it is clean, and look at the sheet yourself.
7. **Save** (a `.dsd` text file).
8. **Review.** The assistant opens the drawing in the window and asks you to look at it. You mark
   what should change, the assistant corrects it and answers each mark (see *Reviewing a drawing*).
9. **Export** the PDF.

## Connecting an AI assistant

When you install Dimension, it lists the AI assistants it finds on your computer. Choose the one you want to use. To
change this later, choose **Help > Connect an AI assistant**. Restart the assistant afterwards. Only one is connected at
a time: choosing another disconnects the one before, and **None** disconnects it.

There is nothing to start or stop. The assistant starts its part of Dimension when it needs it, and closes it again.

Dimension finds Claude Code, Claude Desktop, Codex, Gemini CLI, GitHub Copilot, Grok Build (formerly Cursor) and Grok
Bot. Grok Bot is connected in its own window: open **Connect apps**, choose **Add custom connector** and enter the
command below.

Any other assistant that can start a local MCP server works too, such as Hermes Agent with an open model. Choose **Local
Open Agent** and copy the settings, as JSON for most assistants or as YAML for Hermes Agent. They hold this command and
this argument:

- Command: `C:\Program Files\Dimension\Dimension-mcp.exe`
- Argument: `mcp`

A connected assistant can save drawings beside the part or drawing it has open. To let it save in another folder as well,
add the arguments `--allow` and `C:\Parts`, with your own folder in place of `C:\Parts`.

## Asking an assistant to make a drawing

Once an assistant is connected, say what you want in plain words, for example:

> Make a detail drawing of `C:\Parts\pump_shaft.step`. A3, ASME, millimetres.
> The 25 mm bearing seats are k6. Title "PUMP SHAFT", drawing number PMP-1021,
> material 4140. Save it next to the STEP file and export a PDF.

The assistant imports the part, places views, dimensions it, runs the rule check until it
is clean, looks at the picture, opens the drawing for you to review, and gives you the
PDF when you are content with it.

## Reviewing a drawing: marking it up

When the assistant has finished a drawing it saves it, opens it in the Dimension window on your
screen and asks you to review it. You mark it the way a CAD program selects things, with the
four note tools that stand together on the toolbar: **Mark box**, **Mark circle**, **Mark item**
and **Review notes**.

1. Press **Mark box** (or Ctrl+M), **Mark circle** or **Mark item** (they are also in the View
   menu). The pointer becomes a crosshair and a red bar across the top of the drawing says what
   the tool does. While one of them is on, nothing on the drawing can be moved or changed by the
   mouse. Press the same button again, or Esc, to stop marking.
2. Mark what should change:
   - **Mark box:** press, drag and let go: a box opens from corner to corner.
     Dragged **left to right** it is a *window* (solid blue while you drag): it takes only the
     items that lie **entirely inside** it. Dragged **right to left** it is *crossing* (dashed
     green): it takes **everything it touches**. Holding **Alt** swaps the two, so either rule
     can be had in either direction.
   - **Mark circle:** press at the centre and drag out to the size. A circle takes only what
     lies entirely inside it; with **Alt** held it takes everything it touches.
   - **Mark item**, or a plain **click** with either of the other two: click a dimension,
     callout, note, table or view. **Shift-click** adds further items to the mark you are
     making (Shift-click one again to let it go). A click on empty paper does nothing.

   The status bar says which rule is in force while you drag ("inside only" or "everything
   touched"). An item counts with all of its lines and its lettering, not its number alone: a
   window round the number of a dimension does not take the dimension, a crossing box does. A
   view is taken only when the shape holds the whole of it. A shape that takes nothing marks
   that place on the view or on the paper. A drag shorter than about 3 mm is a click.
3. A small note window opens beside the mark as soon as you let go. **Type what should change**
   and press **OK** (Ctrl+Enter). Cancel (Esc), or OK with nothing typed, drops the mark. The
   mark now carries a numbered red tag.
4. **Resize or move a mark** by its handles: the mark you have just made, or one you chose in the
   Review notes panel or by clicking its tag, shows small white squares: on the four corners and
   four sides of a box, at four points on the rim of a circle. Drag a handle to resize, drag
   inside the mark to move it. Its items are found again by the mark's own rule, the note window
   stays with it, and the whole change is one Undo. A click on empty paper lets go of the mark.
5. Mark the next thing. If you start another mark while a note is still open, what you typed
   is kept.
6. **Save** (Ctrl+S) and tell the assistant: *see my notes*.

The assistant reads the marks, makes the corrections, and answers each one. When it saves, the
window reads the drawing again by itself and stays where you were looking:

- a **green** tag is done, with the assistant's reply under the note;
- an **amber** tag is a question: the assistant did not understand the note, or could not do it as
  asked, and wants to know more. It asks the same in chat. Answer there, or double-click the
  tag and type the answer in the note window; the mark goes back to red for the assistant;
- a **red** tag is still open.

The **Review notes** panel (right-hand side, a tab beside the item list; shown and hidden by
the **Review notes** button on the toolbar) lists every mark with its status, the first line of your note and what the assistant asked or
answered. Click a row to go to the mark; double-click a row or a tag to open its note with
everything said about it, a box to add an answer, **Reopen** (a done mark that is not done
after all) and **Delete**. **Clear done** removes the green ones. Undo and Redo cover all of it.

The marks and notes are kept inside the drawing's `.dsd` file; there is no second file. They
are shown in the window only (View > Show review notes hides them) and are **never in a PDF,
DXF, SVG or PNG** unless a marked-up proof is asked for (`export_drawing(markups=true)`). The
rule check ignores them. If the window is already open on the drawing when the assistant asks for a
review, that window comes forward; a second one is not started.

If the assistant saves while you have changes of your own that are not saved, the window asks whether
to read the saved file again. If you keep yours and save later, your notes and the assistant's answers
are both kept, but the assistant's other corrections are written over by your copy.

A drawing marked with an earlier version, which had a freehand loop in place of the box and the
circle, opens as before: its loops are shown and answered like any other mark, but they have no
handles and cannot be resized.

## What the program does for you (placement rules)

You never give a position for a dimension. The program follows these rules, for
ASME Y14.5 or ISO 129, whichever the drawing uses:

- Dimension lines go **outside the part outline**, the first one 10 mm from it and
  the next ones 7 mm or more apart, shortest nearest the part.
- Extension lines start **at the feature** (with a small gap in ASME) and run just
  past the dimension line. They never cross a neighbouring view.
- When a dimension is too short for its text and arrows, the arrows flip outside
  and the text moves outside.
- Leaders end in a **horizontal shoulder**, run at about 30° to 60°, and never
  double back at an acute angle.
- Radius and diameter leaders point **through the centre** and touch the **real arc**.
- Text is kept clear of part lines, of other text, of other dimension lines and of
  the other views.
- Numbers show the model value exactly (6.35 stays 6.35). Millimetres drop trailing
  zeros and keep the leading zero; inches do the opposite, as the standards say.

If something cannot be placed cleanly (usually because two views are too close
together), the rule check says so and suggests the fix, such as moving a view.

## Feature ids

`list_features` shows the features of a view. Ids look like this:

| Id | What it is |
| --- | --- |
| `E12` | An edge of the part: a straight line, circle or arc in this view. |
| `F7.s1`, `F7.s2` | The two outline lines of a cylinder seen from the side. |
| `H3` | A hole (from the model summary). `P1` is a pattern of equal holes. |
| `D2` | An outside diameter. `R1` a fillet, `C1` a chamfer, `S1` a slot, `B1` a bend. |
| `left`, `right`, `top`, `bottom` | The outermost point of the whole view. |
| `E12.start`, `.end`, `.mid` | A point on an edge. |
| `E40.left`, `.right`, `.top`, `.bottom` | The side of a circle or arc, or that end of an edge. |
| `@12.5,-3` | A free point, in millimetres from the centre of the view. |

## Tolerances

Any dimension can carry a tolerance. Values are in the drawing's units.

| You write | You get |
| --- | --- |
| `{type: 'symmetric', value: 0.05}` | 25 ±0.05 |
| `{type: 'deviation', upper: 0.1, lower: 0}` | 25 +0.1 / 0 (stacked) |
| `{type: 'limits', high: 25.05, low: 24.95}` | 25.05 over 24.95 |
| `{type: 'fit', fit: 'H7'}` | 25 H7 with its limits in brackets (ISO 286 table built in) |
| `{type: 'fit', fit: 'h6', show: 'symbol'}` | 25 h6 |
| `{type: 'basic'}` | 25 in a box |
| `{type: 'reference'}` | (25) |
| `{type: 'min'}` / `{type: 'max'}` | 25 MIN / 25 MAX |

Fits cover every ISO 286-1 class (shafts a to zc, holes A to ZC, grades 1 to 18, sizes up to
3 150 mm) and the ANSI B4.1 inch classes RC, LC, LT, LN and FN.

## The window

Start it with `dimension` (or `dimension drawing.dsd`).

- **Top, first row:** Open, Import (a STEP file), Save, Export, Undo, Redo, Delete,
  Tolerance (for the selected dimension), Check, **Lay out** (gives every dimension and note
  a new place; Undo brings the old places back), Fit, and the four note tools side by side:
  **Mark box**, **Mark circle**, **Mark item** and **Review notes** (see *Reviewing a drawing*).
- **Top, first row, right-hand end: Sheet, Views, Dimensions, Notes and symbols, Other tools.**
  Each opens a list of every tool in that group (Other tools holds File, Look, Edit and Review), so the whole program can be run
  from the toolbar. Choosing one opens a form with all of its options; while the form is
  open, clicking a view or an edge in the drawing puts its id into the form. The title block
  and the general notes have their own simple forms (Sheet > Set title block, Notes and
  symbols > Set general notes).
- **Moving a view:** with Select on, drag the view. A projected view slides only along its
  line of projection, so the views stay lined up. **View settings** (second row) changes a
  view's scale, hidden lines, shading, outline-only and line weight.
- **Top, second row: the dimensioning toolbar.** Click a tool, then click the drawing. A blue
  bar above the sheet says what to click next, and the edge under the mouse lights up orange.
  The tool stays on so you can add several in a row; press **Esc** or **Select** to finish.

  | Tool | What you click |
  | --- | --- |
  | Dimension | One edge, then empty space: the edge's length. Two edges, then where the dimension goes: the distance between them. A circle: its diameter. An arc: its radius. |
  | Between | Two features, then where the dimension goes. Holes and circles are measured centre to centre. Click above or below for a horizontal dimension, left or right for a vertical one. |
  | Diameter, Radius | The circle or arc. |
  | Arc length | The arc. |
  | Angle | Two straight edges. |
  | Datum target | The spot on the part, then its label (A1). |
  | Hole callout | The circle of a hole. A pattern gets its count and bolt circle. |
  | Centre marks | Anywhere in a view: every hole and cylinder in it gets its mark. |
  | Note | Where the text goes, then type it. |
  | Leader note, Datum, Finish | The edge, then type the text, letter or roughness. |
  | Detail view | The centre of the region, then its radius and scale. |
  | Section view | The feature the cut passes through, then the direction of the cut. |

  The program chooses a clear place for each new item by the drafting rules; drag it if you
  want it elsewhere. **Double-click** a dimension or note to change its text.
- **Left (hidden to start with):** the same tools as a list with a form underneath, for
  anyone who prefers it. View > All tools panel shows it.
- **Middle:** the sheet. Wheel to zoom, right-drag to pan, `F` to fit.
  **Drag a dimension, callout or note to move it.** Delete removes the selected item.
- **Help > Standards library (F4):** search and read, section by section, what stands behind the
  drawings: Dimension's own manual of dimensioning practice, the NASA drawing practices, parts of
  the US Navy handbook, and every standard you have added yourself (next section). The assistant uses the
  same library through `search_standards`, `read_standard` and `show_standard_page`.
- **Your company and name.** The title block starts empty. Fill it in once (Sheet > Set title block), tick
  *Start my new drawings with this company, name and tolerances*, and every new drawing begins with them.
  They are kept in `Documents\Dimension\Title block.yaml`, on your computer only.
- **Title block designs.** `set_title_design` switches between the built-in layouts (`standard`, `iso7200`,
  `compact`) or takes a design of your own from a .yaml file; what is filled in is kept.
- **The rule book.** `find_rule` gives each drafting rule in plain words, with the tools that draw it,
  the check that enforces it, and the document, section and page it comes from. `get_rule` gives one rule
  with all its links, `show_rule_example` shows it drawn by Dimension with the tool calls that made it, and
  `list_figures` finds a figure of a standard by number or title and `show_figure` shows it cut out.
- **Templates:** set a drawing up the way you like it (paper size and sheets, standard, units, lettering,
  title block design and corner, company, tolerances, logo, standing notes), then `save_template(name=...)`.
  `new_drawing(template='...')` starts the next drawing from it and `list_templates` shows what is saved. A
  template holds no part, views or dimensions. They are files in `Documents\Dimension\Templates`.
- **Lettering:** ISO drawings are lettered in the ISO 3098 face (osifont), ASME drawings in single-stroke
  Gothic (Routed Gothic), as those standards ask. `set_standard(settings={'lettering': 'plain'})` gives the
  plain face; `'iso'` or `'gothic'` force one or the other.
- **Windows snap layouts:** hover the maximise button (or press Win+Z, or Win with an arrow key) to stand
  Dimension in half, a third or a quarter of the screen. The Standards library and the guides open as
  windows of their own, so they snap beside the drawing the same way.
- **Tools menu:** the rule check (F5), a new layout for the whole drawing, and a fit look-up.
- **Help menu:** this guide (F1), the dimensioning guide (F2: what to dimension and how, by kind of part and
  feature) and the standards quick reference (F3: ASME and ISO symbols, tolerances, fits,
  geometric tolerances). An assistant reads the last two through the `get_guide` tool, so it works from the
  same reference you see. The menu also holds the standards library, the AI assistant, what is new, a place to
  report a problem, and the version of the program.
- **Right:** the list of items and the rule check. **Check drawing** also lists every
  feature that still has no size or position ("NOT DIMENSIONED"). Click a finding to see the item in red.
- File > Save writes the `.dsd`; File > Export writes PDF, DXF, SVG or PNG.
- If the assistant saves the drawing while the window is open, the window reloads it and keeps the
  place you were looking at. With unsaved changes of your own it asks first.

## Adding your own standards

Dimension comes with its own manual, which explains the drafting rules of ASME and ISO in plain words. It does not
contain the standards themselves: those are sold by ASME, ISO, AWS and others and cannot be passed on with a program.
If you own copies, or your company has a drafting manual, add them. The assistant then looks in yours **first**, follows them
where they differ from the built-in manual, and says which document it used.

- **In the window:** Help > Add your standards, or the button of that name when no drawing is open. Choose the file,
  give it a title, and it is read in.
- **Through an assistant:** "add `C:\Standards\our drafting manual.md` to Dimension" (`add_standard`).
- **By hand:** put a `.md` file, or a folder with one and its pictures, in `Documents\Dimension\Standards`.

**Markdown (.md) works best.** The numbered headings become sections that can be looked up, tables stay tables, and
pictures stand beside their text:

```
---
title: ACME drafting manual, issue 7
---
## 4.2 Hole callouts

Give the diameter, then the depth ...

![Figure 4-3. A counterbored hole](figures/4-3.png)
```

An assistant can turn a PDF, a Word file or a scan into such a file for you: ask for it, and read the result over before you
add it. A **PDF** can also be added as it is. Its text is taken out page by page, scanned pages are read by Windows' own
text recognition, and each page is kept as a picture; tables and formulas often come out less well that way.

Your documents stay on your computer, in your own Documents folder. Installing a new version of Dimension leaves them
alone, and somebody you give the program to does not get them. What you may copy for your own use is said in the licence
of each standard.

## The tools

### Dimensions

The dimensioning tools. Each takes feature ids and places itself.

| Tool | What it does | Example |
| --- | --- | --- |
| `add_linear_dimension` | Dimension the distance between two features, horizontally, vertically or along the line joining them. | `add_linear_dimension(view='V1', from='left', to='right', direction='horizontal')` |
| `add_baseline_dimensions` | Dimension several features from one common datum; the dimensions stack outward, shortest nearest the part. | `add_baseline_dimensions(view='V2', features=['left', 'H4', 'H1', 'H6'], direction='horizontal')` |
| `add_chain_dimensions` | Dimension several features end to end in one line (each from the one before). | `add_chain_dimensions(view='V1', features=['left', 'E12', 'E20', 'right'], direction='horizontal')` |
| `add_ordinate_dimensions` | Give positions as plain numbers measured from a zero point, without dimension lines. Good for many holes. | `add_ordinate_dimensions(view='V2', origin='left', features=['H4', 'H1', 'H6', 'right'], direction='horizontal')` |
| `add_diameter_dimension` | Dimension a diameter. On a circle it becomes a leader through the centre; on a cylinder seen from the side it becomes a ⌀ dimension across it. | `add_diameter_dimension(view='V1', feature='D2', tolerance={'type': 'fit', 'fit': 'h6'})` |
| `add_envelope_diameter` | Dimension the diameter over a ring of fins, gear teeth or splines: the circle that just encloses them (tip) or runs along their base (root), drawn in phantom line with a ⌀ leader. | `add_envelope_diameter(view='V1', which='tip', suffix=' OVER FINS', tolerance={'type': 'reference'})` |
| `add_radius_dimension` | Dimension a radius with a leader that points through the arc centre and touches the arc. | `add_radius_dimension(view='V2', feature='E56', count=4)` |
| `add_arc_length_dimension` | Dimension the length measured along an arc (shown with the arc symbol), on a curved dimension line outside the part. | `add_arc_length_dimension(view='V1', feature='E33')` |
| `add_taper_callout` | Call out a conical taper or a flat slope with its symbol and ratio, such as 1:10, on a leader. | `add_taper_callout(view='V1', target='T1')` |
| `add_angular_dimension` | Dimension the angle between two straight edges, or the angle at a point between two other points, with an arc and arrows. | `add_angular_dimension(view='V1', line_a='E3', line_b='E7')` |
| `add_hole_callout` | Call out a hole or hole pattern with one leader: count, diameter, depth or THRU, counterbore and countersink are read from the model. | `add_hole_callout(view='V2', hole='H4')` |
| `add_thread_callout` | Call out a tapped hole: thread size and class, depth or THRU. The model has no thread data, so state the thread. | `add_thread_callout(view='V2', hole='H3', thread='M6x1 - 6H', thread_depth=7)` |
| `add_chamfer_callout` | Call out a chamfer with a leader, such as '2 X 45°'. Size and angle are read from the model when the edge is on a recognised chamfer. | `add_chamfer_callout(view='V1', edge='E9')` |
| `set_tolerance` | Set or change the tolerance of an existing dimension. | `set_tolerance(item='d3', tolerance={'type': 'symmetric', 'value': 0.02})` |
| `add_outline_table` | Define an irregular outline by coordinates: number points along a curved edge and list their X and Y in a table. | `add_outline_table(view='V1', feature='E40', stations=10)` |
| `add_hole_table` | Tag every hole in a view (A1, A2, B1 ...) and put a table of their X and Y positions and sizes on the sheet, instead of dimensioning each hole. | `add_hole_table(view='V2')` |

### Notes and symbols

Notes, geometric tolerances, datums, surface finish and centre lines.

| Tool | What it does | Example |
| --- | --- | --- |
| `add_leader_note` | Attach a text note to a feature with a leader (arrow on an edge, or dot on a surface). | `add_leader_note(view='V1', target='E14.mid', text='KNURL THIS SURFACE')` |
| `add_note` | Put free text on the sheet at a position. | `add_note(text='ALL DIMENSIONS AFTER PLATING', x=20, y=40)` |
| `add_table` | Put a table on the sheet: the first row is the heading. | `add_table(rows=[['MODEL', 'QTY'], ['PMP-100', '75']], x=40, y=200)` |
| `set_general_notes` | Write the numbered general notes of a sheet (material spec, deburr, finish, general tolerance). Replaces the previous list. | `set_general_notes(lines=['DEBURR AND BREAK SHARP EDGES 0.2 MAX', 'FINISH: BLACK OXIDE'])` |
| `add_gdt_frame` | Add a geometric tolerance frame (position, flatness, perpendicularity, runout ...) under a dimension, or on a leader to a feature. | `add_gdt_frame(characteristic='position', tolerance='0.1', diameter_zone=True, modifiers=['M'], datums=['A', 'B'], on='c1')` |
| `add_datum` | Mark a datum feature with a letter in a box and a filled triangle on an edge, or on a dimension for a width or diameter. | `add_datum(letter='A', view='V1', target='E5')` |
| `add_datum_target` | Mark a datum target: a point on the part with a divided circle holding its label (A1) and, optionally, the size of the contact area. | `add_datum_target(view='V2', target='@10,5', label='A1', size='⌀6')` |
| `add_weld_symbol` | Put a welding symbol on a joint: arrow to the joint, the weld type on the reference line, size, length and tail note (AWS A2.4 layout, as ASME drawings use). | `add_weld_symbol(view='V1', target='E22', weld='fillet', size='6', side='both')` |
| `add_balloon` | Put an item balloon (a circle with a number) on a part of an assembly view, on a leader. | `add_balloon(view='V1', target='@20,15', number='3', end='dot')` |
| `add_parts_list` | Put a parts list on the sheet, standing on the title block. Replaces the previous list. | `add_parts_list(rows=[['1', 'PMP-101', 'SHAFT', '1', '4140'], ['2', 'PMP-102', 'FRONT COVER', '1', '6061-T6']])` |
| `add_symmetry_marks` | Draw a line of symmetry across a view: a centre line with two short parallel strokes at each end. | `add_symmetry_marks(view='V1', axis='vertical')` |
| `add_axis_symbol` | Show the datum reference frame's X, Y and Z axes on a view, as arrows from a point (an axis toward the viewer is a dot in a circle). | `add_axis_symbol(view='V1', at='H1')` |
| `add_level` | Mark a level (ISO 129-1): an open arrowhead on a horizontal surface with its height lettered beside it. | `add_level(view='V1', target='top', zero='bottom')` |
| `add_projected_zone` | Show the projected tolerance zone of a hole beside a view: a thick chain line of the projected height with its dimension marked Ⓟ. | `add_projected_zone(view='V1', start='@20,6', height=14)` |
| `add_chain_line` | Mark a limited length of a surface with a thick chain line beside it, for a treatment or tolerance that applies only there. Dimension its ends as usual. | `add_chain_line(view='V1', from='E12.start', to='@20,15')` |
| `add_surface_finish` | Put a surface texture symbol on an edge, laid out to ASME Y14.36: requirement rows under the line, process note above, lay symbol, removal mark, all-around circle. It moves to a leader when it could not be read from the bottom of the sheet. | `add_surface_finish(view='V1', target='E14', ra='0.8')` |
| `add_center_marks` | Add centre marks to holes seen as circles and centrelines to holes and cylinders seen from the side. | `add_center_marks(view='V2')` |
| `add_bolt_circle` | Draw the centreline circle through the holes of a circular pattern. | `add_bolt_circle(view='V2', pattern='P1')` |

### Views

Put views of the part on the sheet.

| Tool | What it does | Example |
| --- | --- | --- |
| `add_standard_views` | Place front, top, right (and other) views lined up by the projection rules, at the largest standard scale that fits. | `add_standard_views(views=['front', 'top', 'right', 'iso'])` |
| `add_view` | Place one view at a chosen position and scale. | `add_view(direction='iso', x=330, y=220, scale=0.5)` |
| `add_section_view` | Cut the part along a line in a view and place the hatched section view beside it. | `add_section_view(view='V1', through='H7', cut='vertical', look='right')` |
| `set_unhatched` | Leave a rib, web, spoke or shaft that a section cuts along its length without section lining, as drafting convention asks. | `set_unhatched(view='V3', around='@0,12', width=6, height=20)` |
| `add_broken_out_section` | Cut a rectangular window into a view, down to a depth, and hatch it: shows an internal feature without a separate section view. | `add_broken_out_section(view='V1', center='H3', width=20, height=14, depth=6)` |
| `break_view` | Shorten a long part by leaving out a stretch of it (a broken view with break lines). Dimensions across the break still show the true length. | `break_view(view='V1', axis='horizontal', start=-40, end=60)` |
| `add_detail_view` | Enlarge a circled region of a view as a detail view. | `add_detail_view(view='V1', center='E14.mid', radius=6, scale=4)` |
| `add_auxiliary_view` | Add a view looking square at an inclined face, projected from a view where that face shows as a sloping edge. | `add_auxiliary_view(view='V1', edge='E12')` |
| `repeat_view` | Draw a view once more and hand some of its dimensions over to it, when one view carries so many that their lines run across each other. Without 'items' the angles go and the lengths stay. The new view stands on the same sheet, or on the one named; its name says that it is a repeated view and what for. It always keeps the scale of the first. | `repeat_view(view='V1')` |
| `move_view` | Move a view. Moving the front view takes the views projected from it along, so they stay lined up. Everything on a view goes with it, loose letters beside it too. | `move_view(view='V1', dy=15)` |
| `space_views` | Space the views evenly: equal distances to the border, the title block and each other, dimensions and labels counted. Views in projection stay lined up. Use it when the dimensions are on and after every move. | `space_views()` |
| `set_view` | Change a view's scale, hidden lines, shading, tangent edges, label, line weight, or show only its outline. | `set_view(view='V3', lines='outline')` |
| `add_overlay` | Draw a second model over a view in phantom line (mating parts, the neighbouring assembly). It is drawn in the same coordinates unless moved with offset, turned with axis and angle, or repeated with count and pitch. | `add_overlay(view='V1', path='D:/parts/tooth.step', offset=[10, 0, 0], count=12, pitch=[15.61, 0, 0])` |
| `remove_overlay` | Remove the overlaid models from a view (all of them, or the one with the given file name). | `remove_overlay(view='V1')` |
| `delete_view` | Remove a view, the detail or section views taken from it, and everything attached to them. | `delete_view(view='V4')` |

### Sheet

Sheets, title block, revisions and the drafting standard.

| Tool | What it does | Example |
| --- | --- | --- |
| `set_standard` | Change the drafting standard, units or a style setting (text height, arrow size, decimal marker, spacing). | `set_standard(standard='ISO')` |
| `add_sheet` | Add another sheet to the drawing. | `add_sheet(size='A3')` |
| `set_sheet_size` | Change the size or orientation of a sheet. | `set_sheet_size(size='A2')` |
| `delete_sheet` | Remove a sheet and everything on it. | `delete_sheet(sheet='S2')` |
| `set_title_block` | Fill in title block fields: title, drawing_no, rev, material, finish, drawn_by, drawn_date, checked_by, approved_by, mass, scale, tolerances and more. | `set_title_block(fields={'title': 'PUMP SHAFT', 'drawing_no': 'PMP-1021'})` |
| `set_title_design` | Change the title block's layout: one of the built-in designs (standard, iso7200, compact) or a design of your own from a .yaml file. What is already filled in is kept. | `set_title_design(design='iso7200')` |
| `add_revision` | Add a line to the revision table (top right of each sheet); the REV box shows the latest. | `add_revision(rev='B', description='SHAFT LENGTHENED 5', date='2026-12-12', by='MP')` |
| `remove_revision` | Take one line out of the revision table. | `remove_revision(rev='A')` |

### File

Start, open, save and export.

| Tool | What it does | Example |
| --- | --- | --- |
| `new_drawing` | Start a new empty drawing: choose the standard, units and sheet size. | `new_drawing(standard='ASME', units='mm', sheet_size='A3')` |
| `save_template` | Keep the open drawing's sheet set-up as a template for later drawings: paper sizes, standard, units, lettering, title block design, corner and standing entries, standing notes. No model, views or dimensions. | `save_template(name='A3 ISO company sheet')` |
| `list_templates` | List the saved drawing templates with what each holds, and the folder they are kept in. | `list_templates()` |
| `delete_template` | Delete a saved drawing template. | `delete_template(name='A3 ISO company sheet')` |
| `import_model` | Load a STEP or IGES part to draw. If the drawing already has views of an older model, dimensions are re-attached to the same features. | `import_model(path='D:/parts/shaft.step')` |
| `reimport_model` | Read the model file again after the part was revised. Dimensions stay on the same features; any that lost their feature are reported. | `reimport_model()` |
| `open_drawing` | Open a saved .dsd drawing. Its model is loaded from the path stored in the file. | `open_drawing(path='D:/drawings/shaft.dsd')` |
| `save_drawing` | Save the drawing as a .dsd file (readable text). Leave the path out to save over the open file. | `save_drawing(path='D:/drawings/shaft.dsd')` |
| `export_drawing` | Export the sheets as PDF (all sheets in one file), DXF, SVG or PNG. | `export_drawing(path='D:/drawings/shaft.pdf')` |
| `save_set` | Write a set file (.dset) that lists the drawings of one job in page order, so the whole set can be exported or checked by naming one file. | `save_set(path='D:/set/pump.dset', drawings=['D:/set/ga.dsd', 'D:/set/shaft.dsd'], title='Pump drawing set')` |
| `export_set` | Combine several saved drawings into one PDF, one page per sheet, in the order given (a drawing set). | `export_set(drawings=['D:/set/ga.dsd', 'D:/set/shaft.dsd'], path='D:/set/pump-set.pdf')` |

### Look

See what is there. These change nothing.

| Tool | What it does | Example |
| --- | --- | --- |
| `describe_model` | Summarise the loaded part: overall size, holes and hole patterns, diameters, fillets, chamfers, slots, bends. | `describe_model()` |
| `get_status` | What is open now: file, model, standard, sheets, views and item counts. | `get_status()` |
| `list_features` | List the edges, circles and arcs of a view with their ids, so dimensions can be attached to them. | `list_features(view='V1')` |
| `list_items` | List the views and every dimension, callout, note and symbol on a sheet, with ids, text and positions. | `list_items()` |
| `render_preview` | Return a picture of the sheet, or of a region of it, so the result can be looked at. Use region or around to zoom in. | `render_preview(around='V1', dpi=250)` |
| `check_drawing` | Check the drawing against the drafting rules, whether the part is fully dimensioned among them, and list every violation with the item id and a suggested fix. Repeat until clean. | `check_drawing()` |
| `check_coverage` | Check that the part is fully dimensioned: every hole, diameter, radius, chamfer, slot and overall size has a size and a position somewhere on the sheets. Lists what is missing with the tool call that adds it. | `check_coverage()` |
| `get_guide` | Read the built-in guides: 'dimensioning' (what to dimension and how), 'standards' (ASME Y14.5 / ISO quick reference), 'review' (showing the drawing to the person and acting on their marks), 'fusion'. With no arguments, lists them and their sections. | `get_guide(topic='dimensioning', section='Shaft or turned part')` |
| `list_standards` | List the documents in the library (Dimension's own manual, the free documents that come with it, and the standards or company rules the person added), or one document's numbered sections with their pages. Says where the person can add their own. | `list_standards()` |
| `add_standard` | Add a standard, company rule or manual of the person's own to the library, so that search_standards and read_standard use it from now on. Takes a Markdown (.md) file, which is best, with its pictures beside it, or a PDF. It is copied into the person's own folder on this computer; the original stays as it is. Only when the person asks for it or agrees. | `add_standard(file='D:/standards/company-rules.md', title='Company drafting rules', family='Company')` |
| `search_standards` | Search the library (Dimension's manual, the free documents and what the person added) for a rule or a term, and get the best passages with their document, section and page. A standard the person added counts before the manual. | `search_standards(query='arc length symbol')` |
| `read_standard` | Read a section or a page of a document in the library as text. | `read_standard(document='iso-129-1', section='7.3')` |
| `show_standard_page` | Show a page of a document in the library as a picture, to see its figures and symbols exactly as printed. The manual has no page pictures: use show_figure. | `show_standard_page(document='iso-129-1', page=35)` |
| `tolerance_stack` | Add up a chain of dimensions with their tolerances: the mean, the worst-case range and the statistical (root sum square) range. | `tolerance_stack(dimensions=['d1', 'd2', '-d3'], general=0.2)` |
| `lookup_fit` | Look up the deviations and limits of an ISO 286 fit class for a size, for example H7 on 25 mm, or a hole and shaft pair with the clearance or interference between them. | `lookup_fit(size_mm=25, fit='H7/g6')` |
| `handoff_details` | List what the CAD program handed over with the model beyond its shape: name, number, material, the thread of each tapped hole, fits, finishes, datums and notes, each with the tool call that draws it. | `handoff_details()` |
| `find_rule` | Look up the rule book: drafting rules in plain words, each linked to the tools that draw it, the check that enforces it, and the section, page and figure it comes from in the standards. Start here before the standards themselves. | `find_rule(query='radius leader')` |
| `get_rule` | One rule from the rule book with all its links: the source passages (document, section, page, figure), the tools that draw it and the checks that enforce it. | `get_rule(id='radius')` |
| `show_rule_example` | Show the worked example of a rule: a small drawing made with Dimension that shows the rule done properly, with the tool calls that drew it. Pass svg=True to get the same figure as vector text. | `show_rule_example(id='holes')` |
| `list_figures` | List the figures of a document in the standards library by number, title and page, or find one by its number or words in its title. | `list_figures(document='asme-y14-5', query='counterbore')` |
| `show_figure` | Show one figure of a document in the standards library, cut out with its caption (the whole page when the figure could not be cut out cleanly). | `show_figure(document='asme-y14-5', figure='4-35')` |
| `list_rules` | List the drafting rules that check_drawing tests. | `list_rules()` |

### Edit

Change, move, delete, undo.

| Tool | What it does | Example |
| --- | --- | --- |
| `move_item` | Move a dimension, callout or note: another side or offset for a dimension line, another angle and length for a leader, x and y for a note. | `move_item(item='d3', side='top')` |
| `edit_item` | Change the text, prefix, suffix, count, decimals, tolerance or other settings of an existing item. | `edit_item(item='d5', changes={'suffix': ' TYP'})` |
| `delete_item` | Delete a dimension, callout, note or symbol. | `delete_item(item='d7')` |
| `tidy_drawing` | Put right by itself what check_drawing finds, as far as nothing has to be decided about the part: centre lines, the notes that name unit and standard, even spacing, a smaller scale for the views where a sheet is cramped (the sheet size stays), a second drawing of a view that carries too many dimensions, a better place for every item that crosses or crowds another, and the removal of sizes given twice. Each change is checked with all the rules and kept only when it helps. Use it when everything is on the drawing; 'left' lists what still needs a decision. | `tidy_drawing()` |
| `lay_out_drawing` | Give every dimension, callout and note a new place. The places of everything on a sheet are planned together: first the sides, the order and which way each leader runs, then the distances. The result is compared with that of tidy_drawing, and the better one is kept for each sheet, so nothing gets worse than with tidy_drawing. Fewer lines cross than when items are placed one after another. Places chosen by hand may be lost; undo brings them back. A full drawing can take a minute or two. Use it once, when everything is on the drawing; after a small change or a person's review use tidy_drawing, which leaves alone what is right. 'planned_together' names the sheets that were planned, 'left' lists what still needs a decision. | `lay_out_drawing()` |
| `undo` | Undo the last change. | `undo()` |
| `redo` | Redo the change that was just undone. | `redo()` |

### Review

Show the finished drawing to the person, read the marks they made on it, answer them. In the window, Open for review takes up the Mark box tool and List markups shows the Review notes panel.

| Tool | What it does | Example |
| --- | --- | --- |
| `open_for_review` | Save the finished drawing and open it in the Dimension window, so the person can mark it up: drag a red box or circle over things, or click them, and write what should change. Tell them what the result says, then wait for 'see my notes'. | `open_for_review()` |
| `list_markups` | Read the person's review marks from the drawing file as saved in the window: each note, what was said since, its shape and rule, the items it is on as they are now, and where it is. Ask about an unclear note with ask_markup; never guess. | `list_markups(status='open')` |
| `reply_markup` | Answer a review mark after acting on it: say what was changed. Marks it done (green in the window) unless done=false. Save afterwards so the person sees it. | `reply_markup(number=1, text='Moved the 45 dimension below the view.')` |
| `ask_markup` | Ask the person about a review mark whose note is unclear or cannot be done as asked. The mark turns amber in the window with the question; put the same question to the person in chat. Save afterwards. | `ask_markup(number=2, question='Which of the two 12 dimensions do you mean, the upper or the lower?')` |
| `delete_markup` | Delete one review mark and its notes. For a mark made by mistake; a mark that was dealt with is answered with reply_markup and kept until the person clears it. | `delete_markup(number=3)` |
| `clear_markups` | Remove the review marks that are done (or those of another status, or all) from the drawing, once the person has seen the answers. | `clear_markups()` |

## What each tool needs

**`add_linear_dimension`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `from` (required): A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `to` (required): A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `direction` (optional): 'horizontal', 'vertical', 'aligned' (true distance between the two points), 'perpendicular' (the gap between two parallel edges, measured square to the first), or an angle in degrees. Default: the gap between the two edges when both are parallel edges, otherwise horizontal.
- `near_feature` (optional): For aligned or perpendicular dimensions of a width inside the part: put the dimension line beside the feature instead of outside the whole view.
- `side` (optional): Side of the view for the dimension line: 'top' or 'bottom' for horizontal, 'left' or 'right' for vertical. Leave out to let the program choose.
- `offset` (optional): Distance in mm from the view outline to the dimension line. Leave out for automatic stacking.
- `origin` (optional): Dimension origin: a small circle replaces the arrowhead at the 'from' end, to show the dimension is measured from that feature.
- `square` (optional): Put the square symbol □ before the value (the size of a square section given once).
- `between` (optional): The dimension applies between two labelled points, for example ['A', 'B']: lettered under the value with the between symbol (ISO 129-1, 7.5).
- `spaces` (optional): Equal spaces: the dimension covers this many equal pitches and is lettered count, pitch and total, such as '5X 18 (=90)'.
- `tolerance` (optional): Tolerance, in drawing units. Examples: {type:'symmetric', value:0.05} gives ±0.05; {type:'deviation', upper:0.1, lower:0} gives +0.1/0; {type:'limits', high:25.05, low:24.95}; {type:'fit', fit:'H7'} (add show:'symbol'|'deviation'|'limits'; an ANSI B4.1 inch class is written 'RC4 hole' or 'RC4 shaft'); {type:'basic'} boxed; {type:'reference'} in brackets; {type:'min'} or {type:'max'}.
- `dual` (optional): Dual dimension: add the value in the other unit (inch or mm) in square brackets. Set the whole drawing with set_standard(settings={dual: true}).
- `not_to_scale` (optional): Underline the value: this dimension is not drawn to scale.
- `prefix` (optional): Text before the value, for example '2X ' or '⌀'.
- `suffix` (optional): Text after the value, for example ' TYP'.
- `text` (optional): Replace the whole text. '<>' stands for the measured value.
- `decimals` (optional): Decimal places. Leave out to show the model value exactly.

**`add_baseline_dimensions`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `features` (required): The datum feature first, then the features to locate from it. Each: A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `direction` (optional): One of: horizontal, vertical.
- `side` (optional): Side of the view for the dimension line: 'top' or 'bottom' for horizontal, 'left' or 'right' for vertical. Leave out to let the program choose.
- `decimals` (optional)

**`add_chain_dimensions`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `features` (required): The datum feature first, then the features to locate from it. Each: A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `direction` (optional): One of: horizontal, vertical.
- `side` (optional): Side of the view for the dimension line: 'top' or 'bottom' for horizontal, 'left' or 'right' for vertical. Leave out to let the program choose.
- `decimals` (optional)

**`add_ordinate_dimensions`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `origin` (required): The zero point: A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `features` (required): Features to locate.
- `direction` (optional): horizontal measures along X (numbers run along the top or bottom).
- `side` (optional): Side of the view for the dimension line: 'top' or 'bottom' for horizontal, 'left' or 'right' for vertical. Leave out to let the program choose.
- `decimals` (optional)

**`add_diameter_dimension`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `feature` (required): A circle or arc id (E27), a hole (H3), an outside diameter (D2), or a cylinder outline (F7.s1).
- `side` (optional): For a cylinder seen from the side, or with style 'linear': Side of the view for the dimension line: 'top' or 'bottom' for horizontal, 'left' or 'right' for vertical. Leave out to let the program choose.
- `spherical` (optional): Spherical diameter: shows S⌀.
- `style` (optional): 'linear' puts a ⌀ dimension across the full circle outside the view, even when the circle is broken into separate arcs (an interrupted ring). Default: a leader on a circle.
- `count` (optional): Number of identical features, shown as '4X'.
- `tolerance` (optional): Tolerance, in drawing units. Examples: {type:'symmetric', value:0.05} gives ±0.05; {type:'deviation', upper:0.1, lower:0} gives +0.1/0; {type:'limits', high:25.05, low:24.95}; {type:'fit', fit:'H7'} (add show:'symbol'|'deviation'|'limits'; an ANSI B4.1 inch class is written 'RC4 hole' or 'RC4 shaft'); {type:'basic'} boxed; {type:'reference'} in brackets; {type:'min'} or {type:'max'}.
- `dual` (optional): Dual dimension: add the value in the other unit (inch or mm) in square brackets. Set the whole drawing with set_standard(settings={dual: true}).
- `not_to_scale` (optional): Underline the value: this dimension is not drawn to scale.
- `prefix` (optional): Text before the value, for example '2X ' or '⌀'.
- `suffix` (optional): Text after the value, for example ' TYP'.
- `text` (optional): Replace the whole text. '<>' stands for the measured value.
- `decimals` (optional): Decimal places. Leave out to show the model value exactly.

**`add_envelope_diameter`**

- `view` (required): A view that looks along the axis of the ring.
- `which` (optional): tip: over the outermost points (default). root: the largest circle that stays inside the part's outline all the way round, as this view shows it (a flange behind the fins counts as outline).
- `center` (optional): Centre of the ring. Default: the centre most circles in the view share, else the middle of the view. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `within` (optional): A diameter in mm: outline beyond it (mounting feet, lugs) is left out, so the circle goes over the fins only.
- `tolerance` (optional): Tolerance, in drawing units. Examples: {type:'symmetric', value:0.05} gives ±0.05; {type:'deviation', upper:0.1, lower:0} gives +0.1/0; {type:'limits', high:25.05, low:24.95}; {type:'fit', fit:'H7'} (add show:'symbol'|'deviation'|'limits'; an ANSI B4.1 inch class is written 'RC4 hole' or 'RC4 shaft'); {type:'basic'} boxed; {type:'reference'} in brackets; {type:'min'} or {type:'max'}.
- `dual` (optional): Dual dimension: add the value in the other unit (inch or mm) in square brackets. Set the whole drawing with set_standard(settings={dual: true}).
- `not_to_scale` (optional): Underline the value: this dimension is not drawn to scale.
- `prefix` (optional): Text before the value, for example '2X ' or '⌀'.
- `suffix` (optional): Text after the value, for example ' TYP'.
- `text` (optional): Replace the whole text. '<>' stands for the measured value.
- `decimals` (optional): Decimal places. Leave out to show the model value exactly.

**`add_radius_dimension`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `feature` (required): An arc id (E56) or a fillet (R1).
- `kind` (optional): R plain radius (default). CR controlled radius (a fair curve with no flats or reversals). SR spherical radius. TRUE R: the true radius of an arc that the view shows foreshortened.
- `full_radius` (optional): A full radius (the rounded end of a slot or tab): shows 'R' with the count and no value, because the width already fixes it.
- `foreshortened` (optional): Foreshortened radius: the leader jogs, for a large radius whose true centre is off the sheet or in the way.
- `count` (optional): Number of identical radii, shown as '4X'.
- `tolerance` (optional): Tolerance, in drawing units. Examples: {type:'symmetric', value:0.05} gives ±0.05; {type:'deviation', upper:0.1, lower:0} gives +0.1/0; {type:'limits', high:25.05, low:24.95}; {type:'fit', fit:'H7'} (add show:'symbol'|'deviation'|'limits'; an ANSI B4.1 inch class is written 'RC4 hole' or 'RC4 shaft'); {type:'basic'} boxed; {type:'reference'} in brackets; {type:'min'} or {type:'max'}.
- `dual` (optional): Dual dimension: add the value in the other unit (inch or mm) in square brackets. Set the whole drawing with set_standard(settings={dual: true}).
- `not_to_scale` (optional): Underline the value: this dimension is not drawn to scale.
- `prefix` (optional): Text before the value, for example '2X ' or '⌀'.
- `suffix` (optional): Text after the value, for example ' TYP'.
- `text` (optional): Replace the whole text. '<>' stands for the measured value.
- `decimals` (optional): Decimal places. Leave out to show the model value exactly.

**`add_arc_length_dimension`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `feature` (required): An arc id from list_features.
- `symbol` (optional): Where the arc symbol goes: 'over' the value (ASME Y14.5, the default on an ASME drawing) or 'before' it (ISO 129-1, the default on an ISO drawing).
- `tolerance` (optional): Tolerance, in drawing units. Examples: {type:'symmetric', value:0.05} gives ±0.05; {type:'deviation', upper:0.1, lower:0} gives +0.1/0; {type:'limits', high:25.05, low:24.95}; {type:'fit', fit:'H7'} (add show:'symbol'|'deviation'|'limits'; an ANSI B4.1 inch class is written 'RC4 hole' or 'RC4 shaft'); {type:'basic'} boxed; {type:'reference'} in brackets; {type:'min'} or {type:'max'}.
- `dual` (optional): Dual dimension: add the value in the other unit (inch or mm) in square brackets. Set the whole drawing with set_standard(settings={dual: true}).
- `not_to_scale` (optional): Underline the value: this dimension is not drawn to scale.
- `prefix` (optional): Text before the value, for example '2X ' or '⌀'.
- `suffix` (optional): Text after the value, for example ' TYP'.
- `text` (optional): Replace the whole text. '<>' stands for the measured value.
- `decimals` (optional): Decimal places. Leave out to show the model value exactly.

**`add_taper_callout`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `target` (required): A taper from describe_model (T1), or a sloping straight edge. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `kind` (optional): conical: change of diameter per length on a round part. slope: rise per length of an inclined flat. Default conical.
- `ratio` (optional): The ratio text, for example '1:10'. Leave out to work it out from the model.

**`add_angular_dimension`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `line_a` (optional): First straight edge id.
- `line_b` (optional): Second straight edge id.
- `vertex` (optional): Instead of two edges: the corner point of the angle, for example a centre hole or '@0,0'. Use with from and to.
- `from` (optional): With vertex: the point the angle starts at.
- `to` (optional): With vertex: the point the angle ends at.
- `flip_a` (optional): Measure from the other side of the first edge (gives 180° minus the angle).
- `flip_b` (optional)
- `radius` (optional): Arc radius on paper in mm. Leave out for automatic.
- `tolerance` (optional): Tolerance, in drawing units. Examples: {type:'symmetric', value:0.05} gives ±0.05; {type:'deviation', upper:0.1, lower:0} gives +0.1/0; {type:'limits', high:25.05, low:24.95}; {type:'fit', fit:'H7'} (add show:'symbol'|'deviation'|'limits'; an ANSI B4.1 inch class is written 'RC4 hole' or 'RC4 shaft'); {type:'basic'} boxed; {type:'reference'} in brackets; {type:'min'} or {type:'max'}.
- `dual` (optional): Dual dimension: add the value in the other unit (inch or mm) in square brackets. Set the whole drawing with set_standard(settings={dual: true}).
- `not_to_scale` (optional): Underline the value: this dimension is not drawn to scale.
- `prefix` (optional): Text before the value, for example '2X ' or '⌀'.
- `suffix` (optional): Text after the value, for example ' TYP'.
- `text` (optional): Replace the whole text. '<>' stands for the measured value.
- `decimals` (optional): Decimal places. Leave out to show the model value exactly.

**`add_hole_callout`**

- `view` (required): A view that shows the hole as a circle.
- `hole` (required): Hole id (H3) or pattern id (P1) from describe_model.
- `count` (optional): Default: the number of holes in the pattern.
- `lines` (optional): Extra text lines, for example 'EQ SP ON ⌀70 BC'.
- `finish` (optional): Surface texture symbol at the end of a line of the callout, by line number: {'1': '1.6'} puts Ra 1.6 after the first line (the hole), {'2': {ra: '0.8', machining: 'required'}} after the counterbore line.
- `spotface` (optional): Call the recognised counterbore a spotface (⌴SF ⌀): a shallow clean-up cut whose depth is not given.
- `tolerance` (optional): Tolerance, in drawing units. Examples: {type:'symmetric', value:0.05} gives ±0.05; {type:'deviation', upper:0.1, lower:0} gives +0.1/0; {type:'limits', high:25.05, low:24.95}; {type:'fit', fit:'H7'} (add show:'symbol'|'deviation'|'limits'; an ANSI B4.1 inch class is written 'RC4 hole' or 'RC4 shaft'); {type:'basic'} boxed; {type:'reference'} in brackets; {type:'min'} or {type:'max'}.
- `text` (optional): Replace the whole callout text (use \n between lines).

**`add_thread_callout`**

- `view` (required): A view that shows the hole as a circle.
- `hole` (required): Hole id or pattern id. describe_model gives a thread_hint when the hole matches a tap drill size.
- `thread` (optional): For example 'M6x1 - 6H' or '1/4-20 UNC - 2B'. May be left out when the model was handed over with its thread data (handoff_details lists them).
- `thread_depth` (optional): Full thread depth in model mm. Leave out to use the hole depth.
- `show_drill` (optional): Add a line with the tap drill diameter and depth.
- `count` (optional)
- `lines` (optional): Extra text lines, for example 'EQ SP ON ⌀70 BC'.

**`add_chamfer_callout`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `edge` (required): An edge of the chamfer.
- `size` (optional)
- `angle` (optional)
- `text` (optional)

**`set_tolerance`**

- `item` (required): Dimension id, for example d3.
- `tolerance` (required): Tolerance, in drawing units. Examples: {type:'symmetric', value:0.05} gives ±0.05; {type:'deviation', upper:0.1, lower:0} gives +0.1/0; {type:'limits', high:25.05, low:24.95}; {type:'fit', fit:'H7'} (add show:'symbol'|'deviation'|'limits'; an ANSI B4.1 inch class is written 'RC4 hole' or 'RC4 shaft'); {type:'basic'} boxed; {type:'reference'} in brackets; {type:'min'} or {type:'max'}.

**`add_outline_table`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `feature` (required): The curved edge (a curve, arc or line id from list_features).
- `stations` (optional): How many points along the edge, ends included. Default 8.
- `origin_x` (optional): Where X is measured from. Default 'left'. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `origin_y` (optional): Where Y is measured from. Default 'bottom'.
- `x` (optional)
- `y` (optional)

**`add_hole_table`**

- `view` (required): A view that shows the holes as circles.
- `origin_x` (optional): Where X is measured from. Default 'left' (the left edge of the view). A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `origin_y` (optional): Where Y is measured from. Default 'bottom'.
- `x` (optional): Sheet mm to the table's left edge. Default: top left of the sheet.
- `y` (optional): Sheet mm to the table's top edge.
- `decimals` (optional): Decimal places of the X and Y positions, shown in full. Default: the drawing's usual places.
- `title` (optional): Your own heading for the table, in place of the automatic one.

**`add_leader_note`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `target` (required): A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `text` (required): Use \n between lines.
- `end` (optional): One of: arrow, dot.
- `box` (optional)
- `all_around` (optional): Draw the all-around circle at the bend of the leader: the note applies all around the outline.

**`add_note`**

- `text` (required)
- `x` (required): Sheet mm from the left.
- `y` (required): Sheet mm from the bottom.
- `sheet` (optional): Sheet id, for example S1. Leave out for the first sheet.
- `height` (optional): Text height in mm.
- `anchor` (optional): One of: top_left, bottom_left, center, left, right, top, bottom.
- `box` (optional)
- `max_width` (optional): Wrap lines longer than this many mm.

**`add_table`**

- `rows` (required): Rows of cell texts, heading row first. A line break (\n) in a cell starts a new line; the row grows to fit.
- `x` (required): Sheet mm from the left to the table's left edge.
- `y` (required): Sheet mm from the bottom to the table's top edge.
- `title` (optional)
- `sheet` (optional): Sheet id, for example S1. Leave out for the first sheet.
- `height` (optional): Text height in mm.
- `col_widths` (optional): Column widths in mm. Leave out to fit the text.
- `grid` (optional): full: every cell boxed. rows: lines between rows only. outline: top, heading and bottom lines.
- `align` (optional): Alignment per column.
- `spans` (optional): Cells that cover several columns, each [row, first column, number of columns], counted from 0. For a group heading over columns 1 to 3 of the first row: [[0, 1, 3]] (leave the covered cells empty).
- `header_rows` (optional): How many rows at the top are headings. Default 1.

**`set_general_notes`**

- `lines` (required): One note per entry, without numbers. An empty list removes the notes.
- `sheet` (optional): Sheet id, for example S1. Leave out for the first sheet.
- `x` (optional)
- `y` (optional)
- `max_width` (optional): Wrap notes longer than this many mm. Default: the free width up to the title block or border.

**`add_gdt_frame`**

- `characteristic` (required): One of: position, flatness, straightness, circularity, cylindricity, perpendicularity, parallelism, angularity, concentricity, symmetry, circular_runout, total_runout, profile_line, profile_surface.
- `tolerance` (required): The tolerance value as text, for example '0.05'.
- `datums` (optional): Datum letters in order, for example ['A', 'B']. Write 'B(M)' for a modifier.
- `diameter_zone` (optional): Put ⌀ before the value (cylindrical tolerance zone).
- `modifiers` (optional): M maximum material, L least material, P projected zone, F free state, T tangent plane, U unequally disposed profile, S regardless of feature size (older drawings), E envelope, I independency, A median feature (ISO), and the ISO 1101 letters CZ common zone, UZ unequally disposed zone (write 'UZ+0.05'), LD minor / MD major / PD pitch diameter, ST statistical tolerance, CF continuous feature, TRANSLATION (after a datum letter, write 'B(TRANSLATION)'), DYNAMIC dynamic profile. Other text, such as a projected height, is shown as written.
- `lower` (optional): Composite frame: a second row under the first sharing the symbol, for the tighter tolerance within the pattern or profile. Example {tolerance: '0.05', datums: ['A']}. Takes tolerance, datums, diameter_zone, modifiers. For three segments, set 'more' inside it to a further {tolerance, datums}.
- `datum` (optional): The toleranced feature is itself a datum: this letter hangs in a box from the frame (combined feature control frame and datum feature symbol).
- `between` (optional): The tolerance applies between two labelled points, for example ['C', 'D']: shown under the frame with the between symbol. Label the points with add_note.
- `from_to` (optional): With between: use the from-to arrow instead (a tolerance that changes from the first point to the second).
- `note` (optional): A word lettered under the frame, such as BOUNDARY, 'SEP REQT', or the ISO 1101 indications LE (line element), NC (not convex), ACS (any cross-section).
- `above` (optional): Text lettered above the frame, for example '6x' or '2x ⌀10 H7'.
- `indicators` (optional): ISO 1101 indicators drawn against the right end of the frame, each {type, symbol, datum}: type is 'intersection_plane' (pointed left end), 'orientation_plane' (pointed both ends), 'direction_feature' (arrow) or 'collection_plane' (circle); symbol is parallelism, perpendicularity, angularity, symmetry or circular_runout; datum is the letter. Example [{type: 'intersection_plane', symbol: 'parallelism', datum: 'B'}].
- `all_around` (optional): With a leader to a feature: the all-around circle at the bend of the leader (profile all around).
- `all_over` (optional): With a leader to a feature: two circles at the bend, meaning the tolerance applies all over the part.
- `on` (optional): Id of the dimension or hole callout to hang the frame under.
- `view` (optional): View id, for example V1 (list_items shows the views).
- `target` (optional): Or: a feature to point at with a leader. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `x` (optional)
- `y` (optional)

**`add_datum`**

- `letter` (required)
- `view` (optional): View id, for example V1 (list_items shows the views).
- `target` (optional): The edge that is the datum surface. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `on` (optional): Or: a linear dimension id, to make the centre plane or axis of that size the datum.
- `leader` (optional): Put the symbol on a leader to the surface, with its triangle on the surface, where there is no room on the outline.

**`add_datum_target`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `target` (required): Where the target is. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `label` (required): Datum letter and number, for example A1.
- `size` (optional): Contact area shown in the top half, for example '⌀6' or '10 X 10'. Leave out for a point.
- `form` (optional): point: a cross (default). line: a phantom line from target to 'to'. area: a hatched phantom circle of the stated size.
- `to` (optional): For form 'line': the other end. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `movable` (optional): Movable datum target (the symbol gets a pointed beak).

**`add_weld_symbol`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `target` (required): The joint line. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `weld` (optional): Weld type. Default fillet.
- `contour` (optional): Finished shape of the weld face, drawn beyond the symbol.
- `finish_method` (optional): How the weld face is finished, lettered beyond the contour: G grind, M machine, C chip, H hammer, R roll, U unspecified.
- `groove_angle` (optional): Groove angle, lettered beyond the symbol, for example '60°'.
- `root_opening` (optional): Root opening (or depth of filling for a plug weld), lettered inside the symbol, for example '3'.
- `count` (optional): Number of spot, seam, stud, plug or slot welds, shown in parentheses.
- `more_lines` (optional): Further reference lines for a sequence of operations, in the order they are made after the first: each {weld, side, size, length}.
- `method` (optional): With weld 'examine': the nondestructive examination method letters in place of a weld symbol, for example VT, PT, MT, RT, UT.
- `supplementary` (optional): Supplementary symbols (AWS A2.4 Figure 4.2), drawn on the side of the reference line away from the weld symbol; the spacer sits on the line.
- `size` (optional): Leg size or depth of preparation, shown left of the symbol, for example '6'.
- `length` (optional): Length, or length-pitch for an intermittent weld, shown right of the symbol, for example '50-150'.
- `side` (optional): arrow: weld on the side the arrow touches (symbol below the line). other: the far side (symbol above). both: both sides.
- `all_around` (optional): Weld all around the joint (circle at the bend of the leader).
- `field` (optional): Field weld, made at site (flag at the bend).
- `tail` (optional): Process or specification in the tail, for example 'GTAW' or 'WPS-12'.

**`add_balloon`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `target` (required): A feature or point on the part. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `number` (required): Item number, matching the parts list.
- `end` (optional): arrow on an edge (default) or dot on a surface.

**`add_parts_list`**

- `rows` (optional): One row per part, in column order: item, part number, description, quantity, material. Leave out to fill the list from the part names and quantities in the STEP assembly file (describe_model lists them under 'parts').
- `columns` (optional): Column headings. Default: ITEM, PART NO, DESCRIPTION, QTY, MATERIAL.
- `sheet` (optional): Sheet id, for example S1. Leave out for the first sheet.

**`add_symmetry_marks`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `axis` (optional): Direction of the line of symmetry in the view. Default vertical.
- `through` (optional): A point the line passes through. Default: the centre of the part. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.

**`add_axis_symbol`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `at` (required): Where the axes start, usually the datum origin. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `labels` (optional): Names for the model X, Y and Z axes. Default X, Y, Z.
- `length` (optional): Arrow length in sheet mm. Default 10.
- `x_axis` (optional): For a frame not lined up with the model: the model direction [x, y, z] of the frame's X axis. Give y_axis too.
- `y_axis` (optional): The model direction of the frame's Y axis; Z follows.

**`add_level`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `target` (required): A point on the surface. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `text` (optional): The level to show. Leave out to show the height in this view, measured from 'zero'.
- `zero` (optional): The feature whose height counts as zero. Default: the centre of the part. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `form` (optional): elevation: on a side view or section (default). plan: on a view from above, where the point is marked with a cross and the level is given as text.

**`add_projected_zone`**

- `view` (required): A view that shows the hole from the side.
- `start` (required): Where the hole axis meets the surface the zone projects from. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `height` (required): Projected height in model mm.
- `direction` (optional): Which way the zone projects in this view. Default up.

**`add_chain_line`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `from` (required): Where the length starts. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `to` (required): Where it ends. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `offset` (optional): Distance from the surface in sheet mm. Default 1.5.

**`add_surface_finish`**

- `view` (optional): View id, for example V1 (list_items shows the views).
- `target` (optional): The edge that shows the surface: an edge id such as E14 from list_features.
- `ra` (optional): Roughness, for example '1.6' (shown as Ra 1.6).
- `text` (optional): Or the full text, for example 'Rz 6.3'.
- `machining` (optional): required: bar across the symbol. prohibited: circle. any: plain tick.
- `leader` (optional)
- `requirements` (optional): Full requirement rows, one per line under the symbol's line, each written 'transmission band / parameter and limit / evaluation length / calculation type' with the parts you need, for example ['0.8 / Ra 3.2', '2.5 / Wt 0.8'] or ['0.0025(G) - 0.8(G) / Ra 0.1 - 0.4 / 4'].
- `band` (optional): With ra: transmission band or cutoff written before it, for example '0.8' gives '0.8 / Ra 1.6'.
- `evaluation` (optional): With ra: evaluation length written after it, as a number of samples or a length.
- `all_around` (optional): The requirement applies all around the outline: one circle where the long leg meets the line.
- `all_over` (optional): The requirement applies all over the part: two circles.
- `operations` (optional): Earlier operations that share this symbol's leader, first operation first (ASME Y14.36 Figure 6-2 b): each a process word such as 'MILL', or {process, ra, requirements, lay, machining}. The symbol itself is the last operation. Example: operations=['MILL', 'GRIND'], process='LAP'.
- `label` (optional): A letter over the symbol, for a requirement spelled out against the same letter in a note.
- `x` (optional): Without view and target: stand the symbol free on the sheet at x, y (its point), for example after a general note 'UOS ALL SURFACES' or in a note that defines a lettered symbol.
- `y` (optional)
- `sheet` (optional)
- `process` (optional): Production method or coating lettered with the symbol, for example 'GRIND' or 'LAP'.
- `lay` (optional): Direction of the surface pattern, shown by its lay symbol beside the value.

**`add_center_marks`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `features` (optional): Hole ids (H1), diameters (D2) or 'axis' for the main axis of a turned part. Leave out for all.

**`add_bolt_circle`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `pattern` (required): Pattern id from describe_model, for example P1.

**`add_standard_views`**

- `views` (optional): Default: front, top, right, iso.
- `sheet` (optional): Sheet id, for example S1. Leave out for the first sheet.
- `scale` (optional): 1 is full size, 0.5 is 1:2, 2 is 2:1. Leave out to choose automatically.
- `gap` (optional): Space between views in mm, for the dimensions that go there. Default 45; use 60 to 80 when a view will carry a tall stack of dimensions.

**`add_view`**

- `direction` (required): One of: front, top, right, left, bottom, back, iso, iso_left, iso_back, iso_bottom.
- `x` (required): Sheet mm from the left edge to the view centre.
- `y` (required): Sheet mm from the bottom edge to the view centre.
- `scale` (optional)
- `sheet` (optional): Sheet id, for example S1. Leave out for the first sheet.
- `show_hidden` (optional)
- `shaded` (optional)
- `eye` (optional): For a pictorial view from any direction: the model direction [x, y, z] from the part to the viewer. Use with up.
- `up` (optional): With eye: the model direction [x, y, z] that points up on the sheet.

**`add_section_view`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `through` (required): Where the cutting line passes: A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm. For an OFFSET section, give several features separated by commas (for example 'H1, H4, H7'): the cutting plane steps sideways to pass through each.
- `cut` (optional): Direction of the cutting line in the parent view. 'inclined' with angle gives an auxiliary section looking square at a sloping cut.
- `angle` (optional): For cut 'inclined': the direction of the cutting line in degrees from horizontal in the parent view.
- `kind` (optional): full: the usual section view. removed: only the cut face, placed anywhere on the sheet. revolved: only the cut face, drawn in thin line on the parent view where it is cut.
- `aligned_through` (optional): ALIGNED section: an off-centre feature (a hole on a bolt circle, a spoke) that the cutting line bends to pass through; that half of the part is swung into line so the feature shows at its true distance. 'through' is then the centre. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `look` (optional): Way the arrows point (the viewing direction).
- `label` (optional): Section letter. Default: next free letter.
- `half` (optional): Half section of a symmetrical part: only this half (as seen in the parent view, along the cutting line) is shown cut open, the other half stays an outside view. top/bottom for a vertical cut, left/right for a horizontal cut. The cut must pass through the centre.
- `x` (optional)
- `y` (optional)
- `scale` (optional)

**`set_unhatched`**

- `view` (required): A section view.
- `around` (optional): The middle of the region to leave unhatched. A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `width` (optional): Width of the region in model mm.
- `height` (optional): Height of the region in model mm.
- `clear` (optional): Hatch everything again.

**`add_broken_out_section`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `center` (required): Centre of the window: A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `width` (required): Window width in model mm.
- `height` (required): Window height in model mm.
- `depth` (required): How deep to cut, in model mm, from the point of the part nearest the viewer.

**`break_view`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `axis` (optional): horizontal: leave out the stretch between two positions across the view (a long shaft lying sideways). vertical: between two heights.
- `start` (optional): Where the left-out stretch begins, in view mm (list_features shows view coordinates).
- `end` (optional): Where it ends.
- `remove` (optional): Remove all breaks from the view.

**`add_detail_view`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `center` (required): Centre of the detail circle: A feature id from list_features (E12, F7.s1), a hole id (H3), or 'left', 'right', 'top', 'bottom' for the outermost point of the view. Add .start .end .mid .left .right .top .bottom to pick a point on the feature (E12.end, E40.left). '@x,y' is a free point in view mm.
- `radius` (required): Circle radius in model mm.
- `scale` (required): Scale of the detail, for example 2 or 5.
- `x` (optional)
- `y` (optional)
- `label` (optional)

**`add_auxiliary_view`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `edge` (required): The sloping straight edge in that view, for example E12.
- `x` (optional)
- `y` (optional)
- `label` (optional)

**`repeat_view`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `items` (optional): Ids of the dimensions that go to the new view. Leave out for all angles.
- `what` (optional): What the new view is for, as lettered under it. Default ANGLES.
- `sheet` (optional): Sheet the new view goes on. Leave out for the same sheet.

**`move_view`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `x` (optional)
- `y` (optional)
- `dx` (optional): Shift right by this many mm.
- `dy` (optional): Shift up by this many mm.

**`space_views`**

- `sheet` (optional): Sheet id, for example S1. Leave out for the first sheet.

**`set_view`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `scale` (optional)
- `show_hidden` (optional)
- `shaded` (optional)
- `tangent_edges` (optional)
- `label` (optional): A name lettered under the view ('B' letters VIEW B). '' takes the name off again.
- `lines` (optional): 'outline' draws only the outside shape and through openings. Use it where many close edges would print as a black band (a lamination stack, a knurl, a thread).
- `line_weight` (optional): Visible line width in mm for this view only. 0 returns to the drawing's standard width.
- `half` (optional): Half view of a symmetrical part: show only this half, ended at the centre line, which gets its symmetry marks. 'none' shows the whole view again.

**`add_overlay`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `path` (required): Full path of the other .step or .iges file.
- `line` (optional): Line type. Default phantom.
- `lines` (optional): 'outline' draws only the other model's outside shape.
- `weight` (optional): Line width in mm. Default thin.
- `offset` (optional): Move the other model by [x, y, z] model mm before drawing it.
- `axis` (optional): With angle: the model direction [x, y, z] through the origin to turn the other model about, before the offset.
- `angle` (optional): Degrees to turn about axis.
- `count` (optional): Draw this many copies in a row, each moved on by pitch.
- `pitch` (optional): With count: the step [dx, dy, dz] in model mm from one copy to the next.

**`remove_overlay`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `path` (optional)

**`delete_view`**

- `view` (required): View id, for example V1 (list_items shows the views).

**`set_standard`**

- `standard` (optional): One of: ASME, ISO.
- `units` (optional): One of: mm, inch.
- `settings` (optional): Style settings in paper mm, for example {text_h: 3.5, arrow_len: 3, first_offset: 10, stack_gap: 7, decimal_marker: ','}. Also dual: true (every length also shown in the other unit in brackets), dual_decimals, fraction: 16 (inch drawings in common fractions to that denominator; 0 for decimals), angle_format: 'dms' (degrees, minutes, seconds) or 'decimal', and terminator: 'filled', 'open', 'oblique' or 'dot' (the ends of dimension lines; ISO 129-1 allows all four, ASME uses filled arrows).

**`add_sheet`**

- `size` (optional): A4, A3, A2, A1, A0, A, B, C, D, E or CUSTOM.
- `orientation` (optional): One of: landscape, portrait.
- `width_mm` (optional)
- `height_mm` (optional)

**`set_sheet_size`**

- `sheet` (optional): Sheet id, for example S1. Leave out for the first sheet.
- `size` (required): A4, A3, A2, A1, A0, A, B, C, D, E or CUSTOM.
- `orientation` (optional): One of: landscape, portrait.
- `width_mm` (optional)
- `height_mm` (optional)

**`delete_sheet`**

- `sheet` (required): Sheet id, for example S1. Leave out for the first sheet.

**`set_title_block`**

- `fields` (required): Field name to text, for example {title: 'PUMP SHAFT', drawing_no: 'PMP-1021', material: '4140 STEEL', drawn_date: '2026-12-12'}. An empty text blanks a field, including one the template fills in (such as drawn_by). Scale, size, sheet and units fill themselves in unless set. 'logo' takes the full path of a picture (.png, .jpg, .bmp, .gif) that is drawn in place of the company name; an empty text removes it.
- `keep` (optional): Also start this person's new drawings with the company, drawn_by and tolerances this block now has. Only when they ask for it or agree.

**`set_title_design`**

- `design` (optional): standard: the full block with tolerance box and signatures, 190 x 56 mm. iso7200: 180 x 36 mm after ISO 7200, no tolerance box. compact: 120 x 30 mm for small sheets.
- `file` (optional): Full path of a .yaml title block design of your own, instead of design. It lists the block's width_mm and height_mm and its fields, each with id, label, x, y, w, h (mm from the block's lower-left corner) and font_size_mm.
- `placement` (optional): The corner of the sheet the title block sits in. Default bottom_right, the usual place. With the block at the top right, the revision table moves to the top left.

**`add_revision`**

- `rev` (required)
- `description` (required)
- `date` (optional)
- `by` (optional)

**`remove_revision`**

- `rev` (required): The revision letter or number of the line to remove.

**`new_drawing`**

- `standard` (optional): ASME Y14.5 (text reads horizontally, in a break in the dimension line) or ISO 129 (text above the line). Default ASME.
- `units` (optional): Units shown on the drawing. The model is always read in millimetres. Default mm.
- `sheet_size` (optional): A4, A3, A2, A1, A0 (ISO) or A, B, C, D, E (ANSI), or CUSTOM. Default A3.
- `orientation` (optional): One of: landscape, portrait.
- `projection` (optional): Default: third angle for ASME, first angle for ISO.
- `width_mm` (optional)
- `height_mm` (optional)
- `template` (optional): Start from a saved template instead: its sheets, standard, units, lettering, title block and standing notes (list_templates names them; a full path to a .dsdt file also works). The other settings are then left out.

**`save_template`**

- `name` (required): A name for the template, for example 'A3 ISO company sheet'.
- `keep_fields` (optional): Also keep the entries that normally belong to one drawing (title, drawing number, revision, dates, mass). Default false.
- `overwrite` (optional): Replace a template of the same name. Default false.

**`delete_template`**

- `name` (required): The template's name, from list_templates.

**`import_model`**

- `path` (required): Full path of a .step, .stp, .iges or .igs file.
- `front` (optional): Where the viewer stands for the front view. Default -Y (Fusion's front with Z up).
- `up` (optional): Which model axis points up in the front view. Default +Z.
- `projection` (optional): How view lines are computed. 'exact' is true geometry (best for single parts, slow on big models). 'fast' works from a fine mesh and handles assemblies of thousands of bodies in seconds. Default auto: fast for assemblies and very detailed parts.
- `features` (optional): Recognise holes, diameters, fillets and so on. Default auto: on, except for very large assemblies.

**`reimport_model`**

- `path` (optional): Path of the revised file. Leave out to re-read the same file.

**`open_drawing`**

- `path` (required)

**`save_drawing`**

- `path` (optional)

**`export_drawing`**

- `path` (required): Output file. The ending picks the format: .pdf .dxf .svg .png
- `sheet` (optional): One sheet id, for example S2. Leave out for all sheets: a PDF holds them all as pages; PNG, SVG and DXF write one file per sheet, named with -sheet1, -sheet2 when there are several.
- `dpi` (optional): PNG resolution. Default 200.
- `markups` (optional): Draw the review marks with their numbers on it: a marked-up proof, not the finished drawing. Default false: an export never shows them.

**`save_set`**

- `path` (required): The set file to write, ending in .dset.
- `drawings` (required): Paths of the .dsd files, first page first. Stored relative to the set file.
- `title` (optional): Title of the set, used for the PDF.

**`export_set`**

- `drawings` (optional): Paths of the .dsd files, first page first.
- `set` (optional): Or: a set file (.dset) written by save_set, which lists the drawings and the title.
- `path` (required): Output .pdf file.
- `title` (optional): Title stored in the PDF.
- `number_pages` (optional): Fill each title block's SHEET box as 'n OF total' across the whole set (unless the drawing sets its own). Default true.

**`list_features`**

- `view` (required): View id, for example V1 (list_items shows the views).
- `kinds` (optional)
- `include_hidden` (optional): Also list features drawn as hidden lines. Default false.
- `min_length` (optional): Skip straight edges shorter than this (model mm).
- `limit` (optional): Most features to return. Default 200.

**`list_items`**

- `sheet` (optional): Sheet id, for example S1. Leave out for the first sheet.
- `view` (optional): Only items of this view.

**`render_preview`**

- `sheet` (optional): Sheet id, for example S1. Leave out for the first sheet.
- `dpi` (optional): Resolution. Default 100 for a whole sheet; use 250 to 400 with a region to read small text.
- `region` (optional): [x0, y0, x1, y1] in sheet mm from the lower-left corner.
- `around` (optional): A view id or item id to zoom on.
- `margin` (optional): Extra mm around 'around'. Default 15.
- `highlight` (optional): Item ids to draw in red.
- `markups` (optional): Also draw the person's review marks with their numbers (red: open, amber: question asked, green: done), to see where each one is. Default false.

**`check_drawing`**

- `sheet` (optional): Sheet id, for example S1. Leave out for the first sheet.
- `items` (optional): Only report findings that involve these item ids (for a quick look after moving one thing).

**`get_guide`**

- `topic` (optional): One of: dimensioning, standards, fusion, review.
- `section` (optional): A section heading or a word to look for, for example 'Shaft', 'Choosing datums', 'Fits', 'Geometric tolerances', 'position'. Leave out for the whole guide.

**`list_standards`**

- `document` (optional): A document id, to get its table of contents. Leave out to list the documents.

**`add_standard`**

- `file` (required): The .md or .pdf file, for example 'D:/standards/company-rules.md'.
- `title` (optional): Its title with the edition, for example 'ASME Y14.5-2018 Dimensioning and Tolerancing'. Left out, the title in the file or its name.
- `family` (optional): Who issued it: ASME, ISO, Company ... or Textbook for a book, which ranks behind the standards.
- `replace` (optional): Put it in place of a document of the same name that was added before. Default false.

**`search_standards`**

- `query` (required): Words to look for, for example 'radius centre not located', 'datum target area', 'equally spaced features'.
- `document` (optional): Search one document only. Leave out to search all.
- `limit` (optional): How many passages to return. Default 6.

**`read_standard`**

- `document` (required): Document id from list_standards, for example 'iso-129-1'.
- `section` (optional): A section number ('7.3') or words of its title ('Radii'). It comes with its sub-sections.
- `page` (optional): Or a page number.

**`show_standard_page`**

- `document` (required): Document id from list_standards, for example 'iso-129-1'.
- `page` (required)

**`tolerance_stack`**

- `dimensions` (required): Dimension ids along the chain, for example ['d1', 'd2', '-d3']; a minus sign for one that runs back the other way.
- `general` (optional): The general tolerance, plus and minus in drawing units, for dimensions with none of their own.

**`lookup_fit`**

- `size_mm` (required): Nominal size in millimetres, up to 3150 for ISO classes; ANSI inch classes run to 19.69 in (500 mm).
- `fit` (required): An ISO class such as 'H7' or 'k6', an ISO pair such as 'H7/g6', or an ANSI B4.1 inch class such as 'RC4', 'LC2', 'LT3', 'LN2' or 'FN1'.

**`find_rule`**

- `query` (optional): Words to look for, for example 'radius leader' or 'section ribs'. Leave out to list a whole topic.
- `topic` (optional): One of: views, sections, lines, dimensions, holes, tolerances, gdt, symbols, sheet, assemblies.
- `tool` (optional): Only rules that this tool draws, for example 'add_hole_callout'.
- `check` (optional): The rule behind a check_drawing finding, by its code, for example 'LEADER_FLAT'.
- `limit` (optional): How many to return. Default 8.

**`get_rule`**

- `id` (required): Rule id from find_rule, for example 'radius'.

**`show_rule_example`**

- `id` (required): Rule id from find_rule, for example 'radius'.
- `svg` (optional): Return the figure as SVG text as well as the picture. Default false.

**`list_figures`**

- `document` (required): Document id from list_standards, for example 'asme-y14-5'.
- `query` (optional): A figure number such as '7-12', or words from its title. Leave out for all.

**`show_figure`**

- `document` (required): Document id from list_standards, for example 'asme-y14-5'.
- `figure` (required): The figure number as list_figures gives it, for example '4-35'.

**`move_item`**

- `item` (required): Item id from list_items.
- `side` (optional): Linear dimension: top, bottom, left or right of its view.
- `offset` (optional): Linear dimension: mm from the view outline to the dimension line.
- `text_shift` (optional): Linear dimension: slide the text along the line by this many mm.
- `angle` (optional): Leader: direction in degrees (0 right, 90 up). For a circle it is the point of the circle the arrow touches.
- `length` (optional): Leader: length in mm from the arrow to the shoulder. Angular dimension: arc radius.
- `x` (optional)
- `y` (optional)
- `auto` (optional): Forget manual placement and let the program place the item again.
- `through` (optional): For a radius: bring the leader from the open side of the arc through its centre to the arc, so the radius of an inside corner can be lettered clear of the part. angle is then where the text stands; without angle and length the leader keeps its length.
- `sheet` (optional): The sheet the item is on, for the ids every sheet has of its own ('notes', 'parts_list'): move_item(item='notes', sheet='S2', x=.., y=..). Leave out for any other item.

**`edit_item`**

- `item` (required)
- `changes` (required): Setting to new value, for example {suffix: ' TYP'} or {text: 'M8x1.25 - 6H'}. null removes a setting.
- `sheet` (optional): The sheet the item is on, for the ids every sheet has of its own ('notes', 'parts_list'): move_item(item='notes', sheet='S2', x=.., y=..). Leave out for any other item.

**`delete_item`**

- `item` (required)
- `sheet` (optional): The sheet the item is on, for the ids every sheet has of its own ('notes', 'parts_list'): move_item(item='notes', sheet='S2', x=.., y=..). Leave out for any other item.

**`open_for_review`**

- `message` (optional): A line for the person, shown in the answer you relay (for example what to look at first).
- `path` (optional): Where to save the drawing (.dsd) when it has not been saved before.

**`list_markups`**

- `status` (optional): Only marks with this status. Default all.

**`reply_markup`**

- `number` (required): The number of the mark, from list_markups.
- `text` (required): What was done, in a sentence, for example 'Moved the 45 dimension below the view and added the R3 callout.'
- `done` (optional): False to leave the mark open, when only part of it is done yet. Default true.

**`ask_markup`**

- `number` (required): The number of the mark, from list_markups.
- `question` (required): The question, with the choices where there are some, for example 'Tolerance on the 25 bore: H7, or the general tolerance?'

**`delete_markup`**

- `number` (required): The number of the mark, from list_markups.

**`clear_markups`**

- `status` (optional): Which marks to remove. Default done.

## What the rule check tests

Errors must be fixed. Warnings are advice.

| Code | Meaning |
| --- | --- |
| `NOT_DRAWN` | An item lost its feature or view and is not drawn. |
| `TEXT_ON_PART` | Text touches a part line (visible or hidden). |
| `TEXT_INSIDE_OUTLINE` | Dimension or note text sits on the part instead of outside its outline. |
| `TEXT_OVERLAP` | Two pieces of text overlap. |
| `TEXT_ON_LINE` | Text is crossed by another item's dimension, extension, leader or centre line. |
| `DIM_INSIDE_OUTLINE` | A dimension line lies on the part instead of outside its outline. |
| `DIMLINE_CROSSES_PART` | A dimension line crosses a part line. |
| `DIMLINES_CROSS` | Two dimension lines cross. |
| `EXT_CROSSES_PART` | An extension line of an angular dimension runs through part lines to reach its arc. |
| `EXT_CROSSES_DIMLINE` | An extension line crosses another dimension line (shorter dimensions belong nearer the part). |
| `LEADER_CROSSES_DIM` | A leader crosses a dimension line or another leader. |
| `LEADER_CROSSES_TEXT` | A leader or dimension line runs through another item's text, or a leader through its own. |
| `ARROW_AT_CORNER` | The arrow of a tolerance frame or a texture symbol ends in a corner, between two faces. |
| `LEADER_ALONG_LINE` | A leader runs along the line it points at. |
| `LEADER_FLAT` | A leader is nearly horizontal or nearly vertical. |
| `LEADER_NO_SHOULDER` | A leader has no horizontal shoulder at its text. |
| `LEADER_ACUTE` | A leader doubles back on its shoulder at an acute angle. |
| `LEADER_NOT_RADIAL` | A radius or diameter leader does not point through the arc centre. |
| `LEADER_OFF_ARC` | A radius or diameter leader does not land on the real arc. |
| `LEADER_CROSSES_PART` | A leader crosses more part lines than it needs to. |
| `LEADER_THROUGH_PART` | A leader reaches its edge from inside the part instead of from outside. |
| `LEADER_SHORT` | A leader is so short that it is nearly all arrowhead. |
| `ARROW_ON_NOTHING` | The arrow of a leader touches no line. |
| `LEADER_LONG` | A leader is much longer than it needs to be. |
| `SPACING_FIRST` | The first dimension line, or the arc of an angle, is too close to the part outline. |
| `SPACING_STACK` | Stacked dimension lines are too close together. |
| `ARROW_ON_OPENING` | In a section an arrow points at the open mouth of a hole instead of at the surface beside it. |
| `ARC_SYMBOL_MIXED` | The arc symbol stands over one arc length and before another in the same drawing. |
| `DATUM_ON_ARROW` | The triangle of a datum lies on the arrow of the dimension it belongs to. |
| `DIM_FAR` | A dimension line stands far out although the space inside it is empty. |
| `OFF_SHEET` | Something lies outside the sheet border. |
| `TITLE_OVERLAP` | Something overlaps the title block or the revision table. |
| `VIEW_OVERLAP` | A view overlaps another view, or an annotation sits on another view. |
| `VIEW_MISALIGNED` | A projected view is not lined up with the view it is projected from. |
| `SECTION_INCOMPLETE` | Bodies of an assembly are missing in a section because they could not be cut there. |
| `CLOSED_CHAIN` | A length that the other dimensions already give when they are added up is not in parentheses. |
| `ONLY_FOR_INFORMATION` | A size stands in parentheses, but nothing else on the drawing gives it. |
| `EDGE_NOT_SHOWN` | A dimension is taken to an edge that the view does not show. |
| `EXT_LONG` | An extension line runs through the view or across the cut face, though the dimension could stand on the other side without that. |
| `ANGLE_NOT_NEEDED` | An angle of 90° between lines drawn square to each other is dimensioned. |
| `DUPLICATE_DIMENSION` | The same size or position is dimensioned twice. |
| `HOLE_NOT_CALLED_OUT` | A hole or hole pattern has no size on the sheet. |
| `TITLE_FIELD_EMPTY` | A title block field that a released drawing needs is empty. |
| `TEXT_ON_BORDER` | Text sits on the zone marks of the sheet border. |
| `CENTER_MARK_MISSING` | A dimensioned view shows holes as circles but has no centre marks. |
| `DATUM_UNDEFINED` | A feature control frame refers to a datum letter that no datum on the drawing defines. |
| `POSITION_NOT_BASIC` | A position tolerance is used, but nothing on the drawing is located by basic dimensions. |
| `TEXT_NOT_DRAWABLE` | Text holds a character the lettering font does not have; it is drawn as a question mark. |
| `ST_NOTE_MISSING` | A statistical tolerance is used but the drawing has no note saying how such features are to be produced. |
| `NO_VIEWS` | The sheet has no views. |
| `CROWDED` | A view with its dimensions and label comes too close to the border, the title block, a note or another view. |
| `LAYOUT_UNEVEN` | The views are not evenly spaced between the borders, the title block and each other. |
| `EXT_NO_GAP` | An extension line runs along the outline without a visible gap. |
| `LINES_COINCIDE` | A thin line runs on top of a centre line, a centre mark or a cutting line. |
| `CENTER_LINE_ON_NOTHING` | A centre line stands for a hole that its view does not show. |
| `CENTER_LINE_MISSING` | A dimensioned view shows a hole from the side without a centre line. |
| `THREAD_NOT_SHOWN` | A thread is drawn as a plain hole or shaft. |
| `UNITS_NOT_STATED` | The drawing does not say which unit its dimensions are in. |
| `STANDARD_NOT_STATED` | The drawing does not name the standard it is dimensioned to. |
| `GENERAL_TOLERANCE_TWICE` | The notes and the title block both give general tolerances. |
| `GENERAL_TOLERANCE_MISSING` | There is no general tolerance, or none for angles. |
| `LOCATION_NOT_TOLERANCED` | A hole has a close size, but nothing says how exactly it has to be placed. |
| `TOO_CLOSE` | Dimensions, notes or leaders of different items stand closer together than a letter is high. |
| `SYMBOL_ON_LINE` | A datum triangle or a texture symbol stands on a detail circle, a centre line, a leader or an arrow of another item. |
| `MATING_PART_HIDDEN` | A mating part is drawn in hidden line instead of phantom line. |
| `JOG_NOT_NEEDED` | A radius leader has a jog although the centre lies in the view. |
| `LETTER_ALONE` | A loose letter, such as one that names a corner, stands beside no view. |
| `NAME_FAR` | The name of a view, or a note that leads up to a symbol, stands far away from it. |
| `TABLES_UNEVEN` | Two tables stand too close together, or side by side at different heights. |
| `SYMBOL_ON_NOTHING` | The triangle of a datum stands on nothing. |
| `VIEW_NOT_NAMED` | A view is neither in line with another view nor named. |
| `VIEW_NAME_ALONE` | One of the views that stand in line with each other is named and the others are not. |
| `DETAIL_SAYS_NOTHING` | A detail view has no dimension, callout or note of its own. |
| `REPEATED_VIEW_SCALE` | A view that is drawn a second time to carry more dimensions has another scale than the first. |
| `VIEW_OVERLOADED` | One view carries angles and lengths whose lines run across each other in several places. |
| `NOT_FULLY_DIMENSIONED` | A feature of the part has no size or no position. |
| `FINISH_NOT_STATED` | The drawing gives no surface finish. |

## Removing Dimension

Open **Settings > Apps > Installed apps** in Windows, find Dimension and choose **Uninstall**. **Uninstall Dimension** in
the Start menu does the same.

The uninstaller removes the program, its shortcuts, its entries in Windows and its entry in the settings of your AI assistant. An
entry you added by hand, as for Grok Bot, you also remove by hand. The uninstaller
asks separately about what you keep in `Documents\Dimension`: your standards, and your project files, which are the
drawings, the templates and the title block there. Both are kept unless you clear their boxes, and even then they only go
to the Recycle Bin. Drawings you saved in other folders are never touched.

## Limits to know about

- A STEP file carries no threads, fits or finishes, so those are stated by you or the assistant.
  The program helps: it hints at a thread when a hole matches a metric or inch tap-drill
  size (`thread_hint`), and it reads the material name and works out the mass when the CAD
  program wrote them into the file.
- The rule check tests placement and `check_coverage` tests that every feature has a size
  and a position. Neither can judge whether the datums and dimensions suit how the part
  works; that is still an engineer's call.
- A whole assembly is drawn from a fine mesh, so its curves are made of very short straight
  pieces; import it with `projection='exact'` if you want true curves and can wait. A single
  view that takes more than 30 seconds by the exact method is drawn by the fast method
  instead, and `describe_model` says so.
- In DXF, linear dimensions are real dimension entities; leaders and callouts are lines,
  arrowheads and text. A few special symbols depend on the font of the CAD program that
  opens the file; the PDF, SVG and PNG always show them exactly.
- Sheet metal is not unfolded here. Make the flat pattern in Fusion, which applies its own
  bend rules and K-factor, export it as STEP and dimension it as its own drawing.
- The built-in manual covers everyday work and says so where a case is rare. For a contract
  that names a standard, the standard itself decides: check against your own copy.
- Where many edges lie closer together than a line width (a lamination stack, a knurl),
  set the view to `lines='outline'` or give it a thinner `line_weight`.
