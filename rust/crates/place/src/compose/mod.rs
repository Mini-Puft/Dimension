//! From a layout to the display list of its sheet: views first, then what is placed on them, then border and title block.

mod frame;
mod views;

use std::borrow::Cow;

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::order;
use dimension_output::{Frag, Layer, LinearDimension, Linetype, Prim, Scene, Shape, TextRec};
use dimension_sheet::Result;
use dimension_sheet::drawing::{Drawing, Sheet};
use dimension_sheet::font::Lettering;
use dimension_sheet::placed::{Placed, Role, arrow_polygon};
use dimension_sheet::style::{Style, Terminator};
use dimension_sheet::textblock::{Align, BlockAnchor, BlockStyle, Fragment, PlacedText, RowKind, TextBlock, plain_lines};
use dimension_sheet::value::text;
use serde_json::{Value, json};

pub use frame::title_values;

use crate::layout::Layout;

/// Everything drawn on one sheet, in drawing order. `layout` is that of the same sheet.
pub fn compose(drawing: &Drawing, sheet: &Sheet, layout: &Layout) -> Result<Scene> {
    let (width, height) = sheet.spec.size_mm()?;
    let mut scene = Scene { width, height, sheet_id: sheet.id.clone(), ..Default::default() };
    let revolved = views::revolved(layout);
    for rt in layout.views.values() {
        let over: Vec<&views::Face> = revolved.iter().filter(|(view, _)| *view == rt.id).map(|(_, face)| face).collect();
        views::draw_view(&mut scene, rt, &drawing.style, &over);
    }
    let mut extensions = vec![];
    for placed in &layout.placed {
        let mut shown = shared_extensions(placed, &mut extensions);
        if ["centermark", "centerline"].contains(&placed.kind.as_str()) && revolved.iter().any(|(view, _)| Some(view) == placed.view.as_ref()) {
            let over: Vec<&views::Face> = revolved.iter().filter(|(view, _)| Some(view) == placed.view.as_ref()).map(|(_, face)| face).collect();
            let lines = shown.lines.iter().flat_map(|(points, role)| views::clear_of(points, &over).into_iter().map(|part| (part, *role))).collect();
            shown.to_mut().lines = lines;
        }
        draw_placed(&mut scene, &shown, &drawing.style);
    }
    frame::draw_frame(&mut scene, drawing, sheet, &layout.pen().lettering)?;
    scene.dimensions = layout.placed.iter().filter_map(linear_dimension).collect();
    Ok(scene)
}

/// A line of the given width, for the item it belongs to.
fn line(points: Vec<Pt>, width: f64, layer: Layer, item: Option<&str>) -> Prim {
    Prim { width, layer, item: item.map(Into::into), ..Prim::new(Shape::Line(points)) }
}

fn fill(points: Vec<Pt>, layer: Layer, item: &str) -> Prim {
    Prim { layer, item: Some(item.into()), ..Prim::new(Shape::Fill(points)) }
}

/// Adds a placed text: its letters as shapes, and the same as real text. `thin` is the width of the lines of a frame.
pub fn emit_text(scene: &mut Scene, placed: &PlacedText, layer: Layer, item: Option<&str>, thin: f64) {
    let shapes = placed.shapes();
    let lettering = |shape: Shape, width: f64| Prim { width, layer, item: item.map(Into::into), lettering: true, ..Prim::new(shape) };
    scene.prims.extend(shapes.fills.into_iter().map(|glyph| lettering(Shape::Glyph(glyph), 0.3)));
    scene.prims.extend(shapes.strokes.into_iter().map(|(points, width)| lettering(Shape::Line(points), width)));
    scene.prims.extend(shapes.lines.into_iter().map(|points| line(points, thin, layer, item)));
    let h = placed.block.h;
    let mut record = |content: &str, at: Pt| {
        let [x, y] = placed.at(at);
        // Two symbols of the program's own lettering are read as the letters they show.
        let text = content.replace('\u{e001}', "ST").replace('\u{e002}', "CF");
        scene.texts.push(TextRec { text, x, y, height: h, rotation: placed.rotation, layer, item: item.map(Into::into) });
    };
    for row in placed.block.rows.iter() {
        let base = row.mid - h / 2.0;
        match &row.kind {
            RowKind::Frame { cells, cell_widths, .. } => {
                let mut x = row.x;
                for (cell, width) in cells.iter().zip(cell_widths) {
                    record(cell, [x + width * 0.25, base]);
                    x += width;
                }
            }
            RowKind::Text { fragments } if fragments.is_empty() => {}
            RowKind::Text { fragments } => record(&fragments.iter().map(as_text).collect::<String>(), [row.plain_x, base]),
        }
    }
}

