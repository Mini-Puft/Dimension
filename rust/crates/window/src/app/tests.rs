//! The window driven as a person drives it: by the names of its buttons, and by dragging on the drawing. The marking-up
//! tests are those of `tests/test_markup.py`.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, vec2};

mod click;
mod drags;
mod pictures;

use super::*;
use dimension_document::MarkEdit;
use dimension_document::marks::{Kind, Mark, Rule, Shape, Status, Who, layout_extents};
use dimension_geom::geom2d::{self as g, Box2, Pt, box_grow, dist};

use crate::pick;
use crate::review::MarkTool;
use crate::samples::{Folder, kit};

/// Answers every file window at once with the same file, and remembers what was asked.
#[derive(Clone, Default)]
struct Answers(Rc<RefCell<(Vec<FileQuestion>, Option<PathBuf>)>>);

impl Chooser for Answers {
    fn choose(&mut self, _ctx: &egui::Context, question: &FileQuestion) -> Receiver<Option<PathBuf>> {
        let (sender, receiver) = channel();
        let mut this = self.0.borrow_mut();
        this.0.push(question.clone());
        sender.send(this.1.clone()).unwrap();
        receiver
    }
}

struct Window {
    h: Harness<'static, App>,
    files: Answers,
    folder: Folder,
}

fn empty(size: [f32; 2]) -> Window {
    with(size, false)
}

/// `graphics`: draw with the graphics card, as the program does.
fn with(size: [f32; 2], graphics: bool) -> Window {
    let files = Answers::default();
    let chooser = files.clone();
    let builder = Harness::builder().with_size(size).with_step_dt(1.0 / 60.0).with_max_steps(12).with_theme(egui::Theme::Light).with_os(egui::os::OperatingSystem::Windows).allow_missing_glyphs();
    let builder = if graphics { builder.wgpu() } else { builder };
    let h = builder.build_eframe(move |cc| {
        let mut app = App::new(&cc.egui_ctx, kit, Box::new(chooser));
        // Whatever the drawing is given to do is done before the test goes on.
        app.patience = Duration::from_secs(120);
        app
    });
    let mut w = Window { h, files, folder: Folder::new() };
    w.settle();
    w
}

fn sized(size: [f32; 2]) -> Window {
    let mut w = empty(size);
    let file = w.folder.plate();
    w.app().open_path(&file);
    w.settle();
    w
}

fn window() -> Window {
    sized([1400.0, 900.0])
}

impl Window {
    fn app(&mut self) -> &mut App {
        self.h.state_mut()
    }

    fn settle(&mut self) {
        self.h.run_steps(3);
    }

