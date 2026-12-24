//! The sheet on the screen: panning and zooming, picking and dragging, and the review marks drawn over it.
//!
//! What the mouse does is worked out here in sheet millimetres and handed on as [`Did`]; nothing here changes the drawing.

mod gpu;
pub mod paint;
mod shapes;

use std::sync::Arc;

use eframe::egui::{self, Pos2, Rect, Vec2, pos2, vec2};
use eframe::egui_wgpu::RenderState;

use dimension_tools::Map;

use crate::document::{Sheet, View};
use dimension_document::marks::{self, Handle, Mark, Rule, Shape, TagRow};
use crate::pick;
use dimension_geom::geom2d::{self as g, Box2, Pt, dist};
use crate::review::MarkTool;

/// How near the mouse must be to a handle to take hold of it, in points of the screen.
const GRAB: f64 = 8.0;
/// A box side shorter than this on the screen shows its corner handles only.
const SIDE: f64 = 40.0;
/// Two presses at one place within this time are a double click.
const DOUBLE_CLICK_S: f64 = 0.5;

/// What the person did on the canvas.
#[derive(Clone, Debug, PartialEq)]
pub enum Did {
    /// Clicked an edge, or a view beside its edges: for the form that is open.
    Picked { feature: Option<String>, view: String },
    Selected(String),
    /// Dragged an annotation: the `move_item` arguments.
    Dropped(String, Map),
    ViewDropped { view: String, dx: f64, dy: f64 },
    /// A click while a tool of the toolbar is in use, with the edge under it: its name and its view.
    Clicked(Pt, Option<(String, String)>),
    Cancelled,
    EditRequested(String),
    /// Mark-up: a new box or circle.
    ShapeDrawn(Shape, Rule),
    /// Mark-up: a mark (None: the one being made) was resized or moved.
    MarkReshaped(Option<u32>, Shape),
    /// Mark-up: what the drag in progress will do, for the status bar.
    Hint(String),
    /// Mark-up: a click; true with Shift held.
    MarkClicked(Pt, bool),
    /// The tag of a mark was clicked, or double-clicked.
    MarkSelected(u32),
    MarkOpened(u32),
}

#[derive(Clone, Debug, PartialEq)]
enum Press {
    Pan { from: Pos2, origin: Pt },
    Item { id: String, start: Pt },
    View { id: String, start: Pt },
    Mark(MarkDrag),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// Opens a new box or circle.
    New,
    Click,
    Resize(Handle),
    Move,
}

/// A press while marking up. One that goes nowhere is a click.
#[derive(Clone, Debug, PartialEq)]
struct MarkDrag {
    start: Pt,
    shift: bool,
    way: Way,
    /// The mark being resized or moved (None: the one being made), as it was.
    number: Option<u32>,
    was: Option<(Shape, Rule)>,
    live: bool,
}

pub struct Canvas {
    pub sheet: Option<Arc<Sheet>>,
    /// The review marks of the sheet on show.
    marks: Vec<Mark>,
    /// Points of the screen per millimetre.
    pub zoom: f64,
    /// Sheet millimetres at the upper left corner.
    pub origin: Pt,
    pub size: Vec2,
    /// Where the upper left corner is in the window.
    pub corner: Pos2,
    fit_next: bool,
    pub selection: Option<String>,
    /// The prompt of the toolbar tool in use.
    tool: Option<String>,
    pub hover: Option<(String, String)>,
    /// Edges already clicked for the tool in use: name and view.
    pub marked: Vec<(String, String)>,
    /// Marking up: the mouse draws marks and cannot change the drawing.
    marking: Option<MarkTool>,
    show_marks: bool,
    /// The mark being made, until its note is given.
    pub pending: Option<Mark>,
    /// The mark chosen in the panel or by its tag.
    pub focus: Option<u32>,
    rows: Vec<TagRow>,
    rows_zoom: f64,
    press: Option<Press>,
    /// The box or circle as it is being dragged.
    rubber: Option<(Shape, Rule)>,
    mouse: Option<Pt>,
    last_press: Option<(f64, Pos2)>,
    painter: Option<gpu::Painter>,
    loaded: Option<Arc<Sheet>>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            sheet: None,
            marks: Vec::new(),
            zoom: 2.0,
            origin: [0.0, 300.0],
            size: vec2(800.0, 600.0),
            corner: Pos2::ZERO,
            fit_next: true,
            selection: None,
            tool: None,
            hover: None,
            marked: Vec::new(),
            marking: None,
            show_marks: true,
            pending: None,
            focus: None,
            rows: Vec::new(),
            rows_zoom: 0.0,
            press: None,
            rubber: None,
            mouse: None,
            last_press: None,
            painter: None,
            loaded: None,
        }
    }
}

