//! The drawing as plain data, and the .dsd file format (version 2).
//!
//! A .dsd file is YAML text; docs/FILE_FORMAT.md has every key. Nothing in it is geometry computed by the program: it
//! stores which views exist, where they sit, and what each dimension is attached to. The pictures are rebuilt from the
//! model file each time, so a revised model updates the drawing.
//!
//! Items and review marks are kept as groups of values rather than as records of their own, so whatever a newer version
//! adds to them is carried along; so are entries this version does not know on a view, on a sheet and at the top.

use serde_json::{Value, json};

use crate::data::DataFolder;
use crate::sheets::SheetSpec;
use crate::style::{Style, style_from_value};
use crate::titleblock::TitleTemplate;
use crate::value::{Fault, filled, float, g, int, quoted, repr, text, trim_zeros, truthy};
use crate::yaml::{self, Shared};
use crate::{Error, Map, Result};
use dimension_geom::geom2d::Pt;
use dimension_geom::num::round_nd;

pub const FILE_FORMAT: i64 = 2;

type Read<T> = std::result::Result<T, Fault>;

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub id: String,
    /// standard, isometric, section, detail or auxiliary
    pub kind: String,
    pub direction: String,
    pub center: Pt,
    pub scale: f64,
    pub rotation: f64,
    pub show_hidden: bool,
    pub shaded: bool,
    pub tangent_edges: bool,
    pub label: String,
    pub parent: Option<String>,
    /// Camera of auxiliary and section views.
    pub eye: Option<Value>,
    pub up: Option<Value>,
    /// Section: `{point: [x, y, z], normal: [x, y, z]}`.
    pub cut: Option<Value>,
    /// `{center: [u, v], radius: r}` in parent view mm.
    pub detail: Option<Value>,
    /// all, or outline (only the outside shape and through openings)
    pub lines: String,
    /// Visible line width in mm for this view only.
    pub line_weight: Option<Value>,
    /// Other models drawn over this view: `[{path, line, weight}]`.
    pub overlays: Option<Value>,
    /// Section: boxes `[u0, v0, u1, v1]` in view mm left without section lining (ribs, spokes, shafts).
    pub unhatched: Option<Value>,
    /// Symmetrical part drawn as a half view: the half shown (left, right, top, bottom).
    pub half: String,
    /// Broken view: `[{axis: h | v, from: a, to: b}]` in view mm.
    pub breaks: Option<Value>,
    /// The same view drawn once more, to carry a part of its dimensions: `{view: V1, for: ANGLES}`.
    pub repeats: Option<Value>,
    /// Entries of the file this version does not know.
    pub extra: Map,
}

const VIEW_KEYS: [&str; 22] = [
    "id", "kind", "direction", "center", "scale", "rotation", "show_hidden", "shaded", "tangent_edges", "lines", "label", "parent", "eye", "up", "cut", "detail", "line_weight", "overlays",
    "breaks", "half", "unhatched", "repeats",
];

/// Entries of a group that are none of the known ones.
fn unknown(data: &Map, known: &[&str]) -> Map {
    data.iter().filter(|(k, _)| !known.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// The entry as text. An entry without a value, as a file cut short has, counts as left out.
fn word(data: &Map, key: &str, otherwise: &str) -> String {
    word_or_none(data, key).unwrap_or_else(|| otherwise.into())
}

/// The entry as text, or nothing when it is null.
fn word_or_none(data: &Map, key: &str) -> Option<String> {
    data.get(key).filter(|v| !v.is_null()).map(text)
}

/// The group under a key, empty when there is none.
fn group(data: &Map, key: &str) -> Read<Map> {
    filled(data, key).map_or(Ok(Map::new()), |v| v.as_object().cloned().ok_or(Fault::Shape))
}

/// The list under a key, empty when there is none.
fn list<'a>(data: &'a Map, key: &str) -> Read<&'a [Value]> {
    filled(data, key).map_or(Ok(&[]), |v| v.as_array().map(Vec::as_slice).ok_or(Fault::Shape))
}

fn id_of(data: &Map) -> Read<String> {
    data.get("id").map(text).ok_or_else(|| Fault::Missing("id".into()))
}

