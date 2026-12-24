//! Forms made from the parameter list of a tool: one box for each parameter.

use eframe::egui::{self, RichText, vec2};
use dimension_document::DraftError;
use dimension_tools::{Map, Result, Tool};
use serde_json::Value;

use crate::document::readable;
use crate::look::{FAINT_TEXT, bold, caption};
use crate::review::main_button;

/// Boxes a clicked edge may be put into.
const FEATURE_BOXES: [&str; 11] = ["from", "to", "feature", "target", "edge", "through", "center", "line_a", "line_b", "origin", "hole"];

/// What a box holds, by its JSON schema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Number,
    Integer,
    /// Yes or no.
    Boolean,
    Choice(Vec<String>),
    /// One entry per line. With `rows` each line is a row of cells, with `numbers` the entries are numbers.
    List { rows: bool, numbers: bool, strings: bool },
    Object,
}

/// One box of a tool form: a line of text, a choice, or a list typed one entry per line.
#[derive(Clone, Debug)]
pub struct Field {
    pub name: String,
    pub kind: Kind,
    pub required: bool,
    pub hint: String,
    pub text: String,
}

fn text_of(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_owned)
}

/// What Python says of a number it cannot read; the messages of the forms have always been these.
fn not_a_number(text: &str, whole: bool) -> DraftError {
    DraftError(if whole { format!("invalid literal for int() with base 10: '{text}'") } else { format!("could not convert string to float: '{text}'") })
}

fn number(text: &str) -> Result<Value> {
    let value: f64 = text.trim().parse().map_err(|_| not_a_number(text, false))?;
    serde_json::Number::from_f64(value).map(Value::Number).ok_or_else(|| not_a_number(text, false))
}

fn json(text: &str) -> Result<Value> {
    serde_json::from_str(text).map_err(|e| DraftError(e.to_string()))
}

impl Field {
    pub fn new(name: &str, spec: &Value, required: bool) -> Self {
        let items = spec.pointer("/items/type").and_then(Value::as_str).unwrap_or_default();
        let kind = match (spec.get("enum").and_then(Value::as_array), spec.get("type").and_then(Value::as_str)) {
            (Some(choices), _) => Kind::Choice(choices.iter().map(text_of).collect()),
            (None, Some("boolean")) => Kind::Boolean,
            (None, Some("number")) => Kind::Number,
            (None, Some("integer")) => Kind::Integer,
            (None, Some("object")) => Kind::Object,
            (None, Some("array")) => Kind::List { rows: items == "array", numbers: matches!(items, "number" | "integer"), strings: items == "string" },
            _ => Kind::Text,
        };
        let hint = spec.get("description").and_then(Value::as_str).unwrap_or_default().to_owned();
        Self { name: name.into(), kind, required, hint, text: String::new() }
    }

    /// What stands faintly in an empty box.
    pub fn placeholder(&self) -> String {
        let required = if self.required { "required. " } else { "" };
        match self.kind {
            Kind::List { rows: true, .. } => format!("{required}One row per line, cells separated by |"),
            Kind::List { .. } => format!("{required}One entry per line (or separated by commas)"),
            _ => required.chars().chain(self.hint.chars().take(90)).collect(),
        }
    }

    fn is_list(&self) -> bool {
        matches!(self.kind, Kind::List { .. })
    }

    /// The value typed; None for an empty box.
    pub fn value(&self) -> Result<Option<Value>> {
        let text = self.text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        let entries = |parts: Vec<&str>| parts.into_iter().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned).collect::<Vec<_>>();
        Ok(Some(match &self.kind {
            Kind::Text | Kind::Choice(_) => text.into(),
            Kind::Number => number(text)?,
            Kind::Integer => text.parse::<i64>().map_err(|_| not_a_number(text, true))?.into(),
            Kind::Boolean => matches!(text.to_lowercase().as_str(), "1" | "true" | "yes" | "y" | "on").into(),
            Kind::Object => json(text)?,
            Kind::List { .. } if text.starts_with('[') => json(text)?,
            Kind::List { rows: true, .. } => {
                text.lines().filter(|l| !l.trim().is_empty()).map(|l| l.split('|').map(|c| Value::from(c.trim())).collect::<Value>()).collect()
            }
            Kind::List { numbers, strings, .. } => {
                // A note may have a comma in it: lists of sentences are split at the ends of lines only.
                let by_lines = text.contains('\n') || (*strings && matches!(self.name.as_str(), "lines" | "drawings"));
                let entries = entries(if by_lines { text.lines().collect() } else { text.split(',').collect() });
                if *numbers { entries.iter().map(|t| number(t)).collect::<Result<_>>()? } else { entries.into_iter().map(Value::from).collect() }
            }
        }))
    }
}

