//! DXF export (R2010) with real layers, linetypes, text and dimension entities.
//!
//! Linear dimensions are written as DIMENSION entities that a CAD program can select and read. Leaders, callouts and
//! symbols are written as lines, solid arrowheads and TEXT, exactly where they sit on the sheet.
//!
//! A DXF file needs some 250 header settings, tables and objects that are the same in every file. They come from
//! `template.dxf`, made by `rust/tools/make_dxf_template.py`; the rest is written here into its marked places.

mod dimension;
mod tags;

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::NEWLINE;
use crate::scene::{DimensionStyle, Layer, Linetype, Prim, Pt, Scene, Shape};
use tags::{Handles, Tags};

const TEMPLATE: &str = include_str!("template.dxf");
/// The first handle the template leaves free.
const FIRST_HANDLE: u32 = 0x8B;
/// Entries the template's tables already have.
const TEMPLATE_LAYERS: usize = 2;
const TEMPLATE_STYLES: usize = 26;
const TEMPLATE_DIMSTYLES: usize = 12;
const TEMPLATE_BLOCKS: usize = 5;

/// Handle of the model space, which owns the entities.
const MODEL_SPACE: &str = "17";
/// The text style and the dimension style of the drawing.
const DIMENSION: &str = "DIMENSION";
/// Colour number for "as the layer".
const BY_LAYER: i32 = 256;

/// The line weights a DXF file can state, in hundredths of a millimetre.
const WEIGHTS: [i32; 24] = [0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211];

/// The nearest line weight, the thinner of two equally near ones.
fn weight(mm: f64) -> i32 {
    let off = |w: i32| (f64::from(w) - mm * 100.0).abs();
    WEIGHTS.into_iter().reduce(|best, w| if off(w) < off(best) { w } else { best }).unwrap_or_default()
}

/// Colour number, linetype and whether the layer's lines are thick.
fn layer_look(layer: Layer) -> (i32, &'static str, bool) {
    match layer {
        Layer::Visible => (7, "CONTINUOUS", true),
        Layer::Hidden => (8, "HIDDEN", false),
        Layer::Center => (1, "CENTER", false),
        Layer::Phantom => (6, "PHANTOM", false),
        Layer::Cut => (1, "PHANTOM", true),
        Layer::Hatch => (8, "CONTINUOUS", false),
        Layer::Dim => (3, "CONTINUOUS", false),
        Layer::Text => (7, "CONTINUOUS", false),
        Layer::Border => (7, "CONTINUOUS", true),
        Layer::Title => (7, "CONTINUOUS", false),
        Layer::Shade => (9, "CONTINUOUS", false),
        Layer::Markup => (1, "CONTINUOUS", false),
    }
}

/// The three drafting symbols that DXF text has codes for.
fn coded(text: &str) -> String {
    text.replace('⌀', "%%c").replace('°', "%%d").replace('±', "%%p")
}

/// True when a DXF text entity shows this text the same in any CAD program: ASCII plus the three DXF codes.
fn plain(text: &str) -> bool {
    text.chars().all(|ch| ch < '\u{7f}' || "⌀°±".contains(ch))
}

