//! One view: shading, section lining, hidden lines, visible lines, other models drawn over it.

use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_geom::project::{hatch_lines, hatch_styles};
use dimension_output::{Layer, Linetype, Prim, Scene};
use dimension_sheet::Value;
use dimension_sheet::style::Style;
use dimension_sheet::value::truthy;

use super::{fill, line};
use crate::clip::clip_circle;
use crate::layout::Layout;
use crate::view::{HalfPlane, ViewRT};

/// A cut face on the sheet: its outline, then the openings in it.
pub(super) type Face = Vec<Vec<Pt>>;

/// The faces of sections revolved in place, each with the view it is drawn on.
pub(super) fn revolved(layout: &Layout) -> Vec<(String, Face)> {
    let on = |rt: &&ViewRT| rt.rec.cut.as_ref().and_then(|c| c.get("revolved")).is_some_and(truthy);
    let faces = |rt: &ViewRT| {
        let parent = rt.rec.parent.clone().unwrap_or_default();
        rt.loops().iter().map(|face| (parent.clone(), face.iter().map(|run| run.iter().map(|p| rt.to_sheet(*p)).collect()).collect())).collect::<Vec<_>>()
    };
    layout.views.values().filter(on).flat_map(faces).collect()
}

/// What of a line is left beside the faces drawn over it: under a revolved section the hidden lines and centre marks of the
/// view are left out, so that its section lining can be read.
pub(super) fn clear_of(points: &[Pt], faces: &[&Face]) -> Vec<Vec<Pt>> {
    let covered = |p: Pt| faces.iter().any(|f| g::point_in_poly(p, &f[0]) && !f[1..].iter().any(|hole| g::point_in_poly(p, hole)));
    if faces.is_empty() {
        return vec![points.to_vec()];
    }
    let mut out: Vec<Vec<Pt>> = vec![];
    let mut open = false;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let way = g::sub(b, a);
        let mut at = vec![0.0, 1.0];
        for run in faces.iter().flat_map(|f| f.iter()) {
            for (k, &p) in run.iter().enumerate() {
                let edge = g::sub(run[(k + 1) % run.len()], p);
                let across = g::cross(way, edge);
                if across.abs() > 1e-12 {
                    let from = g::sub(p, a);
                    let (t, u) = (g::cross(from, edge) / across, g::cross(from, way) / across);
                    if t > 0.0 && t < 1.0 && (0.0..=1.0).contains(&u) {
                        at.push(t);
                    }
                }
            }
        }
        at.sort_by(f64::total_cmp);
        for t in at.windows(2).filter(|t| t[1] - t[0] > 1e-9) {
            if covered(g::lerp(a, b, (t[0] + t[1]) / 2.0)) {
                open = false;
                continue;
            }
            if !open {
                out.push(vec![g::lerp(a, b, t[0])]);
                open = true;
            }
            if let Some(last) = out.last_mut() {
                last.push(g::lerp(a, b, t[1]));
            }
        }
    }
    out
}

pub(super) fn draw_view(scene: &mut Scene, rt: &ViewRT, style: &Style, over: &[&Face]) {
    let id = Some(rt.id.as_str());
    if rt.rec.shaded {
        shade(scene, rt);
    }
    if !rt.loops().is_empty() {
        let lining = section_lining(rt, style).into_iter();
        scene.prims.extend(lining.map(|(p, q)| line(vec![rt.to_sheet(p), rt.to_sheet(q)], style.thin * 0.8, Layer::Hatch, id)));
    }
    let drawn = rt.lines();
    let hidden = |points: Vec<Pt>| Prim { linetype: Linetype::Hidden, ..line(points, style.thin, Layer::Hidden, id) };
    scene.prims.extend(drawn.hidden.iter().flat_map(|points| clear_of(points, over)).map(hidden));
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
        scene.prims.extend(overlay.lines.iter().map(|points| Prim { linetype, ..line(points.clone(), weight, layer, id) }));
    }
}

fn shade(scene: &mut Scene, rt: &ViewRT) {
    let half = rt.half_plane();
    for facet in rt.shades() {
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