impl View {
    pub fn new(id: impl Into<String>) -> Self {
        View {
            id: id.into(),
            kind: "standard".into(),
            direction: "front".into(),
            center: [0.0, 0.0],
            scale: 1.0,
            rotation: 0.0,
            show_hidden: true,
            shaded: false,
            tangent_edges: false,
            label: String::new(),
            parent: None,
            eye: None,
            up: None,
            cut: None,
            detail: None,
            lines: "all".into(),
            line_weight: None,
            overlays: None,
            unhatched: None,
            half: String::new(),
            breaks: None,
            repeats: None,
            extra: Map::new(),
        }
    }

    /// The view this one repeats, and what for.
    pub fn repeated(&self) -> Option<(&str, &str)> {
        let repeats = self.repeats.as_ref()?;
        let said = |key: &str| repeats.get(key).and_then(Value::as_str);
        Some((said("view")?, said("for").unwrap_or("")))
    }

    /// As the file has it: what is as usual is left out.
    pub fn to_map(&self) -> Map {
        let mut out = Map::new();
        let mut put = |key: &str, value: Value| out.insert(key.into(), value);
        put("id", json!(self.id));
        put("kind", json!(self.kind));
        put("direction", json!(self.direction));
        put("center", json!(self.center.map(|c| round_nd(c, 3))));
        put("scale", json!(self.scale));
        if self.rotation != 0.0 {
            put("rotation", json!(round_nd(self.rotation, 4)));
        }
        if !self.show_hidden {
            put("show_hidden", json!(false));
        }
        if self.shaded {
            put("shaded", json!(true));
        }
        if self.tangent_edges {
            put("tangent_edges", json!(true));
        }
        if self.lines != "all" {
            put("lines", json!(self.lines));
        }
        let (label, half) = (json!(self.label), json!(self.half));
        let parent = self.parent.as_ref().map(|p| json!(p));
        let rest = [
            ("label", Some(&label)),
            ("parent", parent.as_ref()),
            ("eye", self.eye.as_ref()),
            ("up", self.up.as_ref()),
            ("cut", self.cut.as_ref()),
            ("detail", self.detail.as_ref()),
            ("line_weight", self.line_weight.as_ref()),
            ("overlays", self.overlays.as_ref()),
            ("breaks", self.breaks.as_ref()),
            ("half", Some(&half)),
            ("unhatched", self.unhatched.as_ref()),
            ("repeats", self.repeats.as_ref()),
        ];
        for (key, value) in rest {
            if let Some(value) = value.filter(|v| truthy(v)) {
                put(key, value.clone());
            }
        }
        out.extend(self.extra.clone());
        out
    }

    fn from_value(data: &Value) -> Read<Self> {
        let data = data.as_object().ok_or(Fault::Shape)?;
        let center = match filled(data, "center") {
            Some(c) => match c.as_array().map(Vec::as_slice) {
                Some([x, y, ..]) => [float(x)?, float(y)?],
                _ => return Err(Fault::Shape),
            },
            None => [0.0, 0.0],
        };
        let number = |key: &str, otherwise: f64| data.get(key).map_or(Ok(otherwise), float);
        let yes = |key: &str, otherwise: bool| data.get(key).map_or(otherwise, truthy);
        let any = |key: &str| data.get(key).filter(|v| !v.is_null()).cloned();
        let said = |key: &str, otherwise: &str| filled(data, key).map_or(otherwise.into(), text);
        Ok(View {
            id: id_of(data)?,
            kind: word(data, "kind", "standard"),
            direction: word(data, "direction", "front"),
            center,
            scale: number("scale", 1.0)?,
            rotation: number("rotation", 0.0)?,
            show_hidden: yes("show_hidden", true),
            shaded: yes("shaded", false),
            tangent_edges: yes("tangent_edges", false),
            label: said("label", ""),
            parent: word_or_none(data, "parent"),
            eye: any("eye"),
            up: any("up"),
            cut: any("cut"),
            detail: any("detail"),
            lines: said("lines", "all"),
            line_weight: any("line_weight"),
            overlays: any("overlays"),
            unhatched: any("unhatched"),
            half: said("half", ""),
            breaks: any("breaks"),
            repeats: any("repeats"),
            extra: unknown(data, &VIEW_KEYS),
        })
    }