    /// Something of the drawing itself, or done to it behind the window's back.
    fn desk<T: Send + 'static>(&mut self, job: impl FnOnce(&mut Desk) -> T + Send + 'static) -> T {
        let (sender, receiver) = channel();
        self.app().work(job, move |_, found| sender.send(found).unwrap());
        self.settle();
        receiver.recv().unwrap()
    }

    /// Say something on a mark as the agent does.
    fn answer_as_agent(&mut self, number: u32, status: Status, text: &'static str) {
        self.desk(move |d| d.session.doc.edit_mark(number, &MarkEdit { status: Some(status.key()), say: Some((Who::Ai, text)), note: None }).unwrap());
    }

    /// The annotations of the first sheet as the drawing keeps them.
    fn stored(&mut self) -> Vec<Map> {
        self.desk(|d| d.session.doc.drawing.sheets[0].items.clone())
    }

    /// The annotation added last.
    fn added(&mut self) -> Map {
        self.stored().pop().unwrap()
    }

    /// The box of everything an item is drawn with.
    fn extent(&mut self, id: &str) -> Box2 {
        let id = id.to_owned();
        self.desk(move |d| layout_extents(&d.session.doc.layout(None).unwrap())[&id].bounds().unwrap())
    }

    fn sheet(&mut self) -> Arc<Sheet> {
        self.app().sheet().unwrap()
    }

    /// Press a button or a line of a menu by its name; of several, the one drawn first.
    fn push(&mut self, name: &str) {
        self.push_nth(name, 0);
    }

    fn push_nth(&mut self, name: &str, nth: usize) {
        let node = self.h.query_all_by_label(name).filter(|n| matches!(n.accesskit_node().role(), egui::accesskit::Role::Button | egui::accesskit::Role::MenuItem | egui::accesskit::Role::ListItem)).nth(nth);
        node.unwrap_or_else(|| panic!("no button {name}")).click();
        self.settle();
    }

    fn key(&mut self, modifiers: Modifiers, key: Key) {
        self.h.key_press_modifiers(modifiers, key);
        self.settle();
    }

    fn on_screen(&mut self, p: Pt) -> Pos2 {
        let canvas = &self.app().canvas;
        canvas.corner + canvas.to_canvas(p).to_vec2()
    }

    fn button(&mut self, p: Pt, pressed: bool, modifiers: Modifiers) {
        let pos = self.on_screen(p);
        self.h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers });
    }

    /// Press at `start` and move to `end` in a few steps, without letting go.
    fn pull(&mut self, start: Pt, end: Pt, modifiers: Modifiers) {
        // Another press at the same place at once would be a double click.
        self.h.run_steps(35);
        self.h.event(Event::ModifiersChanged(modifiers));
        let at = self.on_screen(start);
        self.h.event(Event::PointerMoved(at));
        self.button(start, true, modifiers);
        for k in [0.3, 0.7, 1.0] {
            let at = self.on_screen(g::lerp(start, end, k));
            self.h.event(Event::PointerMoved(at));
        }
        self.settle();
    }

    fn let_go(&mut self, end: Pt, modifiers: Modifiers) {
        self.button(end, false, modifiers);
        self.settle();
        self.h.event(Event::ModifiersChanged(Modifiers::NONE));
        self.settle();
    }

    fn drag_with(&mut self, start: Pt, end: Pt, modifiers: Modifiers) {
        self.pull(start, end, modifiers);
        self.let_go(end, modifiers);
    }

    fn drag(&mut self, start: Pt, end: Pt) {
        self.drag_with(start, end, Modifiers::NONE);
    }

    fn click(&mut self, p: Pt) {
        self.drag(p, p);
    }

    fn double_click(&mut self, p: Pt) {
        self.h.run_steps(35);
        for _ in 0..2 {
            self.button(p, true, Modifiers::NONE);
            self.button(p, false, Modifiers::NONE);
        }
        self.settle();
    }

    /// Type a note and press OK.
    fn accept(&mut self, text: &str) {
        self.app().note_mut().unwrap().text = text.into();
        self.app().note_accepted();
        self.settle();
    }

    fn pending(&mut self) -> Mark {
        self.app().canvas.pending.clone().expect("a mark is being made")
    }

    fn mark(&mut self, number: u32) -> Mark {
        self.app().state.marks.iter().find(|m| m.number == number).cloned().unwrap()
    }

    fn numbers(&mut self) -> Vec<u32> {
        self.app().state.marks.iter().map(|m| m.number).collect()
    }

    fn status(&mut self) -> String {
        self.app().status.clone()
    }

    fn sees(&self, name: &str) -> bool {
        self.h.query_all_by_label(name).next().is_some()
    }

    fn sees_part(&self, name: &str) -> bool {
        self.h.query_all_by_label_contains(name).next().is_some()
    }

    fn dims(&mut self) -> Vec<String> {
        let sheet = self.sheet();
        let numbered = |id: &str| sheet.placed(id).is_some_and(|p| !p.texts.is_empty());
        sheet.items.iter().filter(|i| matches!(i.r#type.as_str(), "linear" | "radius") && numbered(&i.id)).map(|i| i.id.clone()).collect()
    }

    /// A point on the text of an item, where a click lands on it and on nothing else.
    fn on_text(&mut self, id: &str) -> Pt {
        let sheet = self.sheet();
        g::box_center(g::box_of(&sheet.placed(id).unwrap().texts[0]))
    }

    /// A dimension whose lines run well beyond its number: its name, its number, all of it.
    fn far_dim(&mut self) -> (String, Box2, Box2) {
        let sheet = self.sheet();
        self.dims().into_iter().find_map(|id| {
            let number = box_grow(sheet.boxes[&id], 1.5);
            let whole = box_grow(self.extent(&id), 1.5);
            let longer = |i: usize, j: usize| (whole[j] - whole[i]) - (number[j] - number[i]) > 8.0;
            (longer(0, 2) || longer(1, 3)).then_some((id, number, whole))
        }).expect("a dimension with lines beyond its number")
    }

    fn answer(&mut self, text: &str) {
        let label = self.app().questions.front().map(|q| q.title.clone()).expect("a question");
        let question = self.app().questions.pop_front().unwrap();
        assert!(!label.is_empty());
        (question.then)(self.app(), Answer::Text(text.into()));
        self.settle();
    }

    fn question(&mut self) -> String {
        match self.app().questions.front().map(|q| &q.ask) {
            Some(Ask::Text { label, text, .. } | Ask::Number { label, text, .. }) => format!("{label} [{text}]"),
            Some(Ask::Choice { label, options, .. }) => format!("{label} [{}]", options.join(", ")),
            Some(Ask::Message { text, .. }) => text.clone(),
            Some(Ask::Fields(fields)) => fields.iter().map(|f| f.id.clone()).collect::<Vec<_>>().join(", "),
            None => String::new(),
        }
    }
}

const ALT: Modifiers = Modifiers::ALT;
/// Ctrl as Windows reports it.
const CTRL: Modifiers = Modifiers { command: true, ..Modifiers::CTRL };

// ---- the toolbar ----

#[test]
fn the_note_tools_stand_together_and_exclude_each_other() {
    let mut w = window();
    let lefts: Vec<_> = ["Mark box", "Mark circle", "Mark item", "Review notes"].iter().map(|n| w.h.get_by_label(n).rect()).collect();
    assert!(lefts.windows(2).all(|p| (p[0].right() - p[1].left()).abs() < 1.0 && p[0].top() == p[1].top()), "next to each other: {lefts:?}");
    assert!(w.app().canvas.marking().is_none() && !w.app().shown(Dock::Review) && w.app().canvas.marks_shown());
    // Pressing any of the three enters mark-up mode with that tool.
    w.push("Mark box");
    assert_eq!(w.app().canvas.marking(), Some(MarkTool::Box));
    assert!(w.app().shown(Dock::Review) && w.status().contains("Mark box"));
    w.push("Mark circle");
    assert_eq!(w.app().canvas.marking(), Some(MarkTool::Circle));
    w.push("Mark item");
    assert_eq!(w.app().canvas.marking(), Some(MarkTool::Item));
    assert!(w.status().contains("Mark item"));
    // Pressing the active one again leaves the mode; so does Esc, and so does picking a dimensioning tool.
    w.push("Mark item");
    assert!(w.app().canvas.marking().is_none() && w.status() == "Marking up is off.");
    w.push("Mark circle");
    w.key(Modifiers::NONE, Key::Escape);
    assert!(w.app().canvas.marking().is_none());
    w.key(CTRL, Key::M);
    assert_eq!(w.app().canvas.marking(), Some(MarkTool::Box), "Ctrl+M enters with the box tool");
    w.push("Radius");
    assert!(w.app().canvas.marking().is_none() && w.app().tool.is_some_and(|t| t.key == "radius"));
    w.push("Mark box");
    assert!(w.app().canvas.marking().is_some() && w.app().tool.is_none());
    // One tool is lit at a time, and Select leaves the mode too.
    let lit = |w: &Window, name: &str| w.h.get_by_label(name).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
    assert!(lit(&w, "Mark box") && !lit(&w, "Select"));
    w.push("Select");
    assert!(w.app().canvas.marking().is_none() && lit(&w, "Select") && !lit(&w, "Mark box"));
    w.push("Mark box");
    // The fourth shows and hides the panel, in the mode or out of it.
    w.push("Review notes");
    assert!(!w.app().shown(Dock::Review) && w.app().canvas.marking().is_some());
    w.push("Review notes");
    assert!(w.app().shown(Dock::Review));
}

#[test]
fn the_window_has_its_menus_bars_panels_and_status_line_at_every_size() {
    for size in [[1500.0, 950.0], [1000.0, 700.0], [640.0, 500.0], [480.0, 320.0]] {
        let mut w = sized(size);
        for name in ["File", "Edit", "View", "Tools", "Help", "Open", "Select", "Drawing", "Items and rule check", "Check drawing"] {
            assert!(w.sees(name), "{name} at {size:?}");
        }
        assert_eq!(w.sees("More tools") || w.sees("More drawing tools"), size[0] < 950.0, "everything is on the bars at 1000 wide: {size:?}");
        assert!(w.app().canvas.size.x >= 150.0 && w.app().canvas.size.y >= 80.0, "{size:?}: {:?}", w.app().canvas.size);
        assert!(w.status().starts_with("Pick a tool on the toolbar"));
    }
}

#[test]
fn what_does_not_fit_on_the_bars_is_in_their_last_button() {
    let mut w = sized([480.0, 320.0]);
    assert!(["Mark box", "Mark circle", "Mark item", "Review notes"].iter().all(|n| w.sees(n)), "the note tools stay");
    assert!(!w.sees("Fit"));
    w.app().canvas.zoom = 9.0;
    w.push("More tools");
    w.push("Fit");
    assert!(w.app().canvas.zoom < 9.0);
}

#[test]
fn menus_and_keys_do_what_their_lines_say() {
    let mut w = window();
    w.push("Edit");
    assert!(w.sees("Delete selected item"));
    w.key(Modifiers::NONE, Key::Escape);
    let zoom = w.app().canvas.zoom;
    w.app().canvas.zoom = 9.0;
    w.key(Modifiers::NONE, Key::F);
    assert!((w.app().canvas.zoom - zoom).abs() < 1e-9, "F fits the sheet");
    let id = w.dims().remove(0);
    let at = w.on_text(&id);
    w.click(at);
    assert_eq!(w.status(), format!("Selected {id}. Drag to move, Delete to remove."));
    w.key(Modifiers::NONE, Key::Delete);
    assert!(w.sheet().item(&id).is_none() && w.app().state.dirty);
    w.key(CTRL, Key::Z);
    assert!(w.sheet().item(&id).is_some());
    w.key(CTRL, Key::Y);
    assert!(w.sheet().item(&id).is_none());
    // A letter typed into a box is not a shortcut.
    w.app().ask_text("Note", "Text of the note:", "", false, |_, _| {});
    w.settle();
    w.app().canvas.zoom = 9.0;
    w.h.event(Event::Text("F".into()));
    w.key(Modifiers::NONE, Key::F);
    assert_eq!(w.app().canvas.zoom, 9.0);
    assert_eq!(w.question(), "Text of the note: [F]");
}

// ---- marking up ----

#[test]
fn box_drag_window_and_crossing() {
    let mut w = window();
    w.push("Mark box");
    let (id, number, whole) = w.far_dim();
    w.app().canvas.show_box(box_grow(whole, 12.0));
    let (lower_left, upper_right) = ([number[0], number[1]], [number[2], number[3]]);
    let (from, to) = ([whole[0], whole[1]], [whole[2], whole[3]]);
    // Left to right is a window: the box is shown live, and the status bar names the rule.
    w.pull(from, to, Modifiers::NONE);
    assert!(w.status().contains("inside only"), "{}", w.status());
    assert!(w.app().canvas.pending.is_none() && w.app().note().is_none(), "nothing is made until the button is let go");
    w.let_go(to, Modifiers::NONE);
    assert!(!w.app().state.dirty, "nothing is stored until the note is given");
    assert!(w.app().note().is_some_and(Note::is_new), "the note is asked for at once");
    let pending = w.pending();
    assert!(pending.kind == Kind::Box && pending.shape.unwrap().1 == Rule::Window && pending.items.contains(&id));
    w.app().note_cancelled();
    // A window round the number only does not take the dimension: its lines run on outside the box.
    w.drag(lower_left, upper_right);
    assert!(!w.pending().items.contains(&id));
    w.app().note_cancelled();
    // The same box dragged right to left is crossing: everything it touches, upward or downward.
    w.pull(upper_right, lower_left, Modifiers::NONE);
    assert!(w.status().contains("everything touched"));
    w.let_go(lower_left, Modifiers::NONE);
    assert!(w.pending().shape.unwrap().1 == Rule::Crossing && w.pending().items.contains(&id));
    w.app().note_cancelled();
    w.drag([number[2], number[1]], [number[0], number[3]]);
    assert!(w.pending().items.contains(&id));
    w.app().note_cancelled();
    // Alt gives the other rule in either direction.
    w.drag_with(lower_left, upper_right, ALT);
    assert!(w.pending().shape.unwrap().1 == Rule::Crossing && w.pending().items.contains(&id));
    w.app().note_cancelled();
    w.drag_with(upper_right, lower_left, ALT);
    assert!(w.pending().shape.unwrap().1 == Rule::Window && !w.pending().items.contains(&id));
    // The note makes it a mark.
    w.accept("Move this further out");
    let mark = w.mark(1);
    assert!(mark.note == "Move this further out" && mark.status == Status::Open && w.app().state.dirty);
    assert!(w.app().title.ends_with('*'), "{}", w.app().title);
    let rows = w.app().canvas.mark_rows().to_vec();
    assert!(rows.len() == 1 && !g::point_in_poly(rows[0].tag, &mark.outline().unwrap()));
    assert!(w.sees("1 Open:  Move this further out"));
    // OK with nothing typed discards the mark being made.
    w.drag(from, to);
    w.accept("   ");
    assert!(w.numbers() == [1] && w.app().canvas.pending.is_none());
    // Starting the next mark keeps a note that was typed and not yet confirmed.
    w.drag(to, from);
    w.app().note_mut().unwrap().text = "typed, then went on".into();
    let elsewhere = [whole[2] + 4.0, whole[3] + 4.0];
    w.drag(elsewhere, [elsewhere[0] + 9.0, elsewhere[1] + 7.0]);
    assert_eq!(w.mark(2).note, "typed, then went on");
    assert!(w.app().canvas.pending.is_some() && w.mark(2).shape.unwrap().1 == Rule::Crossing);
    // Undo and redo cover the marks.
    w.app().note_cancelled();
    w.settle();
    w.key(CTRL, Key::Z);
    assert_eq!(w.numbers(), [1]);
    w.key(CTRL, Key::Y);
    assert_eq!(w.numbers(), [1, 2]);
    // A drag shorter than about 3 mm is a click: on an item it marks that item, as the item tool does.
    w.app().canvas.fit();
    let spot = w.on_text(&id);
    w.drag(spot, [spot[0] + 0.6, spot[1] + 0.3]);
    assert!(w.pending().kind == Kind::Items && w.pending().items == [id] && w.pending().shape.is_none());
    w.app().note_cancelled();
    // The marks stay on show outside the mode, until the view menu hides them.
    w.push("Mark box");
    assert!(w.app().canvas.marking().is_none() && w.app().canvas.mark_rows().len() == 2);
    w.push("View");
    w.push("Show review notes");
    assert!(w.app().canvas.mark_rows().is_empty());
}

#[test]
fn circle_drag_from_the_centre() {
    let mut w = window();
    w.push("Mark circle");
    let (id, number, whole) = w.far_dim();
    let centre = g::box_center(number);
    let far = |b: Box2| g::box_poly(b).into_iter().map(|q| dist(centre, q)).fold(0.0, f64::max);
    let (reach, short) = (far(whole), far(number));
    w.app().canvas.show_box(box_grow([centre[0] - reach, centre[1] - reach, centre[0] + reach, centre[1] + reach], 6.0));
    assert!(short < reach - 3.0);
    w.drag(centre, [centre[0] + short, centre[1]]);
    let pending = w.pending();
    let Some((Shape::Circle { centre: found, radius }, Rule::Window)) = pending.shape else { panic!("{pending:?}") };
    assert!(dist(found, centre) < 0.6 && (radius - short).abs() < 0.6 && !pending.items.contains(&id));
    w.app().note_cancelled();
    // With Alt held it is crossing: it touches the dimension, so it takes it.
    w.drag_with(centre, [centre[0], centre[1] + short], ALT);
    assert!(w.pending().shape.unwrap().1 == Rule::Crossing && w.pending().items.contains(&id));
    w.app().note_cancelled();
    // Large enough to hold the whole dimension it takes it; the direction makes no difference.
    w.drag(centre, [centre[0] - reach, centre[1]]);
    assert!(w.pending().shape.unwrap().1 == Rule::Window && w.pending().items.contains(&id));
    w.accept("Check this");
    assert_eq!(w.mark(1).kind, Kind::Circle);
}

#[test]
fn handles_resize_and_move_the_selected_mark() {
    let mut w = window();
    w.push("Mark box");
    let (id, number, whole) = w.far_dim();
    w.app().canvas.show_box(box_grow(whole, 25.0));
    // The mark being made has handles, and resizing it finds its items again, with the same note.
    w.drag([number[0], number[1]], [number[2], number[3]]);
    assert!(!w.pending().items.contains(&id));
    w.app().note_mut().unwrap().text = "half typed".into();
    w.drag([number[0], number[1]], [whole[0], whole[1]]);
    w.drag([number[2], number[3]], [whole[2], whole[3]]);
    assert!(w.pending().items.contains(&id) && w.app().note().unwrap().text == "half typed" && w.app().note().unwrap().mark.items.contains(&id));
    assert!(w.numbers().is_empty(), "still nothing stored");
    w.accept("All of this dimension");
    let mark = w.mark(1);
    assert!(mark.items.contains(&id) && w.app().canvas.selected_shape().unwrap().0 == Some(1), "the mark just made is selected");
    // A side handle moves one edge; one undo step.
    let bounds = |m: &Mark| m.shape.unwrap().0.bounds();
    let [x0, y0, x1, y1] = bounds(&mark);
    let side = [x1, (y0 + y1) / 2.0];
    w.drag(side, [x1 + 10.0, side[1] + 3.0]);
    let wider = w.mark(1);
    assert!((bounds(&wider)[2] - x1 - 10.0).abs() < 0.6 && bounds(&wider)[..2] == [x0, y0] && bounds(&wider)[3] == y1 && wider.note == mark.note);
    assert!(w.status().starts_with("Note 1: box, inside only"), "{}", w.status());
    w.key(CTRL, Key::Z);
    assert_eq!(w.mark(1), mark, "one step back");
    // Dragging inside moves it; its items are found again.
    let inside = [x0 + (x1 - x0) * 0.3, y0 + (y1 - y0) * 0.3];
    let shift = whole[2] - whole[0] + 6.0;
    w.drag(inside, [inside[0] + shift, inside[1]]);
    assert!((bounds(&w.mark(1))[0] - x0 - shift).abs() < 0.6 && !w.mark(1).items.contains(&id) && w.app().note().is_none());
    w.key(CTRL, Key::Z);
    // With its note open, the note follows the resize.
    w.app().open_mark(1);
    w.settle();
    w.drag([x1, y1], [x1 + 5.0, y1 + 5.0]);
    let stored = w.mark(1);
    assert_eq!(w.app().note().unwrap().mark.shape, stored.shape);
    w.app().note_cancelled();
    // A circle: the radius follows the handle, the centre stays.
    w.push("Mark circle");
    let centre = [whole[2] + 30.0, whole[3] + 10.0];
    w.app().canvas.show_box(box_grow([centre[0], centre[1], centre[0], centre[1]], 20.0));
    w.drag(centre, [centre[0] + 8.0, centre[1]]);
    w.accept("A place");
    let Some((Shape::Circle { centre: was, radius }, _)) = w.mark(2).shape else { panic!() };
    w.drag([was[0], was[1] + radius], [was[0], was[1] + 14.0]);
    let Some((Shape::Circle { centre: now, radius }, _)) = w.mark(2).shape else { panic!() };
    assert!(now == was && (radius - 14.0).abs() < 0.6);
    // Choosing a mark in the panel, or clicking its tag, selects it.
    w.app().go_to_mark(1, false);
    let tag = w.app().canvas.mark_rows().iter().find(|r| r.number == 2).unwrap().tag;
    w.click(tag);
    assert_eq!(w.app().canvas.focus, Some(2));
    // A freehand loop from an old file is shown and selected like any other, and has no handles.
    let old = json!({"number": 3, "sheet": "S1", "kind": "loop", "loop": [[20, 20], [40, 21], [41, 35], [21, 36]], "items": [], "note": "from an old file"});
    w.desk(move |d| d.session.doc.drawing.markups.push(old.as_object().unwrap().clone()));
    w.app().go_to_mark(3, false);
    assert!(w.app().canvas.selected_shape().is_none() && w.app().canvas.mark_rows().iter().any(|r| r.number == 3));
    // Outside the mode nothing has handles.
    w.app().mark_with(None);
    w.app().go_to_mark(1, false);
    assert!(w.app().canvas.selected_shape().is_none());
}

#[test]
fn click_marks_and_shift_click_adds() {
    let mut w = window();
    w.push("Mark item");
    let dims = w.dims();
    let [first, second, third] = [0, 1, 2].map(|i| dims[i].clone());
    w.click([4.0, 4.0]);
    assert!(w.app().canvas.pending.is_none() && w.app().note().is_none(), "a click on empty paper does nothing");
    let at = w.on_text(&first);
    w.click(at);
    assert_eq!(w.pending().items, std::slice::from_ref(&first));
    for id in [&second, &third, &second] {
        w.app().note_mut().unwrap().text = "goes on".into();
        let at = w.on_text(id);
        // The note may stand over the item: put it away from here, as a person would.
        w.app().canvas.origin = [at[0] - 20.0, at[1] + 20.0];
        w.drag_with(at, at, Modifiers::SHIFT);
        assert_eq!(w.app().note().unwrap().text, "goes on");
    }
    assert_eq!(w.pending().items, [first.clone(), third.clone()], "Shift-click adds, and lets go of one already taken");
    assert_eq!(w.app().note().unwrap().mark.items, [first.clone(), third.clone()]);
    w.accept("These two disagree");
    assert!(w.mark(1).kind == Kind::Items && w.mark(1).items == [first, third]);
    // A click on a view, away from any annotation, marks that spot of the view.
    w.app().canvas.fit();
    let sheet = w.sheet();
    let top = sheet.views.iter().find(|v| v.direction == "top").unwrap();
    let c = g::box_center(sheet.boxes[&top.id]);
    let zoom = w.app().canvas.zoom;
    let spots = (-30..=30).step_by(4).flat_map(|dx| (-20..=20).step_by(4).map(move |dy| [c[0] + f64::from(dx), c[1] + f64::from(dy)]));
    let spot = spots.into_iter().find(|p| pick::anything_at(&sheet, *p, zoom) == Some(top.id.as_str())).unwrap();
    w.click(spot);
    assert!(w.pending().items == [top.id.clone()] && w.pending().view.as_ref() == Some(&top.id));
    w.accept("Section through this hole");
    // Double-click on a tag opens the note of that mark, with what was said.
    w.answer_as_agent(1, Status::Question, "Which of the two is right?");
    let tag = w.app().canvas.mark_rows().iter().find(|r| r.number == 1).unwrap().tag;
    w.double_click(tag);
    assert_eq!(w.app().note().unwrap().number, Some(1));
    assert!(w.sees("Which of the two is right?"));
    w.app().note_mut().unwrap().answer = "The upper one".into();
    w.app().note_accepted();
    let said: Vec<_> = w.mark(1).thread.iter().map(|e| (e.who, e.text.clone())).collect();
    assert!(w.mark(1).status == Status::Open && said == [(Who::Ai, "Which of the two is right?".into()), (Who::User, "The upper one".into())]);
}

#[test]
fn the_note_is_typed_into_and_answered_by_keys_and_buttons() {
    let mut w = window();
    w.push("Mark item");
    let id = w.dims().remove(0);
    let at = w.on_text(&id);
    w.click(at);
    assert!(w.sees_part(&format!("On {id}")), "{}", w.app().note().unwrap().about());
    assert!(w.sees("Review note"));
    assert_eq!(w.h.query_all_by_label("Delete").count(), 1, "only the one on the bar");
    w.h.event(Event::Text("Two decimals here".into()));
    w.key(CTRL, Key::Enter);
    assert!(w.app().note().is_none() && w.mark(1).note == "Two decimals here");
    w.click(at);
    w.h.event(Event::Text("never mind".into()));
    w.key(Modifiers::NONE, Key::Escape);
    assert!(w.app().note().is_none() && w.numbers() == [1] && w.app().canvas.pending.is_none());
    assert!(w.app().canvas.marking().is_some(), "Esc in the note ends the note, not the marking up");
    w.click(at);
    w.push("OK");
    assert!(w.app().note().is_none() && w.numbers() == [1], "OK with nothing typed");
    // An existing mark: what was said, a box to answer, Reopen and Delete.
    w.answer_as_agent(1, Status::Question, "Two decimals on every dimension, or this one?");
    w.app().open_mark(1);
    w.settle();
    assert!(w.sees("Review note 1 - question") && w.h.query_all_by_label("Delete").count() == 2 && !w.sees("Reopen"));
    w.h.event(Event::Text("This one only".into()));
    w.push("OK");
    assert!(w.mark(1).status == Status::Open && w.mark(1).thread.last().unwrap().text == "This one only");
    w.answer_as_agent(1, Status::Done, "Done.");
    w.app().open_mark(1);
    w.settle();
    w.push("Reopen");
    assert!(w.mark(1).status == Status::Open && w.app().note().is_none());
    w.app().open_mark(1);
    w.settle();
    w.push_nth("Delete", 1);
    assert!(w.numbers().is_empty() && w.status() == "Note 1 deleted. Ctrl+Z brings it back.");
    w.key(CTRL, Key::Z);
    assert_eq!(w.numbers(), [1]);
}

#[test]
fn the_panel_goes_to_marks_opens_and_clears_them() {
    let mut w = window();
    let (dims, sheet) = (w.dims(), w.sheet());
    for (id, note) in dims.clone().into_iter().zip(["First thing\nwith more below", "Second thing", "Third thing"]) {
        w.desk(move |d| {
            let mark = d.session.doc.mark_for_items(None, &[id], None).unwrap();
            d.session.doc.add_mark(mark, note).unwrap()
        });
    }
    w.answer_as_agent(2, Status::Question, "Which side do you want it on?");
    w.answer_as_agent(3, Status::Done, "Moved below the view.");
    w.push("Review notes");
    let row = "2 Question:  Second thing\nAI asks:  Which side do you want it on?";
    assert!(w.sees("1 Open:  First thing") && w.sees(row) && w.sees("3 Done:  Third thing\nAI:  Moved below the view."));
    assert!(w.sees_part("1 review note open, 1 awaiting an answer, 1 done"));
    // Choosing a row goes to the mark.
    (w.app().canvas.zoom, w.app().canvas.origin) = (9.0, [0.0, 60.0]);
    w.push(row);
    assert!(w.app().canvas.focus == Some(2) && w.status().contains("Which side"));
    let (at, size) = (g::box_center(sheet.boxes[&dims[1]]), w.app().canvas.size);
    let q = w.app().canvas.to_canvas(at);
    assert!((0.25..0.75).contains(&(q.x / size.x)) && (0.25..0.75).contains(&(q.y / size.y)), "the mark is brought to the middle");
    // Clear done.
    w.push("Clear done");
    assert!(w.numbers() == [1, 2] && w.status() == "Removed 1 note that was done. Ctrl+Z brings them back.");
    w.key(CTRL, Key::Z);
    assert_eq!(w.numbers(), [1, 2, 3]);
}

// ---- the tools ----

#[test]
fn a_dimension_is_two_clicks_and_a_place() {
    let mut w = window();
    w.push("Dimension");
    assert!(w.status().starts_with("Click an edge, circle or arc"), "{}", w.status());
    let sheet = w.sheet();
    let zoom = w.app().canvas.zoom;
    let clear = |f: &&crate::document::Feature| {
        let p = g::lerp(f.line[0], f.line[1], 0.5);
        f.kind == crate::document::EdgeKind::Line && f.line.len() == 2 && pick::feature_at(&sheet, p, zoom).is_some_and(|g| g.id == f.id && g.view == f.view)
    };
    let edge = sheet.features.iter().filter(|f| f.visible).find(clear).unwrap().clone();
    let count = w.stored().len();
    w.click([4.0, 4.0]);
    assert!(w.status().starts_with("Nothing there: click an edge, circle or arc."));
    w.click(g::lerp(edge.line[0], edge.line[1], 0.5));
    assert_eq!(w.app().canvas.marked, [(edge.id.clone(), edge.view.clone())]);
    w.click([6.0, 6.0]);
    let added = w.added();
    assert_eq!((w.stored().len(), &added["type"], &added["view"]), (count + 1, &json!("linear"), &json!(edge.view)));
    let id = added["id"].as_str().unwrap().to_owned();
    assert!(w.status().starts_with(&format!("Added {id}  ")) && w.app().canvas.selection == Some(id) && w.app().tool.is_some(), "{}", w.status());
    // What cannot be done is said, and nothing is changed.
    w.app().carry_out("add_radius_dimension", json!({"view": edge.view, "feature": edge.id}));
    assert!(w.status().starts_with("Not done: ") && w.stored().len() == count + 1, "{}", w.status());
    w.key(Modifiers::NONE, Key::Escape);
    assert!(w.app().tool.is_none() && w.status().starts_with("Select:"));
}

#[test]
fn tools_ask_what_the_clicks_do_not_say() {
    let mut w = window();
    let sheet = w.sheet();
    let view = sheet.views.iter().find(|v| v.direction == "top").unwrap().clone();
    let p = view.center;
    let edge = sheet.features.iter().find(|f| f.view == view.id && f.visible && f.kind == crate::document::EdgeKind::Line).unwrap().clone();
    let on_edge = Some((edge.id.clone(), edge.view.clone()));
    let click = |w: &mut Window, tool: &str, feature: Option<(String, String)>| {
        w.app().choose_tool(Some(tool));
        w.app().tool_click(p, feature);
    };
    click(&mut w, "datum", on_edge.clone());
    assert_eq!(w.question(), "Datum letter: [A]");
    w.answer("c");
    let datum = w.added();
    assert_eq!((&datum["type"], &datum["letter"]), (&json!("datum"), &json!("C")));
    click(&mut w, "weld", on_edge.clone());
    assert!(w.question().starts_with("Weld type: [fillet, square, v, bevel, u, j, plug, spot, seam"), "{}", w.question());
    w.answer("examine");
    w.answer("PT");
    assert_eq!(w.question(), "Size (leg or depth), or leave as is for none: [6]");
    w.answer("");
    w.answer("both");
    assert_eq!(w.added()["type"], "weld", "{}", w.status());
    click(&mut w, "section", on_edge.clone());
    w.answer("horizontal");
    assert!(w.sheet().views.iter().any(|v| v.kind == "section"), "{}", w.status());
    click(&mut w, "target", None);
    w.answer("A2");
    assert_eq!(w.added()["type"], "datum_target", "{}", w.status());
    click(&mut w, "balloon", None);
    assert_eq!(w.question(), "Item number: [1]");
    w.answer("7");
    click(&mut w, "balloon", None);
    assert_eq!(w.question(), "Item number: [8]");
    w.app().questions.clear();
    click(&mut w, "note", None);
    w.answer("BREAK EDGES");
    assert_eq!(w.added()["text"], "BREAK EDGES");
    click(&mut w, "detail", None);
    assert!(w.question().starts_with("Radius of the region in model mm: ["));
    w.app().questions.clear();
    click(&mut w, "viewset", None);
    assert_eq!(w.app().form().unwrap().field("view").map(|f| f.text.clone()), Some(view.id.clone()));
}

#[test]
fn a_tool_from_a_group_opens_its_form_and_clicks_fill_it() {
    let mut w = window();
    let ctx = w.h.ctx.clone();
    w.app().command(&ctx, Command::Tool("add_gdt_frame"));
    w.settle();
    assert!(w.app().form().is_some() && w.sees("Run"));
    let sheet = w.sheet();
    let zoom = w.app().canvas.zoom;
    let edge = sheet.features.iter().find(|f| pick::item_at(&sheet, f.line[0]).is_none() && pick::feature_at(&sheet, f.line[0], zoom).is_some()).unwrap();
    let hit = pick::feature_at(&sheet, edge.line[0], zoom).unwrap();
    w.app().did(Did::Picked { feature: Some(hit.id.clone()), view: hit.view.clone() });
    assert_eq!(w.app().form().unwrap().field("view").map(|f| f.text.clone()), Some(hit.view.clone()));
    w.push("Run");
    assert!(w.app().form().is_some(), "the form stays, with what it said");
    // The tools that have a window or question of their own open that.
    w.app().command(&ctx, Command::Tool("set_title_block"));
    assert!(w.question().contains("title") && !w.question().contains("projection") && w.question().contains("logo"));
}

#[test]
fn the_title_block_sends_only_what_changed() {
    let mut w = window();
    let ctx = w.h.ctx.clone();
    w.app().command(&ctx, Command::Tool("set_title_block"));
    let question = w.app().questions.pop_front().unwrap();
    let Ask::Fields(fields) = &question.ask else { panic!() };
    let now = fields.iter().map(|f| (f.id.clone(), if f.id == "title" { "NEW TITLE".into() } else { f.text.clone() })).collect();
    (question.then)(w.app(), Answer::Fields(now));
    let title = w.desk(|d| d.session.doc.drawing.title.clone());
    assert_eq!((&title["title"], &title["drawing_no"], title.contains_key("scale")), (&json!("NEW TITLE"), &json!("T-001"), false));
    // Nothing changed, nothing done.
    let steps = w.desk(|d| d.session.doc.steps());
    w.app().command(&ctx, Command::Tool("set_title_block"));
    let question = w.app().questions.pop_front().unwrap();
    let Ask::Fields(fields) = &question.ask else { panic!() };
    let now = fields.iter().map(|f| (f.id.clone(), f.text.clone())).collect();
    (question.then)(w.app(), Answer::Fields(now));
    assert_eq!(w.desk(|d| d.session.doc.steps()), steps);
}

#[test]
fn lay_out_on_the_toolbar_is_one_step_and_shows_the_check() {
    let mut w = window();
    let places = |w: &mut Window| w.desk(|d| d.session.doc.drawing.sheets.iter().flat_map(|s| s.items.clone()).collect::<Vec<_>>());
    let (before, steps) = (places(&mut w), w.desk(|d| d.session.doc.steps()));
    w.push("Lay out");
    assert_eq!(w.status(), "The drawing has a new layout. Undo brings the old places back.");
    assert!(!w.app().found.is_empty() && w.app().form().is_none());
    assert_ne!(w.desk(|d| d.session.doc.steps()), steps);
    w.key(CTRL, Key::Z);
    assert_eq!(places(&mut w), before);
}

#[test]
fn dropping_a_view_keeps_it_in_line() {
    let mut w = window();
    let sheet = w.sheet();
    let top = sheet.views.iter().find(|v| v.direction == "top").unwrap();
    w.app().did(Did::ViewDropped { view: top.id.clone(), dx: 5.0, dy: 7.0 });
    let now = w.sheet().view(&top.id).unwrap().center;
    assert!((now[0] - top.center[0]).abs() < 1e-9 && (now[1] - top.center[1] - 7.0).abs() < 1e-9 && w.status().starts_with("Moved view"), "{now:?}");
}

// ---- files ----

#[test]
fn unsaved_changes_are_asked_about() {
    let mut w = window();
    let id = w.dims().remove(0);
    w.app().run("delete_item", json!({"item": id}), |_, _| {});
    w.push("Edit"); // a menu open does not matter
    w.key(Modifiers::NONE, Key::Escape);
    w.key(CTRL, Key::N);
    assert_eq!(w.question(), "Save changes before starting a new drawing?");
    w.push("Cancel");
    assert!(w.app().state.dirty && w.question().is_empty());
    w.key(CTRL, Key::N);
    w.push("Discard");
    assert!(w.sheet().items.is_empty() && w.sheet().views.is_empty() && w.app().state.path.is_none());
}

#[test]
fn files_are_asked_for_opened_and_dropped() {
    let mut w = empty([1200.0, 800.0]);
    w.push("Mark box");
    assert_eq!(w.status(), "Open a drawing first, then mark it up.");
    let file = w.folder.plate();
    w.files.0.borrow_mut().1 = Some(file);
    w.key(CTRL, Key::O);
    assert_eq!(w.files.0.borrow().0, [FileQuestion::Open]);
    assert!(!w.sheet().items.is_empty() && w.app().title == "Dimension - plate.dsd", "{}", w.app().title);
    w.app().take(std::path::Path::new("part.txt"));
    assert_eq!(w.question(), "part.txt is neither a Dimension drawing (.dsd) nor a STEP or IGES model.");
}

#[test]
fn opening_a_marked_drawing_says_so() {
    let mut w = window();
    let hold = |w: &mut Window, number: u32, status: Status| {
        let id = w.dims().remove(0);
        w.desk(move |d| {
            let mark = d.session.doc.mark_for_items(None, &[id], None).unwrap();
            assert_eq!(d.session.doc.add_mark(mark, "one").unwrap().number, number);
            d.session.doc.edit_mark(number, &MarkEdit { status: Some(status.key()), ..MarkEdit::default() }).unwrap()
        });
    };
    hold(&mut w, 1, Status::Open);
    hold(&mut w, 2, Status::Open);
    assert_eq!(review::waiting(&w.app().state.marks).unwrap(), "This drawing has 2 review notes open: see the Review notes panel (View menu).");
    hold(&mut w, 3, Status::Question);
    assert!(review::waiting(&w.app().state.marks).unwrap().contains("2 review notes open and 1 question from the AI assistant"));
}

#[test]
fn a_drawing_is_open_in_one_window_only() {
    let mut first = window();
    let file = first.folder.join("plate.dsd");
    let mut second = empty([1000.0, 700.0]);
    second.app().open_path(&file);
    second.settle();
    assert_eq!(second.status(), "plate.dsd is open in another window, which was asked to come to the front.");
    assert!(second.app().state.sheet_ids.is_empty() && second.app().state.path.is_none());
    // The first says what is wanted, as when the agent asks for a review.
    first.until("called", |app| app.shown(Dock::Review));
    // Its own file it may open again.
    first.app().open_path(&file);
    first.settle();
    assert!(!first.status().contains("another window"));
    let Window { h, folder: _folder, .. } = first;
    drop(h);
    second.app().open_path(&file);
    second.settle();
    assert_eq!(second.app().state.path, Some(file), "free again once that window is closed");
}

/// What the agent does meanwhile, in a program of its own: here a second drawing of the same file.
fn agent(file: &std::path::Path, job: impl FnOnce(&mut dimension_document::Document)) {
    let mut desk = Desk::new(kit().unwrap());
    desk.open(&file.to_string_lossy()).unwrap();
    job(&mut desk.session.doc);
    desk.session.doc.save(None).unwrap();
}

impl Window {
    /// Until the window has noticed that its file was written, some seconds at most.
    fn until(&mut self, what: &str, ready: impl Fn(&mut App) -> bool) {
        for _ in 0..100 {
            self.h.run_steps(1);
            if ready(self.app()) {
                return self.settle();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("{what}: {}", self.status());
    }
}

#[test]
fn the_drawing_is_read_again_when_its_file_changes() {
    let mut w = window();
    let file = w.folder.join("plate.dsd");
    w.app().canvas.show_box([10.0, 10.0, 40.0, 40.0]);
    let place = (w.app().canvas.zoom, w.app().canvas.origin);
    agent(&file, |doc| {
        let mark = doc.mark_for_items(None, &["d1".into()], None).unwrap();
        doc.add_mark(mark, "n").unwrap();
        doc.edit_mark(1, &MarkEdit { status: Some("question"), say: Some((Who::Ai, "Why?")), note: None }).unwrap();
    });
    w.until("read again", |app| !app.state.marks.is_empty());
    assert_eq!(w.status(), "The drawing changed on disk and was reloaded. The AI assistant asks about 1 note: see Review notes.");
    assert!(w.app().shown(Dock::Review) && (w.app().canvas.zoom, w.app().canvas.origin) == place, "the view stays where it was");
    // With unsaved changes here: ask, and ask once.
    w.app().run("delete_item", json!({"item": "d1"}), |_, _| {});
    agent(&file, |doc| {
        doc.edit_mark(1, &MarkEdit { status: Some("done"), say: Some((Who::Ai, "Done.")), note: None }).unwrap();
    });
    w.until("asked", |app| !app.questions.is_empty());
    assert!(w.question().starts_with("plate.dsd was saved by another program"));
    w.push("No");
    std::thread::sleep(Duration::from_millis(1200));
    w.settle();
    assert!(w.question().is_empty() && w.mark(1).status == Status::Question && w.status().starts_with("The drawing changed on disk. Your unsaved changes were kept"));
    // Saving keeps both: what was changed here, and the agent's answer.
    w.key(CTRL, Key::S);
    w.until("saved", |app| !app.state.dirty);
    assert!(!w.app().state.dirty && w.mark(1).status == Status::Done && w.sheet().item("d1").is_none());
    assert_eq!(w.status(), "Saved. The AI assistant's answers to the review notes, saved meanwhile, were kept.");
    std::thread::sleep(Duration::from_millis(1200));
    w.settle();
    assert!(w.status().starts_with("Saved."), "its own saving is no news: {}", w.status());
}

#[test]
fn a_long_job_does_not_stop_the_window() {
    let mut w = window();
    let (go, wait) = channel::<()>();
    w.app().patience = Duration::from_millis(20);
    let started = std::time::Instant::now();
    w.app().work(move |_| {
        dimension_geom::progress::report("Counting to a hundred");
        wait.recv_timeout(Duration::from_secs(20)).unwrap();
    }, |app, ()| app.status = "Counted.".into());
    assert!(started.elapsed() < Duration::from_secs(5) && w.app().line.busy());
    // Later jobs wait their turn; what each leads to follows in the same order.
    w.app().run("delete_item", json!({"item": "d1"}), |app, _| app.status += " Deleted.");
    w.settle();
    assert!((w.sees_part("Counting to a hundred ...") || w.sees_part("Working ...")) && w.sheet().item("d1").is_some());
    // Keys and clicks are for the drawing as it will be; zooming goes on.
    let key = Event::Key { key: Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    let click = |pressed, button| Event::PointerButton { pos: Pos2::ZERO, button, pressed, modifiers: Modifiers::NONE };
    let mut input = egui::RawInput { events: vec![key, click(true, PointerButton::Primary), click(false, PointerButton::Primary), click(true, PointerButton::Secondary)], ..egui::RawInput::default() };
    let ctx = w.h.ctx.clone();
    eframe::App::raw_input_hook(w.app(), &ctx, &mut input);
    assert_eq!(input.events, [click(false, PointerButton::Primary), click(true, PointerButton::Secondary)]);
    go.send(()).unwrap();
    w.until("done", |app| !app.line.busy());
    assert_eq!(w.status(), "Counted. Deleted.");
    assert!(w.sheet().item("d1").is_none());
}

#[test]
fn a_fault_of_the_program_is_said_and_the_window_goes_on() {
    let mut w = window();
    w.app().work(|_| -> () { panic!("a fault made by the test") }, |app, ()| app.status = "never".into());
    assert!(w.question().starts_with("Dimension hit an internal error.") && w.status() != "never");
    w.app().questions.clear();
    assert_eq!(w.desk(|d| d.session.doc.drawing.sheets.len()), 1);
}

// ---- panels ----

#[test]
fn the_check_is_listed_and_a_finding_selects_its_item() {
    let mut w = window();
    w.push("Check drawing");
    let texts: Vec<_> = w.app().found.iter().map(|f| f.text.clone()).collect();
    assert!(!texts.is_empty());
    let known = |t: &String| ["ERROR: ", "WARNING: ", "INFO: ", "NOT DIMENSIONED: "].iter().any(|s| t.starts_with(s)) || t == "No rule violations." || t.starts_with("Every recognised");
    assert!(texts.iter().all(known), "{texts:?}");
    let id = w.dims().remove(1);
    let item = w.sheet().item(&id).unwrap().clone();
    let row = format!("{} {}  ·  {} {}", item.kind(), item.text, item.whereabouts, item.id);
    assert!(!item.whereabouts.is_empty() && w.sees(&row), "{row}");
    w.push(&row);
    assert_eq!(w.app().canvas.selection, Some(id));
}

#[test]
fn panels_close_float_and_come_back() {
    let mut w = window();
    w.push("Close Items and rule check");
    assert_eq!(w.app().items_dock, Place::Hidden);
    w.push("View");
    w.push("Items and rule check panel");
    assert!(w.app().shown(Dock::Items));
    w.push("Review notes");
    assert!(w.app().shown(Dock::Review) && !w.app().shown(Dock::Items), "in front of the other");
    w.push("Show in a window of its own");
    assert!(w.app().review_dock == Place::Floating && w.app().shown(Dock::Items));
    w.push("Put back into the main window");
    assert!(w.app().review_dock == Place::Docked && w.app().shown(Dock::Review));
    // The list of all tools.
    w.push("View");
    w.push("All tools panel (list on the left)");
    assert!(w.app().tools_panel && w.sees("Pick a tool above"));
    w.h.get_by_label("Add linear dimension").click();
    w.settle();
    assert_eq!(w.app().panel_form.as_ref().map(|f| f.tool.name), Some("add_linear_dimension"));
    assert!(w.app().canvas.size.x > vec2(400.0, 0.0).x);
}

#[test]
fn the_reference_windows_open() {
    let mut w = window();
    let ctx = w.h.ctx.clone();
    if crate::books::data_folder().is_none() {
        return; // the tests run outside the project
    }
    w.app().command(&ctx, Command::Guide("dimensioning"));
    w.settle();
    assert!(w.app().guide.is_some());
    w.app().command(&ctx, Command::Standards);
    w.settle();
    assert!(w.app().library.as_ref().is_some_and(|l| !l.adding));
    w.app().command(&ctx, Command::AddStandards);
    w.settle();
    assert!(w.app().library.as_ref().is_some_and(|l| l.adding));
}

/// The library window by itself, with a folder of its own for the person's documents.
fn library(own: &std::path::Path, size: [f32; 2]) -> Harness<'static, Option<crate::books::Library>> {
    let (data, own) = (crate::books::data_folder().unwrap(), own.to_path_buf());
    let build = Harness::builder().with_size(egui::vec2(size[0], size[1])).with_max_steps(200);
    build.build_ui_state(move |ui, state: &mut Option<crate::books::Library>| {
        let ctx = ui.ctx().clone();
        state.get_or_insert_with(|| { crate::look::apply(&ctx); crate::books::Library::with_folder(&ctx, &data, Some(own.clone())) }).ui(ui);
    }, None)
}

#[test]
fn a_document_is_added_in_the_library_window() {
    if crate::books::data_folder().is_none() {
        return;
    }
    let root = std::env::temp_dir().join(format!("dimension-window-library-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut w = library(&root.join("mine"), [1200.0, 800.0]);
    w.run();
    w.get_by_label_contains("Add your standards...").click();
    w.run();
    assert!(w.query_by_label_contains("None yet.").is_some());
    std::fs::write(root.join("Company rules.md"), "---\ntitle: Company rules, issue 3\nfamily: Company\n---\n## 4 Holes\nEvery hole is reamed.\n").unwrap();
    let ctx = w.ctx.clone();
    w.state_mut().as_mut().unwrap().add(&ctx, root.join("Company rules.md"));
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        w.step();
        if w.query_by_label_contains("Added: Company rules, issue 3 (1 page, 1 section)").is_some() {
            break;
        }
    }
    assert!(w.query_by_label_contains("Added: Company rules, issue 3 (1 page, 1 section)").is_some());
    assert!(w.query_by_label_contains("Yours (1)").is_some());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn bodies_missing_in_a_section_are_told_of() {
    let mut w = window();
    w.desk(|d| {
        let clamp = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/models/TM08_clamp_assembly.step");
        d.run("new_drawing", json!({})).unwrap();
        d.import(clamp.to_str().unwrap()).unwrap();
        let mut model = Arc::into_inner(d.session.doc.model.take().unwrap()).unwrap();
        let most = (0..model.body.solids).map(|n| model.body.shape.solid(n).unwrap().volume()).fold(0.0, f64::max);
        model.knife = Some(Box::new(move |leaves, shape, tool| if shape.volume() > most * 0.999 { None } else { dimension_geom::project::kernel(leaves, shape, tool) }));
        d.session.doc.model = Some(Arc::new(model));
    });
    assert!(!w.sees_part("could not be cut"));
    w.app().run("add_section_view", json!({"view": "V1", "through": "@0,0", "cut": "vertical"}), |_, _| {});
    w.settle();
    assert!(w.sees_part("One body of the assembly could not be cut and is missing in section A."));
    w.push("OK");
    // Once is enough.
    w.app().run("set_view", json!({"view": "V1", "show_hidden": true}), |_, _| {});
    w.settle();
    assert!(!w.sees_part("could not be cut"));
}
