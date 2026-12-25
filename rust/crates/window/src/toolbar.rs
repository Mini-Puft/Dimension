//! The two toolbars and the menus: which buttons there are, in which order, and how they are drawn.

use eframe::egui::{self, Align2, Color32, FontId, Key, KeyboardShortcut, Modifiers, Popup, PopupCloseBehavior, Rect, Sense, Stroke, vec2};

use dimension_tools::Tool;

use crate::document::readable;
use crate::icons::{self, menu_key};
use crate::look::{self, BLUE, EDGE, FAINT_TEXT, INK};
use crate::review::MarkTool;

/// Everything a button, a menu or a key can ask for.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    New,
    Open,
    Import,
    Reimport,
    Save,
    SaveAs,
    Export,
    Undo,
    Redo,
    Delete,
    /// Let the program place the selected item again.
    Auto,
    Tolerance,
    Check,
    /// Every dimension and note gets a new place.
    LayOut,
    Fit,
    NextSheet,
    /// The list of all tools on the left.
    ToolsPanel,
    /// Take up a marking tool, or lay it down when it is in use.
    Mark(MarkTool),
    /// Show or hide the Review notes panel.
    ReviewNotes,
    /// Show or hide the marks on the drawing.
    ShowMarks,
    ItemsPanel,
    Guide(&'static str),
    Standards,
    /// The page of the library where a person adds documents of their own.
    AddStandards,
    LookupFit,
    /// Which AI assistant may start Dimension.
    Connect,
    /// A page of the project, in the browser.
    Site(&'static str),
    About,
    /// The form of a tool, or its own window where there is one.
    Tool(&'static str),
    /// Take up a tool that works by clicking the drawing; None is Select.
    Pick(Option<&'static str>),
}

/// A tool that works by clicking the drawing: a short conversation that asks for one thing at a time.
#[derive(Debug, PartialEq, Eq)]
pub struct PickTool {
    pub key: &'static str,
    pub label: &'static str,
    pub tip: &'static str,
    /// One for each click.
    pub prompts: &'static [&'static str],
}

const fn pick(key: &'static str, label: &'static str, tip: &'static str, prompts: &'static [&'static str]) -> PickTool {
    PickTool { key, label, tip, prompts }
}

pub const PICK_TOOLS: [PickTool; 18] = [
    pick("dimension", "Dimension", "Smart dimension: click an edge for its length, two edges for the distance between them, a circle for its diameter or an arc for its radius.",
        &["Click an edge, circle or arc", "Click a second edge, or click empty space to dimension the first edge by itself", "Click where the dimension should go"]),
    pick("linear", "Between", "Distance between two features, measured centre to centre for holes and circles.",
        &["Click the first feature (edge, hole or circle)", "Click the second feature", "Click where the dimension should go (above or below for horizontal, left or right for vertical)"]),
    pick("diameter", "Diameter", "Diameter of a circle, hole or cylinder.", &["Click a circle, or the side of a cylinder"]),
    pick("radius", "Radius", "Radius of an arc or fillet.", &["Click an arc"]),
    pick("arclength", "Arc length", "Length measured along an arc.", &["Click an arc"]),
    pick("angle", "Angle", "Angle between two straight edges.", &["Click the first straight edge", "Click the second straight edge"]),
    pick("hole", "Hole callout", "Call out a hole or a whole hole pattern: count, diameter, depth, counterbore, bolt circle.", &["Click a hole (its circle)"]),
    pick("centermarks", "Centre marks", "Centre marks and centrelines for every hole and cylinder in a view.", &["Click the view"]),
    pick("note", "Note", "Free text anywhere on the sheet.", &["Click where the note should go"]),
    pick("leader", "Leader note", "A note with an arrow pointing at an edge.", &["Click the edge the note points to"]),
    pick("datum", "Datum", "Datum letter on an edge.", &["Click the edge that is the datum"]),
    pick("target", "Datum target", "Datum target point with its label in a divided circle.", &["Click the spot on the part"]),
    pick("finish", "Finish", "Surface finish symbol with a roughness value on an edge.", &["Click the edge of the surface"]),
    pick("weld", "Weld", "Welding symbol on a joint.", &["Click the joint (an edge)"]),
    pick("balloon", "Balloon", "Item balloon for a parts list.", &["Click the part"]),
    pick("viewset", "View settings", "Scale, hidden lines, shading, outline-only and line weight of a view. (Drag a view with the Select tool to move it.)", &["Click the view"]),
    pick("detail", "Detail view", "Enlarged detail of a small region.", &["Click the centre of the region to enlarge"]),
    pick("section", "Section view", "Cut the part through a feature and show the hatched section.", &["Click the feature the cut passes through (a hole, or an edge)"]),
];

pub fn pick_tool(key: &str) -> Option<&'static PickTool> {
    PICK_TOOLS.iter().find(|t| t.key == key)
}

/// Name, title and description of a tool in a menu.
type ToolLine = (&'static str, String, &'static str);

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    icon: String,
    label: String,
    tools: Vec<ToolLine>,
}

/// What stands on a toolbar.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Button { icon: String, label: String, tip: String, command: Command },
    /// A button that opens a menu of tools.
    Menu { icon: String, label: String, tip: String, tools: Vec<ToolLine> },
    /// A button that opens a menu of groups of tools.
    Groups { icon: String, label: String, tip: String, groups: Vec<Group> },
    Separator,
}

