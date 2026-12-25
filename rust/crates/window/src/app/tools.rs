//! The tools of the toolbar: from clicks on the drawing, and a question or two, to a call of the tool the agent uses.

use dimension_geom::geom2d::Pt;
use dimension_tools::{Result, find};
use serde_json::{Value, json};

use super::{App, NO_SHEET};
use crate::ask::{Answer, Ask, AskField, Question};
use crate::document::{EdgeKind, Feature, Sheet, TitleField};
use crate::forms::Form;
use crate::pick;
use crate::review::MarkTool;
use crate::toolbar::{Command, pick_tool};

/// The box to tick under the fields of the title block.
const KEEP: &str = "keep";
/// Fields of the title block that fill themselves in.
const AUTOMATIC: [&str; 4] = ["scale", "size", "sheet", "units"];

/// The next letter that is not a datum yet, without I, O, Q, S and Z, which are easily misread.
fn next_datum_letter(used: &[String]) -> char {
    "ABCDEFGHJKLMNPRTUVWXY".chars().find(|c| !used.contains(&c.to_string())).unwrap_or('Z')
}

/// A place on a view, as the tools take it.
fn spot([u, v]: Pt) -> String {
    format!("@{u:.3},{v:.3}")
}

fn tenth(x: f64) -> f64 {
    (x * 10.0).round_ties_even() / 10.0
}