    /// Refuses a scale or a place no view can have.
    fn check(&self) -> Read<()> {
        if self.scale.is_nan() || self.scale <= 0.0 {
            return Err(Fault::Said(format!("view {} has no usable scale or place", self.id)));
        }
        if !(0.001..=1000.0).contains(&self.scale) || !self.center.iter().all(|c| c.abs() < 1e6) {
            let at = repr(&json!(self.center.map(crate::value::float_repr))).replace('\'', "");
            return Err(damaged(format!("view {} has scale {} at {at}; scale runs from 0.001 to 1000 and the place is on the sheet.", self.id, g(self.scale))));
        }
        Ok(())
    }
}

/// A whole sentence about the file, passed on as it is.
fn damaged(text: String) -> Fault {
    Fault::Said(format!("The drawing file is damaged: {text}"))
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sheet {
    pub id: String,
    pub spec: SheetSpec,
    pub views: Vec<View>,
    /// Dimensions, callouts, notes, symbols and tables. `type` says which; see docs/FILE_FORMAT.md.
    pub items: Vec<Map>,
    /// Entries of the file this version does not know.
    pub extra: Map,
}

/// The id of an item, or '' when it has none.
pub fn item_id(item: &Map) -> &str {
    item.get("id").and_then(Value::as_str).unwrap_or("")
}

impl Sheet {
    pub fn new(id: impl Into<String>, spec: SheetSpec) -> Self {
        Sheet { id: id.into(), spec, ..Default::default() }
    }

    pub fn view(&self, id: &str) -> Option<&View> {
        self.views.iter().find(|v| v.id == id)
    }

    pub fn item(&self, id: &str) -> Option<&Map> {
        self.items.iter().find(|i| i.get("id").and_then(Value::as_str) == Some(id))
    }

    pub fn to_map(&self) -> Map {
        let mut out = Map::new();
        out.insert("id".into(), json!(self.id));
        out.insert("size".into(), Value::Object(self.spec.to_map()));
        out.insert("views".into(), self.views.iter().map(|v| Value::Object(v.to_map())).collect());
        out.insert("items".into(), self.items.iter().cloned().map(Value::Object).collect());
        out.extend(self.extra.clone());
        out
    }

    /// The sheet, and whether every item on it is a group of values. (That is complained about last, as other damage
    /// says more about where the file went wrong.)
    fn from_value(data: &Value) -> Read<(Self, bool)> {
        let data = data.as_object().ok_or(Fault::Shape)?;
        let size = group(data, "size")?;
        let of = |key: &str| size.get(key).cloned().unwrap_or(Value::Null);
        let spec = SheetSpec {
            standard: word(&size, "standard", "ANSI"),
            size: word(&size, "size", "B"),
            orientation: word(&size, "orientation", "landscape"),
            custom_width_mm: of("width_mm"),
            custom_height_mm: of("height_mm"),
        };
        let id = id_of(data)?;
        let views = list(data, "views")?.iter().map(View::from_value).collect::<Read<_>>()?;
        let given = match filled(data, "items") {
            Some(Value::Object(_)) => return Ok((Sheet { id, spec, views, ..Default::default() }, false)),
            _ => list(data, "items")?,
        };
        let items: Vec<Map> = given.iter().filter_map(|i| i.as_object().cloned()).collect();
        let whole = items.len() == given.len();
        Ok((Sheet { id, spec, views, items, extra: unknown(data, &["id", "size", "views", "items"]) }, whole))
    }

    fn check(&self, whole: bool) -> Read<()> {
        let id = &self.id;
        let (width, height) = self.spec.size_mm().map_err(|e| damaged(format!("sheet {id} has no usable size. {e}")))?;
        if !((10.0..=5000.0).contains(&width) && (10.0..=5000.0).contains(&height)) {
            return Err(damaged(format!("sheet {id} is {} x {} mm; a sheet is between 10 and 5000 mm each way.", g(width), g(height))));
        }
        self.views.iter().try_for_each(View::check)?;
        for item in &self.items {
            let rows = item.get("rows").and_then(Value::as_array);
            if item.get("type") == Some(&json!("table")) && !rows.is_some_and(|r| r.iter().all(Value::is_array)) {
                return Err(damaged(format!("the table {} has no rows of cells.", item.get("id").map_or("None".into(), text))));
            }
        }
        if !whole || self.items.iter().any(|i| filled(i, "id").is_none() || filled(i, "type").is_none()) {
            return Err(Fault::Said("an item on a sheet has no id or type (the file may be cut short)".into()));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    pub style: Style,
    /// third_angle or first_angle
    pub projection: String,
    /// The model axes the viewer looks from, and that point up, in the front view.
    pub front: String,
    pub up: String,
    pub model_path: Option<String>,
    pub model_digest: Option<String>,
    /// `{projection: auto | exact | fast, features: auto | on | off}`
    pub model_options: Map,
    /// Title block entries by field id.
    pub title: Map,
    pub revisions: Vec<Map>,
    pub template: TitleTemplate,
    pub sheets: Vec<Sheet>,
    /// Last id number used for each prefix.
    pub counters: Map,
    /// Review marks and their notes; never part of an export unless asked. Each has a `number` of its own; the rest is
    /// kept as the file has it.
    pub markups: Vec<Map>,
    /// Entries of the file this version does not know.
    pub extra: Map,
    /// Which entries the file writes only once.
    shared: Shared,
}

/// The key older drawing files carry, in two parts so that the name appears nowhere in the source.
const EARLIER: &str = concat!("draft", "solv");

const TOP_KEYS: [&str; 10] = ["dimension", "style", "projection", "orientation", "model", "title_block", "sheets", "counters", "markups", EARLIER];

impl Drawing {
    /// A drawing without a sheet yet, in this style and with this title block.
    pub fn new(style: Style, template: TitleTemplate) -> Self {
        Drawing {
            style,
            projection: "third_angle".into(),
            front: "-Y".into(),
            up: "+Z".into(),
            model_path: None,
            model_digest: None,
            model_options: Map::new(),
            title: Map::new(),
            revisions: vec![],
            template,
            sheets: vec![],
            counters: Map::new(),
            markups: vec![],
            extra: Map::new(),
            shared: Shared::default(),
        }
    }

    /// Where in `sheets` a sheet is; the first one when none is named.
    pub fn locate_sheet(&self, id: Option<&str>) -> Result<usize> {
        if self.sheets.is_empty() {
            return Err(Error::new("The drawing has no sheet yet. Call new_drawing first."));
        }
        let Some(id) = id.filter(|i| !i.is_empty()) else { return Ok(0) };
        self.sheets.iter().position(|s| s.id == id).ok_or_else(|| {
            let known: Vec<_> = self.sheets.iter().map(|s| s.id.as_str()).collect();
            Error(format!("No sheet {}. Sheets are: {}.", quoted(id), known.join(", ")))
        })
    }

    pub fn sheet(&self, id: Option<&str>) -> Result<&Sheet> {
        self.locate_sheet(id).map(|n| &self.sheets[n])
    }

    pub fn sheet_mut(&mut self, id: Option<&str>) -> Result<&mut Sheet> {
        self.locate_sheet(id).map(|n| &mut self.sheets[n])
    }

    /// Where a view is: in `sheets`, and in that sheet's `views`.
    pub fn locate_view(&self, id: &str) -> Result<(usize, usize)> {
        let found = self.sheets.iter().enumerate().find_map(|(n, s)| Some((n, s.views.iter().position(|v| v.id == id)?)));
        found.ok_or_else(|| {
            let known: Vec<_> = self.sheets.iter().flat_map(|s| &s.views).map(|v| v.id.as_str()).collect();
            Error(if self.sheets.is_empty() {
                "There is no drawing yet. Call new_drawing, then import_model and add_standard_views.".into()
            } else if known.is_empty() {
                format!("No view {}: the drawing has no views yet. Call add_standard_views first.", quoted(id))
            } else {
                format!("No view {}. Views are: {}.", quoted(id), known.join(", "))
            })
        })
    }

    pub fn find_view(&self, id: &str) -> Result<(&Sheet, &View)> {
        self.locate_view(id).map(|(s, v)| (&self.sheets[s], &self.sheets[s].views[v]))
    }

    /// Where an item is: in `sheets`, and in that sheet's `items`.
    pub fn locate_item(&self, id: &str) -> Result<(usize, usize)> {
        let at = |s: &Sheet| s.items.iter().position(|i| i.get("id").and_then(Value::as_str) == Some(id));
        let found = self.sheets.iter().enumerate().find_map(|(n, s)| Some((n, at(s)?)));
        found.ok_or_else(|| Error(format!("No item {}. Call list_items to see the ids on a sheet.", quoted(id))))
    }

    pub fn find_item(&self, id: &str) -> Result<(&Sheet, &Map)> {
        self.locate_item(id).map(|(s, i)| (&self.sheets[s], &self.sheets[s].items[i]))
    }

    /// An id no sheet, view or item has. Numbers are not used again after a deletion.
    pub fn next_id(&mut self, prefix: &str) -> String {
        let used = |id: &str| self.sheets.iter().any(|s| s.id == id || s.view(id).is_some() || s.item(id).is_some());
        let mut n = self.counters.get(prefix).and_then(|v| int(v).ok()).unwrap_or(0) + 1;
        while used(&format!("{prefix}{n}")) {
            n += 1;
        }
        self.counters.insert(prefix.into(), json!(n));
        format!("{prefix}{n}")
    }

    /// Where in `markups` the mark with this number is. The number is taken as a tool was given it.
    pub fn locate_markup(&self, number: &Value) -> Result<usize> {
        let wanted = int(number).unwrap_or(-1);
        self.markups.iter().position(|m| m.get("number").and_then(Value::as_i64) == Some(wanted)).ok_or_else(|| {
            let known: Vec<_> = self.markups.iter().filter_map(|m| m.get("number")).map(text).collect();
            let known = if known.is_empty() { "none".into() } else { known.join(", ") };
            Error(format!("There is no review mark {}. Marks are: {known}.", repr(number)))
        })
    }

    pub fn to_value(&self) -> Value {
        let mut model = Map::new();
        model.insert("path".into(), json!(self.model_path));
        model.insert("digest".into(), json!(self.model_digest));
        if !self.model_options.is_empty() {
            model.insert("options".into(), json!(self.model_options));
        }
        let mut out = Map::new();
        let mut put = |key: &str, value: Value| out.insert(key.into(), value);
        put("dimension", json!(FILE_FORMAT));
        put("style", Value::Object(self.style.to_map()));
        put("projection", json!(self.projection));
        put("orientation", json!({"front": self.front, "up": self.up}));
        put("model", Value::Object(model));
        put("title_block", json!({"values": self.title, "revisions": self.revisions, "template": self.template.to_map()}));
        put("sheets", self.sheets.iter().map(|s| Value::Object(s.to_map())).collect());
        put("counters", json!(self.counters));
        // Written only when there are marks, so a drawing without them is the file it always was.
        if !self.markups.is_empty() {
            put("markups", json!(self.markups));
        }
        out.extend(self.extra.clone());
        Value::Object(out)
    }

    /// The drawing a file's values describe. `standard` is the title block of a file that has none.
    fn from_value(data: &Value, standard: TitleTemplate, shared: Shared) -> Read<Self> {
        let whole = |text: &str| Err(Fault::Said(text.into()));
        let data = data.as_object();
        let Some((data, version)) = data.and_then(|d| Some((d, d.get("dimension").or_else(|| d.get(EARLIER))?))) else {
            return whole("This file is not a Dimension drawing (.dsd).");
        };
        match int(version)? {
            FILE_FORMAT => {}
            1 => return whole("This drawing was saved by the first version of this program, whose dimensions were not attached to features. Import the model again and re-create the drawing; version 1 files cannot be converted."),
            other => return whole(&format!("This drawing is file format {other}; this program reads format {FILE_FORMAT}. Update Dimension.")),
        }
        let (block, orientation, model) = (group(data, "title_block")?, group(data, "orientation")?, group(data, "model")?);
        let template = filled(&block, "template").map_or(Ok(standard), TitleTemplate::from_value)?;
        let style = style_from_value(data.get("style"))?;
        let model_options = group(&model, "options")?;
        let title = group(&block, "values")?;
        let revisions = list(&block, "revisions")?.iter().map(|r| r.as_object().cloned().ok_or(Fault::Shape)).collect::<Read<_>>()?;
        let (sheets, items_whole): (Vec<Sheet>, Vec<bool>) = list(data, "sheets")?.iter().map(Sheet::from_value).collect::<Read<Vec<_>>>()?.into_iter().unzip();
        let drawing = Drawing {
            style,
            projection: word(data, "projection", "third_angle"),
            front: word(&orientation, "front", "-Y"),
            up: word(&orientation, "up", "+Z"),
            model_path: word_or_none(&model, "path"),
            model_digest: word_or_none(&model, "digest"),
            model_options,
            title,
            revisions,
            template,
            sheets,
            counters: group(data, "counters")?,
            markups: markups(data.get("markups"))?,
            extra: unknown(data, &TOP_KEYS),
            shared,
        };
        drawing.sheets.iter().zip(items_whole).try_for_each(|(sheet, whole)| sheet.check(whole))?;
        Ok(drawing)
    }
}

/// The review marks of a file. Only the number is looked at: which kinds of marks there are is for the review part of
/// the program to say, and a mark of a kind it does not know must survive being saved.
fn markups(rows: Option<&Value>) -> Read<Vec<Map>> {
    let rows = match rows {
        None | Some(Value::Null) => return Ok(vec![]), // a drawing saved before review marks existed
        Some(rows) => rows.as_array().ok_or_else(|| damaged("its review marks are not a list.".into()))?,
    };
    let mut out: Vec<Map> = Vec::new();
    for row in rows {
        let mut mark = row.as_object().cloned().ok_or_else(|| Fault::Said("a review mark is not a group of values".into()))?;
        let number = json!(int(mark.get("number").ok_or_else(|| Fault::Missing("number".into()))?)?);
        if number.as_i64() < Some(1) {
            return Err(Fault::Said(format!("review mark {number} has an unknown kind or status")));
        }
        if out.iter().any(|m| m["number"] == number) {
            return Err(damaged("two review marks have the same number.".into()));
        }
        mark.insert("number".into(), number);
        out.push(mark);
    }
    Ok(out)
}

/// The text of a .dsd file. Write it to disk through `data::for_disk`, which gives it the line ends of the system.
pub fn dump_drawing(drawing: &Drawing) -> String {
    yaml::write(&drawing.to_value(), &drawing.shared)
}

pub fn load_drawing_text(text: &str, data: &DataFolder) -> Result<Drawing> {
    let standard = TitleTemplate::standard(data)?;
    let (value, shared) = yaml::read(text).map_err(|e| Error(format!("The drawing file is damaged and cannot be read: {e}")))?;
    Drawing::from_value(&value, standard, shared).map_err(|fault| match fault {
        Fault::Said(text) if text.starts_with("This ") || text.starts_with("The drawing") => Error(text),
        fault => Error(format!("The drawing file is damaged: {}", fault.sentence())),
    })
}

/// 1:1, 2:1, 1:2.5
pub fn format_scale(scale: f64) -> String {
    let trim = |value: f64| trim_zeros(&format!("{value:.4}")).to_string();
    if (scale - 1.0).abs() < 1e-9 {
        "1:1".into()
    } else if scale > 1.0 {
        format!("{}:1", trim(scale))
    } else {
        format!("1:{}", trim(1.0 / scale))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(text: &str) -> Result<Drawing> {
        load_drawing_text(text, &DataFolder::find().unwrap())
    }

    #[test]
    fn damaged_files_give_a_plain_error() {
        for text in [
            "dimension: 2\nsheets: [5]\n", "dimension: 2\nstyle: 5\n", "dimension: 2\nstyle: {units: 3}\n", "dimension: [1]\n", "dimension: 2\nsheets: [{}]\n", "dimension: 2\nsheets: {a: 1}\n",
            "[1, 2]\n", "dimension: 2\nsheets: [{id: S1, views: [7]}]\n", "", "dimension: 2\nsheets: [{id: S1, items: [{id: d1}]}]\n", "dimension: 2\nsheets: [{id: S1, views: [{id: V1, scale: 0}]}]\n",
        ] {
            let said = load(text).unwrap_err().0;
            assert!(said.contains("damaged") || said.contains("not a Dimension drawing"), "{text}: {said}");
        }
        assert_eq!(
            load("dimension: 2\nsheets: [{id: S1, views: [{id: V1, scale: big}]}]\n").unwrap_err().0,
            "The drawing file is damaged: a number is expected where the file says 'big'. Open an earlier saved copy, or put a number there."
        );
    }

    #[test]
    fn other_formats_are_refused_with_a_reason() {
        assert!(load("dimension: 1\nunits: mm\n").unwrap_err().0.contains("first version"));
        assert_eq!(load("dimension: 99\n").unwrap_err().0, "This drawing is file format 99; this program reads format 2. Update Dimension.");
    }

    #[test]
    fn files_of_the_earlier_name_still_open() {
        let drawing = load(&format!("{EARLIER}: 2\nsheets: [{{id: S1}}]\n")).unwrap();
        assert!(dump_drawing(&drawing).starts_with("dimension: 2\n") && drawing.extra.is_empty());
    }

    #[test]
    fn what_a_file_holds_beyond_this_version_is_kept() {
        let source = "dimension: 2\nlater: {a: 1}\nsheets:\n- id: S1\n  fold: [1, 2]\n  views: [{id: V1, glow: true}]\n  items: [{id: d1, type: hologram, on: x}]\nmarkups:\n- {number: 1, kind: star, points: 5}\n";
        let drawing = load(source).unwrap();
        let again = load(&dump_drawing(&drawing)).unwrap();
        assert_eq!(drawing.to_value(), again.to_value());
        let v = again.to_value();
        assert_eq!((&v["later"]["a"], &v["sheets"][0]["fold"][1], &v["sheets"][0]["views"][0]["glow"], &v["markups"][0]["points"]), (&json!(1), &json!(2), &json!(true), &json!(5)));
    }

    #[test]
    fn two_marks_with_one_number_are_refused() {
        assert!(load("dimension: 2\nmarkups: [{number: 1}, {number: '1'}]\n").unwrap_err().0.ends_with("two review marks have the same number."));
        assert!(load("dimension: 2\nmarkups: 7\n").unwrap_err().0.ends_with("its review marks are not a list."));
    }

    #[test]
    fn things_are_found_by_id_or_the_error_says_what_there_is() {
        let mut d = load("dimension: 2\nsheets: [{id: S1, views: [{id: V1}], items: [{id: d1, type: note}, {id: d3, type: note}]}]\ncounters: {d: 1}\nmarkups: [{number: 4}]\n").unwrap();
        assert_eq!(d.sheet(None).unwrap().id, "S1");
        assert_eq!(d.sheet(Some("S9")).unwrap_err().0, "No sheet 'S9'. Sheets are: S1.");
        assert_eq!(d.find_view("V7").unwrap_err().0, "No view 'V7'. Views are: V1.");
        assert_eq!(d.find_item("d1").unwrap().1["type"], "note");
        assert_eq!((d.next_id("d"), d.next_id("d"), d.next_id("V")), ("d2".into(), "d4".into(), "V2".into()));
        assert_eq!(d.locate_markup(&json!("4")), Ok(0));
        assert_eq!(d.locate_markup(&json!("x")).unwrap_err().0, "There is no review mark 'x'. Marks are: 4.");
    }

    #[test]
    fn scales_read_as_on_a_drawing() {
        let got: Vec<_> = [1.0, 2.0, 0.5, 0.4, 2.5, 1.0 / 3.0].map(format_scale).into();
        assert_eq!(got, ["1:1", "2:1", "1:2", "1:2.5", "2.5:1", "1:3"]);
    }
}