fn button(icon: &str, label: &str, tip: &str, keys: &str, command: Command) -> Entry {
    let keys = if keys.is_empty() { String::new() } else { format!("  ({keys})") };
    Entry::Button { icon: icon.into(), label: label.into(), tip: format!("{label}: {tip}{keys}"), command }
}

/// The groups of tools in the order the tools name them.
pub fn groups(tools: &[Tool]) -> Vec<&'static str> {
    let mut out = Vec::new();
    for tool in tools {
        if !out.contains(&tool.group) {
            out.push(tool.group);
        }
    }
    out
}

/// The tools of a group that can be used by hand: a preview is for the agent, the person sees the sheet itself.
pub fn in_group<'a>(tools: &'a [Tool], group: &str) -> impl Iterator<Item = &'a Tool> {
    tools.iter().filter(move |t| t.group == group && t.name != "render_preview")
}

/// The first row: files, editing, checking, the marking tools side by side, and every tool there is, by group.
pub fn first_row(tools: &[Tool]) -> Vec<Entry> {
    let mut out = vec![
        button("open", "Open", "Open a saved drawing (.dsd).", "", Command::Open),
        button("import", "Import", "Load a STEP model and place its views.", "", Command::Import),
        button("save", "Save", "Save the drawing.", "", Command::Save),
        button("export", "Export", "Export as PDF, DXF, SVG or PNG.", "", Command::Export),
        Entry::Separator,
        button("undo", "Undo", "Undo the last change.", "Ctrl+Z", Command::Undo),
        button("redo", "Redo", "Redo.", "Ctrl+Y", Command::Redo),
        button("delete", "Delete", "Delete the selected item.", "Del", Command::Delete),
        button("tolerance", "Tolerance", "Give the selected dimension a tolerance.", "", Command::Tolerance),
        Entry::Separator,
        button("check", "Check", "Check the drawing against the drafting rules.", "F5", Command::Check),
        button("lay_out_drawing", "Lay out", "Lay out: give every dimension and note a new place. A full drawing can take a minute or two; Undo brings the old places back.", "", Command::LayOut),
        button("fit", "Fit", "Show the whole sheet.", "F", Command::Fit),
        Entry::Separator,
    ];
    out.extend(MarkTool::ALL.map(|t| button(t.icon(), t.label(), t.tip(), if t == MarkTool::Box { "Ctrl+M" } else { "" }, Command::Mark(t))));
    out.push(button("review_notes", "Review notes", REVIEW_TIP, "", Command::ReviewNotes));
    out.push(Entry::Separator);
    let lines = |group| in_group(tools, group).map(|t| (t.name, readable(t.name), t.description)).collect();
    // The groups that draw have a button each. What the others hold is on the bars already in its usual form.
    let (drawing, others): (Vec<_>, Vec<_>) = groups(tools).into_iter().partition(|g| matches!(*g, "Sheet" | "Views" | "Dimensions" | "Notes and symbols"));
    out.extend(drawing.into_iter().map(|group| Entry::Menu {
        icon: menu_key(group),
        label: group.into(),
        tip: format!("{group}: every {} tool, each with all of its options", group.to_lowercase()),
        tools: lines(group),
    }));
    let groups = others.into_iter().map(|group| Group { icon: menu_key(group), label: group.into(), tools: lines(group) }).collect();
    out.push(Entry::Groups { icon: "menu_other".into(), label: "Other tools".into(), tip: "Other tools: files, looking, editing and review, each tool with all of its options".into(), groups });
    out
}

