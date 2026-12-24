//! One display list per sheet. PNG, PDF, SVG, DXF and the window all draw from it.

use serde::{Deserialize, Serialize};

/// A point on the sheet, millimetres from its lower left corner.
pub type Pt = [f64; 2];
pub type Rgb = [u8; 3];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Linetype {
    #[default]
    Solid,
    Hidden,
    Center,
    Phantom,
}

impl Linetype {
    /// Dash pattern in millimetres on paper: line, gap, line, gap. None for a solid line.
    pub fn dashes(self) -> Option<&'static [f64]> {
        match self {
            Self::Solid => None,
            Self::Hidden => Some(&[3.0, 1.5]),
            Self::Center => Some(&[9.0, 1.5, 1.5, 1.5]),
            Self::Phantom => Some(&[10.0, 1.3, 1.5, 1.3, 1.5, 1.3]),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Layer {
    #[default]
    Visible,
    Hidden,
    Center,
    Phantom,
    Cut,
    Hatch,
    Dim,
    Text,
    Border,
    Title,
    Shade,
    /// Review marks, only on a proof that was asked to show them.
    Markup,
}

impl Layer {
    pub const ALL: [Self; 12] = [
        Self::Visible,
        Self::Hidden,
        Self::Center,
        Self::Phantom,
        Self::Cut,
        Self::Hatch,
        Self::Dim,
        Self::Text,
        Self::Border,
        Self::Title,
        Self::Shade,
        Self::Markup,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Visible => "VISIBLE",
            Self::Hidden => "HIDDEN",
            Self::Center => "CENTER",
            Self::Phantom => "PHANTOM",
            Self::Cut => "CUT",
            Self::Hatch => "HATCH",
            Self::Dim => "DIM",
            Self::Text => "TEXT",
            Self::Border => "BORDER",
            Self::Title => "TITLE",
            Self::Shade => "SHADE",
            Self::Markup => "MARKUP",
        }
    }
}

/// What one entry of the display list draws.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "pts", rename_all = "lowercase")]
pub enum Shape {
    /// An open polyline; a closed one repeats its first point.
    Line(Vec<Pt>),
    /// A closed polygon filled with the colour.
    Fill(Vec<Pt>),
    /// The outlines of one letter, filled by the non-zero rule: inner contours cut the counters out.
    Glyph(Vec<Vec<Pt>>),
    /// A picture ([`Prim::image`]) between four corners: lower left, lower right, upper right, upper left.
    Image([Pt; 4]),
}

/// One entry of the display list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Prim {
    #[serde(flatten)]
    pub shape: Shape,
    /// Line width in millimetres.
    pub width: f64,
    #[serde(default)]
    pub linetype: Linetype,
    #[serde(default)]
    pub layer: Layer,
    /// 0 is black, 255 white.
    #[serde(default)]
    pub gray: u8,
    /// The annotation, view or title field this belongs to.
    #[serde(default)]
    pub item: Option<String>,
    /// Part of a piece of text (DXF writes real text instead).
    #[serde(default)]
    pub lettering: bool,
    /// The picture file of a [`Shape::Image`].
    #[serde(default)]
    pub image: String,
    /// For the few things that are not drawn in black or grey: review marks on a proof.
    #[serde(default)]
    pub color: Option<Rgb>,
}

impl Prim {
    /// A shape in the default style: solid, 0.3 mm, black, on the VISIBLE layer.
    pub fn new(shape: Shape) -> Self {
        Self { shape, width: 0.3, linetype: Linetype::Solid, layer: Layer::Visible, gray: 0, item: None, lettering: false, image: String::new(), color: None }
    }

    pub fn rgb(&self) -> Rgb {
        self.color.unwrap_or([self.gray; 3])
    }
}

/// The same lettering as real text, for DXF export and PDF text search.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextRec {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub height: f64,
    /// Degrees, counter-clockwise.
    pub rotation: f64,
    pub layer: Layer,
    #[serde(default)]
    pub item: Option<String>,
}

/// A piece of a dimension's text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Frag {
    Text { text: String },
    /// Two small lines over each other: limits or unequal tolerances. `scale` is their height against the text's.
    Stacked { upper: String, lower: String, scale: f64 },
}

/// A placed linear dimension with one line of text, as the DXF writer needs it to make a DIMENSION entity.
///
/// The composer lists every such dimension; [`crate::dxf`] decides which ones an entity can show as drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinearDimension {
    /// The annotation; its primitives carry the same name in [`Prim::item`].
    pub id: String,
    /// The two measured points on the sheet, and a point on the dimension line.
    pub p1: Pt,
    pub p2: Pt,
    pub line: Pt,
    /// Direction of the dimension line in degrees.
    pub angle: f64,
    /// The measured size of the part, where it is known.
    pub value: Option<f64>,
    /// Middle of the text.
    pub center: Pt,
    pub frags: Vec<Frag>,
    /// A basic dimension: the text stands in a box.
    pub boxed: bool,
    /// How many arrowheads were drawn.
    pub arrows: usize,
    /// True when a thick line is part of it (a not-to-scale underline).
    pub thick: bool,
    /// Whether the text fitted between the extension lines, where the layout recorded it.
    #[serde(default)]
    pub text_inside: Option<bool>,
    /// True when the layout moved the text off the middle of the dimension line.
    #[serde(default)]
    pub text_shift: bool,
}

/// The parts of the drawing's style that a DXF file states in its layers and dimension style, in millimetres.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DimensionStyle {
    pub text_h: f64,
    pub arrow_len: f64,
    pub ext_gap: f64,
    pub ext_over: f64,
    pub text_gap: f64,
    /// "above" sets the text over the dimension line; anything else sets it in the line.
    pub text_mode: String,
    pub thin: f64,
    pub thick: f64,
}

impl DimensionStyle {
    pub fn text_above(&self) -> bool {
        self.text_mode == "above"
    }
}

/// Everything drawn on one sheet, in drawing order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    /// Sheet size in millimetres.
    pub width: f64,
    pub height: f64,
    pub prims: Vec<Prim>,
    pub texts: Vec<TextRec>,
    #[serde(default)]
    pub dimensions: Vec<LinearDimension>,
    #[serde(default)]
    pub sheet_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scene_reads_back_from_its_json() {
        let text = r#"{"width": 297.0, "height": 210.0, "sheet_id": "S1", "texts": [], "prims": [
            {"kind": "line", "pts": [[1, 2], [3.5, 4]], "width": 0.6, "linetype": "hidden", "layer": "HIDDEN", "gray": 0, "item": "V1", "lettering": false, "image": "", "color": null},
            {"kind": "glyph", "pts": [[[0, 0], [1, 0], [1, 1]]], "width": 0.3, "layer": "MARKUP", "color": [255, 0, 7]}]}"#;
        let scene: Scene = serde_json::from_str(text).unwrap();
        assert_eq!(scene.prims[0].shape, Shape::Line(vec![[1.0, 2.0], [3.5, 4.0]]));
        assert_eq!((scene.prims[0].linetype, scene.prims[0].layer), (Linetype::Hidden, Layer::Hidden));
        assert_eq!(scene.prims[1].rgb(), [255, 0, 7]);
        let again: Scene = serde_json::from_str(&serde_json::to_string(&scene).unwrap()).unwrap();
        assert_eq!(again, scene);
    }

    #[test]
    fn layers_are_named_alike_in_files_and_in_json() {
        for layer in Layer::ALL {
            assert_eq!(serde_json::to_value(layer).unwrap(), layer.name());
        }
    }
}