/// The sheet as a DXF file.
pub fn to_dxf(scene: &Scene, style: &DimensionStyle) -> String {
    let mut handles = Handles::new(FIRST_HANDLE);
    let marked = scene.prims.iter().any(|p| p.layer == Layer::Markup);
    let mut layers = Tags::default();
    let mut layer_count = TEMPLATE_LAYERS;
    for layer in Layer::ALL.into_iter().filter(|&l| l != Layer::Markup || marked) {
        let (color, linetype, thick) = layer_look(layer);
        layers.table_entry("LAYER", &handles.next(), "1", "AcDbLayerTableRecord", layer.name());
        layers.int(70, 0).int(62, color).text(6, linetype);
        layers.int(370, weight(if thick { style.thick } else { style.thin })).text(390, "13").text(347, "21");
        layer_count += 1;
    }
    let text_style = handles.next();
    let mut styles = Tags::default();
    styles.table_entry("STYLE", &text_style, "5", "AcDbTextStyleTableRecord", DIMENSION);
    styles.int(70, 0).real(40, 0.0).real(41, 1.0).real(50, 0.0).int(71, 0).real(42, 2.5).text(3, "arial.ttf").text(4, "");
    let mut dimstyles = Tags::default();
    dimension::style_entry(&mut dimstyles, &handles.next(), &text_style, style);

    let mut entities = Tags::default();
    let mut blocks = dimension::Blocks::default();
    let mut as_dimension = HashSet::new();
    for dim in scene.dimensions.iter().filter(|dim| dimension::shows_as_drawn(dim, style)) {
        dimension::write(dim, style, &mut handles, &mut blocks, &mut entities);
        as_dimension.insert(dim.id.as_str());
    }

    // Text with drafting symbols (depth, counterbore, geometric tolerance marks, circled letters) depends on the
    // reader's font as a DXF text entity. Such items are written as the sheet draws them: outlines, no text entity.
    let drawn: HashSet<&str> = scene.texts.iter().filter(|rec| !plain(&rec.text)).filter_map(|rec| rec.item.as_deref()).filter(|item| !item.is_empty()).collect();
    let is_in = |set: &HashSet<&str>, item: &Option<String>| item.as_deref().is_some_and(|item| set.contains(item));
    for prim in &scene.prims {
        if !(is_in(&as_dimension, &prim.item) || prim.layer == Layer::Shade || (prim.lettering && !is_in(&drawn, &prim.item))) {
            write_prim(prim, &mut handles, &mut entities);
        }
    }
    for rec in &scene.texts {
        if is_in(&as_dimension, &rec.item) || is_in(&drawn, &rec.item) || rec.text.trim().is_empty() {
            continue;
        }
        entities.entity("TEXT", &handles.next(), MODEL_SPACE, rec.layer.name()).text(100, "AcDbText");
        entities.point(10, [rec.x, rec.y]).real(40, rec.height).text(1, coded(&rec.text).replace(['\n', '\r'], "").trim_end_matches('^'));
        if rec.rotation != 0.0 {
            entities.real(50, rec.rotation);
        }
        entities.text(7, DIMENSION).point(11, [rec.x, rec.y]).text(100, "AcDbText");
    }

    let appid = handles.next();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    // Days since noon of 1 January 4713 BC, as DXF counts time.
    let today = format!("{:.9}", now.as_secs_f64() / 86400.0 + 2_440_587.5);
    let id = |salt: u8| unique_id((salt, now.as_nanos(), &entities.text));
    let filled = [
        ("LOCAL_TIME", today.clone()),
        ("UTC_TIME", today),
        ("HANDSEED", handles.next()),
        ("FINGERPRINT", id(1)),
        ("VERSION", id(2)),
        ("LAYER_COUNT", layer_count.to_string()),
        ("LAYERS", layers.text),
        ("STYLE_COUNT", (TEMPLATE_STYLES + 1).to_string()),
        ("STYLES", styles.text),
        ("APPID_HANDLE", appid),
        ("DIMSTYLE_COUNT", (TEMPLATE_DIMSTYLES + 1).to_string()),
        ("DIMSTYLES", dimstyles.text),
        ("BLOCK_RECORD_COUNT", (TEMPLATE_BLOCKS + as_dimension.len()).to_string()),
        ("BLOCK_RECORDS", blocks.records.text),
        ("BLOCKS", blocks.contents.text),
        ("ENTITIES", entities.text),
    ];
    let mut out = String::with_capacity(TEMPLATE.len() + filled.iter().map(|(_, text)| text.len()).sum::<usize>() * 6 / 5);
    for line in TEMPLATE.lines() {
        let marker = line.strip_prefix("{{").and_then(|rest| rest.strip_suffix("}}"));
        match marker.and_then(|name| filled.iter().find(|(known, _)| *known == name)) {
            None => out.push_str(line),
            Some((_, text)) if text.is_empty() => continue, // a list with nothing in it leaves no empty line behind
            Some((_, text)) => out.push_str(&text.strip_suffix('\n').unwrap_or(text).replace('\n', NEWLINE)),
        }
        out.push_str(NEWLINE);
    }
    out
}