const REVIEW_TIP: &str = "Show or hide the Review notes panel: every mark with its note, and what the AI assistant asked or answered.";

/// The second row: the tools that work by clicking the drawing.
pub fn second_row() -> Vec<Entry> {
    let tip = "Select: click an item to select it, drag it to move it, double-click it to change its text.  (Esc)";
    let mut out = vec![Entry::Button { icon: "select".into(), label: "Select".into(), tip: tip.into(), command: Command::Pick(None) }];
    for tool in &PICK_TOOLS {
        if matches!(tool.key, "note" | "detail") {
            out.push(Entry::Separator);
        }
        out.push(button(tool.key, tool.label, tool.tip, "", Command::Pick(Some(tool.key))));
    }
    out
}

/// Which buttons are switched on.
#[derive(Clone, Debug, Default)]
pub struct Active {
    pub marking: Option<MarkTool>,
    pub review_notes: bool,
    pub tool: Option<&'static str>,
    pub tools_panel: bool,
    pub items_panel: bool,
    pub marks_shown: bool,
}

impl Active {
    fn on(&self, command: &Command) -> Option<bool> {
        match command {
            Command::Mark(tool) => Some(self.marking == Some(*tool)),
            Command::ReviewNotes => Some(self.review_notes),
            // While marking up, the mouse does not select.
            Command::Pick(tool) => Some(self.tool == *tool && self.marking.is_none()),
            Command::ToolsPanel => Some(self.tools_panel),
            Command::ItemsPanel => Some(self.items_panel),
            Command::ShowMarks => Some(self.marks_shown),
            _ => None,
        }
    }
}

/// What came of showing a bar or a menu: the command chosen, and the tip of what the mouse is on, for the status bar.
#[derive(Default)]
pub struct Chosen {
    pub command: Option<Command>,
    pub tip: Option<String>,
}

// ---- the menus ----

type MenuLine = Option<(&'static str, Command, &'static str)>;

