//! What the examples share: the views, and a copy of what `dimension-geom` does with raw lines before it draws them.
#![allow(dead_code)]

use std::collections::{HashMap, HashSet};

use dimension_geom::geom2d::{self as g, Pt, SegGrid};
use dimension_geom::num::{key_nd, round0};
use dimension_geom::project::{Camera, make_camera, standard_camera};

pub type Polyline = Vec<Pt>;

pub fn cameras() -> Vec<(&'static str, Camera)> {
    let mut out: Vec<_> = ["front", "back", "top", "bottom", "right", "left", "iso"].into_iter().map(|n| (n, standard_camera(n, "-Y", "+Z").unwrap())).collect();
    out.push(("odd1", make_camera([0.31, -0.77, 0.52], [0.0, 0.0, 1.0])));
    out.push(("odd2", make_camera([-0.61, 0.27, -0.35], [0.0, 0.0, 1.0])));
    out
}

pub fn cell_size(bx: g::Box2, count: usize) -> f64 {
    let span = (bx[2] - bx[0]).max(bx[3] - bx[1]).max(1e-6);
    (span / 400.0).max((span / 60.0).max(1.0).min(span / 60f64.max((count as f64).sqrt() / 2.0)))
}

pub fn unique(polylines: Vec<Polyline>) -> Vec<Polyline> {
    let mut seen = HashSet::new();
    let r = |p: Pt| (key_nd(p[0], 3), key_nd(p[1], 3));
    polylines
        .into_iter()
        .filter(|poly| {
            let (a, b) = (r(poly[0]), r(poly[poly.len() - 1]));
            seen.insert((a.min(b), a.max(b), r(poly[poly.len() / 2]), poly.len()))
        })
        .collect()
}

pub fn drop_covered(hidden: Vec<Polyline>, visible: &[Polyline]) -> Vec<Polyline> {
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

/// The raw lines as `dimension-geom` draws them: visible, hidden.
pub fn tidy(visible: Vec<Polyline>, hidden: Vec<Polyline>, smooth: Vec<Polyline>) -> (Vec<Polyline>, Vec<Polyline>) {
    let visible: Vec<Polyline> = visible.into_iter().chain(smooth).collect();
    let hidden = drop_covered(unique(hidden), &visible);
    (unique(visible), hidden)
}

pub fn grids(bbox: g::Box2, visible: &[Polyline], hidden: &[Polyline]) -> (SegGrid, SegGrid) {
    let cell = cell_size(bbox, visible.iter().chain(hidden).map(Vec::len).sum());
    let grid = |polys: &[Polyline]| {
        let mut grid = SegGrid::new(cell);
        for poly in polys {
            grid.add_polyline(poly, ());
        }
        grid
    };
    (grid(visible), grid(hidden))
}

pub fn length(p: &[Pt]) -> f64 {
    p.windows(2).map(|w| g::dist(w[0], w[1])).sum()
}

/// The point at a share of the length.
pub fn at(l: &[Pt], k: f64) -> Pt {
    let mut left = length(l) * k;
    for w in l.windows(2) {
        let d = g::dist(w[0], w[1]);
        if left <= d && d > 0.0 {
            return g::lerp(w[0], w[1], left / d);
        }
        left -= d;
    }
    l[l.len() - 1]
}

/// Whether two lines have the same ends, whichever way round, the same middle and the same length.
pub fn same(a: &[Pt], b: &[Pt], tol: f64) -> bool {
    let (p, q) = ([a[0], at(a, 0.5), a[a.len() - 1]], [b[0], at(b, 0.5), b[b.len() - 1]]);
    let ends = (g::dist(p[0], q[0]) < tol && g::dist(p[2], q[2]) < tol) || (g::dist(p[0], q[2]) < tol && g::dist(p[2], q[0]) < tol);
    ends && g::dist(p[1], q[1]) < 2.0 * tol && (length(a) - length(b)).abs() < 4.0 * tol
}

/// Pairs the lines of two lists: those of `b` without a partner, those of `a` without one, and how many pairs stand
/// in another order.
pub fn pair(a: &[Polyline], b: &[Polyline], tol: f64) -> (Vec<usize>, Vec<usize>, usize) {
    let mut free = vec![true; a.len()];
    let (mut missing, mut last, mut turned) = (Vec::new(), 0usize, 0);
    for (j, q) in b.iter().enumerate() {
        match (0..a.len()).filter(|&i| free[i] && same(&a[i], q, tol)).min_by_key(|&i| i.abs_diff(last)) {
            Some(i) => {
                free[i] = false;
                turned += usize::from(i < last);
                last = i;
            }
            None => missing.push(j),
        }
    }
    (missing, (0..a.len()).filter(|&i| free[i]).collect(), turned)
}

/// Length of the lines of `a` that have no line of `b` within `tol`, and the largest distance found (up to 0.5).
pub fn stray(a: &[Polyline], b: &[Polyline], tol: f64) -> (f64, f64) {
    let cell = cell_size(g::box_of(a.iter().chain(b).flatten()), b.iter().map(Vec::len).sum());
    let mut grid: SegGrid = SegGrid::new(cell);
    for poly in b {
        grid.add_polyline(poly, ());
    }
    let (mut off, mut far) = (0.0, 0f64);
    for w in a.iter().flat_map(|p| p.windows(2)) {
        let d = g::dist(w[0], w[1]);
        let n = (d / 0.05).ceil().clamp(1.0, 400.0) as usize;
        for k in 0..n {
            let p = g::lerp(w[0], w[1], (k as f64 + 0.5) / n as f64);
            let mut reach = tol;
            while reach < 0.5 && !grid.point_near(p, reach) {
                reach *= 1.5;
            }
            if reach > tol {
                off += d / n as f64;
                far = far.max(reach);
            }
        }
    }
    (off, far)
}

type Node = (i64, i64);

fn node(p: Pt) -> Node {
    (round0(p[0] * 2000.0) as i64, round0(p[1] * 2000.0) as i64)
}

/// Join short pieces end to end into polylines, breaking at corners and branches.
pub fn chain(segments: impl IntoIterator<Item = [Pt; 2]>) -> Vec<Polyline> {
    let mut seen: HashSet<(Node, Node)> = HashSet::new();
    let segs: Vec<[Pt; 2]> = segments
        .into_iter()
        .filter(|&[p, q]| {
            let (a, b) = (node(p), node(q));
            a != b && seen.insert((a.min(b), a.max(b)))
        })
        .collect();
    let mut at: HashMap<Node, Vec<usize>> = HashMap::new();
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


/// The lines of a mesh as `dimension-geom` draws them: visible, hidden.
pub fn tidy_fast(visible: Vec<[Pt; 2]>, hidden: Vec<[Pt; 2]>, smooth: Vec<[Pt; 2]>) -> (Vec<Polyline>, Vec<Polyline>) {
    let visible = chain(visible.into_iter().chain(smooth));
    let hidden = drop_covered(chain(hidden), &visible);
    (visible, hidden)
}

/// The direction up the paper.
#[allow(dead_code)]
pub fn up(c: &Camera) -> [f64; 3] {
    let (a, b) = (c.eye, c.right);
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
