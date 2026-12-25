//! The sheet itself: border, zones, title block and revision table.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_output::{Layer, Linetype, Prim, Scene, Shape, TextRec, picture};
use dimension_sheet::drawing::{Drawing, Sheet, format_scale};
use dimension_sheet::font::Lettering;
use dimension_sheet::sheets::{border_rect, margin_mm, zone_divisions, zone_labels};
use dimension_sheet::style::Units;
use dimension_sheet::textblock::{Align, BlockAnchor, plain_lines};
use dimension_sheet::titleblock::{BlockPlacement, FieldDef, Placement, place_block};
use dimension_sheet::value::{float, text};
use dimension_sheet::{Map, Result};

use super::{TextLook, line, simple_text, text_block};
use crate::item::said;

/// What a title block of inch drawings says of its tolerances when the drawing has nothing of its own.
const INCH_TOLERANCES: &str = "UNLESS OTHERWISE SPECIFIED\nDIMENSIONS ARE IN INCHES\nTOLERANCES:\n.XX ±.01   .XXX ±.005\nANGLES ±0.5°\nBREAK SHARP EDGES .010 MAX";

pub(super) fn draw_frame(scene: &mut Scene, drawing: &Drawing, sheet: &Sheet, lettering: &Lettering) -> Result<()> {
    let template = &drawing.template;
    let (width, height) = (scene.width, scene.height);
    let margin = margin_mm(width, height);
    let [x0, y0, x1, y1] = border_rect(width, height, margin);
    scene.prims.push(line(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]], template.border_weight_mm, Layer::Border, None));
    scene.prims.extend(zone_divisions(width, height, margin).into_iter().map(|(a, b)| line(vec![a, b], 0.3, Layer::Border, None)));
    let zone = TextLook::new((margin * 0.35).min(3.0), BlockAnchor::Center, Layer::Border);
    for label in zone_labels(width, height, margin) {
        simple_text(scene, lettering, &label.text, [label.x, label.y], zone);
    }
    let block = place_block(width, height, template);
    let weight = template.line_weight_mm;
    let outline = rectangle(block.x, block.y, block.width, block.height);
    scene.prims.push(line(outline, template.border_weight_mm, Layer::Title, Some("title_block")));
    let values = title_values(drawing, sheet);
    for field in &template.fields {
        let value = said(&values, &field.id).unwrap_or_default();
        draw_field(scene, field, &value, &block, weight, said(&drawing.title, "logo").as_deref(), lettering);
    }
    if !template.projection_symbol.is_empty() {
        let part = |key: &str, usual: f64| template.projection_symbol.get(key).map_or(Ok(usual), float);
        let [x, y, w, h] = block.rect(part("x", 2.0)?, part("y", 2.0)?, part("width", 26.0)?, part("height", 12.0)?);
        for outline in projection_mark(drawing.projection != "first_angle", x, y, w, h) {
            scene.prims.push(line(outline, weight, Layer::Title, None));
        }
        let axis = vec![[x + 0.5, y + h / 2.0], [x + w - 0.5, y + h / 2.0]];
        scene.prims.push(Prim { linetype: Linetype::Center, ..line(axis, weight * 0.7, Layer::Title, None) });
    }
    let right = if template.placement == Placement::TopRight { x0 + 124.0 } else { x1 };
    revision_table(scene, drawing, [right, y1], weight, lettering);
    Ok(())
}

/// One box of the title block, with its label and what the drawing says there.
fn draw_field(scene: &mut Scene, field: &FieldDef, value: &str, block: &BlockPlacement, weight: f64, logo: Option<&str>, lettering: &Lettering) {
    let k = block.scale;
    let [x, y, w, h] = block.rect(field.x, field.y, field.w, field.h);
    scene.prims.push(line(rectangle(x, y, w, h), weight, Layer::Title, None));
    let label_h = 1.5 * k;
    if !field.label.is_empty() {
        simple_text(scene, lettering, &field.label, [x + 0.9 * k, y + h - 0.9 * k], TextLook::new(label_h, BlockAnchor::TopLeft, Layer::Title));
    }
    if value.is_empty() || field.id == "projection" {
        return;
    }
    let top_room = if field.label.is_empty() { 0.6 * k } else { label_h + 1.6 * k };
    let (room_w, room_h) = (w - 2.4 * k, h - top_room - 0.8 * k);
    if let Some((logo, picture)) = logo.filter(|_| field.id == "company").and_then(|logo| Some((logo, picture::load(logo)?))) {
        // The logo takes the place of the company name, as large as fits its box.
        let (pw, ph) = (f64::from(picture.width()), f64::from(picture.height()));
        let fit = (room_w / pw).min(room_h / ph);
        let (w0, h0) = (pw * fit, ph * fit);
        let (px, py) = (x + (w - w0) / 2.0, y + 0.8 * k + (room_h - h0) / 2.0);
        let corners = [[px, py], [px + w0, py], [px + w0, py + h0], [px, py + h0]];
        scene.prims.push(Prim { layer: Layer::Title, item: Some("title:logo".into()), image: logo.into(), ..Prim::new(Shape::Image(corners)) });
        // The name stays findable as text.
        let height = (field.font_size_mm * k).min(h0);
        scene.texts.push(TextRec { text: value.into(), x: px, y: py, height, rotation: 0.0, layer: Layer::Title, item: Some("title:company".into()) });
        return;
    }
    let size = field.font_size_mm * k;
    let left = field.align == "left";
    let align = if left { Align::Left } else { Align::Center };
    let probe = text_block(value, size, Align::from_word(&field.align), lettering);
    // Several lines shrink until they sit inside the box with air above and below, never on its lines.
    let air = if plain_lines(value).len() > 1 { 0.86 } else { 1.0 };
    // A name in the middle of its box keeps clear of both sides.
    let room_w = if left { room_w } else { room_w - 2.6 * k };
    let fit = (room_w / probe.width.max(1e-6)).min(1.0).min(room_h * air / probe.height.max(1e-6));
    let mid = y + 0.8 * k + room_h / 2.0;
    let (at, anchor) = if left { ([x + 1.2 * k, mid], BlockAnchor::Left) } else { ([x + w / 2.0, mid], BlockAnchor::Center) };
    let item = format!("title:{}", field.id);
    simple_text(scene, lettering, value, at, TextLook { align, thin: weight, item: Some(&item), ..TextLook::new(size * fit, anchor, Layer::Title) });
}

