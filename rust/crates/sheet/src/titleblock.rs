//! Title blocks: a list of labelled boxes, read from a YAML file.

use std::path::{Path, PathBuf};

use dimension_geom::geom2d::Box2;
use serde_json::{Value, json};

use crate::data::{DataFolder, read_text};
use crate::sheets::margin_mm;
use crate::style::words;
use crate::value::{Fault, filled, float, g, quoted, text};
use crate::{Error, Map, Result, yaml};

words! {
    /// The corner of the sheet the block sits in.
    Placement { BottomRight = "bottom_right", BottomLeft = "bottom_left", TopRight = "top_right", TopLeft = "top_left" }
}

/// One box of a title block. Positions are millimetres from the block's lower-left corner.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldDef {
    pub id: String,
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub font_size_mm: f64,
    /// left, center or right
    pub align: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TitleTemplate {
    pub name: String,
    pub line_weight_mm: f64,
    pub border_weight_mm: f64,
    pub width_mm: f64,
    pub height_mm: f64,
    pub fields: Vec<FieldDef>,
    pub logo: Map,
    pub projection_symbol: Map,
    /// What a field says when the drawing has no entry of its own.
    pub defaults: Map,
    pub placement: Placement,
}

/// A group of values, or an empty one where there is none.
fn group(data: &Map, key: &str) -> std::result::Result<Map, Fault> {
    filled(data, key).map_or(Ok(Map::new()), |v| v.as_object().cloned().ok_or(Fault::Shape))
}

fn number(data: &Map, key: &str, otherwise: f64) -> std::result::Result<f64, Fault> {
    data.get(key).map_or(Ok(otherwise), float)
}

fn needed<'a>(data: &'a Map, key: &str) -> std::result::Result<&'a Value, Fault> {
    data.get(key).ok_or_else(|| Fault::Missing(key.into()))
}

impl FieldDef {
    fn from_value(item: &Value) -> std::result::Result<Self, Fault> {
        let item = item.as_object().ok_or(Fault::Shape)?;
        let id = needed(item, "id")?.as_str().ok_or(Fault::Shape)?;
        Ok(FieldDef {
            id: id.into(),
            // An unquoted NO or OFF in the file is YAML's "false": a box without a label, as it has always been drawn.
            label: item.get("label").map_or_else(|| id.to_uppercase(), |v| if v.is_null() || v == &Value::Bool(false) { String::new() } else { text(v) }),
            x: float(needed(item, "x")?)?,
            y: float(needed(item, "y")?)?,
            w: float(needed(item, "w")?)?,
            h: float(needed(item, "h")?)?,
            font_size_mm: number(item, "font_size_mm", 3.0)?,
            align: item.get("align").map_or("center".into(), text),
        })
    }

    fn to_value(&self) -> Value {
        json!({"id": self.id, "label": self.label, "x": self.x, "y": self.y, "w": self.w, "h": self.h, "font_size_mm": self.font_size_mm, "align": self.align})
    }
}

impl TitleTemplate {
    pub fn field_ids(&self) -> impl Iterator<Item = &str> {
        self.fields.iter().map(|f| f.id.as_str())
    }

    pub fn to_map(&self) -> Map {
        let mut out = Map::new();
        out.insert("name".into(), json!(self.name));
        if self.placement != Placement::BottomRight {
            out.insert("placement".into(), json!(self.placement.word()));
        }
        out.insert("line_weight_mm".into(), json!(self.line_weight_mm));
        out.insert("border_weight_mm".into(), json!(self.border_weight_mm));
        out.insert("defaults".into(), json!(self.defaults));
        out.insert(
            "title_block".into(),
            json!({
                "width_mm": self.width_mm,
                "height_mm": self.height_mm,
                "logo": self.logo,
                "projection_symbol": self.projection_symbol,
                "fields": self.fields.iter().map(FieldDef::to_value).collect::<Vec<_>>(),
            }),
        );
        out
    }