/// The menu bar: text, command and keys of every entry; None is a line between them.
pub fn menus() -> [(&'static str, Vec<MenuLine>); 5] {
    let e = |text, command, keys| Some((text, command, keys));
    [
        ("File", vec![
            e("New drawing", Command::New, "Ctrl+N"),
            e("Open drawing...", Command::Open, "Ctrl+O"),
            e("Import model (STEP)...", Command::Import, "Ctrl+I"),
            e("Re-import revised model...", Command::Reimport, ""),
            None,
            e("Save", Command::Save, "Ctrl+S"),
            e("Save as...", Command::SaveAs, "Ctrl+Shift+S"),
            e("Export PDF / DXF / SVG / PNG...", Command::Export, "Ctrl+E"),
        ]),
        ("Edit", vec![
            e("Undo", Command::Undo, "Ctrl+Z"),
            e("Redo", Command::Redo, "Ctrl+Y"),
            e("Delete selected item", Command::Delete, "Del"),
            e("Place selected item automatically again", Command::Auto, ""),
        ]),
        ("View", vec![
            e("Fit sheet", Command::Fit, "F"),
            e("Next sheet", Command::NextSheet, "PgDown"),
            None,
            e("All tools panel (list on the left)", Command::ToolsPanel, ""),
            e("Items and rule check panel", Command::ItemsPanel, ""),
            None,
            e("Mark box", Command::Mark(MarkTool::Box), "Ctrl+M"),
            e("Mark circle", Command::Mark(MarkTool::Circle), ""),
            e("Mark item", Command::Mark(MarkTool::Item), ""),
            e("Review notes", Command::ReviewNotes, ""),
            e("Show review notes", Command::ShowMarks, ""),
        ]),
        ("Tools", vec![
            e("Check drawing", Command::Check, "F5"),
            e("Lay out drawing", Command::LayOut, ""),
            None,
            e("Look up a fit...", Command::LookupFit, ""),
        ]),
        ("Help", vec![
            e("User guide", Command::Guide("user"), "F1"),
            e("Dimensioning guide", Command::Guide("dimensioning"), "F2"),
            e("Standards quick reference", Command::Guide("standards"), "F3"),
            None,
            e("Standards library", Command::Standards, "F4"),
            e("Add your standards...", Command::AddStandards, ""),
            None,
            e("Connect an AI assistant...", Command::Connect, ""),
            None,
            e("What's new", Command::Site("/releases"), ""),
            e("Report a problem", Command::Site("/issues"), ""),
            e("About Dimension", Command::About, ""),
        ]),
    ]
}

/// The keys of the menus. Those without Ctrl, and Ctrl+Z and Ctrl+Y, mean something else while typing.
fn keys(text: &str) -> Option<(KeyboardShortcut, bool)> {
    let (modifiers, key) = match text.rsplit_once('+') {
        Some(("Ctrl+Shift", key)) => (Modifiers::COMMAND | Modifiers::SHIFT, key),
        Some((_, key)) => (Modifiers::COMMAND, key),
        None => (Modifiers::NONE, text),
    };
    let key = match key {
        "Del" => Key::Delete,
        "PgDown" => Key::PageDown,
        other => Key::from_name(other)?,
    };
    let typing_too = modifiers != Modifiers::NONE && !matches!(key, Key::Z | Key::Y) || matches!(key, Key::F1 | Key::F2 | Key::F3 | Key::F4 | Key::F5);
    Some((KeyboardShortcut::new(modifiers, key), typing_too))
}

/// The command whose keys were pressed.
pub fn pressed(ctx: &egui::Context, typing: bool) -> Option<Command> {
    let mut all: Vec<_> = menus().into_iter().flat_map(|(_, lines)| lines).flatten().filter_map(|(_, command, text)| Some((keys(text)?, command))).collect();
    // Ctrl+Shift+S before Ctrl+S, which would take it too.
    all.sort_by_key(|((shortcut, _), _)| !shortcut.modifiers.shift);
    ctx.input_mut(|i| all.into_iter().find(|((shortcut, typing_too), _)| (*typing_too || !typing) && i.consume_shortcut(shortcut)).map(|(_, command)| command))
}

pub fn menu_bar(ui: &mut egui::Ui, active: &Active) -> Chosen {
    let mut out = Chosen::default();
    egui::MenuBar::new().ui(ui, |ui| {
        ui.spacing_mut().button_padding = vec2(12.0, 5.0);
        for (title, lines) in menus() {
            ui.menu_button(title, |ui| {
                ui.set_min_width(260.0);
                // Room for a tick before every line of a menu that has some.
                let gutter = if lines.iter().flatten().any(|(_, command, _)| active.on(command).is_some()) { "      " } else { "" };
                for line in lines {
                    let Some((text, command, keys)) = line else {
                        ui.separator();
                        continue;
                    };
                    let on = active.on(&command);
                    let response = ui.add(egui::Button::new(format!("{gutter}{text}")).shortcut_text(keys).wrap_mode(egui::TextWrapMode::Extend));
                    if on == Some(true) {
                        let c = response.rect.left_center() + vec2(12.0, 0.0);
                        ui.painter().line(vec![c + vec2(-4.0, 0.0), c + vec2(-1.0, 3.5), c + vec2(5.0, -4.0)], Stroke::new(1.6, BLUE));
                    }
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::MenuItem, true, on.unwrap_or(false), text));
                    if response.clicked() {
                        out.command = Some(command);
                    }
                }
            });
        }
    });
    out
}

// ---- the bars ----

const HEIGHT: f32 = 56.0;
/// The button with what did not fit.
const MORE: f32 = 30.0;

