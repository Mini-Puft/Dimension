"""Write docs/USER_GUIDE.md. The tool tables come straight from the program, so the guide cannot go stale.

Run:  cargo run -q -p dimension-tools --example describe > tools.json   (in the folder rust)
      python scripts/make_guide.py rust/tools.json
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROGRAM = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8-sig"))
TOOLS, RULES = PROGRAM["tools"], dict(PROGRAM["rules"])

INTRO = """# Dimension user guide

Dimension turns a STEP part into a detail drawing: views, dimensions, tolerances,
notes and a filled-in title block, exported as PDF, DXF, SVG or PNG.

It is built to be driven by an AI agent (Claude) through MCP, and it has a
window so you can open the same drawing, look at it, drag things and save.
The agent and the window use exactly the same tools, listed below with the same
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
8. **Review.** Claude opens the drawing in the window and asks you to look at it. You mark
   what should change, Claude corrects it and answers each mark (see *Reviewing a drawing*).
9. **Export** the PDF.

## Asking Claude to make a drawing

Once Dimension is connected to Claude (see the README), say what you want in plain
words, for example:

> Make a detail drawing of `C:\\Parts\\pump_shaft.step`. A3, ASME, millimetres.
> The 25 mm bearing seats are k6. Title "PUMP SHAFT", drawing number PMP-1021,
> material 4140. Save it next to the STEP file and export a PDF.

Claude imports the part, places views, dimensions it, runs the rule check until it
is clean, looks at the picture, opens the drawing for you to review, and gives you the
PDF when you are content with it.

## Reviewing a drawing: marking it up

When Claude has finished a drawing it saves it, opens it in the Dimension window on your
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
6. **Save** (Ctrl+S) and tell Claude: *see my notes*.

Claude reads the marks, makes the corrections, and answers each one. When it saves, the
window reads the drawing again by itself and stays where you were looking:

- a **green** tag is done, with Claude's reply under the note;
- an **amber** tag is a question: Claude did not understand the note, or could not do it as
  asked, and wants to know more. It asks the same in chat. Answer there, or double-click the
  tag and type the answer in the note window; the mark goes back to red for Claude;
- a **red** tag is still open.

The **Review notes** panel (right-hand side, a tab beside the item list; shown and hidden by
the **Review notes** button on the toolbar) lists every mark with its status, the first line of your note and what Claude asked or
answered. Click a row to go to the mark; double-click a row or a tag to open its note with
everything said about it, a box to add an answer, **Reopen** (a done mark that is not done
after all) and **Delete**. **Clear done** removes the green ones. Undo and Redo cover all of it.

The marks and notes are kept inside the drawing's `.dsd` file; there is no second file. They
are shown in the window only (View > Show review notes hides them) and are **never in a PDF,
DXF, SVG or PNG** unless a marked-up proof is asked for (`export_drawing(markups=true)`). The
rule check ignores them. If the window is already open on the drawing when Claude asks for a
review, that window comes forward; a second one is not started.

If Claude saves while you have changes of your own that are not saved, the window asks whether
to read the saved file again. If you keep yours and save later, your notes and Claude's answers
are both kept, but Claude's other corrections are written over by your copy.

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
  Tolerance (for the selected dimension), Check, Fit, and the four note tools side by side:
  **Mark box**, **Mark circle**, **Mark item** and **Review notes** (see *Reviewing a drawing*).
- **Top, first row, right-hand end: File, Look, Sheet, Views, Dimensions, Notes and symbols,
  Edit, Review.** Each opens a list of every tool in that group, so the whole program can be run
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
- **Help > Standards library (F3):** search and read, section by section, what stands behind the
  drawings: Dimension's own manual of dimensioning practice, the NASA drawing practices, parts of
  the US Navy handbook, and every standard you have added yourself (next section). Claude uses the
  same library through `search_standards`, `read_standard` and `show_standard_page`.
- **Your company and name.** The title block starts empty. Fill it in once (Sheet > Set title block), tick
  *Start my new drawings with this company, name and tolerances*, and every new drawing begins with them.
  They are kept in `Documents\\Dimension\\Title block.yaml`, on your computer only.
- **Title block designs.** `set_title_design` switches between the built-in layouts (`standard`, `iso7200`,
  `compact`) or takes a design of your own from a .yaml file; what is filled in is kept.
- **The rule book.** `find_rule` gives each drafting rule in plain words, with the tools that draw it,
  the check that enforces it, and the document, section and page it comes from. `get_rule` gives one rule
  with all its links, `show_rule_example` shows it drawn by Dimension with the tool calls that made it, and
  `list_figures` finds a figure of a standard by number or title and `show_figure` shows it cut out.
- **Templates:** set a drawing up the way you like it (paper size and sheets, standard, units, lettering,
  title block design and corner, company, tolerances, logo, standing notes), then `save_template(name=...)`.
  `new_drawing(template='...')` starts the next drawing from it and `list_templates` shows what is saved. A
  template holds no part, views or dimensions. They are files in `Documents\\Dimension\\Templates`.
- **Lettering:** ISO drawings are lettered in the ISO 3098 face (osifont), ASME drawings in single-stroke
  Gothic (Routed Gothic), as those standards ask. `set_standard(settings={'lettering': 'plain'})` gives the
  plain face; `'iso'` or `'gothic'` force one or the other.
- **Windows snap layouts:** hover the maximise button (or press Win+Z, or Win with an arrow key) to stand
  Dimension in half, a third or a quarter of the screen. The Standards library and the guides open as
  windows of their own, so they snap beside the drawing the same way.