fn as_text(fragment: &Fragment) -> String {
    match fragment {
        Fragment::Text(s) => s.clone(),
        Fragment::Stack { upper, lower, .. } => format!(" {upper}/{lower}"),
        // Room left for a symbol. (The Python version writes its two sizes into the text; kept for the same files.)
        Fragment::Space { width, above } => format!(" {}/{}", text(&json!(width)), text(&json!(above))),
    }
}

/// How [`simple_text`] sets its text.
#[derive(Debug, Clone, Copy)]
pub struct TextLook<'a> {
    pub height: f64,
    pub anchor: BlockAnchor,
    pub align: Align,
    pub layer: Layer,
    pub rotation: f64,
    /// Width of the lines of a frame.
    pub thin: f64,
    pub item: Option<&'a str>,
}

impl TextLook<'_> {
    pub fn new(height: f64, anchor: BlockAnchor, layer: Layer) -> Self {
        TextLook { height, anchor, align: Align::Left, layer, rotation: 0.0, thin: 0.3, item: None }
    }
}

fn text_block(string: &str, height: f64, align: Align, lettering: &Lettering) -> TextBlock {
    TextBlock::new(&plain_lines(string), height, BlockStyle { align, boxed: false, line_gap: 0.55 }, lettering)
}

/// Adds plain text, lettered at a point.
pub fn simple_text(scene: &mut Scene, lettering: &Lettering, string: &str, at: Pt, look: TextLook<'_>) -> PlacedText {
    let placed = text_block(string, look.height, look.align, lettering).place(at, look.anchor, look.rotation);
    emit_text(scene, &placed, look.layer, look.item, look.thin);
    placed
}

/// Layer, line type, and whether the line is thick.
fn look_of(role: Role) -> (Layer, Linetype, bool) {
    match role {
        Role::Dim | Role::Ext | Role::Leader | Role::Frame | Role::Symbol => (Layer::Dim, Linetype::Solid, false),
        Role::Center => (Layer::Center, Linetype::Center, false),
        Role::CenterSolid => (Layer::Center, Linetype::Solid, false),
        Role::Phantom => (Layer::Phantom, Linetype::Phantom, false),
        Role::Thick => (Layer::Cut, Linetype::Solid, true),
        Role::Cut => (Layer::Cut, Linetype::Phantom, false),
        Role::HiddenThin => (Layer::Dim, Linetype::Hidden, false),
        Role::Chain => (Layer::Cut, Linetype::Center, true),
    }
}

/// Dimensions in a chain or a stack share extension lines. Drawn on top of each other they would look heavier than the
/// rest, so of each only what is not drawn yet is drawn.
fn shared_extensions<'a>(placed: &'a Placed, drawn: &mut Vec<(Pt, Pt)>) -> Cow<'a, Placed> {
    const SAME: f64 = 0.02;
    if !placed.lines.iter().any(|(line, role)| *role == Role::Ext && line.len() == 2) {
        return Cow::Borrowed(placed);
    }
    let mut own = placed.clone();
    own.lines.clear();
    for (line, role) in &placed.lines {
        let &[a, b] = &line[..] else {
            own.lines.push((line.clone(), *role));
            continue;
        };
        if *role != Role::Ext || g::dist(a, b) < 1e-6 {
            own.lines.push((line.clone(), *role));
            continue;
        }
        let u = g::unit(g::sub(b, a));
        let length = g::dist(a, b);
        let along = |p: Pt| g::dot(g::sub(p, a), u);
        let on = |p: Pt| g::cross(u, g::sub(p, a)).abs() < SAME;
        let mut covered: Vec<(f64, f64)> = drawn.iter().filter(|(p, q)| on(*p) && on(*q)).map(|(p, q)| (along(*p).min(along(*q)), along(*p).max(along(*q)))).collect();
        covered.sort_by(order);
        let mut from = 0.0f64;
        for (lo, hi) in covered.into_iter().chain([(length, length)]) {
            if lo.min(length) - from > SAME {
                own.lines.push((vec![g::add(a, g::mul(u, from)), g::add(a, g::mul(u, lo.min(length)))], Role::Ext));
            }
            from = from.max(hi);
        }
        drawn.push((a, b));
    }
    Cow::Owned(own)
}