/// A number without needless zeros.
fn short(x: f64) -> String {
    let text = format!("{x:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

impl App {
    /// Take up a tool that works by clicking the drawing, or lay it down.
    pub fn choose_tool(&mut self, key: Option<&str>) {
        if self.canvas.marking().is_some() {
            self.mark_with(None); // a dimensioning tool, Select or Esc ends the marking up
        }
        let ended = self.status.starts_with("Marking up is off");
        self.picks.clear();
        self.tool = key.and_then(pick_tool);
        self.canvas.marked.clear();
        self.canvas.set_tool(self.tool.map(|t| t.prompts[0].to_owned()));
        self.status = match self.tool {
            Some(tool) => tool.prompts[0].into(),
            None if ended => std::mem::take(&mut self.status),
            None => "Select: drag an item to move it, double-click it to change its text.".into(),
        };
    }

    /// Ask for the next click.
    fn step(&mut self, index: usize) {
        let Some(tool) = self.tool else { return };
        let prompt = tool.prompts[index.min(tool.prompts.len() - 1)];
        self.canvas.set_tool(Some(prompt.to_owned()));
        self.canvas.marked.clone_from(&self.picks);
        self.status = prompt.into();
    }

    /// Carry out what was clicked, say what happened, and get ready for the next one.
    pub(super) fn carry_out(&mut self, tool: &'static str, arguments: Value) {
        self.picks.clear();
        self.work(move |desk| desk.run(tool, arguments), |app, done| app.carried_out(done.map(Value::Object)));
    }

    fn carried_out(&mut self, done: Result<Value>) {
        let result = match done {
            Ok(result) => result,
            Err(why) => {
                self.step(0);
                self.status = format!("Not done: {why}");
                return;
            }
        };
        let first = result.pointer("/added/0").unwrap_or(&result);
        let id = first.get("id").and_then(Value::as_str);
        let text = first.get("text").and_then(Value::as_str).unwrap_or_default().replace('\n', " / ");
        let mut message = id.map_or_else(|| "Done.".to_owned(), |id| format!("Added {id}  {text}").trim().to_owned());
        if let Some(problem) = result.pointer("/rule_violations/0/message").and_then(Value::as_str) {
            message += &format!("   Rule problem: {problem}  Drag it to a clear spot.");
        }
        if id.is_some() {
            self.canvas.selection = id.map(str::to_owned);
        }
        self.step(0);
        self.status = format!("{message}   {}", self.status);
    }

    pub(super) fn tool_click(&mut self, p: Pt, feature: Option<(String, String)>) {
        let (Some(tool), Some(sheet)) = (self.tool, self.sheet()) else { return };
        let edge = feature.as_ref().and_then(|(id, view)| pick::feature(&sheet, id, view)).cloned();
        let view = edge.as_ref().map(|e| e.view.clone()).or_else(|| pick::view_at(&sheet, p).map(|v| v.id.clone()));
        match tool.key {
            "dimension" | "linear" => return self.linear_click(&sheet, p, edge, tool.key == "dimension"),
            "angle" => return self.angle_click(edge),
            "note" => {
                let at = p.map(tenth);
                return self.ask_text("Note", "Text of the note:", "", true, move |app, text| app.carry_out("add_note", json!({"text": text, "x": at[0], "y": at[1]})));
            }
            _ => {}
        }
        // The tools that need an edge.
        let needed = match tool.key {
            "diameter" => Some("a circle, or the side of a cylinder"),
            "radius" | "arclength" => Some("an arc"),
            "hole" => Some("the circle of a hole"),
            "leader" | "datum" | "finish" => Some("an edge"),
            "weld" => Some("the joint line"),
            "section" => Some("a hole or an edge"),
            _ => None,
        };
        if let Some(what) = needed {
            let Some(edge) = edge else { return self.nothing_there(what) };
            return self.edge_click(tool.key, &sheet, edge);
        }
        // The tools that need a view.
        let Some(view) = view else {
            self.status = match tool.key {
                "target" => "Click inside a view, on the spot the part rests on.",
                "balloon" => "Click on a part inside a view.",
                "detail" => "Click inside a view, at the centre of the region to enlarge.",
                _ => "Click inside a view.",
            }
            .into();
            return;
        };
        self.view_click(tool.key, &sheet, &view, p, edge);
    }

    fn nothing_there(&mut self, what: &str) {
        self.status = format!("Nothing there: click {what}. Zoom in with the wheel if edges are close together.");
    }

    fn linear_click(&mut self, sheet: &Sheet, p: Pt, edge: Option<Feature>, smart: bool) {
        let named = |(id, view): &(String, String)| pick::feature(sheet, id, view).cloned();
        let picked: Vec<_> = self.picks.iter().filter_map(named).collect();
        let call = |a: &Feature, b: Option<&Feature>| pick::linear_call(sheet, a, b, p, self.state.first_offset, smart).map_or(Value::Null, Value::Object);
        match (&picked[..], edge) {
            ([], None) => self.nothing_there("an edge, circle or arc"),
            ([], Some(e)) if smart && e.kind == EdgeKind::Circle => self.carry_out("add_diameter_dimension", json!({"view": e.view, "feature": e.id})),
            ([], Some(e)) if smart && e.kind == EdgeKind::Arc => self.carry_out("add_radius_dimension", json!({"view": e.view, "feature": e.id})),
            ([], Some(e)) => {
                self.picks = vec![(e.id, e.view)];
                self.step(1);
            }
            ([first], Some(e)) if e.view != first.view => self.status = "Both features must be in the same view.".into(),
            ([first], Some(e)) if e.id != first.id => {
                self.picks.push((e.id, e.view));
                self.step(2);
            }
            ([first], None) if smart => {
                let arguments = call(first, None);
                self.carry_out("add_linear_dimension", arguments);
            }
            ([_], _) => self.status = "Click a second feature.".into(),
            ([first, second, ..], _) => {
                let arguments = call(first, Some(second));
                self.carry_out("add_linear_dimension", arguments);
            }
        }
    }

    fn angle_click(&mut self, edge: Option<Feature>) {
        let Some(edge) = edge else { return self.nothing_there("a straight edge") };
        if edge.kind != EdgeKind::Line {
            self.status = "That is not a straight edge.".into();
            return;
        }
        match self.picks.first().cloned() {
            None => {
                self.picks = vec![(edge.id, edge.view)];
                self.step(1);
            }
            Some((first, view)) if first != edge.id && view == edge.view => self.carry_out("add_angular_dimension", json!({"view": view, "line_a": first, "line_b": edge.id})),
            Some(_) => {}
        }
    }

    fn edge_click(&mut self, key: &str, sheet: &Sheet, Feature { id, view, .. }: Feature) {
        match key {
            "diameter" => self.carry_out("add_diameter_dimension", json!({"view": view, "feature": id})),
            "radius" => self.carry_out("add_radius_dimension", json!({"view": view, "feature": id})),
            "arclength" => self.carry_out("add_arc_length_dimension", json!({"view": view, "feature": id})),
            "hole" => self.carry_out("add_hole_callout", json!({"view": view, "hole": id})),
            "leader" => self.ask_text("Leader note", "Text of the note:", "", true, move |app, text| app.carry_out("add_leader_note", json!({"view": view, "target": id, "text": text}))),
            "datum" => {
                self.work(|desk| next_datum_letter(&desk.letters()), move |app, letter| {
                    app.ask_text("Datum", "Datum letter:", letter, false, move |app, letter| app.carry_out("add_datum", json!({"view": view, "letter": letter.to_uppercase(), "target": id})));
                });
            }
            "finish" => self.ask_text("Surface finish", "Roughness Ra in micrometres (for example 1.6):", "1.6", false, move |app, ra| {
                app.carry_out("add_surface_finish", json!({"view": view, "target": id, "ra": ra}));
            }),
            "weld" => self.weld(view, id),
            "section" => self.ask_choice("Section view", "Direction of the cutting line:", vec!["vertical".into(), "horizontal".into()], move |app, cut| {
                app.carry_out("add_section_view", json!({"view": view, "through": id, "cut": cut}));
            }),
            _ => debug_assert!(false, "{key} on sheet {} has no edge tool", sheet.id),
        }
    }

    /// Weld type, examination method where one is asked for, size, side of the joint.
    fn weld(&mut self, view: String, target: String) {
        const COMMON: [&str; 9] = ["fillet", "square", "v", "bevel", "u", "j", "plug", "spot", "seam"];
        let known = find("add_weld_symbol").and_then(|t| t.properties.get("weld")?.get("enum")?.as_array().cloned()).unwrap_or_default();
        let known: Vec<&str> = known.iter().filter_map(Value::as_str).collect();
        let (common, rest): (Vec<&str>, Vec<&str>) = known.iter().partition(|w| COMMON.contains(w));
        let kinds = COMMON.into_iter().filter(|w| common.contains(w)).chain(rest).map(str::to_owned).collect();
        self.ask_choice("Weld", "Weld type:", kinds, move |app, weld| {
            let mut call = json!({"view": view, "target": target, "weld": weld});
            if weld == "examine" {
                app.ask_text("Weld", "Examination method letters (VT, PT, MT, RT or UT):", "VT", false, move |app, method| {
                    call["method"] = method.into();
                    app.weld_size(call);
                });
            } else {
                app.weld_size(call);
            }
        });
    }

    fn weld_size(&mut self, mut call: Value) {
        let ask = Ask::Text { label: "Size (leg or depth), or leave as is for none:".into(), text: "6".into(), lines: false };
        // No size is an answer here too.
        self.ask(Question::new("Weld", ask, move |app, answer| {
            if let Answer::Text(size) = answer
                && !size.trim().is_empty()
            {
                call["size"] = size.trim().into();
            }
            app.ask_choice("Weld", "Which side of the joint:", ["arrow", "other", "both"].map(str::to_owned).into(), move |app, side| {
                call["side"] = side.into();
                app.carry_out("add_weld_symbol", call);
            });
        }));
    }

    fn view_click(&mut self, key: &str, sheet: &Sheet, id: &str, p: Pt, edge: Option<Feature>) {
        let Some(view) = sheet.view(id) else { return };
        let (place, view_id) = (view.from_sheet(p), id.to_owned());
        match key {
            "centermarks" => self.carry_out("add_center_marks", json!({"view": view_id})),
            "target" => self.ask_text("Datum target", "Label (datum letter and number):", "A1", false, move |app, label| {
                app.carry_out("add_datum_target", json!({"view": view_id, "target": spot(place), "label": label}));
            }),
            "viewset" => {
                let (scale, hidden) = (short(view.scale), if view.show_hidden { "yes" } else { "no" });
                self.show_form("set_view");
                if let Some(form) = &mut self.form {
                    form.set("view", view_id);
                    form.set("scale", scale);
                    form.set("show_hidden", hidden);
                }
            }
            "balloon" => {
                self.work(|desk| desk.last_balloon() + 1, move |app, next| app.ask_text("Balloon", "Item number:", next.to_string(), false, move |app, number| {
                    let call = match edge {
                        Some(edge) => json!({"view": view_id, "target": edge.id, "number": number}),
                        None => json!({"view": view_id, "target": spot(place), "number": number, "end": "dot"}),
                    };
                    app.carry_out("add_balloon", call);
                }));
            }
            "detail" => {
                let radius = tenth(8.0 / view.scale).max(1.0);
                let scale = (view.scale * 2.0).max(2.0);
                let ask = Ask::Number { label: "Radius of the region in model mm:".into(), text: format!("{radius:.1}"), least: 0.1, most: 10000.0 };
                self.ask(Question::new("Detail view", ask, move |app, answer| {
                    let Answer::Number(radius) = answer else { return };
                    let ask = Ask::Number { label: "Scale of the detail (2 means 2:1):".into(), text: format!("{scale:.1}"), least: 0.1, most: 100.0 };
                    app.ask(Question::new("Detail view", ask, move |app, answer| {
                        if let Answer::Number(scale) = answer {
                            app.carry_out("add_detail_view", json!({"view": view_id, "center": spot(place), "radius": radius, "scale": scale}));
                        }
                    }));
                }));
            }
            _ => debug_assert!(false, "{key} has no view tool"),
        }
    }

    // ---- what is not a click tool ----

    /// Open any tool: its own window or question where there is one, otherwise its full form.
    pub(super) fn open_tool(&mut self, ctx: &eframe::egui::Context, name: &'static str) {
        let own = match name {
            "open_drawing" => Command::Open,
            "import_model" => Command::Import,
            "reimport_model" => Command::Reimport,
            "save_drawing" => Command::SaveAs,
            "export_drawing" => Command::Export,
            "check_drawing" => Command::Check,
            "lay_out_drawing" => Command::LayOut,
            "undo" => Command::Undo,
            "redo" => Command::Redo,
            "list_standards" | "search_standards" | "read_standard" | "show_standard_page" => Command::Standards,
            "add_standard" => Command::AddStandards,
            "get_guide" => Command::Guide("dimensioning"),
            "lookup_fit" => Command::LookupFit,
            "set_title_block" => return self.title_block(),
            "set_general_notes" => return self.general_notes(),
            // In the window the review is done by hand: the person is already looking at the drawing.
            "open_for_review" => return self.mark_with(Some(MarkTool::Box)),
            "list_markups" => return self.show_dock(super::Dock::Review),
            _ => return self.show_form(name),
        };
        self.command(ctx, own);
    }

    fn show_form(&mut self, name: &'static str) {
        let Some(tool) = find(name) else { return };
        let mut form = Form::new(tool);
        self.choose_tool(None);
        if let Some(item) = &self.canvas.selection {
            form.set("item", item.clone());
        }
        let nothing_to_fill_in = form.fields.is_empty();
        self.form = Some(form);
        if nothing_to_fill_in {
            self.run_form(false);
        }
    }

    pub fn form(&mut self) -> Option<&mut Form> {
        self.form.as_mut()
    }

    /// Every field of the title block in one form.
    fn title_block(&mut self) {
        if self.state.sheet_ids.is_empty() {
            self.status = NO_SHEET.into();
            return;
        }
        self.work(|desk| desk.title_fields(), |app, fields| app.if_done(fields, Self::ask_title_block));
    }

    fn ask_title_block(&mut self, fields: Vec<TitleField>) {
        let field = |f: TitleField| AskField {
            lines: matches!(f.id.as_str(), "title" | "tolerances") || f.value.contains('\n'),
            hint: if AUTOMATIC.contains(&f.id.as_str()) {
                "fills itself in"
            } else if f.id == "logo" {
                "full path of a .png or .jpg; shown in place of the company name"
            } else {
                ""
            },
            label: if f.id == "logo" { "LOGO PICTURE".into() } else if f.label.is_empty() { f.id.replace('_', " ").to_uppercase() } else { f.label },
            text: f.value,
            id: f.id,
            tick: false,
        };
        let mut fields: Vec<_> = fields.into_iter().filter(|f| f.id != "projection").map(field).collect();
        let hint = "Start my new drawings with this company, name and tolerances";
        fields.push(AskField { id: KEEP.into(), label: String::new(), text: String::new(), lines: false, hint, tick: true });
        let before: Vec<_> = fields.iter().map(|f| f.text.clone()).collect();
        self.ask(Question::new("Dimension - Title block", Ask::Fields(fields), move |app, answer| {
            let Answer::Fields(now) = answer else { return };
            let changes: Vec<_> = now.into_iter().zip(before).filter(|((_, text), old)| text != old).map(|(field, _)| field).collect();
            if !changes.is_empty() {
                app.work(move |desk| desk.set_title(changes, &AUTOMATIC), |app, done| app.if_done(done, |_, _| {}));
            }
        }));
    }

    fn general_notes(&mut self) {
        let Some(sheet) = self.sheet() else {
            self.status = NO_SHEET.into();
            return;
        };
        // The heading and the numbers are the program's.
        let unnumbered = |line: &str| match line.split_once(". ") {
            Some((head, rest)) if !head.is_empty() && head.bytes().all(|b| b.is_ascii_digit()) => rest.to_owned(),
            _ => line.to_owned(),
        };
        let old = sheet.item("notes").map(|i| i.text.lines().skip(1).map(unnumbered).collect::<Vec<_>>().join("\n")).unwrap_or_default();
        let ask = Ask::Text { label: "One note per line, without numbers. Empty removes the notes.".into(), text: old, lines: true };
        self.ask(Question::new("General notes", ask, move |app, answer| {
            let Answer::Text(text) = answer else { return };
            let lines: Vec<_> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
            app.run("set_general_notes", json!({"lines": lines, "sheet": sheet.id}), |_, _| {});
        }));
    }

    /// Double click: change what a dimension or note says.
    pub(super) fn edit_text(&mut self, id: &str) {
        let Some(sheet) = self.sheet() else { return };
        let (Some(item), id) = (sheet.item(id), id.to_owned()) else { return };
        let edit = |app: &mut Self, id: String, changes: Value| {
            app.run("edit_item", json!({"item": id, "changes": changes}), |app, _| app.canvas.selection = Some(id));
        };
        if matches!(item.r#type.as_str(), "note" | "leader_note") {
            let text = item.own_text.clone().unwrap_or_else(|| item.text.clone());
            return self.ask_text("Edit note", "Text:", text, true, move |app, text| edit(app, id, json!({"text": text})));
        }
        let current = item.own_text.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| {
            let around = |text: &Option<String>| text.clone().filter(|t| !t.is_empty());
            [around(&item.prefix), Some("<>".into()), around(&item.suffix)].into_iter().flatten().collect::<Vec<_>>().join(" ")
        });
        let label = "Text. '<>' stands for the measured value, so '2X <>' or '<> TYP' keep it live:";
        self.ask_text("Edit dimension text", label, current, false, move |app, text| {
            let changes = match text.split_once("<>") {
                Some((before, after)) => json!({"prefix": before, "suffix": after, "text": ""}),
                None => json!({"text": text}),
            };
            edit(app, id, changes);
        });
    }

    pub(super) fn tolerance(&mut self) {
        let Some(item) = self.canvas.selection.clone() else {
            self.status = "Select a dimension first (click it), then press Tolerance.".into();
            return;
        };
        let kinds = ["± symmetric (±0.05)", "+/- deviation (+0.1 / 0)", "fit (H7, g6 ...)", "limits (high / low)", "basic (boxed)", "reference (in brackets)", "none"];
        let label = format!("Tolerance for {item}:");
        self.ask_choice("Tolerance", label, kinds.map(str::to_owned).into(), move |app, kind| {
            let word = kind.split(' ').next().unwrap_or_default().to_owned();
            let (label, text) = match word.as_str() {
                "±" => ("Plus and minus:", "0.05"),
                "+/-" => ("Upper and lower, separated by a space (for example 0.1 0):", "0.1 0"),
                "fit" => ("Fit class:", "H7"),
                "limits" => ("High and low limit, separated by a space:", ""),
                _ => return app.set_tolerance(&item, Some(json!({"type": word}))),
            };
            app.ask_text("Tolerance", label, text, false, move |app, value| app.set_tolerance(&item, tolerance(&word, &value)));
        });
    }

    fn set_tolerance(&mut self, item: &str, tolerance: Option<Value>) {
        let Some(tolerance) = tolerance else {
            self.status = "That is not a number. Nothing was changed.".into();
            return;
        };
        let id = item.to_owned();
        self.run("set_tolerance", json!({"item": item, "tolerance": tolerance}), |app, _| app.canvas.selection = Some(id));
    }

    pub(super) fn look_up_fit(&mut self) {
        self.ask_text("Look up a fit", "Size in mm and the class or pair, for example:  25 H7/g6", "25 H7/g6", false, |app, text| {
            let asked = text.split_once(char::is_whitespace).and_then(|(size, fit)| Some((size.parse::<f64>().ok()?, fit.trim().to_owned())));
            let Some((size, fit)) = asked else { return app.message("Give the size in mm and the class, for example:  25 H7/g6") };
            app.run("lookup_fit", json!({"size_mm": size, "fit": fit}), move |app, found| {
                let title = format!("Fit at {} mm", short(size));
                app.ask(Question::new(title, Ask::Message { text: fit_words(&Value::Object(found)), buttons: &["OK"] }, |_, _| {}));
            });
        });
    }
}

/// The tolerance a kind and the numbers typed for it mean; None when they are not numbers.
fn tolerance(kind: &str, value: &str) -> Option<Value> {
    let numbers = || value.split_whitespace().map(|t| t.parse::<f64>().ok()).collect::<Option<Vec<_>>>();
    match (kind, &numbers().unwrap_or_default()[..]) {
        ("fit", _) => Some(json!({"type": "fit", "fit": value})),
        ("±", [value]) => Some(json!({"type": "symmetric", "value": value})),
        ("+/-", [upper, lower, ..]) => Some(json!({"type": "deviation", "upper": upper, "lower": lower})),
        ("limits", [high, low, ..]) => Some(json!({"type": "limits", "high": high, "low": low})),
        _ => None,
    }
}

/// What the look-up of a fit found, one line for each class.
fn fit_words(result: &Value) -> String {
    let number = |row: &Value, key: &str| row.get(key).and_then(Value::as_f64).unwrap_or_default();
    let word = |row: &Value, key: &str| row.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    let classes = result.get("classes").and_then(Value::as_object);
    let mut lines: Vec<_> = classes.into_iter().flatten().map(|(name, row)| {
        let [upper, lower] = ["upper_deviation_mm", "lower_deviation_mm"].map(|key| number(row, key));
        format!("{name} ({}):  {upper:+.3} / {lower:+.3}   limits {:.3} to {:.3}", word(row, "kind"), number(row, "max_size_mm"), number(row, "min_size_mm"))
    }).collect();
    if let Some(fit) = result.get("fit") {
        let kind = crate::document::readable(&word(fit, "kind"));
        lines.push(format!("{kind} fit: loosest {:+.3}, tightest {:+.3} (positive is clearance)", number(fit, "loosest_mm"), number(fit, "tightest_mm")));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tolerances_are_read_from_what_is_typed() {
        assert_eq!(tolerance("±", "0.05"), Some(json!({"type": "symmetric", "value": 0.05})));
        assert_eq!(tolerance("+/-", "0.1 0"), Some(json!({"type": "deviation", "upper": 0.1, "lower": 0.0})));
        assert_eq!(tolerance("limits", "10.1 9.9"), Some(json!({"type": "limits", "high": 10.1, "low": 9.9})));
        assert_eq!(tolerance("fit", "H7"), Some(json!({"type": "fit", "fit": "H7"})));
        assert_eq!([tolerance("±", "abc"), tolerance("limits", "10.1"), tolerance("+/-", "a b")], [None, None, None]);
    }

    #[test]
    fn letters_and_numbers_for_the_boxes() {
        assert_eq!([next_datum_letter(&[]), next_datum_letter(&["A", "B", "C", "D", "E", "F", "G", "H"].map(String::from))], ['A', 'J']);
        assert_eq!([short(2.0), short(0.5), short(1.0 / 3.0)], ["2", "0.5", "0.3333"]);
        assert_eq!(spot([1.0, -2.34567]), "@1.000,-2.346");
    }

    #[test]
    fn a_fit_is_told_in_lines() {
        let found = json!({"classes": {"H7": {"kind": "hole", "upper_deviation_mm": 0.021, "lower_deviation_mm": 0.0, "max_size_mm": 25.021, "min_size_mm": 25.0}}, "fit": {"kind": "clearance", "loosest_mm": 0.041, "tightest_mm": 0.007}});
        assert_eq!(fit_words(&found), "H7 (hole):  +0.021 / +0.000   limits 25.021 to 25.000\nClearance fit: loosest +0.041, tightest +0.007 (positive is clearance)");
    }
}