/// A form for one tool, with what running it gave.
#[derive(Clone, Debug)]
pub struct Form {
    pub tool: &'static Tool,
    pub fields: Vec<Field>,
    /// The box last typed in: a click on the drawing goes there.
    last_edit: Option<usize>,
    pub result: String,
}

impl Form {
    pub fn new(tool: &'static Tool) -> Self {
        let fields = tool.properties.iter().map(|(name, spec)| Field::new(name, spec, tool.required.contains(&name.as_str()))).collect();
        Self { tool, fields, last_edit: None, result: String::new() }
    }

    pub fn field(&mut self, name: &str) -> Option<&mut Field> {
        self.fields.iter_mut().find(|f| f.name == name)
    }

    /// Put something into a box, when the form has it.
    pub fn set(&mut self, name: &str, text: impl Into<String>) {
        if let Some(field) = self.field(name) {
            field.text = text.into();
        }
    }

    /// Put the name of a clicked edge into the box being edited, and its view into the view box if that is empty.
    pub fn fill(&mut self, feature: Option<&str>, view: &str) {
        if let Some(field) = self.field("view")
            && field.text.is_empty()
        {
            field.text = view.to_owned();
        }
        let Some(feature) = feature else { return };
        let mut target = self.last_edit.filter(|&i| self.fields[i].name != "view");
        if target.is_none_or(|i| !self.fields[i].text.is_empty() && !self.fields[i].is_list()) {
            let free = |f: &Field| (FEATURE_BOXES.contains(&f.name.as_str()) || f.name == "features") && (f.text.is_empty() || f.is_list());
            target = self.fields.iter().position(free).or(target);
        }
        let Some(field) = target.map(|i| &mut self.fields[i]) else { return };
        if field.is_list() && !field.text.is_empty() {
            field.text.push('\n');
            field.text.push_str(feature);
        } else {
            field.text = feature.to_owned();
        }
    }

    pub fn arguments(&self) -> Result<Map> {
        let mut out = Map::new();
        for field in &self.fields {
            if let Some(value) = field.value()? {
                out.insert(field.name.clone(), value);
            }
        }
        Ok(out)
    }

    /// Show what running the tool gave.
    pub fn show_result(&mut self, result: &Result<Map>) {
        self.result = match result {
            Err(why) => format!("Not done: {why}"),
            Ok(values) => indented(values),
        };
    }

    /// The form; true when Run was pressed.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> bool {
        ui.label(RichText::new(readable(self.tool.name)).font(bold(13.0)));
        ui.add(egui::Label::new(format!("{}\nExample: {}", self.tool.description, self.tool.example)).wrap());
        let mut run = false;
        let widest = self.fields.iter().map(|f| f.name.len()).max().unwrap_or(0) as f32 * 6.5;
        let labels = (widest + 8.0).min(ui.available_width() * 0.4);
        for (i, field) in self.fields.iter_mut().enumerate() {
            ui.horizontal_top(|ui| {
                let name = field.name.replace('_', " ");
                caption(ui, &name, labels);
                let response = field_ui(ui, field, &name);
                if response.has_focus() {
                    self.last_edit = Some(i);
                }
            });
        }
        if ui.add_sized([ui.available_width(), 28.0], main_button("Run")).clicked() {
            run = true;
        }
        let rows = ((ui.available_height() / 17.0) as usize).clamp(4, 40);
        egui::ScrollArea::vertical().id_salt("result").max_height(ui.available_height().max(80.0)).show(ui, |ui| {
            let mut shown = self.result.as_str();
            ui.add(egui::TextEdit::multiline(&mut shown).hint_text("The result appears here.").desired_rows(rows.saturating_sub(1)).desired_width(f32::INFINITY));
        });
        run
    }
}

fn field_ui(ui: &mut egui::Ui, field: &mut Field, name: &str) -> egui::Response {
    let width = ui.available_width();
    let placeholder = RichText::new(field.placeholder()).color(FAINT_TEXT);
    let choices = match &field.kind {
        Kind::Boolean => Some(vec!["yes".to_owned(), "no".to_owned()]),
        Kind::Choice(choices) => Some(choices.clone()),
        _ => None,
    };
    let response = if let Some(choices) = choices {
        let shown = if field.text.is_empty() { " ".to_owned() } else { field.text.clone() };
        let combo = egui::ComboBox::from_id_salt(name).selected_text(shown).width(width).truncate();
        combo.show_ui(ui, |ui| {
            for choice in std::iter::once(String::new()).chain(choices) {
                let label = if choice.is_empty() { " ".to_owned() } else { choice.clone() };
                ui.selectable_value(&mut field.text, choice, label);
            }
        })
        .response
    } else {
        let edit = if field.is_list() { egui::TextEdit::multiline(&mut field.text).desired_rows(3) } else { egui::TextEdit::singleline(&mut field.text) };
        ui.add(edit.hint_text(placeholder).desired_width(width).margin(vec2(6.0, 4.0)))
    };
    response.ctx.accesskit_node_builder(response.id, |node| node.set_label(name));
    if field.hint.is_empty() { response } else { response.on_hover_text(&field.hint) }
}

