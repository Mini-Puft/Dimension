//! The circle that just encloses a ring of features (fins, teeth, splines), or just fits inside it.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::{self, hypot, key_nd, round_nd};
use dimension_geom::project::{EntKind, Seen};
use indexmap::IndexMap;

use crate::view::{Ring, ViewRT};

/// Which of the two circles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingPart {
    Tip,
    Root,
}

/// Radius in view mm of the circle about `center` that encloses the part outline (tip) or fits inside its outer edge
/// (root). With a `limit`, only what lies inside that radius counts.
pub fn envelope_radius(rt: &ViewRT, center: Pt, part: RingPart, limit: Option<f64>) -> f64 {
    let (tip, root) = rt.kept_ring(center, limit, || {
        // A ring that stands on a larger body has no outline of its own in the part's shadow: the view knows it from the
        // lines it draws. It is looked for about the centre to four places first, as the Python version does.
        let drawn = |c: Pt, l: f64| rt.drawn_envelope(c, l);
        let about_rounded = limit.filter(|&l| l != 0.0).and_then(|l| drawn(center.map(|c| round_nd(c, 4)), l));
        about_rounded.or_else(|| limit.and_then(|l| drawn(center, l))).unwrap_or_else(|| shadow_ring(rt, center, limit))
    });
    match part {
        RingPart::Tip => tip,
        RingPart::Root => root,
    }
}

/// The reach that at least twelve directions share, looking from the largest down.
pub(crate) fn common_reach(ordered: &[f64]) -> f64 {
    let shared = |r: f64| ordered.iter().filter(|&&q| r - 0.15 <= q && q <= r + 1e-9).count() >= 12;
    ordered.iter().copied().find(|&r| shared(r)).unwrap_or(ordered[0])
}

/// Tip and root read from the part's shadow in the view.
fn shadow_ring(rt: &ViewRT, center: Pt, limit: Option<f64>) -> Ring {
    let from_center = |p: Pt| hypot(p[0] - center[0], p[1] - center[1]);
    let [x0, y0, x1, y1] = rt.geom.bbox();
    let far = [[x0, y0], [x0, y1], [x1, y0], [x1, y1]].into_iter().map(from_center).fold(f64::NEG_INFINITY, f64::max) + 1.0;
    let step = (far / 4000.0).max(0.01);
    // How far the part reaches in each direction, found with long steps and then with short ones.
    let mut reach: Vec<f64> = (0..720)
        .map(|k| {
            let a = (k as f64 * 0.5).to_radians();
            let (ux, uy) = (a.cos(), a.sin());
            let empty = |t: f64| t > 0.0 && !rt.geom.on_material([center[0] + ux * t, center[1] + uy * t]);
            let mut t = far;
            while empty(t) {
                t -= step * 8.0;
            }
            if t <= 0.0 {
                return 0.0;
            }
            t = far.min(t + step * 8.0);
            while empty(t) {
                t -= step;
            }
            t.max(0.0)
        })
        .collect();
    if let Some(limit) = limit {
        // Directions in which the outline runs on past the limit hold a foot or a lug: they are left out.
        reach.retain(|&r| r <= limit);
        if reach.is_empty() {
            reach.push(0.0);
        }
    }
    reach.sort_by(|a, b| b.total_cmp(a));
    // What is left may still hold the flanks of those feet. A ring of fins or teeth repeats all the way round, so its tip
    // is the largest reach that many directions share.
    let mut tip = if limit.is_some() { common_reach(&reach) } else { reach[0] };
    let mut root = reach[reach.len() - 1];
    // The mask above is a picture of the part, good to about a pixel. Take the exact sizes from the drawn lines: the
    // farthest point of any visible line for the tip, and an arc about this centre for the root where there is one.
    let exact = rt.geom.visible().iter().flatten().map(|&p| from_center(p)).filter(|&d| limit.is_none_or(|l| d <= l));
    let near_tip: Vec<f64> = exact.filter(|d| (d - tip).abs() < (0.01 * tip).max(0.5)).collect();
    if !near_tip.is_empty() {
        tip = if limit.is_none() { near_tip.iter().copied().fold(f64::NEG_INFINITY, f64::max) } else { most_shared(&near_tip) };
    }
    let entities = || rt.geom.entities().by_id.values();
    let arcs = entities().filter(|e| matches!(e.kind, EntKind::Arc | EntKind::Circle)).filter(|e| e.center.is_some_and(|c| from_center(c) < 0.02)).filter_map(|e| e.radius);
    let near = arcs.filter(|r| (r - root).abs() < (0.005 * root).max(0.3));
    if let Some(r) = num::min_by(near, |r| (r - root).abs()) {
        root = r;
    } else {
        // No arc there: the root is the flat bottom of a slot or the flat between teeth. Its true distance is the nearest
        // point of that straight line, not a pixel of the picture.
        let flats = entities().filter(|e| e.kind == EntKind::Line && e.visible == Seen::Visible).map(|e| g::point_seg_dist(center, e.p0, e.p1));
        let close = flats.filter(|d| (d - root).abs() < (0.01 * root).max(0.5));
        root = num::min_by(close, |d| (d - root).abs()).unwrap_or(root);
    }
    (tip, root)
}

/// With feet left out, the fin tips are the distance most of these points share; of equals the larger.
fn most_shared(distances: &[f64]) -> f64 {
    let mut counts: IndexMap<i64, (usize, f64)> = IndexMap::new();
    for &d in distances {
        counts.entry(key_nd(d, 2)).or_insert((0, round_nd(d, 2))).0 += 1;
    }
    num::max_by(counts.into_values(), |&count| count).map_or(0.0, |(_, d)| d)
}