impl Canvas {
    // ---- content ----

    /// Show a sheet with its marks, or nothing.
    pub fn show(&mut self, sheet: Option<Arc<Sheet>>, marks: Vec<Mark>) {
        self.sheet = sheet;
        self.marks = marks;
        self.rows_zoom = 0.0;
    }

    /// Fit the sheet into the canvas as soon as its size is known.
    pub fn fit_soon(&mut self) {
        self.fit_next = true;
    }

    fn sides(&self) -> (f64, f64) {
        (f64::from(self.size.x).max(50.0), f64::from(self.size.y).max(50.0))
    }

    pub fn fit(&mut self) {
        let Some(sheet) = &self.sheet else { return };
        let (w, h) = self.sides();
        let (sw, sh) = (sheet.scene.width, sheet.scene.height);
        self.zoom = (w / sw).min(h / sh) * 0.97;
        self.origin = [-(w / self.zoom - sw) / 2.0, sh + (h / self.zoom - sh) / 2.0];
    }

    /// Bring a place on the sheet into view: pan to it, and zoom when it would be too small or too large to see.
    pub fn show_box(&mut self, b: Box2) {
        let (w, h) = self.sides();
        let (bw, bh) = ((b[2] - b[0]).max(1.0), (b[3] - b[1]).max(1.0));
        // The zoom at which the place and 15 mm around it fill the canvas.
        let fits = (w / (bw + 30.0)).min(h / (bh + 30.0));
        if self.zoom > fits {
            self.zoom = fits.max(0.2);
        } else if bw.max(bh) * self.zoom < 70.0 {
            self.zoom = self.zoom.max(160.0 / bw.max(bh)).min(fits).min(12.0);
        }
        let [cx, cy] = g::box_center(b);
        self.origin = [cx - w / self.zoom / 2.0, cy + h / self.zoom / 2.0];
        self.fit_next = false;
    }

    /// True when a place on the sheet is wholly on the screen.
    pub fn sees(&self, b: Box2) -> bool {
        let (upper, lower) = (self.to_canvas([b[0], b[3]]), self.to_canvas([b[2], b[1]]));
        upper.x >= 0.0 && upper.y >= 0.0 && lower.x <= self.size.x && lower.y <= self.size.y
    }

    /// Sheet millimetres of a place on the canvas (points from its upper left corner).
    pub fn to_sheet(&self, at: Pos2) -> Pt {
        [self.origin[0] + f64::from(at.x) / self.zoom, self.origin[1] - f64::from(at.y) / self.zoom]
    }

    pub fn to_canvas(&self, p: Pt) -> Pos2 {
        pos2(((p[0] - self.origin[0]) * self.zoom) as f32, ((self.origin[1] - p[1]) * self.zoom) as f32)
    }

    fn zoom_at(&mut self, at: Pos2, factor: f64) {
        let before = self.to_sheet(at);
        self.zoom = (self.zoom * factor).clamp(0.2, 60.0);
        let after = self.to_sheet(at);
        self.origin = [self.origin[0] + before[0] - after[0], self.origin[1] + before[1] - after[1]];
    }

    // ---- what the mouse is for ----