/// A GUID in braces. It only has to differ from file to file.
fn unique_id(from: impl Hash) -> String {
    let half = |n: u8| {
        let mut hasher = DefaultHasher::new();
        (n, &from).hash(&mut hasher);
        hasher.finish()
    };
    let (a, b) = (half(0), half(1));
    // The fixed digits say "version 4, random".
    format!("{{{:08X}-{:04X}-4{:03X}-{:04X}-{:012X}}}", a >> 32, a >> 16 & 0xFFFF, a & 0xFFF, b >> 48 & 0x3FFF | 0x8000, b & 0xFFFF_FFFF_FFFF)
}

fn write_prim(prim: &Prim, handles: &mut Handles, out: &mut Tags) {
    let layer = prim.layer.name();
    let on_layer = layer_look(prim.layer).1;
    match &prim.shape {
        // The tag of a review mark: a ring, so its number shows.
        Shape::Fill(pts) if prim.layer == Layer::Markup => polyline(pts, true, layer, None, handles, out),
        Shape::Line(pts) if pts.len() >= 2 => {
            let linetype = match prim.linetype {
                Linetype::Solid => (on_layer != "CONTINUOUS").then_some("CONTINUOUS"),
                _ if on_layer != "CONTINUOUS" => None,
                Linetype::Hidden => Some("HIDDEN"),
                Linetype::Center => Some("CENTER"),
                Linetype::Phantom => Some("PHANTOM"),
            };
            if let [a, b] = pts[..] {
                out.entity("LINE", &handles.next(), MODEL_SPACE, layer).some_text(6, linetype);
                out.text(100, "AcDbLine").point(10, a).point(11, b);
            } else {
                let closed = pts.len() > 3 && pts.first() == pts.last();
                polyline(&pts[..pts.len() - usize::from(closed)], closed, layer, linetype, handles, out);
            }
        }
        Shape::Fill(pts) => match pts[..] {
            [] | [_] | [_, _] => {}
            [a, b, c] => {
                out.entity("SOLID", &handles.next(), MODEL_SPACE, layer).text(100, "AcDbTrace");
                out.point(10, a).point(11, b).point(12, c).point(13, c);
            }
            _ => hatch(&[pts], layer, handles, out),
        },
        Shape::Glyph(contours) if !contours.is_empty() => {
            // Inner contours cut the counters of letters out.
            let contours: Vec<&[Pt]> = contours.iter().map(Vec::as_slice).filter(|c| c.len() >= 3).collect();
            hatch(&contours, layer, handles, out);
        }
        _ => {}
    }
}

fn polyline(pts: &[Pt], closed: bool, layer: &str, linetype: Option<&str>, handles: &mut Handles, out: &mut Tags) {
    out.entity("LWPOLYLINE", &handles.next(), MODEL_SPACE, layer).some_text(6, linetype);
    out.text(100, "AcDbPolyline").int(90, pts.len() as i32).int(70, i32::from(closed));
    for &p in pts {
        out.point2(10, p);
    }
}

/// A solid filling with the given outlines.
fn hatch(contours: &[&[Pt]], layer: &str, handles: &mut Handles, out: &mut Tags) {
    out.entity("HATCH", &handles.next(), MODEL_SPACE, layer).text(100, "AcDbHatch");
    out.point(10, [0.0, 0.0]).real(210, 0.0).real(220, 0.0).real(230, 1.0);
    out.text(2, "SOLID").int(70, 1).int(71, 0).int(91, contours.len() as i32);
    for contour in contours {
        out.int(92, 3).int(72, 0).int(73, 1).int(93, contour.len() as i32);
        for &p in *contour {
            out.point2(10, p);
        }
        out.int(97, 0);
    }
    out.int(75, 0).int(76, 1).int(98, 0);
}

#[cfg(test)]
mod tests;