/// How closely a bar is set. The first that fits the width of the window is used; only when none does, the last button takes
/// what is left over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fit {
    Roomy,
    Close,
    /// With shorter captions where there are some.
    Short,
    /// The files and editing buttons, which everybody knows, without captions.
    Known,
    /// Captions on the note tools only.
    Icons,
}

const FITS: [Fit; 5] = [Fit::Roomy, Fit::Close, Fit::Short, Fit::Known, Fit::Icons];

/// The four note tools stay on the bar however narrow the window is.
fn stays(entry: &Entry) -> bool {
    matches!(entry, Entry::Button { command: Command::Mark(_) | Command::ReviewNotes, .. })
}

impl Fit {
    /// The caption of an entry; empty for a picture alone.
    fn caption(self, entry: &Entry) -> &str {
        let (Entry::Button { label, .. } | Entry::Menu { label, .. } | Entry::Groups { label, .. }) = entry else { return "" };
        let known = matches!(entry, Entry::Button { command, .. } if !matches!(command, Command::Pick(_)));
        if !stays(entry) && (self == Self::Icons || (self == Self::Known && known)) {
            return "";
        }
        if matches!(self, Self::Roomy | Self::Close) {
            return label;
        }
        match label.as_str() {
            "Notes and symbols" => "Symbols",
            "Hole callout" => "Hole",
            "Centre marks" => "Centres",
            "Leader note" => "Leader",
            "Datum target" => "Target",
            "View settings" => "Settings",
            "Detail view" => "Detail",
            "Section view" => "Section",
            _ => label,
        }
    }

    fn font(self) -> FontId {
        FontId::proportional(match self {
            Self::Roomy => 12.5,
            Self::Close | Self::Short => 12.0,
            Self::Known | Self::Icons => 11.5,
        })
    }

    /// The side of a picture.
    fn icon(self) -> f32 {
        if matches!(self, Self::Known | Self::Icons) { 28.0 } else { 32.0 }
    }

    fn width(self, ui: &egui::Ui, entry: &Entry) -> f32 {
        let (margin, icon, separator) = match self {
            Self::Roomy => (13.0, 41.0, 9.0),
            Self::Close | Self::Short => (7.0, 36.0, 7.0),
            Self::Known | Self::Icons => (6.0, 31.0, 6.0),
        };
        let arrow = match entry {
            Entry::Separator => return separator,
            Entry::Button { .. } => 0.0,
            Entry::Menu { .. } | Entry::Groups { .. } => 9.0,
        };
        let caption = self.caption(entry);
        if caption.is_empty() {
            return icon + arrow;
        }
        let words = ui.painter().layout_no_wrap(caption.to_owned(), self.font(), Color32::BLACK);
        (words.size().x + arrow + margin).max(icon).ceil()
    }
}

/// Which entries are on the bar: all, or as many as fit beside those that stay and the button with the rest.
fn which_fit(widths: &[f32], stay: &[bool], room: f32) -> Vec<bool> {
    if widths.iter().sum::<f32>() <= room {
        return vec![true; widths.len()];
    }
    let mut left = room - MORE - widths.iter().zip(stay).filter(|(_, stay)| **stay).map(|(w, _)| w).sum::<f32>();
    let mut full = false;
    let fits = |(width, stay): (&f32, &bool)| {
        if *stay {
            return true;
        }
        // After the first that does not fit nothing else is taken, so that the order stays the same.
        full |= *width > left;
        left -= *width;
        !full
    };
    widths.iter().zip(stay).map(fits).collect()
}