    /// Take up a tool of the toolbar, or lay it down. The prompt says what to click next.
    pub fn set_tool(&mut self, prompt: Option<String>) {
        if prompt.is_none() {
            self.marked.clear();
        }
        self.tool = prompt;
        self.hover = None;
    }

    pub fn marking(&self) -> Option<MarkTool> {
        self.marking
    }

    pub fn set_marking(&mut self, tool: Option<MarkTool>) {
        if self.marking.is_none() && tool.is_some() {
            self.selection = None;
            self.press = None;
        }
        if tool.is_none() {
            self.pending = None;
        }
        self.marking = tool;
        self.drop_mark_drag();
    }

    pub fn marks_shown(&self) -> bool {
        self.show_marks
    }

    pub fn show_marks(&mut self, on: bool) {
        self.show_marks = on;
        self.rows_zoom = 0.0;
    }

    pub fn dragging(&self) -> bool {
        self.press.is_some()
    }

    fn drop_mark_drag(&mut self) {
        if matches!(self.press, Some(Press::Mark(_))) {
            self.press = None;
        }
        self.rubber = None;
    }

    // ---- review marks ----

    /// Where the marks of this sheet and their tags stand.
    pub fn mark_rows(&mut self) -> &[TagRow] {
        if self.rows_zoom.to_bits() != self.zoom.to_bits() {
            self.rows_zoom = self.zoom;
            self.rows = match &self.sheet {
                // On the screen a tag is always the same size, easy to read and to click, however far in or out the sheet is.
                Some(sheet) if self.show_marks => marks::place_tags(&self.marks, &sheet.boxes, Some([sheet.scene.width, sheet.scene.height]), 11.0 / self.zoom),
                _ => Vec::new(),
            };
        }
        &self.rows
    }

    fn tag_at(&mut self, p: Pt) -> Option<u32> {
        marks::tag_at(self.mark_rows(), p, marks::TAG_SLACK)
    }

    /// The longest drag, in millimetres, that still counts as a click: 3 mm, less when zoomed far in.
    pub fn click_limit(&self) -> f64 {
        (14.0 / self.zoom).clamp(0.4, marks::CLICK_MM)
    }

    /// The box or circle that shows grab handles while marking up: the mark being made, else the mark chosen.
    /// Its number (None: the one being made), its shape and the mark.
    pub fn selected_shape(&self) -> Option<(Option<u32>, (Shape, Rule), &Mark)> {
        self.marking?;
        let here = |m: &&Mark| self.sheet.as_ref().is_some_and(|s| s.id == m.sheet);
        if let Some(pending) = &self.pending {
            return Some(pending).filter(here).and_then(|m| Some((None, m.shape?, m)));
        }
        let focus = self.focus.filter(|_| self.show_marks)?;
        let mark = self.marks.iter().filter(here).find(|m| m.number == focus)?;
        Some((Some(mark.number), mark.shape?, mark))
    }

    /// What of the selected shape is under a point: a handle, or its inside.
    fn grip(&mut self, p: Pt) -> Option<Way> {
        let (_, (shape, _), _) = self.selected_shape()?;
        if let Some(handle) = shape.handle_at(p, GRAB / self.zoom, SIDE / self.zoom) {
            return Some(Way::Resize(handle));
        }
        (shape.contains(p) && self.tag_at(p).is_none()).then_some(Way::Move)
    }