/// Title block values with the automatic ones filled in.
pub fn title_values(drawing: &Drawing, sheet: &Sheet) -> Map {
    const AUTOMATIC: [&str; 6] = ["sheet", "size", "units", "scale", "rev", "note"];
    let mut values = drawing.template.defaults.clone();
    for (key, value) in drawing.title.iter().filter(|(_, v)| !v.is_null()) {
        if value == "" && AUTOMATIC.contains(&key.as_str()) {
            values.shift_remove(key); // emptied by the person: back to the automatic one
        } else {
            values.insert(key.clone(), value.clone());
        }
    }
    let inch = drawing.style.units == Units::Inch;
    let mut otherwise = |key: &str, value: String| {
        values.entry(key).or_insert(value.into());
    };
    let number = drawing.sheets.iter().position(|s| s.id == sheet.id).map_or(1, |n| n + 1);
    otherwise("sheet", format!("{number} OF {}", drawing.sheets.len()));
    otherwise("size", if sheet.spec.standard == "CUSTOM" { "-".into() } else { sheet.spec.size.clone() });
    otherwise("units", if inch { "INCH" } else { "MM" }.into());
    let main = sheet.views.iter().find(|v| matches!(v.kind.as_str(), "standard" | "section")).or(sheet.views.first());
    if let Some(main) = main {
        otherwise("scale", format_scale(main.scale));
    }
    if let Some(last) = drawing.revisions.last() {
        otherwise("rev", last.get("rev").map(text).unwrap_or_default());
    }
    otherwise("note", "DO NOT SCALE DRAWING".into());
    if inch && !drawing.title.contains_key("tolerances") {
        values.insert("tolerances".into(), INCH_TOLERANCES.into());
    }
    values
}

fn revision_table(scene: &mut Scene, drawing: &Drawing, [x1, y1]: Pt, weight: f64, lettering: &Lettering) {
    const COLUMNS: [(&str, f64, &str); 4] = [("REV", 12.0, "rev"), ("DESCRIPTION", 70.0, "description"), ("DATE", 24.0, "date"), ("BY", 18.0, "by")];
    const ROW: f64 = 6.0;
    if drawing.revisions.is_empty() {
        return;
    }
    let total: f64 = COLUMNS.iter().map(|c| c.1).sum();
    let x0 = x1 - total;
    for (n, row) in std::iter::once(None).chain(drawing.revisions.iter().map(Some)).enumerate() {
        let top = y1 - n as f64 * ROW;
        scene.prims.push(line(rectangle(x0, top - ROW, total, ROW), weight, Layer::Title, None));
        let mut x = x0;
        for (name, width, key) in COLUMNS {
            if x > x0 {
                scene.prims.push(line(vec![[x, top], [x, top - ROW]], weight, Layer::Title, None));
            }
            let value = row.map_or(Some(name.to_string()), |row| said(row, key));
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                let usual = if row.is_none() { 2.0 } else { 2.5 };
                let probe = text_block(&value, usual, Align::Left, lettering);
                let h = usual * ((width - 2.0) / probe.width.max(1e-6)).min(1.0);
                simple_text(scene, lettering, &value, [x + width / 2.0, top - ROW / 2.0], TextLook::new(h, BlockAnchor::Center, Layer::Title));
            }
            x += width;
        }
    }
}

fn rectangle(x: f64, y: f64, w: f64, h: f64) -> Vec<Pt> {
    vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]]
}

/// Truncated cone and its end view. Third angle puts the circles on the left.
fn projection_mark(third: bool, x: f64, y: f64, w: f64, h: f64) -> [Vec<Pt>; 3] {
    let cy = y + h / 2.0;
    let (big, small) = (h * 0.42, h * 0.24);
    let (length, gap) = (h * 0.9, h * 0.35);
    let total = 2.0 * big + gap + length;
    let left = x + (w - total) / 2.0;
    let (cx, cone) = if third { (left + big, left + 2.0 * big + gap) } else { (left + length + gap + big, left) };
    let outline = vec![[cone, cy - small], [cone, cy + small], [cone + length, cy + big], [cone + length, cy - big], [cone, cy - small]];
    [outline, g::arc_points([cx, cy], big, 0.0, 360.0, 6.0), g::arc_points([cx, cy], small, 0.0, 360.0, 8.0)]
}