pub fn bar(ui: &mut egui::Ui, name: &str, entries: &[Entry], active: &Active) -> Chosen {
    let mut out = Chosen::default();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let room = ui.available_width();
        let all = |fit: Fit| entries.iter().map(|e| fit.width(ui, e)).collect::<Vec<_>>();
        let fit = FITS.into_iter().find(|f| all(*f).iter().sum::<f32>() <= room).unwrap_or(Fit::Icons);
        let widths = all(fit);
        let shown = which_fit(&widths, &entries.iter().map(stays).collect::<Vec<_>>(), room);
        for (i, (entry, width)) in entries.iter().zip(&widths).enumerate().filter(|(i, _)| shown[*i]) {
            match entry {
                Entry::Separator => {
                    // None at the end of what is shown.
                    let more = (i + 1..entries.len()).any(|j| shown[j]);
                    let (rect, _) = ui.allocate_exact_size(vec2(*width, HEIGHT), Sense::hover());
                    if more {
                        ui.painter().vline(rect.center().x, rect.y_range().shrink(3.0), Stroke::new(1.0, EDGE));
                    }
                }
                Entry::Button { tip, command, .. } => {
                    let response = tool_button(ui, *width, entry, fit, active.on(command));
                    hover(&response, tip, &mut out);
                    if response.on_hover_text(tip).clicked() {
                        out.command = Some(command.clone());
                    }
                }
                Entry::Menu { label, tip, tools, .. } => {
                    let response = tool_button(ui, *width, entry, fit, None);
                    hover(&response, tip, &mut out);
                    let open = Popup::menu(&response).accessible_name(label).gap(2.0).show(|ui| tool_menu(ui, tools, &mut out)).is_some();
                    if !open {
                        response.on_hover_text(tip);
                    }
                }
                Entry::Groups { label, tip, groups, .. } => {
                    let response = tool_button(ui, *width, entry, fit, None);
                    hover(&response, tip, &mut out);
                    let open = Popup::menu(&response).accessible_name(label).gap(2.0).show(|ui| group_menu(ui, groups, &mut out)).is_some();
                    if !open {
                        response.on_hover_text(tip);
                    }
                }
            }
        }
        if shown.contains(&false) {
            let left: Vec<_> = entries.iter().zip(&shown).filter(|(_, shown)| !**shown).map(|(e, _)| e).collect();
            let response = more_button(ui, name);
            Popup::menu(&response).accessible_name("More tools").close_behavior(PopupCloseBehavior::CloseOnClick).gap(2.0).show(|ui| rest(ui, &left, active, &mut out));
            response.on_hover_text("The tools that do not fit in the width of the window");
        }
    });
    out
}

fn hover(response: &egui::Response, tip: &str, out: &mut Chosen) {
    if response.hovered() {
        out.tip = Some(tip.split_once(": ").map_or(tip, |(_, rest)| rest).to_owned());
    }
}

/// An icon with its caption beneath, or alone in the middle when the caption is empty; `label` is its name either way. `on` is None for a button that cannot be switched on.
fn tool_button(ui: &mut egui::Ui, width: f32, entry: &Entry, fit: Fit, on: Option<bool>) -> egui::Response {
    let (Entry::Button { icon, label, .. } | Entry::Menu { icon, label, .. } | Entry::Groups { icon, label, .. }) = entry else { unreachable!("a line has no button") };
    let (size, caption, menu) = (vec2(width, HEIGHT), fit.caption(entry), matches!(entry, Entry::Menu { .. } | Entry::Groups { .. }));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| match on {
        Some(on) => egui::WidgetInfo::selected(egui::Role::Button, true, on, label),
        None => egui::WidgetInfo::labeled(egui::Role::Button, true, label),
    });
    let lit = on == Some(true);
    let open = menu && Popup::is_id_open(ui.ctx(), Popup::default_response_id(&response));
    let ground = rect.shrink2(vec2(1.0, 1.0));
    ui.painter().rect_filled(ground, 6.0, look::ground(lit, response.is_pointer_button_down_on() || open, response.hovered()));
    if lit {
        let bar = Rect::from_center_size(ground.center_bottom() - vec2(0.0, 1.5), vec2((width - 16.0).min(26.0), 3.0));
        ui.painter().rect_filled(bar, 1.5, BLUE);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(ground, 6.0, Stroke::new(1.5, INK), egui::StrokeKind::Inside);
    }
    let points = ui.ctx().pixels_per_point();
    let whole = |v: f32| (v * points).round() / points;
    let (side, shift) = (fit.icon(), if menu { 4.0 } else { 0.0 });
    let at = egui::pos2(whole(rect.center().x - shift - side / 2.0), whole(if caption.is_empty() { rect.center().y - side / 2.0 } else { rect.top() + 3.0 + (32.0 - side) / 2.0 }));
    let texture = icons::texture(ui.ctx(), icon, side);
    let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    ui.painter().image(texture, Rect::from_min_size(at, vec2(side, side)), uv, Color32::WHITE);
    ui.painter().text(rect.center_bottom() - vec2(shift, 12.0), Align2::CENTER_CENTER, caption, fit.font(), if lit { BLUE } else { INK });
    if menu {
        let tip = if caption.is_empty() { rect.right_center() + vec2(-6.0, 3.0) } else { rect.right_bottom() + vec2(-8.0, -9.5) };
        ui.painter().line(vec![tip + vec2(-3.0, -3.0), tip, tip + vec2(3.0, -3.0)], Stroke::new(1.2, FAINT_TEXT));
    }
    response
}