    /// The mouse is at `p` with the button down while marking up: the shape as it now stands.
    fn mark_drag_to(&mut self, p: Pt, alt: bool) -> Option<Did> {
        let limit = self.click_limit();
        let tool = self.marking?;
        let Some(Press::Mark(drag)) = &mut self.press else { return None };
        if drag.way == Way::Click || (!drag.live && !matches!(drag.way, Way::Resize(_)) && marks::is_click(drag.start, p, limit)) {
            return None; // not far enough yet to be a drag: it may still be a click
        }
        drag.live = true;
        let (shape, rule, hint) = match (drag.way, drag.was) {
            (way @ (Way::Resize(_) | Way::Move), Some((was, rule))) => {
                let (shape, doing) = match way {
                    Way::Resize(handle) => (was.reshaped(handle, p), "Resizing"),
                    _ => (was.shifted(p[0] - drag.start[0], p[1] - drag.start[1]), "Moving"),
                };
                (shape, rule, format!("{doing} the {} ({}): its items are found again when you let go.", was.word(), rule.words()))
            }
            _ => {
                let circle = tool == MarkTool::Circle;
                let rule = marks::drag_rule(circle, drag.start, p, alt);
                let shape = if circle { Shape::circle(drag.start, dist(drag.start, p)) } else { Shape::boxed(drag.start, p) };
                let takes = match rule {
                    Rule::Window => "takes only the items lying entirely inside it",
                    Rule::Crossing => "takes every item it touches",
                };
                let how = match (alt, circle) {
                    (true, _) => "Let go of Alt",
                    (false, true) => "Hold Alt",
                    (false, false) => "Drag the other way, or hold Alt",
                };
                let word = if circle { "Circle" } else { "Box" };
                (shape, rule, format!("{word}, {}: {takes}.  {how} for {}.", rule.words(), rule.other().words()))
            }
        };
        self.rubber = Some((shape, rule));
        Some(Did::Hint(hint))
    }

    // ---- mouse and keys, in sheet millimetres ----

    /// The left button went down.
    pub fn press(&mut self, p: Pt, shift: bool, double: bool) -> Vec<Did> {
        self.mouse = Some(p);
        if double {
            return self.press_twice(p).into_iter().collect();
        }
        let sheet = self.sheet.clone();
        let feature = || sheet.as_ref().and_then(|s| pick::feature_at(s, p, self.zoom)).map(|f| (f.id.clone(), f.view.clone()));
        if self.tool.is_some() {
            return vec![Did::Clicked(p, feature())];
        }
        if let Some(tool) = self.marking {
            // The drawing itself is not touched. A drag starts here: on a handle of the selected mark it resizes it, inside that
            // mark it moves it, anywhere else it opens a new box or circle.
            let grip = if shift { None } else { self.grip(p) };
            let (number, was) = grip.and(self.selected_shape()).map_or((None, None), |(number, was, _)| (number, Some(was)));
            let way = grip.unwrap_or(if tool == MarkTool::Item { Way::Click } else { Way::New });
            self.press = Some(Press::Mark(MarkDrag { start: p, shift, way, number, was, live: false }));
            return vec![];
        }
        if let Some(number) = self.tag_at(p) {
            return vec![Did::MarkSelected(number)];
        }
        let Some(sheet) = sheet else { return vec![] };
        if let Some(id) = pick::item_at(&sheet, p) {
            self.selection = Some(id.to_owned());
            self.press = Some(Press::Item { id: id.to_owned(), start: p });
            return vec![Did::Selected(id.to_owned())];
        }
        self.selection = None;
        let view = pick::view_at(&sheet, p).map(|v: &View| v.id.clone());
        self.press = view.clone().map(|id| Press::View { id, start: p });
        match (pick::feature_at(&sheet, p, self.zoom), view) {
            (Some(f), _) => vec![Did::Picked { feature: Some(f.id.clone()), view: f.view.clone() }],
            (None, Some(view)) => vec![Did::Picked { feature: None, view }],
            (None, None) => vec![],
        }
    }

    fn press_twice(&mut self, p: Pt) -> Option<Did> {
        if self.tool.is_some() {
            return None;
        }
        if let Some(number) = self.tag_at(p) {
            self.press = None;
            self.rubber = None;
            return Some(Did::MarkOpened(number));
        }
        if self.marking.is_some() {
            return None; // nothing on the drawing is edited while marking up
        }
        let id = pick::item_at(self.sheet.as_deref()?, p)?.to_owned();
        self.press = None;
        Some(Did::EditRequested(id))
    }

