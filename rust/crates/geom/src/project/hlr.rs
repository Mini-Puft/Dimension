//! Visible and hidden lines of a body seen by a camera, by the exact method or from a mesh, tidied for drawing.

use std::collections::hash_map::Entry;

use dimension_shape::Lines;
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};

use super::{Camera, cell_size};
use crate::body::Body;
use crate::error::{Error, Result};
use crate::geom2d::{self as g, Pt, SegGrid};
use crate::num::{key_nd, round0};
use crate::vec::Vec3;

pub type Polyline = Vec<Pt>;

/// The lines of a view in the camera's plane, measured from the model's origin.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ViewLines {
    pub visible: Vec<Polyline>,
    pub hidden: Vec<Polyline>,
}

/// The exact lines of a view. None when they are not found within this many seconds.
pub(super) fn lines_in_time(body: &Body, camera: &Camera, deflection: f64, tangent_edges: bool, limit: f64) -> Result<Option<ViewLines>> {
    let limit = std::time::Duration::try_from_secs_f64(limit.max(0.0)).ok();
    let raw = body.shape.hidden_lines_within(camera.eye, camera.right, deflection, tangent_edges, limit)?;
    Ok(raw.map(tidied))
}

/// Smooth edges go with the visible lines, and what would be drawn twice is drawn once.
fn tidied(raw: Lines<Polyline>) -> ViewLines {
    let visible: Vec<Polyline> = raw.visible.into_iter().chain(raw.smooth).collect();
    let hidden = drop_covered(unique(raw.hidden), &visible);
    ViewLines { visible: unique(visible), hidden }
}

/// Lines from a fine mesh: seconds instead of minutes for assemblies and very detailed parts.
pub fn fast_lines(body: &Body, camera: &Camera, tangent_edges: bool) -> Result<ViewLines> {
    ensure_mesh(body)?;
    let raw = body.shape.hidden_lines_fast(camera.eye, camera.right, tangent_edges)?;
    let visible = chain(raw.visible.into_iter().chain(raw.smooth));
    let hidden = drop_covered(chain(raw.hidden), &visible);
    Ok(ViewLines { visible, hidden })
}

pub fn mesh_deflection(body: &Body) -> f64 {
    (body.size() * 2e-4).clamp(0.02, 0.2)
}

/// Meshes the body once.
pub fn ensure_mesh(body: &Body) -> Result<()> {
    body.meshed.get_or_init(|| body.shape.mesh(mesh_deflection(body), 0.2)).clone().map_err(Error::from)
}

/// The triangles of the body's mesh, wound so that their normals point out of the part. None when it cannot be meshed.
pub fn tessellate(body: &Body) -> &[[Vec3; 3]] {
    body.triangles.get_or_init(|| ensure_mesh(body).ok().and_then(|()| body.shape.triangles().ok()).unwrap_or_default())
}

type Node = (i64, i64);

fn node(p: Pt) -> Node {
    (round0(p[0] * 2000.0) as i64, round0(p[1] * 2000.0) as i64)
}

/// Join short pieces end to end into polylines, breaking at corners and branches.
pub(crate) fn chain(segments: impl IntoIterator<Item = [Pt; 2]>) -> Vec<Polyline> {
    let mut seen: FxHashSet<(Node, Node)> = FxHashSet::default();
    let segs: Vec<[Pt; 2]> = segments
        .into_iter()
        .filter(|&[p, q]| {
            let (a, b) = (node(p), node(q));
            a != b && seen.insert((a.min(b), a.max(b)))
        })
        .collect();
    let mut at: FxHashMap<Node, Vec<usize>> = FxHashMap::default();
    for (i, &[p, q]) in segs.iter().enumerate() {
        at.entry(node(p)).or_default().push(i);
        at.entry(node(q)).or_default().push(i);
    }
    let mut used = vec![false; segs.len()];
    let extend = |poly: &mut Polyline, used: &mut [bool]| {
        loop {
            let (a, b) = (poly[poly.len() - 2], poly[poly.len() - 1]);
            let Some(&[first, second]) = at.get(&node(b)).map(Vec::as_slice) else { return };
            let next = if used[second] { first } else { second };
            if used[next] {
                return;
            }
            let [p, q] = segs[next];
            let far = if node(p) == node(b) { q } else { p };
            let (d0, d1) = (g::sub(b, a), g::sub(far, b));
            let (n0, n1) = (g::length(d0), g::length(d1));
            if n0 > 0.0 && n1 > 0.0 && g::dot(d0, d1) / (n0 * n1) < 0.7 {
                return; // a real corner: start a new line so dashes restart there
            }
            used[next] = true;
            poly.push(far);
        }
    };
    let mut out = Vec::new();
    for i in 0..segs.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut poly = segs[i].to_vec();
        extend(&mut poly, &mut used);
        poly.reverse();
        extend(&mut poly, &mut used);
        out.push(poly);
    }
    out
}