fn more_button(ui: &mut egui::Ui, name: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(MORE, HEIGHT), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("More {name}")));
    let pressed = response.is_pointer_button_down_on() || Popup::is_id_open(ui.ctx(), Popup::default_response_id(&response));
    ui.painter().rect_filled(rect.shrink(1.0), 6.0, look::ground(false, pressed, response.hovered()));
    for x in [-6.0, 0.0, 6.0] {
        ui.painter().circle_filled(rect.center() + vec2(x, 0.0), 1.6, INK);
    }
    response
}

fn small_icon(ui: &egui::Ui, icon: &str) -> egui::Image<'static> {
    let side = 20.0;
    let texture = icons::texture(ui.ctx(), icon, side);
    egui::Image::from_texture((texture, vec2(side, side))).fit_to_exact_size(vec2(side, side))
}

/// The tools of a group, each with its picture; a long list scrolls.
fn tool_menu(ui: &mut egui::Ui, tools: &[ToolLine], out: &mut Chosen) {
    let room = ui.ctx().content_rect().bottom() - ui.cursor().top() - 12.0;
    egui::ScrollArea::vertical().max_height(room.max(120.0)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for &(name, ref title, description) in tools {
            let button = egui::Button::image_and_text(small_icon(ui, name), title).wrap_mode(egui::TextWrapMode::Extend).min_size(vec2(210.0, 28.0));
            let response = ui.add(button);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, true, title));
            if response.hovered() {
                out.tip = Some(description.to_owned());
            }
            if response.on_hover_text(description).clicked() {
                out.command = Some(Command::Tool(name));
                ui.close();
            }
        }
    });
}

/// A line of a menu that opens the tools of a group.
fn sub_menu(ui: &mut egui::Ui, icon: &str, label: &str, tools: &[ToolLine], out: &mut Chosen) {
    let button = egui::Button::image_and_text(small_icon(ui, icon), label).min_size(vec2(180.0, 28.0));
    egui::containers::menu::SubMenuButton::from_button(button.right_text(egui::containers::menu::SubMenuButton::arrow_atom(None))).ui(ui, |ui| tool_menu(ui, tools, out));
}

fn group_menu(ui: &mut egui::Ui, groups: &[Group], out: &mut Chosen) {
    ui.spacing_mut().item_spacing.y = 1.0;
    for Group { icon, label, tools } in groups {
        sub_menu(ui, icon, label, tools, out);
    }
    ui.separator();
    let list = ui.add(egui::Button::new("Every tool in one list").min_size(vec2(180.0, 28.0)));
    list.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, true, "Every tool in one list"));
    if list.on_hover_text("Show or hide the panel with every tool on the left").clicked() {
        out.command = Some(Command::ToolsPanel);
        ui.close();
    }
}