    /// The mouse moved, or Alt went down or up.
    pub fn moved(&mut self, p: Pt, alt: bool) -> Option<Did> {
        self.mouse = Some(p);
        if matches!(self.press, Some(Press::Mark(_))) {
            return self.mark_drag_to(p, alt);
        }
        if self.tool.is_some() {
            self.hover = self.sheet.as_ref().and_then(|s| pick::feature_at(s, p, self.zoom)).map(|f| (f.id.clone(), f.view.clone()));
        }
        None
    }

    /// The left button came up.
    pub fn release(&mut self, end: Pt, alt: bool) -> Vec<Did> {
        self.mouse = Some(end);
        let mut out: Vec<Did> = self.mark_drag_to(end, alt).into_iter().collect();
        match self.press.take() {
            Some(Press::Mark(drag)) => {
                let click = marks::is_click(drag.start, end, self.click_limit());
                out.push(match (self.rubber.take(), drag.way) {
                    // It went nowhere: a click, on a tag or on an item.
                    (None, _) => self.tag_at(drag.start).map_or(Did::MarkClicked(drag.start, drag.shift), Did::MarkSelected),
                    // Dragged out and brought back to where it began: nothing is made.
                    (Some(_), Way::New) if click => Did::Hint(String::new()),
                    (Some((shape, rule)), Way::New) => Did::ShapeDrawn(shape, rule),
                    (Some((shape, _)), _) => Did::MarkReshaped(drag.number, shape),
                });
            }
            Some(Press::View { id, start }) if dist(start, end) > 2.0 => {
                let tenth = |x: f64| (x * 10.0).round_ties_even() / 10.0;
                out.push(Did::ViewDropped { view: id, dx: tenth(end[0] - start[0]), dy: tenth(end[1] - start[1]) });
            }
            Some(Press::Item { id, start }) if dist(start, end) > 1.0 => {
                let change = self.sheet.as_ref().and_then(|s| pick::drag_change(s, &id, start, end));
                out.extend(change.map(|change| Did::Dropped(id, change)));
            }
            _ => {}
        }
        out
    }

    /// Esc with the button down gives up the drag, not the marking up.
    pub fn escape(&mut self) -> Option<Did> {
        if matches!(self.press, Some(Press::Mark(_))) {
            self.drop_mark_drag();
            return Some(Did::Hint(String::new()));
        }
        (self.tool.is_some() || self.marking.is_some()).then_some(Did::Cancelled)
    }

    // ---- on the screen ----

