//! Marking the drawing up: from a drag or a click to a mark with its note, and what the panel and the tags do.

use eframe::egui::{self, Rect, pos2};

use dimension_document::{MarkEdit, Result};
use dimension_document::marks::{Mark, Rule, Shape, Status, Who, plural};
use dimension_geom::geom2d::{self as g, Box2, Pt};

use super::{App, Dock};
use crate::desk::Desk;
use crate::pick;
use crate::review::{MarkTool, Note, NoteDid, taken_words};

/// Room between a mark and its note: clear of the mark, its handles and the tag that will sit at its upper right.
const NOTE_GAP: f32 = 30.0;

/// Where the note goes: to the right of its mark when there is room, otherwise to the left.
fn beside(mark: Rect, size: egui::Vec2, area: Rect) -> egui::Pos2 {
    let mut x = mark.right() + NOTE_GAP;
    if x + size.x > area.right() {
        x = mark.left() - NOTE_GAP - size.x;
    }
    if x < area.left() {
        x = (mark.right() + NOTE_GAP).min(area.right() - size.x).max(area.left());
    }
    pos2(x, mark.top().min(area.bottom() - size.y).max(area.top()))
}

impl App {
    pub fn note(&self) -> Option<&Note> {
        self.note.as_ref()
    }

    pub fn note_mut(&mut self) -> Option<&mut Note> {
        self.note.as_mut()
    }

    fn mark(&self, number: u32) -> Option<Mark> {
        self.state.marks.iter().find(|m| m.number == number).cloned()
    }

    /// Take up a mark tool, which enters mark-up mode: the mouse marks the drawing and cannot change it. None leaves the mode.
    pub fn mark_with(&mut self, tool: Option<MarkTool>) {
        let was = self.canvas.marking();
        let Some(tool) = tool else {
            if was.is_some() {
                self.settle_note();
                self.canvas.set_marking(None);
                self.status = if self.state.marks.is_empty() { "Marking up is off." } else { "Marking up is off. Save (Ctrl+S), then tell the AI assistant: see my notes." }.into();
            }
            return;
        };
        if self.canvas.sheet.is_none() {
            self.status = "Open a drawing first, then mark it up.".into();
            return;
        }
        if was == Some(tool) {
            return;
        }
        if was.is_none() {
            self.choose_tool(None);
            self.canvas.show_marks(true);
            self.show_dock(Dock::Review);
        }
        // Another of the three: the mode, and a note being typed, stay.
        self.canvas.set_marking(Some(tool));
        self.status = tool.status().into();
    }

    /// The marks on the drawing, after anything changed.
    pub(super) fn show_marks(&mut self) {
        let known = |number: Option<u32>| number.is_some_and(|n| self.state.marks.iter().any(|m| m.number == n));
        if !known(self.canvas.focus) {
            self.canvas.focus = None;
        }
        if self.note.as_ref().is_some_and(|n| !n.is_new() && !known(n.number)) {
            self.note = None;
        }
        let sheet = self.state.sheet.clone();
        let here = self.state.marks.iter().filter(|m| sheet.as_ref().is_some_and(|s| s.id == m.sheet)).cloned().collect();
        self.canvas.show(sheet, here);
    }

    /// Where a mark is drawn on the sheet on show, or where it was made.
    fn mark_bounds(&self, mark: &Mark) -> Option<Box2> {
        let sheet = self.canvas.sheet.as_ref().filter(|s| s.id == mark.sheet);
        let outlines = sheet.map(|s| mark.outlines(&s.boxes)).unwrap_or_default();
        if outlines.is_empty() { mark.bounds } else { Some(g::box_of(outlines.iter().flatten())) }
    }

