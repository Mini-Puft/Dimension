//! A scene as SVG: millimetre units, one group per run of a layer.

use std::collections::HashSet;
use std::fmt::Write;

use base64::Engine;

use crate::numbers::trimmed as f;
use crate::scene::{Layer, Pt, Scene, Shape};
use crate::{NEWLINE, picture};

/// The sheet as an SVG document.
pub fn to_svg(scene: &Scene) -> String {
    let h = scene.height;
    let (w_text, h_text) = (f(scene.width), f(h));
    let mut out = vec![
        r#"<?xml version="1.0" encoding="UTF-8"?>"#.to_owned(),
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w_text}mm" height="{h_text}mm" viewBox="0 0 {w_text} {h_text}">"#),
        format!(r#"<rect width="{w_text}" height="{h_text}" fill="white"/>"#),
    ];
    // SVG's y axis points down.
    let points = |pts: &[Pt], between: &str, each: &str| {
        let mut text = String::with_capacity(pts.len() * 16);
        for (n, p) in pts.iter().enumerate() {
            let _ = write!(text, "{}{}{between}{}", if n > 0 { each } else { "" }, f(p[0]), f(h - p[1]));
        }
        text
    };
    let mut layer: Option<Layer> = None;
    let mut named = HashSet::new();
    for prim in &scene.prims {
        if layer != Some(prim.layer) {
            if layer.is_some() {
                out.push("</g>".to_owned());
            }
            layer = Some(prim.layer);
            // An id may be used once; later runs of the layer carry its name as a class.
            let attribute = if named.insert(prim.layer) { "id" } else { "class" };
            out.push(format!(r#"<g {attribute}="{}">"#, prim.layer.name()));
        }
        let [r, g, b] = prim.rgb();
        let color = format!("rgb({r},{g},{b})");
        match &prim.shape {
            Shape::Line(pts) if pts.len() < 2 => {}
            Shape::Line(pts) => {
                let dash = prim.linetype.dashes().map_or(String::new(), |pattern| {
                    format!(r#" stroke-dasharray="{}""#, pattern.iter().map(|&v| f(v)).collect::<Vec<_>>().join(" "))
                });
                out.push(format!(
                    r#"<polyline points="{}" fill="none" stroke="{color}" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round"{dash}/>"#,
                    points(pts, ",", " "),
                    f(prim.width)
                ));
            }
            Shape::Fill(pts) => {
                // The stroke hides hairlines between shading triangles.
                let seam = if prim.layer == Layer::Shade { format!(r#" stroke="{color}" stroke-width="0.2" stroke-linejoin="round""#) } else { String::new() };
                out.push(format!(r#"<polygon points="{}" fill="{color}"{seam}/>"#, points(pts, ",", " ")));
            }
            Shape::Image([low, _, high, _]) => {
                if let Some(picture) = picture::load(&prim.image) {
                    out.push(format!(
                        r#"<image x="{}" y="{}" width="{}" height="{}" preserveAspectRatio="none" href="data:image/png;base64,{}"/>"#,
                        f(low[0]),
                        f(h - high[1]),
                        f(high[0] - low[0]),
                        f(high[1] - low[1]),
                        base64::engine::general_purpose::STANDARD.encode(picture.to_png())
                    ));
                }
            }
            Shape::Glyph(contours) => {
                let d: Vec<String> = contours.iter().map(|c| format!("M{} Z", points(c, " ", " L"))).collect();
                out.push(format!(r#"<path d="{}" fill="{color}" fill-rule="nonzero"/>"#, d.join(" ")));
            }
        }
    }
    if layer.is_some() {
        out.push("</g>".to_owned());
    }
    out.push("</svg>".to_owned());
    out.join(NEWLINE)
}