/// JSON as the forms have always shown it: indented by one space.
fn indented(values: &Map) -> String {
    let mut out = Vec::new();
    let mut writer = serde_json::Serializer::with_formatter(&mut out, serde_json::ser::PrettyFormatter::with_indent(b" "));
    if serde::Serialize::serialize(values, &mut writer).is_err() {
        return String::new();
    }
    String::from_utf8(out).unwrap_or_default()
}

/// What the form of a tool is called when it stands in a window of its own.
pub fn window_title(tool: &Tool) -> String {
    format!("Dimension - {}", readable(tool.name))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use dimension_tools::{TOOLS, find};

    fn form(name: &str) -> Form {
        Form::new(find(name).unwrap())
    }

    fn typed(kind: Value, name: &str, text: &str) -> std::result::Result<Option<Value>, String> {
        let mut field = Field::new(name, &kind, false);
        field.text = text.into();
        field.value().map_err(|e| e.0)
    }

    #[test]
    fn every_tool_has_a_form_with_its_boxes() {
        for tool in TOOLS.iter() {
            let form = Form::new(tool);
            assert_eq!(form.fields.len(), tool.properties.len(), "{}", tool.name);
            assert!(tool.required.iter().all(|r| form.fields.iter().any(|f| f.name == *r && f.required && f.placeholder().starts_with("required. "))), "{}", tool.name);
            assert!(form.arguments().unwrap().is_empty(), "an empty form asks for nothing");
        }
        let form = form("add_gdt_frame");
        assert!(matches!(&form.fields[0].kind, Kind::Choice(c) if c.contains(&"flatness".to_owned())));
    }

    #[test]
    fn boxes_are_read_by_their_kind() {
        let list = |of: &str| json!({"type": "array", "items": {"type": of}});
        assert_eq!(typed(json!({"type": "number"}), "x", " 2.50 "), Ok(Some(json!(2.5))));
        assert_eq!(typed(json!({"type": "number"}), "x", "abc"), Err("could not convert string to float: 'abc'".into()));
        assert_eq!(typed(json!({"type": "integer"}), "n", "1.5"), Err("invalid literal for int() with base 10: '1.5'".into()));
        assert_eq!(typed(json!({"type": "boolean"}), "b", "no"), Ok(Some(json!(false))));
        assert_eq!(typed(json!({"type": "string"}), "s", "  "), Ok(None));
        assert_eq!(typed(list("string"), "features", "E1, E2"), Ok(Some(json!(["E1", "E2"]))));
        assert_eq!(typed(list("string"), "lines", "ONE, TWO"), Ok(Some(json!(["ONE, TWO"]))), "a comma is part of a note");
        assert_eq!(typed(list("number"), "ys", "1\n2.5\n"), Ok(Some(json!([1.0, 2.5]))));
        assert_eq!(typed(list("array"), "rows", "A | 1\n\nB|2"), Ok(Some(json!([["A", "1"], ["B", "2"]]))));
        assert_eq!(typed(list("string"), "views", "[\"front\"]"), Ok(Some(json!(["front"]))));
        assert_eq!(typed(json!({"type": "object"}), "changes", "{\"suffix\": \" TYP\"}"), Ok(Some(json!({"suffix": " TYP"}))));
        assert!(typed(json!({"type": "object"}), "changes", "{").is_err());
    }

    #[test]
    fn clicked_edges_go_into_the_next_free_box() {
        let mut linear = form("add_linear_dimension");
        linear.fill(Some("E1"), "V1");
        linear.fill(Some("E2"), "V2");
        let text = |form: &mut Form, name: &str| form.field(name).unwrap().text.clone();
        assert_eq!([text(&mut linear, "view"), text(&mut linear, "from"), text(&mut linear, "to")], ["V1", "E1", "E2"]);
        let mut chain = form("add_chain_dimensions");
        chain.fill(None, "V1");
        chain.fill(Some("E1"), "V1");
        chain.fill(Some("E2"), "V1");
        assert_eq!(text(&mut chain, "features"), "E1\nE2", "a list takes every edge that is clicked");
    }

    #[test]
    fn results_are_shown_indented_and_refusals_in_words() {
        let mut form = form("get_status");
        form.show_result(&Ok(json!({"a": [1, {"b": "ü"}]}).as_object().unwrap().clone()));
        assert_eq!(form.result, "{\n \"a\": [\n  1,\n  {\n   \"b\": \"ü\"\n  }\n ]\n}");
        form.show_result(&Err(DraftError("There is no sheet.".into())));
        assert_eq!(form.result, "Not done: There is no sheet.");
    }
}