/// The end of a bar that did not fit, as a menu.
fn rest(ui: &mut egui::Ui, entries: &[&Entry], active: &Active, out: &mut Chosen) {
    let room = ui.ctx().content_rect().bottom() - ui.cursor().top() - 12.0;
    egui::ScrollArea::vertical().max_height(room.max(120.0)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for (i, entry) in entries.iter().enumerate() {
            match entry {
                Entry::Separator if i > 0 => {
                    ui.separator();
                }
                Entry::Separator => {}
                Entry::Button { icon, label, tip, command } => {
                    let on = active.on(command) == Some(true);
                    let button = egui::Button::image_and_text(small_icon(ui, icon), label).selected(on).min_size(vec2(180.0, 28.0));
                    let response = ui.add(button);
                    hover(&response, tip, out);
                    if response.on_hover_text(tip).clicked() {
                        out.command = Some(command.clone());
                        ui.close();
                    }
                }
                Entry::Menu { icon, label, tools, .. } => sub_menu(ui, icon, label, tools, out),
                Entry::Groups { groups, .. } => group_menu(ui, groups, out),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimension_tools::TOOLS;

    fn labels(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| match e { Entry::Button { label, .. } | Entry::Menu { label, .. } | Entry::Groups { label, .. } => label.as_str(), Entry::Separator => "|" }).collect()
    }

    #[test]
    fn the_buttons_stand_in_their_order() {
        assert_eq!(labels(&first_row(&TOOLS)), [
            "Open", "Import", "Save", "Export", "|", "Undo", "Redo", "Delete", "Tolerance", "|", "Check", "Lay out", "Fit", "|", "Mark box", "Mark circle", "Mark item", "Review notes", "|",
            "Sheet", "Views", "Dimensions", "Notes and symbols", "Other tools",
        ]);
        assert_eq!(labels(&second_row()), [
            "Select", "Dimension", "Between", "Diameter", "Radius", "Arc length", "Angle", "Hole callout", "Centre marks", "|", "Note", "Leader note", "Datum", "Datum target", "Finish", "Weld", "Balloon",
            "View settings", "|", "Detail view", "Section view",
        ]);
    }

    #[test]
    fn every_button_and_every_tool_has_its_picture_and_no_two_buttons_share_one() {
        let (mut seen, mut shown) = (std::collections::HashSet::new(), 0);
        for entry in first_row(&TOOLS).into_iter().chain(second_row()) {
            if let Entry::Button { icon, tip, .. } | Entry::Menu { icon, tip, .. } | Entry::Groups { icon, tip, .. } = &entry {
                assert!(icons::picture(icon, 32).is_some(), "{icon}");
                assert!(seen.insert(icons::key_for(icon).to_owned()), "{icon} is on the bars twice");
                assert!(tip.len() > 8);
            }
            let tools: Vec<_> = match &entry {
                Entry::Menu { tools, .. } => vec![tools],
                Entry::Groups { groups, .. } => groups.iter().map(|g| &g.tools).collect(),
                _ => continue,
            };
            for tools in tools {
                assert!(!tools.is_empty() && tools.iter().all(|(name, ..)| icons::picture(name, 20).is_some()));
                shown += tools.len();
            }
        }
        assert_eq!(shown, TOOLS.len() - 1, "the menus of the bars lead to every tool");
        let listed: usize = groups(&TOOLS).iter().map(|g| in_group(&TOOLS, g).count()).sum();
        assert_eq!(listed, TOOLS.len() - 1, "every tool but the preview for the agent");
    }

    #[test]
    fn all_keys_of_the_menus_are_understood_and_different() {
        let mut seen = std::collections::HashSet::new();
        for (text, _, keys_text) in menus().into_iter().flat_map(|(_, l)| l).flatten() {
            if !keys_text.is_empty() {
                let (shortcut, _) = keys(keys_text).unwrap_or_else(|| panic!("{text}: {keys_text}"));
                assert!(seen.insert(format!("{shortcut:?}")), "{keys_text} twice");
            }
        }
        assert_eq!(seen.len(), 17);
    }

    #[test]
    fn what_does_not_fit_goes_into_the_last_button() {
        let count = |room: f32| which_fit(&[50.0; 10], &[false; 10], room).into_iter().filter(|f| *f).count();
        assert_eq!([500.0, 499.0, 130.0, 10.0].map(count), [10, 9, 2, 0]);
        // Those that stay are there first, and the others keep their order.
        let mut stay = [false; 6];
        stay[3] = true;
        assert_eq!(which_fit(&[50.0, 50.0, 80.0, 60.0, 20.0, 20.0], &stay, 220.0), [true, true, false, true, false, false]);
    }
}
