//! What a window needs to know about the drawing beyond the tools: each sheet as it is drawn, and what every thing on it
//! is, so that it can be pointed at, dragged and marked. The rows are JSON in the shapes the window reads
//! (`Item`, `Placed`, `View`, `Feature`, `TitleField`, `Finding` and `Gap` in its document.rs).

use dimension_document::{Document, Result};
use dimension_geom::geom2d::Pt;
use dimension_geom::project::Seen;
use dimension_output::Scene;
use dimension_place::{Layout, ViewRT};
use dimension_review::{Summary, check, coverage};
use dimension_sheet::Map;
use dimension_sheet::placed::Placed;
use dimension_sheet::value::{text, truthy};
use serde_json::{Value, json};

use crate::Session;

/// One sheet as it is drawn, without review marks, and what each thing on it is.
pub struct SheetOnShow {
    pub id: String,
    pub scene: Scene,
    /// The annotations as the drawing lists them.
    pub items: Vec<Value>,
    /// Everything as it was placed, in sheet millimetres; a view's own label and cutting lines too.
    pub placed: Vec<Value>,
    pub views: Vec<Value>,
    /// The edges a dimension can be put on.
    pub features: Vec<Value>,
}

impl Session {
    /// Takes as long as laying the sheet out when something has changed: ask again only when `doc.changes()` has risen.
    pub fn sheet_on_show(&mut self, id: &str) -> Result<SheetOnShow> {
        let listed = self.doc.list_items(Some(id), None)?;
        let rows = listed.get("items").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        let layout = self.doc.layout(Some(id))?;
        let items = rows.iter().zip(&layout.sheet.items).map(|(row, item)| item_row(row, item, &layout)).collect();
        Ok(SheetOnShow {
            id: id.into(),
            scene: self.doc.scene(Some(id), false)?,
            items,
            placed: layout.placed.iter().map(placed_row).collect(),
            views: layout.views.values().map(view_row).collect(),
            features: layout.views.values().flat_map(|view| feature_rows(&layout, view)).collect(),
        })
    }

    /// The fields of the title block with what they say now.
    pub fn title_fields(&self) -> Vec<Value> {
        let drawing = &self.doc.drawing;
        let says = |id: &str| drawing.title.get(id).or_else(|| drawing.template.defaults.get(id)).filter(|v| truthy(v)).map(text).unwrap_or_default();
        drawing.template.fields.iter().map(|f| json!({"id": f.id, "label": f.label, "value": says(&f.id)})).collect()
    }

    /// The rule check of all sheets (`findings`) and the coverage check (`gaps`) together.
    pub fn check_all(&mut self) -> Result<Value> {
        let doc: &mut Document = &mut self.doc;
        Ok(json!({"findings": Summary::of(check(doc, None)?).findings, "gaps": coverage(doc)?.missing}))
    }
}

/// Where an item belongs, in words: the features it stands on and the view, `H1, Section A-A`.
fn whereabouts(item: &Map, layout: &Layout) -> String {
    let mut words: Vec<String> = vec![];
    let ends = ["target", "a", "b"].into_iter().filter_map(|key| item.get(key)?.get("ref")).chain(item.get("ref")).filter_map(Value::as_str);
    for name in ends.chain(item.get("refs").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str)) {
        if !name.is_empty() && !words.iter().any(|w| w == name) {
            words.push(name.to_owned());
        }
    }
    if let Some(view) = item.get("view").and_then(Value::as_str).and_then(|id| layout.views.get(id)) {
        let named = |kind: &str| format!("{kind} {}", view.rec.label).trim_end().to_owned();
        words.push(match view.rec.kind.as_str() {
            "section" => named("Section"),
            "detail" => named("Detail"),
            "auxiliary" => named("View"),
            "isometric" => "3D view".into(),
            _ => {
                let direction = &view.rec.direction;
                format!("{}{} view", direction[..1.min(direction.len())].to_uppercase(), direction.get(1..).unwrap_or(""))
            }
        });
    }
    words.join(", ")
}

fn item_row(row: &Value, item: &Map, layout: &Layout) -> Value {
    let own = |key: &str| item.get(key).cloned().unwrap_or(Value::Null);
    // Letters and texts typed as numbers in a drawing file are still words here.
    let word = |key: &str| item.get(key).filter(|v| !v.is_null()).map(text);
    json!({
        "id": row["id"], "type": row.get("type").cloned().unwrap_or(json!("")), "text": row.get("text").map(text).unwrap_or_default(),
        "at": [place(item, "x"), place(item, "y")],
        "own_text": word("text"), "prefix": word("prefix"), "suffix": word("suffix"), "letter": word("letter"), "number": own("number"), "whereabouts": whereabouts(item, layout),
    })
}

fn place(item: &Map, key: &str) -> f64 {
    item.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn placed_row(placed: &Placed) -> Value {
    let info: Map = ["side", "tip", "center", "radius", "vertex"].into_iter().filter_map(|key| Some((key.to_owned(), placed.info.get(key).filter(|v| !v.is_null())?.clone()))).collect();
    json!({
        "id": placed.id, "type": placed.kind, "view": placed.view, "info": info,
        "lines": placed.lines.iter().map(|(line, _)| line).collect::<Vec<_>>(),
        "tips": placed.arrows.iter().map(|(tip, _)| tip).collect::<Vec<_>>(),
        "texts": placed.texts.iter().map(|t| t.polygon(0.0)).collect::<Vec<_>>(),
        "fills": placed.fills.iter().filter(|f| f.len() >= 2).collect::<Vec<_>>(),
    })
}

fn view_row(view: &ViewRT) -> Value {
    let rec = &view.rec;
    json!({
        "id": view.id, "kind": rec.kind, "direction": rec.direction, "label": Some(&rec.label).filter(|l| !l.is_empty()), "scale": rec.scale, "show_hidden": rec.show_hidden,
        "box": view.bbox(), "center": view.center, "rotation": view.rotation, "origin": view.from_sheet(view.center),
    })
}

fn feature_rows<'a>(layout: &'a Layout, view: &'a ViewRT) -> impl Iterator<Item = Value> + 'a {
    view.geom.entities().by_id.values().filter_map(move |entity| {
        let points = entity.polyline();
        // A detail shows only what lies in its circle.
        if view.clip.is_some() && !points.iter().any(|p| view.in_view(*p)) {
            return None;
        }
        let line: Vec<Pt> = points.iter().map(|p| view.to_sheet(*p)).collect();
        let anchor = layout.anchor(view, &Map::from_iter([("ref".into(), json!(entity.id)), ("at".into(), json!("auto"))]), None);
        let anchor = anchor.ok().or_else(|| line.first().copied())?;
        Some(json!({"id": entity.id, "view": view.id, "kind": entity.kind.name(), "visible": entity.visible == Seen::Visible, "line": line, "anchor": anchor}))
    })
}