- **Help menu:** the dimensioning guide (F1: what to dimension and how, by kind of part and
  feature), the standards quick reference (F2: ASME and ISO symbols, tolerances, fits,
  geometric tolerances) and a fit look-up. Claude reads the same two guides through the
  `get_guide` tool, so it works from the same reference you see.
- **Right:** the list of items and the rule check. **Check drawing** also lists every
  feature that still has no size or position ("NOT DIMENSIONED"). Click a finding to see the item in red.
- File > Save writes the `.dsd`; File > Export writes PDF, DXF, SVG or PNG.
- If Claude saves the drawing while the window is open, the window reloads it and keeps the
  place you were looking at. With unsaved changes of your own it asks first.

## Adding your own standards

Dimension comes with its own manual, which explains the drafting rules of ASME and ISO in plain words. It does not
contain the standards themselves: those are sold by ASME, ISO, AWS and others and cannot be passed on with a program.
If you own copies, or your company has a drafting manual, add them. Claude then looks in yours **first**, follows them
where they differ from the built-in manual, and says which document it used.

- **In the window:** Help > Add your standards, or the button of that name when no drawing is open. Choose the file,
  give it a title, and it is read in.
- **Through Claude:** "add `C:\\Standards\\our drafting manual.md` to Dimension" (`add_standard`).
- **By hand:** put a `.md` file, or a folder with one and its pictures, in `Documents\\Dimension\\Standards`.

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

Claude can turn a PDF, a Word file or a scan into such a file for you: ask for it, and read the result over before you
add it. A **PDF** can also be added as it is. Its text is taken out page by page, scanned pages are read by Windows' own
text recognition, and each page is kept as a picture; tables and formulas often come out less well that way.

Your documents stay on your computer, in your own Documents folder. Installing a new version of Dimension leaves them
alone, and somebody you give the program to does not get them. What you may copy for your own use is said in the licence
of each standard.

"""

GROUP_TEXT = {
    "File": "Start, open, save and export.",
    "Look": "See what is there. These change nothing.",
    "Sheet": "Sheets, title block, revisions and the drafting standard.",
    "Views": "Put views of the part on the sheet.",
    "Dimensions": "The dimensioning tools. Each takes feature ids and places itself.",
    "Notes and symbols": "Notes, geometric tolerances, datums, surface finish and centre lines.",
    "Edit": "Change, move, delete, undo.",
    "Review": "Show the finished drawing to the person, read the marks they made on it, answer them. In the window, Open for review takes up the Mark box tool and List markups shows the Review notes panel.",
}
ORDER = ["Dimensions", "Notes and symbols", "Views", "Sheet", "File", "Look", "Edit", "Review"]


def build() -> str:
    out = [INTRO, "## The tools\n"]
    for group in ORDER:
        tools = [t for t in TOOLS if t["group"] == group]
        out.append(f"### {group}\n\n{GROUP_TEXT[group]}\n")
        out.append("| Tool | What it does | Example |\n| --- | --- | --- |")
        for t in tools:
            out.append(f"| `{t['name']}` | {t['description']} | `{t['example']}` |")
        out.append("")
    out.append("## What each tool needs\n")
    for group in ORDER:
        for t in [t for t in TOOLS if t["group"] == group]:
            if not t["properties"]:
                continue
            out.append(f"**`{t['name']}`**\n")
            for name, spec in t["properties"].items():
                need = "required" if name in t["required"] else "optional"
                text = spec.get("description", "")
                if "enum" in spec and not text:
                    text = "One of: " + ", ".join(str(e) for e in spec["enum"]) + "."
                out.append(f"- `{name}` ({need}): {text}".rstrip(": "))
            out.append("")
    out.append("## What the rule check tests\n")
    out.append("Errors must be fixed. Warnings are advice.\n")
    out.append("| Code | Meaning |\n| --- | --- |")
    for code, text in RULES.items():
        out.append(f"| `{code}` | {text} |")
    out.append("")
    out.append(
        "## Limits to know about\n\n"
        "- A STEP file carries no threads, fits or finishes, so those are stated by you or Claude.\n"
        "  The program helps: it hints at a thread when a hole matches a metric or inch tap-drill\n"
        "  size (`thread_hint`), and it reads the material name and works out the mass when the CAD\n"
        "  program wrote them into the file.\n"
        "- The rule check tests placement and `check_coverage` tests that every feature has a size\n"
        "  and a position. Neither can judge whether the datums and dimensions suit how the part\n"
        "  works; that is still an engineer's call.\n"
        "- A whole assembly is drawn from a fine mesh, so its curves are made of very short straight\n"
        "  pieces; import it with `projection='exact'` if you want true curves and can wait. A single\n"
        "  view that takes more than 90 seconds by the exact method is drawn by the fast method\n"
        "  instead, and `describe_model` says so.\n"
        "- In DXF, linear dimensions are real dimension entities; leaders and callouts are lines,\n"
        "  arrowheads and text. A few special symbols depend on the font of the CAD program that\n"
        "  opens the file; the PDF, SVG and PNG always show them exactly.\n"
        "- Sheet metal is not unfolded here. Make the flat pattern in Fusion, which applies its own\n"
        "  bend rules and K-factor, export it as STEP and dimension it as its own drawing.\n"
        "- The built-in manual covers everyday work and says so where a case is rare. For a contract\n"
        "  that names a standard, the standard itself decides: check against your own copy.\n"
        "- Where many edges lie closer together than a line width (a lamination stack, a knurl),\n"
        "  set the view to `lines='outline'` or give it a thinner `line_weight`.\n"
    )
    return "\n".join(out)


if __name__ == "__main__":
    target = ROOT / "docs" / "USER_GUIDE.md"
    target.write_text(build(), encoding="utf-8")
    print(f"wrote {target}")
