//! What the window shows of a drawing: each sheet as it is drawn, and what every thing on it is. The rows come from
//! `dimension_tools::Session` as JSON.

use std::collections::HashMap;

use dimension_document::{DraftError, Result};
use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_output::Scene;
use dimension_tools::SheetOnShow;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Rows of JSON as what they are.
pub fn read<T: DeserializeOwned>(rows: Vec<Value>) -> Result<Vec<T>> {
    rows.into_iter().map(serde_json::from_value).collect::<serde_json::Result<_>>().map_err(|e| DraftError(format!("The drawing cannot be shown: {e}")))
}

/// One field of the title block.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TitleField {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub value: String,
}

/// A name from the code as words: the first letter large, the rest small.
pub fn readable(name: &str) -> String {
    let name = name.replace("gdt", "geometric tolerance").replace("drf", "datum reference frame");
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters.flat_map(char::to_lowercase)).collect::<String>().replace('_', " "))
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Check {
    #[serde(default)]
    pub findings: Vec<Finding>,
    /// Features that still have no size or position.
    #[serde(default)]
    pub gaps: Vec<Gap>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Finding {
    pub severity: String,
    pub message: String,
    pub item: Option<String>,
    pub fix: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Gap {
    pub feature: String,
    pub missing: String,
    #[serde(default)]
    pub fix: String,
}

// ---- a sheet ----

/// One sheet as it is drawn: the display list, and what each thing on it is.
#[derive(Debug, Default)]
pub struct Sheet {
    pub id: String,
    pub scene: Scene,
    pub items: Vec<Item>,
    pub placed: Vec<Placed>,
    pub views: Vec<View>,
    pub features: Vec<Feature>,
    /// The box a mark is drawn round, by id: the lettering of an item that has some, else the whole of it; and every view.
    pub boxes: HashMap<String, Box2>,
}

/// An annotation as the drawing lists it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    pub r#type: String,
    /// What it reads on the sheet.
    pub text: String,
    /// The feature and the view it belongs to, in words.
    pub whereabouts: String,
    /// The text it was given in place of the measured value, and what stands before and after the value.
    pub own_text: Option<String>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    /// Where a note or table was put.
    pub at: Pt,
}

impl Item {
    /// What it is, in the words of the toolbar.
    pub fn kind(&self) -> String {
        match self.r#type.as_str() {
            "linear" => "Dimension".into(),
            "angular" => "Angle".into(),
            "arc_length" => "Arc length".into(),
            "centerline" => "Centre line".into(),
            "centermark" => "Centre mark".into(),
            "chain_line" => "Chain line".into(),
            "finish" => "Surface finish".into(),
            "weld" => "Weld symbol".into(),
            "gdt" => "Tolerance frame".into(),
            other => readable(other),
        }
    }
}

/// An annotation as it was placed: sheet millimetres. Views draw a few things of their own (labels, cutting lines) which are
/// placed but are not items.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Placed {
    pub id: String,
    pub r#type: String,
    pub view: Option<String>,
    pub lines: Vec<Vec<Pt>>,
    /// The box round each piece of lettering, from its lower left corner counter-clockwise as the text reads.
    pub texts: Vec<[Pt; 4]>,
    pub info: PlacedInfo,
}

/// What dragging an annotation needs to know about how it was placed.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct PlacedInfo {
    /// The side of the view a dimension line stands on.
    pub side: Option<String>,
    /// Where a leader points.
    pub tip: Option<Pt>,
    /// The circle a leader points at.
    pub center: Option<Pt>,
    pub radius: Option<f64>,
    /// Where the legs of an angle meet.
    pub vertex: Option<Pt>,
}

impl Placed {
    pub fn segments(&self) -> impl Iterator<Item = (Pt, Pt)> + '_ {
        self.lines.iter().flat_map(|l| l.windows(2).map(|w| (w[0], w[1])))
    }
}

/// A view on the sheet and how its own coordinates lie there.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct View {
    pub id: String,
    pub kind: String,
    pub direction: String,
    pub scale: f64,
    pub show_hidden: bool,
    #[serde(rename = "box")]
    pub bounds: Box2,
    /// Where its origin lies on the sheet, how it is turned (degrees), and the view coordinates of that origin.
    pub center: Pt,
    pub rotation: f64,
    pub origin: Pt,
}

impl View {
    /// View millimetres of a point on the sheet.
    pub fn from_sheet(&self, p: Pt) -> Pt {
        let (s, c) = self.rotation.to_radians().sin_cos();
        let [x, y] = g::sub(p, self.center);
        [(x * c + y * s) / self.scale + self.origin[0], (-x * s + y * c) / self.scale + self.origin[1]]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeKind {
    Line,
    Circle,
    Arc,
    Curve,
}

/// An edge that can be dimensioned, as one view shows it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Feature {
    pub id: String,
    pub view: String,
    pub kind: EdgeKind,
    pub visible: bool,
    /// Sheet millimetres.
    pub line: Vec<Pt>,
    /// Where a dimension to it would start: the centre of a circle, else the middle or the nearer end.
    pub anchor: Pt,
}

impl Sheet {
    pub fn new(drawn: SheetOnShow, boxes: impl IntoIterator<Item = (String, Box2)>) -> Result<Self> {
        let SheetOnShow { id, scene, items, placed, views, features } = drawn;
        Ok(Self { id, scene, items: read(items)?, placed: read(placed)?, views: read(views)?, features: read(features)?, boxes: boxes.into_iter().collect() })
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn view(&self, id: &str) -> Option<&View> {
        self.views.iter().find(|v| v.id == id)
    }

    pub fn placed(&self, id: &str) -> Option<&Placed> {
        self.placed.iter().find(|p| p.id == id)
    }
}