    /// Choose a mark: show it (on its sheet), light up what it is on, and say what the agent asked or answered.
    pub fn go_to_mark(&mut self, number: u32, pan: bool) {
        let Some(mark) = self.mark(number) else { return };
        if self.canvas.sheet.as_ref().is_some_and(|s| s.id != mark.sheet) && self.state.sheet_ids.contains(&mark.sheet) {
            let id = mark.sheet.clone();
            self.work(move |desk| desk.sheet = Some(id), move |app, ()| {
                app.canvas.fit();
                app.focus_mark(&mark, pan);
            });
        } else {
            self.focus_mark(&mark, pan);
        }
    }

    fn focus_mark(&mut self, mark: &Mark, pan: bool) {
        let number = mark.number;
        self.canvas.focus = Some(number);
        if pan && let Some(bounds) = self.mark_bounds(mark) {
            self.canvas.show_box(bounds);
        }
        let said = mark.last_from(Who::Ai);
        let words = if said.is_empty() { mark.first_line(160) } else { said.to_owned() };
        let lead = match mark.status {
            Status::Question if !said.is_empty() => "the AI assistant asks: ",
            Status::Done if !said.is_empty() => "done. The AI assistant: ",
            _ => "",
        };
        self.status = format!("Note {number}: {lead}{words}").replace('\n', " ");
    }

    /// Another mark is started, or the mode is left, while a note is open: keep what was typed, drop an empty one.
    pub(super) fn settle_note(&mut self) {
        let Some(note) = &self.note else {
            self.canvas.pending = None;
            return;
        };
        let (text, answer) = (note.text.trim(), note.answer.trim());
        let changed = note.number.and_then(|n| self.mark(n)).is_some_and(|m| !answer.is_empty() || (!text.is_empty() && text != m.note));
        if (note.is_new() && !text.is_empty()) || changed { self.note_accepted() } else { self.note_cancelled() }
    }

    /// OK in the note window: a new mark is made with its note; an existing one gets its note changed or an answer added.
    pub fn note_accepted(&mut self) {
        let Some(note) = self.note.take() else { return };
        let (text, answer) = (note.text.trim().to_owned(), note.answer.trim().to_owned());
        let Some(number) = note.number else {
            let Some(pending) = self.canvas.pending.take().filter(|_| !text.is_empty()) else { return };
            self.work(move |desk| desk.session.doc.add_mark(pending, &text), |app, made| app.if_done(made, |app, made| {
                app.canvas.focus = Some(made.number);
                app.status = format!("Note {} added. Mark the next thing, or save (Ctrl+S) and tell the AI assistant: see my notes.", made.number);
            }));
            return;
        };
        let Some(mark) = self.mark(number) else { return };
        let changed = Some(text).filter(|t| !t.is_empty() && *t != mark.note);
        let answer = Some(answer).filter(|a| !a.is_empty());
        if changed.is_none() && answer.is_none() {
            return;
        }
        // An answer hands the mark back to the agent: it is open again, with the answer in what was said.
        let what = if answer.is_some() { "answered: it is open again for the AI assistant" } else { "changed" };
        let words = format!("Note {number} {what}. Save (Ctrl+S) so the AI assistant can read it.");
        self.edit_mark(words, move |desk| {
            let edit = MarkEdit { note: changed.as_deref(), status: answer.is_some().then_some("open"), say: answer.as_deref().map(|a| (Who::User, a)) };
            desk.session.doc.edit_mark(number, &edit).map(drop)
        });
    }

    fn edit_mark(&mut self, words: String, edit: impl FnOnce(&mut Desk) -> Result<()> + Send + 'static) {
        self.work(edit, |app, done| app.if_done(done, |app, ()| app.status = words));
    }

    pub fn note_cancelled(&mut self) {
        self.canvas.pending = None;
        self.note = None;
    }