    /// A title block from the values of a file.
    pub fn from_value(data: &Value) -> std::result::Result<Self, Fault> {
        let data = data.as_object().ok_or(Fault::Shape)?;
        let block = match data.get("title_block") {
            Some(block) => block.as_object().ok_or(Fault::Shape)?,
            None => data,
        };
        let fields = match block.get("fields") {
            Some(rows) => rows.as_array().ok_or(Fault::Shape)?.iter().map(FieldDef::from_value).collect::<std::result::Result<_, _>>()?,
            None => Vec::new(),
        };
        Ok(TitleTemplate {
            name: data.get("name").map_or("custom".into(), text),
            line_weight_mm: number(data, "line_weight_mm", 0.3)?,
            border_weight_mm: number(data, "border_weight_mm", 0.6)?,
            width_mm: number(block, "width_mm", 190.0)?,
            height_mm: number(block, "height_mm", 56.0)?,
            fields,
            logo: group(block, "logo")?,
            projection_symbol: group(block, "projection_symbol")?,
            defaults: group(data, "defaults")?,
            placement: data.get("placement").and_then(Value::as_str).and_then(Placement::from_word).unwrap_or(Placement::BottomRight),
        })
    }

    /// A design of one's own, from a .yaml file.
    pub fn from_file(path: &Path) -> Result<Self> {
        let bad = |why: String| Error(format!("The title block file {} cannot be used: {why}", path.display()));
        let (data, _) = yaml::read(&read_text(path)?).map_err(|e| bad(e.0))?;
        TitleTemplate::from_value(&data).map_err(|fault| bad(Error::from(fault).0))
    }

    /// The standard block, with the entries this person keeps for every drawing.
    pub fn standard(data: &DataFolder) -> Result<Self> {
        Ok(Self::from_file(&data.join("standard.yaml"))?.with_own_entries())
    }

    /// The same with the entries this person keeps for every drawing. A file of theirs that cannot be read is left aside:
    /// the program must start all the same.
    pub fn with_own_entries(mut self) -> Self {
        if let Some(own) = own_entries_file().and_then(|file| own_entries(&file)) {
            self.defaults.extend(own);
        }
        self
    }
}

/// The title block entries that are the same on every drawing of one person.
pub const OWN_ENTRIES: [&str; 3] = ["company", "drawn_by", "tolerances"];

/// Where a person's own entries are kept: `Documents\Dimension\Title block.yaml`, or the file DIMENSION_TITLE_BLOCK names.
/// It is no part of the program, so an installation leaves it alone and a copy given to someone else does not have it.
pub fn own_entries_file() -> Option<PathBuf> {
    let given = std::env::var_os("DIMENSION_TITLE_BLOCK").filter(|v| !v.is_empty()).map(PathBuf::from);
    given.or_else(|| Some(std::env::home_dir()?.join("Documents").join("Dimension").join("Title block.yaml")))
}

fn own_entries(file: &Path) -> Option<Map> {
    let (Value::Object(mut kept), _) = yaml::read(&read_text(file).ok()?).ok()? else { return None };
    kept.retain(|key, value| OWN_ENTRIES.contains(&key.as_str()) && value.is_string());
    Some(kept)
}

/// Keeps the entries of `values` that are the same on every drawing, for the drawings to come. An empty one is kept
/// empty. Returns what the file says then.
pub fn keep_own_entries(file: &Path, values: &Map) -> Result<Map> {
    let mut kept = own_entries(file).unwrap_or_default();
    for key in OWN_ENTRIES {
        if let Some(value) = values.get(key) {
            kept.insert(key.into(), text(value).into());
        }
    }
    let failed = |e: std::io::Error| Error(format!("{} cannot be written: {e}.", file.display()));
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(failed)?;
    }
    std::fs::write(file, yaml::write(&Value::Object(kept.clone()), &Default::default())).map_err(failed)?;
    Ok(kept)
}

/// The built-in designs and what each is for.
pub const DESIGNS: [(&str, &str); 3] = [
    ("standard", "The full block: tolerance box, signatures, material, finish, title, number. 190 x 56 mm."),
    ("iso7200", "Laid out after ISO 7200: 180 x 36 mm, data fields in four rows, no tolerance box."),
    ("compact", "A small block for small sheets and simple parts: 120 x 30 mm."),
];

/// One of the built-in designs. The house defaults (company, drawn by) carry over.
pub fn load_design(name: &str, data: &DataFolder) -> Result<TitleTemplate> {
    if !DESIGNS.iter().any(|(n, _)| *n == name) {
        let names: Vec<_> = DESIGNS.iter().map(|(n, _)| *n).collect();
        return Err(Error(format!("Title block designs are: {}. A design of your own is a .yaml file given as file=.", names.join(", "))));
    }
    let house = TitleTemplate::standard(data)?;
    if name == "standard" {
        return Ok(house);
    }
    let mut made = TitleTemplate::from_file(&data.join("titleblocks").join(format!("{name}.yaml")))?;
    made.defaults = house.defaults.into_iter().filter(|(k, _)| made.field_ids().any(|id| id == k)).collect();
    Ok(made)
}