    /// `typing`: the keyboard belongs to a box of text or a question.
    pub fn ui(&mut self, ui: &mut egui::Ui, state: Option<&RenderState>, typing: bool) -> Vec<Did> {
        let points = ui.ctx().pixels_per_point();
        // Whole pixels, so that a pixel of the picture is a pixel of the screen.
        let whole = |v: f32| (v * points).round() / points;
        let room = ui.available_rect_before_wrap();
        let rect = Rect::from_min_max(pos2(whole(room.min.x), whole(room.min.y)), pos2(whole(room.max.x), whole(room.max.y)));
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, "Drawing"));
        (self.corner, self.size) = (rect.min, rect.size());
        if self.fit_next && self.sheet.is_some() && rect.width() > 60.0 {
            self.fit();
            self.fit_next = false;
        }
        let did = self.input(ui, &response, rect, typing);
        self.cursor(ui, &response);
        self.paint(ui, rect, state);
        did
    }

    fn input(&mut self, ui: &egui::Ui, response: &egui::Response, rect: Rect, typing: bool) -> Vec<Did> {
        let over = response.contains_pointer();
        let (events, time, space) = ui.input(|i| (i.events.clone(), i.time, i.key_down(egui::Key::Space)));
        let mut out = Vec::new();
        for event in events {
            match event {
                egui::Event::PointerButton { pos, button, pressed: true, modifiers } if over && rect.contains(pos) => {
                    response.request_focus();
                    let at = (pos - rect.min).to_pos2();
                    if button != egui::PointerButton::Primary || (space && !typing) {
                        self.press = Some(Press::Pan { from: at, origin: self.origin });
                        continue;
                    }
                    let double = self.last_press.is_some_and(|(when, place)| time - when < DOUBLE_CLICK_S && place.distance(at) < 5.0);
                    // A third press begins anew.
                    self.last_press = (!double).then_some((time, at));
                    out.extend(self.press(self.to_sheet(at), modifiers.shift, double));
                }
                egui::Event::PointerButton { pos, button, pressed: false, modifiers } => match self.press {
                    Some(Press::Pan { .. }) => self.press = None,
                    Some(_) if button == egui::PointerButton::Primary => out.extend(self.release(self.to_sheet((pos - rect.min).to_pos2()), modifiers.alt)),
                    _ => {}
                },
                egui::Event::PointerMoved(pos) => {
                    let at = (pos - rect.min).to_pos2();
                    if let Some(Press::Pan { from, origin }) = self.press {
                        let by = at - from;
                        self.origin = [origin[0] - f64::from(by.x) / self.zoom, origin[1] + f64::from(by.y) / self.zoom];
                    } else if self.press.is_some() || over {
                        out.extend(self.moved(self.to_sheet(at), ui.input(|i| i.modifiers.alt)));
                    }
                }
                egui::Event::PointerGone => self.hover = None,
                egui::Event::MouseWheel { unit, delta, .. } if over => {
                    // One notch of a wheel is one step; a touchpad sends many small amounts.
                    let notches = if unit == egui::MouseWheelUnit::Point { delta.y / 50.0 } else { delta.y.signum() };
                    if delta.y != 0.0
                        && let Some(pos) = response.hover_pos().or_else(|| ui.input(|i| i.pointer.latest_pos()))
                    {
                        self.zoom_at((pos - rect.min).to_pos2(), 1.2_f64.powf(f64::from(notches)));
                    }
                }
                egui::Event::Zoom(factor) if over => {
                    if let Some(pos) = response.hover_pos() {
                        self.zoom_at((pos - rect.min).to_pos2(), f64::from(factor));
                    }
                }
                egui::Event::Key { key: egui::Key::Escape, pressed: true, .. } if !typing => out.extend(self.escape()),
                _ => {}
            }
        }
        // Alt pressed or let go during a drag swaps the rule.
        if let (Some(Press::Mark(_)), Some(mouse)) = (&self.press, self.mouse) {
            out.extend(self.mark_drag_to(mouse, ui.input(|i| i.modifiers.alt)));
        }
        out
    }

    fn cursor(&mut self, ui: &egui::Ui, response: &egui::Response) {
        use egui::CursorIcon as Icon;
        if !response.contains_pointer() && self.press.is_none() {
            return;
        }
        let grip = match (&self.press, self.mouse) {
            (Some(Press::Mark(drag)), _) => Some(drag.way).filter(|w| matches!(w, Way::Move | Way::Resize(_))),
            (_, Some(p)) => self.grip(p),
            _ => None,
        };
        let icon = match grip {
            _ if matches!(self.press, Some(Press::Pan { .. })) => Icon::Grabbing,
            _ if ui.input(|i| i.key_down(egui::Key::Space)) && !ui.ctx().text_edit_focused() => Icon::Grab,
            Some(Way::Move) => Icon::Move,
            Some(Way::Resize(Handle::N | Handle::S)) => Icon::ResizeVertical,
            Some(Way::Resize(Handle::E | Handle::W)) => Icon::ResizeHorizontal,
            Some(Way::Resize(Handle::Ne | Handle::Sw)) => Icon::ResizeNeSw,
            Some(Way::Resize(Handle::Nw | Handle::Se)) => Icon::ResizeNwSe,
            _ if self.tool.is_some() || self.marking.is_some() => Icon::Crosshair,
            _ => Icon::Default,
        };
        ui.ctx().set_cursor_icon(icon);
    }
}

#[cfg(test)]
mod tests;