    pub(super) fn note_window(&mut self, ctx: &egui::Context, canvas: Rect) {
        let escape = self.typing && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let Some(note) = &self.note else { return };
        let on = self.mark_bounds(&note.mark).map_or(canvas, |b| {
            let at = |p: Pt| canvas.min + self.canvas.to_canvas(p).to_vec2();
            Rect::from_two_pos(at([b[0], b[3]]), at([b[2], b[1]]))
        });
        // The frame of the window is a little larger than what is in it.
        let size = note.size() + egui::vec2(16.0, 40.0);
        let area = Rect::from_min_max(canvas.min, pos2(canvas.right() + size.x / 2.0, canvas.bottom())).intersect(ctx.content_rect());
        let at = beside(on, size, area);
        let Some(did) = self.note.as_mut().and_then(|n| n.show(ctx, at, escape)) else { return };
        let number = self.note.as_ref().and_then(|n| n.number);
        match (did, number) {
            (NoteDid::Accept, _) => self.note_accepted(),
            (NoteDid::Reopen, Some(number)) => {
                self.note = None;
                let edit = MarkEdit { status: Some("open"), ..MarkEdit::default() };
                self.edit_mark(format!("Note {number} is open again."), move |desk| desk.session.doc.edit_mark(number, &edit).map(drop));
            }
            (NoteDid::Delete, Some(number)) => {
                self.note = None;
                self.edit_mark(format!("Note {number} deleted. Ctrl+Z brings it back."), move |desk| desk.session.doc.delete_mark(number).map(drop));
            }
            _ => self.note_cancelled(),
        }
    }

    /// Double click on a tag or a row: the note with everything said about the mark.
    pub fn open_mark(&mut self, number: u32) {
        self.settle_note();
        self.when_done(move |app| {
            let Some(mark) = app.mark(number) else { return };
            let hidden = app.canvas.sheet.as_ref().is_some_and(|s| s.id != mark.sheet) || app.mark_bounds(&mark).is_some_and(|b| !app.canvas.sees(b));
            app.go_to_mark(number, hidden);
            app.when_done(|app| app.note = Some(Note::of(mark)));
        });
    }

    pub(super) fn clear_done(&mut self) {
        self.work(|desk| desk.session.doc.clear_marks(Status::Done.key()), |app, gone| app.if_done(gone, |app, gone| {
            let n = gone.len();
            let were = if n == 1 { "was" } else { "were" };
            app.status = if n > 0 { format!("Removed {n} note{} that {were} done. Ctrl+Z brings them back.", plural(n)) } else { "No note is done yet.".into() };
        }));
    }

    /// Say what is wanted when the agent asks for a review: the drawing is here to be looked at and marked.
    pub fn invite_review(&mut self) {
        self.show_dock(Dock::Review);
        self.status = "The AI assistant asks you to review this drawing. Press Mark box (Ctrl+M) or Mark circle and drag over what should change, or Mark item and click it; type a note on each mark; then save (Ctrl+S) and tell the AI assistant: see my notes.".into();
    }

    // ---- making and changing marks on the canvas ----

    fn begin(&mut self, mark: Mark) {
        self.canvas.pending = Some(mark.clone());
        self.note = Some(Note::new(mark));
    }

    /// A box or circle was dragged: find what it takes by its rule, and ask for the note at once.
    pub(super) fn shape_drawn(&mut self, shape: Shape, rule: Rule) {
        self.settle_note();
        self.found_by(shape, rule, |app, mark| {
            app.status = taken_words(&mark) + "  Type the note. Drag a handle to resize the mark, drag inside it to move it.";
            app.begin(mark);
        });
    }

    /// Go on with the mark a shape makes on the sheet on show.
    fn found_by(&mut self, shape: Shape, rule: Rule, then: impl FnOnce(&mut Self, Mark) + Send + 'static) {
        self.work(move |desk| {
            let sheet = desk.sheet.clone();
            desk.session.doc.mark_for_shape(sheet.as_deref(), rule, shape)
        }, |app, found| app.if_done(found, then));
    }