fn draw_placed(scene: &mut Scene, placed: &Placed, style: &Style) {
    let item = Some(placed.id.as_str());
    for (points, role) in &placed.lines {
        let (layer, linetype, thick) = look_of(*role);
        scene.prims.push(Prim { linetype, ..line(points.clone(), if thick { style.thick } else { style.thin }, layer, item) });
    }
    // Strokes and dots end dimension lines only; a leader keeps its arrow.
    let ends = if matches!(placed.kind.as_str(), "linear" | "ordinate" | "angular") || style.terminator == Terminator::Open { style.terminator } else { Terminator::Filled };
    for &(tip, direction) in &placed.arrows {
        scene.prims.push(match ends {
            Terminator::Oblique => {
                // A short stroke at 45 degrees across the end of the dimension line.
                let d = g::unit(direction);
                let angle = d[1].atan2(d[0]) + 45f64.to_radians();
                let k = style.arrow_len * 0.6;
                let (dx, dy) = (k * angle.cos(), k * angle.sin());
                line(vec![[tip[0] - dx, tip[1] - dy], [tip[0] + dx, tip[1] + dy]], style.thick * 0.8, Layer::Dim, item)
            }
            Terminator::Dot => fill(g::arc_points(tip, style.arrow_w * 0.55, 0.0, 360.0, 30.0), Layer::Dim, &placed.id),
            Terminator::Open => {
                let [point, left, right] = arrow_polygon(tip, direction, style);
                line(vec![left, point, right], style.thin, Layer::Dim, item)
            }
            Terminator::Filled => fill(arrow_polygon(tip, direction, style).into(), Layer::Dim, &placed.id),
        });
    }
    scene.prims.extend(placed.fills.iter().map(|polygon| fill(polygon.clone(), Layer::Dim, &placed.id)));
    for text in &placed.texts {
        let layer = Layer::ALL.into_iter().find(|l| l.name() == text.layer).unwrap_or(Layer::Dim);
        emit_text(scene, text, layer, item, style.thin);
    }
}

/// What the DXF writer needs of a linear dimension with one line of text.
fn linear_dimension(placed: &Placed) -> Option<LinearDimension> {
    let dxf = placed.dxf.as_ref().filter(|_| placed.kind == "linear")?;
    let [text] = &placed.texts[..] else { return None };
    let [row] = &text.block.rows[..] else { return None };
    let RowKind::Text { fragments } = &row.kind else { return None };
    let point = |key: &str| -> Option<Pt> { Some([dxf[key].get(0)?.as_f64()?, dxf[key].get(1)?.as_f64()?]) };
    let frag = |f: &Fragment| match f {
        Fragment::Text(text) => Some(Frag::Text { text: text.clone() }),
        Fragment::Stack { upper, lower, scale } => Some(Frag::Stacked { upper: upper.clone(), lower: lower.clone(), scale: *scale }),
        Fragment::Space { .. } => None,
    };
    Some(LinearDimension {
        id: placed.id.clone(),
        p1: point("p1")?,
        p2: point("p2")?,
        line: point("line")?,
        angle: dxf["angle"].as_f64()?,
        value: placed.value,
        center: text.center(),
        frags: fragments.iter().filter_map(frag).collect(),
        boxed: text.block.boxed,
        arrows: placed.arrows.len(),
        thick: placed.lines.iter().any(|(_, role)| *role == Role::Thick),
        text_inside: placed.info.get("text_inside").and_then(Value::as_bool),
        text_shift: placed.info.get("text_shift").is_some_and(dimension_sheet::value::truthy),
    })
}