/// Lines with the same ends, middle and number of points are drawn once.
fn unique(polylines: Vec<Polyline>) -> Vec<Polyline> {
    let mut seen: FxHashMap<(Node, Node, Node, usize), ()> = FxHashMap::default();
    let r = |p: Pt| (key_nd(p[0], 3), key_nd(p[1], 3));
    polylines
        .into_iter()
        .filter(|poly| {
            let (a, b) = (r(poly[0]), r(poly[poly.len() - 1]));
            match seen.entry((a.min(b), a.max(b), r(poly[poly.len() / 2]), poly.len())) {
                Entry::Occupied(_) => false,
                Entry::Vacant(slot) => {
                    slot.insert(());
                    true
                }
            }
        })
        .collect()
}

/// A hidden line lying exactly under a visible line is not drawn.
fn drop_covered(hidden: Vec<Polyline>, visible: &[Polyline]) -> Vec<Polyline> {
    if visible.is_empty() || hidden.is_empty() {
        return hidden;
    }
    let mut grid: SegGrid = SegGrid::new(cell_size(g::box_of(visible.iter().flatten()), visible.iter().map(Vec::len).sum()));
    for poly in visible {
        grid.add_polyline(poly, ());
    }
    let covered = |poly: &Polyline| {
        let n = poly.len();
        let picks = if n > 2 {
            [poly[0], poly[n - 1], poly[n / 2], poly[n / 4], poly[3 * n / 4]]
        } else {
            let at = |t| g::lerp(poly[0], poly[1], t);
            [poly[0], at(0.5), poly[1], at(0.25), at(0.75)]
        };
        picks.iter().all(|&p| grid.point_near(p, 0.01))
    };
    hidden.into_iter().filter(|poly| !covered(poly)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_join_until_a_corner() {
        let line = chain([[[0.0, 0.0], [1.0, 0.0]], [[2.0, 0.1], [1.0, 0.0]], [[2.0, 0.1], [2.0, 5.0]], [[1.0, 0.0], [0.0, 0.0]]]);
        assert_eq!(line, vec![vec![[2.0, 0.1], [1.0, 0.0], [0.0, 0.0]], vec![[2.0, 5.0], [2.0, 0.1]]]);
    }

    #[test]
    fn a_hidden_line_under_a_visible_one_goes() {
        let visible = vec![vec![[0.0, 0.0], [10.0, 0.0]]];
        let hidden = vec![vec![[2.0, 0.0], [5.0, 0.0]], vec![[2.0, 1.0], [5.0, 1.0]], vec![[8.0, 0.0], [12.0, 0.0]]];
        assert_eq!(drop_covered(hidden.clone(), &visible), hidden[1..]);
    }

    #[test]
    fn the_same_line_backwards_is_the_same_line() {
        let (a, b) = (vec![[0.0, 0.0], [1.0, 1.0], [2.0, 0.0]], vec![[2.0, 0.0], [1.0, 1.0], [0.0, 0.0]]);
        assert_eq!(unique(vec![a.clone(), b]), vec![a]);
    }
}