    /// A handle of the selected mark was dragged, or the mark was moved: its items are found again by its own rule. For a mark
    /// that is stored this is one undo step; the note stays on the mark.
    pub(super) fn mark_reshaped(&mut self, number: Option<u32>, shape: Shape) {
        if let Some(number) = number {
            return self.work(move |desk| desk.session.doc.reshape_mark(number, shape), move |app, done| app.if_done(done, |app, mark| {
                app.canvas.focus = Some(number);
                let words = taken_words(&mark);
                let mut letters = words.chars();
                let first = letters.next().map(|c| c.to_ascii_lowercase());
                app.status = format!("Note {number}: {}{}  Ctrl+Z puts it back.", first.into_iter().collect::<String>(), letters.as_str());
                app.note_follows(mark);
            }));
        }
        let Some((_, rule)) = self.canvas.pending.as_ref().and_then(|m| m.shape) else { return };
        self.found_by(shape, rule, |app, mark| {
            app.canvas.pending = Some(mark.clone());
            app.status = taken_words(&mark);
            app.note_follows(mark);
        });
    }

    /// The note that is open for this mark stays with it, and the typing goes on.
    fn note_follows(&mut self, mark: Mark) {
        let number = Some(mark.number).filter(|n| *n > 0);
        if let Some(note) = self.note.as_mut().filter(|n| n.number == number) {
            note.mark = mark;
            (note.place, note.focus) = (true, true);
        }
    }

    /// Go on with a mark on these items of the sheet on show.
    fn mark_on(&mut self, items: Vec<String>, at: Option<Pt>, then: impl FnOnce(&mut Self, Mark) + Send + 'static) {
        self.work(move |desk| {
            let sheet = desk.sheet.clone();
            desk.session.doc.mark_for_items(sheet.as_deref(), &items, at)
        }, |app, found| app.if_done(found, then));
    }

    /// A click while marking up: on an item it starts a mark on that item; with Shift it adds the item to the mark being made.
    pub(super) fn mark_clicked(&mut self, p: Pt, shift: bool) {
        let Some(sheet) = self.sheet() else { return };
        let Some(hit) = pick::anything_at(&sheet, p, self.canvas.zoom) else {
            if self.canvas.pending.is_none() {
                self.canvas.focus = None; // a click on empty paper lets go of the chosen mark
            }
            return;
        };
        if shift
            && self.note.as_ref().is_some_and(Note::is_new)
            && let Some(pending) = self.canvas.pending.clone()
        {
            let mut ids = pending.items.clone();
            match ids.iter().position(|id| id == hit) {
                // Shift-click on one already in the mark takes it out again.
                Some(at) if ids.len() > 1 => {
                    ids.remove(at);
                }
                Some(_) => {}
                None => ids.push(hit.to_owned()),
            }
            // A box or circle keeps its shape and takes the item as well; clicked items are boxed afresh.
            return match pending.shape {
                Some((shape, _)) => self.widen(Mark { items: ids, kind: shape.kind(), ..pending }),
                None => self.mark_on(ids, None, Self::widen),
            };
        }
        let at = sheet.view(hit).map(|_| p);
        self.settle_note();
        self.mark_on(vec![hit.to_owned()], at, Self::begin);
    }

    /// The mark being made is on other items now.
    fn widen(&mut self, mark: Mark) {
        self.status = format!("The note is on {}.", mark.items.join(", "));
        if let Some(note) = &mut self.note {
            note.mark = mark.clone();
            note.focus = true;
        }
        self.canvas.pending = Some(mark);
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::vec2;

    use super::*;

    #[test]
    fn a_note_stands_beside_its_mark() {
        let area = Rect::from_min_size(pos2(0.0, 100.0), vec2(1000.0, 600.0));
        let mark = |x: f32| Rect::from_min_size(pos2(x, 200.0), vec2(80.0, 50.0));
        assert_eq!(beside(mark(100.0), vec2(300.0, 200.0), area), pos2(210.0, 200.0));
        assert_eq!(beside(mark(800.0), vec2(300.0, 200.0), area), pos2(470.0, 200.0), "to the left where there is no room to the right");
        let wide = Rect::from_min_size(pos2(50.0, 650.0), vec2(900.0, 40.0));
        assert_eq!(beside(wide, vec2(300.0, 200.0), area), pos2(700.0, 500.0), "over the mark when there is no room at all, but on the screen");
    }
}
