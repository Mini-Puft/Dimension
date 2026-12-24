# Review: showing the drawing to the person and acting on their marks

A drawing is not finished when the checks are clean. It is finished when the person who asked for it has
looked at it. Dimension lets them mark it up the way a CAD program selects: they drag a red box or circle
over what should change, or click an item, and write a note on it. The marks and notes are kept in the drawing
file itself (the `.dsd`), so there is one file and nothing beside it. You read the marks, make the
corrections, and answer each one.

## The order of work

1. Finish the drawing: `check_drawing` has no errors, `check_coverage` has nothing missing, and you have
   looked at `render_preview` yourself.
2. `save_drawing`, then `open_for_review`. It saves, opens the drawing in the Dimension window on the
   person's screen (or brings the window forward when it is open already) and gives you a few sentences
   to pass on: tell the person the drawing is open, how to mark it, and to say "see my notes" when done.
   Then stop and wait. Do not export the final PDF or DXF yet.
3. When the person says they have marked it: `list_markups`. It reads the file again as they saved it.
4. `render_preview(markups=true)` shows where each mark is, with its number. Zoom with `region` on the
   box of a mark to see exactly what the box or circle covers.
5. For each open mark, in order: decide what is asked, make the correction with the ordinary tools
   (`move_item`, `edit_item`, `set_tolerance`, `delete_item`, the `add_*` tools ...).
6. `check_drawing` again, and fix what the corrections broke.
7. `reply_markup(number, text)` on each mark you acted on, saying in one sentence what you did.
8. `save_drawing`. The window reads the file again by itself: the marks turn green with your reply under
   them. Tell the person in chat what you changed and that the answers are on the marks.
9. If they mark it again, repeat from step 3. When no mark is open and none awaits an answer, export.

## Reading a mark

Each mark from `list_markups` has:

- `number`: how you refer to it in `reply_markup` and `ask_markup`, and what is written on its tag.
- `status`: `open` (yours to do), `question` (you asked; waiting for the person), `done`.
- `note`: what the person wrote. `thread`: what was said after that, by you (`ai`) and by them (`user`),
  oldest first. Read the whole thread: an answer to your question is its last entry.
- `kind`: `box` or `circle` (a shape the person dragged, which took one or more items), `items` (items
  clicked one by one), `area` (a dragged shape that took no item: a place on a view or on the paper),
  `loop` (a freehand loop from an earlier version of the program; still read, no longer made).
- `shape`: how the mark was made: `box`, `circle`, `items`, or `loop`. An `area` mark has the shape of
  the box or circle that was dragged.
- `rule`, for a box or circle: how it took its items, in words. `window` means only the items lying
  entirely inside the shape were taken (a box dragged left to right, or a plain circle): the person
  enclosed exactly these. `crossing` means every item the shape touches was taken (a box dragged right to
  left, or with Alt held): a quick sweep, so it may hold a neighbour that was not meant. An item counts
  with all of its lines and lettering, not its number alone.
- `items`: each item the mark is on, with its `id`, `kind` and the `text` it shows now. An item that has
  been deleted since is listed with `gone: true`. A view counts as an item when the shape holds the whole
  of it or the person clicked on it.
- `view`: the view the mark lies on. `in_view.where` says where on the view in words ("upper right");
  `in_view.point` is the same spot as a free point (`@x,y`) that the tools accept.
- `box` and `centre` in sheet mm, as `render_preview(region=...)` takes them.

An `area` mark names no item. It is usually about something that is missing ("dimension this slot",
"section through here") or about the geometry at that place. Use `list_features` on the view to find the
features near `in_view.point`.

## When a note is unclear: ask, never guess

Ask with `ask_markup(number, question)` and put the same question to the person in chat, when:

- the note can be read two ways ("move this": where to?);
- it names something you cannot find, or the mark holds several items and the note fits more than one
  (likelier with a `crossing` mark, which takes everything it touches);
- what is asked breaks a drafting rule or cannot be drawn (say why, and offer what can be done);
- it asks for a value you do not have (a tolerance, a fit, a finish, a thread) and nothing on the drawing
  or in the model gives it.

Make the question easy to answer: name the item, give the choices. "The 25 bore: H7, or the general
tolerance?" is better than "What tolerance?". The mark turns amber in the window with your question on
it. Save after asking so the window shows it. Go on with the other marks meanwhile.

The answer comes either in chat or in the window. Answered in the window, the mark is `open` again and
the answer is the last entry of its `thread`. Answered in chat, act on it and `reply_markup` as usual.

Do not mark a note done that you did not do. If only part was done, `reply_markup(number, text,
done=false)` says what was done and what is still open.

## Replies

A reply is one or two plain sentences on what changed, in the words of the drawing: "Moved the 45 below
the view and added the missing R3." Not a description of the tools you called. If you did something
other than what was asked, say so and why.

## Things to know

- The marks are never in an export or in `render_preview` unless you ask with `markups=true`. A PDF with
  `export_drawing(markups=true)` is a marked-up proof, not the drawing.
- `check_drawing` and `check_coverage` do not look at the marks.
- If `list_markups` refuses because the file was saved in the window while you have unsaved changes,
  call `save_drawing`: your changes are written, and the notes the person added are kept in the file.
- `delete_markup` and `clear_markups` remove marks. Leave the done marks in place until the person has
  seen your replies; they clear them in the window ("Clear done"), or ask you to.
- `get_status` and `open_drawing` say how many marks are open or await an answer. A drawing opened with
  open marks has work waiting: call `list_markups`.
- Do not export final files while a mark is open or awaits an answer, unless the person asks for them.