/// Refuses a design that could not be drawn: no fields, fields outside the block, sizes that make no sense.
pub fn check_template(template: &TitleTemplate) -> Result<()> {
    let refuse = |text: String| Err(Error(text));
    let (width, height) = (template.width_mm, template.height_mm);
    if !((20.0..=600.0).contains(&width) && (8.0..=300.0).contains(&height)) {
        return refuse("A title block is 20 to 600 mm wide and 8 to 300 mm high.".into());
    }
    if template.fields.is_empty() {
        return refuse("A title block design needs at least one field.".into());
    }
    for (n, f) in template.fields.iter().enumerate() {
        let id = quoted(&f.id);
        if template.field_ids().take(n).any(|seen| seen == f.id) {
            return refuse(format!("The field {id} appears twice in the design."));
        }
        if f.w <= 0.0 || f.h <= 0.0 || f.x < -1e-6 || f.y < -1e-6 || f.x + f.w > width + 1e-6 || f.y + f.h > height + 1e-6 {
            return refuse(format!("The field {id} lies outside the block ({} x {} mm).", g(width), g(height)));
        }
        if !(0.8..=20.0).contains(&f.font_size_mm) {
            return refuse(format!("The letter height of {id} must be from 0.8 to 20 mm."));
        }
    }
    Ok(())
}

/// Where a title block sits on a sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockPlacement {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    pub margin: f64,
}

impl BlockPlacement {
    /// A box of the block on the sheet: x, y, width, height.
    pub fn rect(&self, local_x: f64, local_y: f64, w: f64, h: f64) -> Box2 {
        [self.x + local_x * self.scale, self.y + local_y * self.scale, w * self.scale, h * self.scale]
    }
}

/// Puts the block in its corner of the border, shrunk evenly on a small sheet.
pub fn place_block(width: f64, height: f64, template: &TitleTemplate) -> BlockPlacement {
    let margin = margin_mm(width, height);
    let (inner_w, inner_h) = (width - 2.0 * margin, height - 2.0 * margin);
    let scale = 1f64.min(inner_w / template.width_mm).min(inner_h * 0.42 / template.height_mm);
    let (block_w, block_h) = (template.width_mm * scale, template.height_mm * scale);
    let left = matches!(template.placement, Placement::BottomLeft | Placement::TopLeft);
    let top = matches!(template.placement, Placement::TopLeft | Placement::TopRight);
    let x = if left { margin } else { width - margin - block_w };
    let y = if top { height - margin - block_h } else { margin };
    BlockPlacement { x, y, width: block_w, height: block_h, scale, margin }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn designs_load_and_can_be_drawn() {
        let data = DataFolder::find().unwrap();
        for (name, _) in DESIGNS {
            let made = load_design(name, &data).unwrap();
            assert_eq!(made.name, name);
            check_template(&made).unwrap();
            assert_eq!(TitleTemplate::from_value(&Value::Object(made.to_map())).unwrap(), made);
        }
        assert!(load_design("fancy", &data).unwrap_err().0.starts_with("Title block designs are: standard, iso7200, compact."));
    }

    #[test]
    fn a_design_that_cannot_be_drawn_is_refused() {
        let good = load_design("compact", &DataFolder::find().unwrap()).unwrap();
        let refused = |change: &dyn Fn(&mut TitleTemplate)| {
            let mut t = good.clone();
            change(&mut t);
            check_template(&t).unwrap_err().0
        };
        assert!(refused(&|t| t.width_mm = 700.0).starts_with("A title block is 20 to 600"));
        assert!(refused(&|t| t.fields.clear()).ends_with("at least one field."));
        assert_eq!(refused(&|t| t.fields[1].id = "title".into()), "The field 'title' appears twice in the design.");
        assert_eq!(refused(&|t| t.fields[0].x = 100.0), "The field 'title' lies outside the block (120 x 30 mm).");
        assert_eq!(refused(&|t| t.fields[0].font_size_mm = 0.5), "The letter height of 'title' must be from 0.8 to 20 mm.");
    }

    #[test]
    fn a_block_sits_in_its_corner() {
        let mut t = load_design("standard", &DataFolder::find().unwrap()).unwrap();
        t.placement = Placement::TopLeft;
        let p = place_block(420.0, 297.0, &t);
        assert_eq!((p.x, p.y, p.scale), (10.0, 297.0 - 10.0 - 56.0, 1.0));
        assert!(place_block(210.0, 148.0, &t).scale < 1.0, "shrunk on a small sheet");
    }
}
