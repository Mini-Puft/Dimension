//! One view: shading, section lining, hidden lines, visible lines, other models drawn over it.

use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_geom::project::{hatch_lines, hatch_styles};
use dimension_output::{Layer, Linetype, Prim, Scene};
use dimension_sheet::Value;
use dimension_sheet::style::Style;

use super::{fill, line};
use crate::clip::clip_circle;
use crate::view::{HalfPlane, ViewRT};

pub(super) fn draw_view(scene: &mut Scene, rt: &ViewRT, style: &Style) {
    let id = Some(rt.id.as_str());
    if rt.rec.shaded {
        shade(scene, rt);
    }
    if !rt.loops().is_empty() {
        let lining = section_lining(rt, style).into_iter();
        scene.prims.extend(lining.map(|(p, q)| line(vec![rt.to_sheet(p), rt.to_sheet(q)], style.thin * 0.8, Layer::Hatch, id)));
    }
    let drawn = rt.lines();
    let hidden = |points: &Vec<Pt>| Prim { linetype: Linetype::Hidden, ..line(points.clone(), style.thin, Layer::Hidden, id) };
    scene.prims.extend(drawn.hidden.iter().map(hidden));
    let weight = rt.line_weight().unwrap_or(style.thick);
    scene.prims.extend(drawn.visible.iter().map(|points| line(points.clone(), weight, Layer::Visible, id)));
    scene.prims.extend(rt.break_lines().into_iter().map(|points| line(points, style.thin, Layer::Visible, id)));
    for overlay in rt.overlay_lines() {
        let (layer, linetype) = match overlay.line.as_str() {
            "phantom" => (Layer::Phantom, Linetype::Phantom),
            "hidden" => (Layer::Hidden, Linetype::Hidden),
            "center" => (Layer::Center, Linetype::Center),
            "solid" => (Layer::Visible, Linetype::Solid),
            _ => (Layer::Visible, Linetype::Phantom),
        };
        let usual = if linetype == Linetype::Solid { style.thick } else { style.thin };
        let weight = overlay.weight.filter(|&w| w != 0.0).unwrap_or(usual);
        scene.prims.extend(overlay.lines.into_iter().map(|points| Prim { linetype, ..line(points, weight, layer, id) }));
    }
}

fn shade(scene: &mut Scene, rt: &ViewRT) {
    let half = rt.half_plane();
    for facet in rt.whole().triangles() {
        let mut add = |corners: [Pt; 3]| scene.prims.push(Prim { gray: facet.tone, ..fill(corners.map(|p| rt.to_sheet(p)).into(), Layer::Shade, &rt.id) });
        // A half view shades only the half it shows.
        let inside = |p: &Pt| half.is_none_or(|h| p[h.axis] * h.sign >= h.limit - 1e-9);
        if facet.points.iter().all(inside) {
            add(facet.points);
        } else if let Some(half) = half
            && facet.points.iter().any(inside)
        {
            let kept = clip_triangle(facet.points, half);
            for k in 1..kept.len().saturating_sub(1) {
                add([kept[0], kept[k], kept[k + 1]]);
            }
        }
    }
}

/// The part of a triangle on the kept side of the dividing line of a half view.
fn clip_triangle(corners: [Pt; 3], half: HalfPlane) -> Vec<Pt> {
    let over = |p: Pt| p[half.axis] * half.sign - half.limit;
    let mut out = Vec::new();
    for i in 0..3 {
        let (p, q) = (corners[i], corners[(i + 1) % 3]);
        let (dp, dq) = (over(p), over(q));
        if dp >= 0.0 {
            out.push(p);
        }
        if (dp >= 0.0) != (dq >= 0.0) {
            out.push(g::lerp(p, q, dp / (dp - dq)));
        }
    }
    out
}

/// The lining of the cut faces, in view mm.
fn section_lining(rt: &ViewRT, style: &Style) -> Vec<(Pt, Pt)> {
    let whole = rt.whole();
    let spacing = style.hatch_spacing / rt.scale;
    let bare = unhatched(rt);
    let mut out = Vec::new();
    // The parts of an assembly are lined in different directions and spacings so they can be told apart.
    for (face, look) in rt.loops().iter().zip(hatch_styles(rt.loops(), rt.loop_parts())) {
        for (a, b) in hatch_lines(std::slice::from_ref(face), spacing * look.factor, look.angle) {
            if !whole.breaks.is_empty() && whole.in_gap(g::lerp(a, b, 0.5)) {
                continue; // nothing is drawn in the gap of a broken view
            }
            let mut pieces = vec![(a, b)];
            // Ribs, spokes and the like cut along their length are left without section lining (ASME Y14.3, 4.2).
            for &keep_clear in &bare {
                pieces = pieces.into_iter().flat_map(|(p, q)| g::clip_segment_outside_box(p, q, keep_clear)).collect();
            }
            if let Some((center, radius)) = rt.clip {
                // A detail of a section: the lining ends at the detail circle, like the outline.
                let runs: Vec<Vec<Pt>> = pieces.iter().map(|&(p, q)| vec![p, q]).collect();
                pieces = clip_circle(&runs, center, radius).iter().map(|run| (run[0], run[run.len() - 1])).collect();
            }
            out.extend(pieces);
        }
    }
    out
}

/// Boxes in view mm that are left without lining.
fn unhatched(rt: &ViewRT) -> Vec<Box2> {
    let corner = |v: &Value| -> Option<Box2> {
        let at = |n: usize| v.get(n)?.as_f64();
        let (a, b, c, d) = (at(0)?, at(1)?, at(2)?, at(3)?);
        Some([a.min(c), b.min(d), a.max(c), b.max(d)])
    };
    rt.base.unhatched.as_ref().and_then(Value::as_array).into_iter().flatten().filter_map(corner).collect()
}
