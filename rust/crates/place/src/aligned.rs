//! The drawn lines of an aligned section (ASME Y14.3, 3.8).

use dimension_geom::geom2d::{self as g, Pt, SegGrid};
use dimension_geom::model::Section;
use dimension_geom::num::{hypot, round0};
use dimension_geom::project::{Camera, Swing};
use dimension_geom::vec::{Vec3, dot};
use indexmap::IndexMap;

use crate::clip::Polyline;
use crate::view::closed;

/// Where the halves of the part meet: the bend, and the direction towards the half that was not turned.
struct Bend {
    at: Pt,
    keep: Pt,
    tol: f64,
}

impl Bend {
    /// Positive on the half that was not turned.
    fn side(&self, q: Pt) -> f64 {
        g::dot(g::sub(q, self.at), self.keep)
    }

    /// Along the seam where the halves meet.
    fn seam(&self, a: Pt, b: Pt) -> bool {
        self.side(a).abs() <= self.tol && self.side(b).abs() <= self.tol
    }

    /// Pieces of a polyline on the kept side and on the swung side of the bend.
    fn split(&self, line: &[Pt]) -> (Vec<Polyline>, Vec<Polyline>) {
        let (mut near, mut far) = (Vec::new(), Vec::new());
        let (mut run, mut run_near): (Polyline, bool) = (Vec::new(), false);
        for (a, b) in line.windows(2).map(|w| (w[0], w[1])) {
            let (sa, sb) = (self.side(a), self.side(b));
            let mut cuts = vec![0.0, 1.0];
            if (sa > 0.0) != (sb > 0.0) && (sa - sb).abs() > 1e-12 {
                cuts.insert(1, sa / (sa - sb));
            }
            for (t0, t1) in cuts.windows(2).map(|w| (w[0], w[1])) {
                if t1 - t0 < 1e-12 {
                    continue;
                }
                let (q0, q1) = (g::lerp(a, b, t0), g::lerp(a, b, t1));
                let is_near = self.side(g::lerp(q0, q1, 0.5)) > self.tol;
                if !run.is_empty() && run_near != is_near {
                    if run_near { &mut near } else { &mut far }.push(std::mem::take(&mut run));
                }
                if run.is_empty() {
                    run.push(q0);
                }
                run.push(q1);
                run_near = is_near;
            }
        }
        if run.len() >= 2 {
            if run_near { &mut near } else { &mut far }.push(run);
        }
        (near, far)
    }
}

/// The stretches of a polyline whose segments pass the test.
fn runs(line: &[Pt], keep: impl Fn(Pt, Pt) -> bool) -> Vec<Polyline> {
    let (mut out, mut run): (Vec<Polyline>, Polyline) = (Vec::new(), Vec::new());
    for (a, b) in line.windows(2).map(|w| (w[0], w[1])) {
        if keep(a, b) {
            if run.is_empty() {
                run.push(a);
            }
            run.push(b);
        } else if !run.is_empty() {
            out.push(std::mem::take(&mut run));
        }
    }
    if !run.is_empty() {
        out.push(run);
    }
    out
}

/// The outlines of cut faces, to ask whether a line runs along one.
struct Outlines {
    grid: SegGrid,
    tol: f64,
}

impl Outlines {
    fn new(loops: &[Vec<Vec<Pt>>], span: f64, tol: f64) -> Outlines {
        let mut grid = SegGrid::new((span / 200.0).max(0.5));
        for ring in loops.iter().flatten() {
            grid.add_polyline(&closed(ring), ());
        }
        Outlines { grid, tol }
    }

    fn along(&self, a: Pt, b: Pt) -> bool {
        [a, g::lerp(a, b, 0.5), b].iter().all(|&q| self.grid.point_near(q, self.tol))
    }
}

/// The swung half joins the other as if the cut were flat.
///
/// The part is drawn from one half as it stands and the other half turned into line with it. That turned half gives the
/// cut face, which is what the section is for; but where the two meet, and behind the cutting plane, turning it would
/// leave lines that no flat cut shows. So on the swung side only the outline of the cut face is taken from the turned
/// half, and what is seen beyond the plane is taken from the part cut straight through (`flat`).
pub(crate) fn aligned_lines(section: &Section, camera: &Camera, point: Vec3, swing: &Swing, flat: Option<&Section>, hidden: bool) -> Vec<Polyline> {
    let geom = &section.geom;
    let drawn = |s: &Section| if hidden { s.geom.hidden.clone() } else { s.geom.visible.clone() };
    let keep = [dot(swing.keep, camera.right), dot(swing.keep, camera.up)];
    let size = hypot(keep[0], keep[1]);
    if size < 1e-9 || section.loops.is_empty() {
        return drawn(section);
    }
    let [x0, y0, x1, y1] = geom.bbox;
    let span = (x1 - x0).max(y1 - y0).max(1e-6);
    let tol = (0.002 * span).max(0.03);
    let bend = Bend { at: geom.project(point), keep: [keep[0] / size, keep[1] / size], tol };
    let rings = Outlines::new(&section.loops, span, tol);

    let (mut out, mut loose) = (Vec::new(), Vec::new());
    for line in drawn(section) {
        let (near, far) = bend.split(&line);
        out.extend(near);
        for piece in far {
            // Of the turned half: the outline of the cut face, but not the seam where the halves meet ...
            out.extend(runs(&piece, |a, b| rings.along(a, b) && !bend.seam(a, b)));
            loose.extend(runs(&piece, |a, b| !rings.along(a, b) && !bend.seam(a, b)));
        }
    }
    // ... and lines that together join two points of that outline: the far rim of a hole the plane cuts across.
    out.extend(bridging(loose, &rings.grid, tol));

    let Some(flat) = flat else { return out };
    // The outline of the straight cut's own face: not wanted, the swung face replaces it.
    let own = Outlines::new(&flat.loops, span, tol);
    let boxes: Vec<_> = section.loops.iter().map(|face| g::box_of(&face[0])).collect();
    let on_face = |q: Pt| section.loops.iter().zip(&boxes).any(|(face, &b)| g::box_contains(b, q, 0.0) && g::point_in_poly(q, &face[0]) && !face[1..].iter().any(|hole| g::point_in_poly(q, hole)));
    for line in drawn(flat) {
        for piece in bend.split(&line).1 {
            // Of the part cut straight through: what shows beyond the plane where the swung cut face is open.
            out.extend(runs(&piece, |a, b| !rings.along(a, b) && !own.along(a, b) && !on_face(g::lerp(a, b, 0.5))));
        }
    }
    out
}

/// Of loose pieces, those that belong to a chain with at least two free ends, all of them on the outline.
fn bridging(loose: Vec<Polyline>, outline: &SegGrid, tol: f64) -> Vec<Polyline> {
    fn root(group: &mut [usize], mut n: usize) -> usize {
        while group[n] != n {
            group[n] = group[group[n]];
            n = group[n];
        }
        n
    }
    let key = |q: Pt| q.map(|c| round0(c / (2.0 * tol)) as i64);
    let mut group: Vec<usize> = (0..loose.len()).collect();
    let mut ends: IndexMap<[i64; 2], Vec<usize>> = IndexMap::new();
    for (n, piece) in loose.iter().enumerate() {
        for q in [piece[0], piece[piece.len() - 1]] {
            ends.entry(key(q)).or_default().push(n);
        }
    }
    for members in ends.values() {
        for &n in &members[1..] {
            let (a, b) = (root(&mut group, n), root(&mut group, members[0]));
            group[a] = b;
        }
    }
    let chain_of: Vec<usize> = (0..loose.len()).map(|n| root(&mut group, n)).collect();
    // For each chain: how many free ends it has, and whether every one of them is on the outline.
    let mut free = vec![(0, true); loose.len()];
    for (k, members) in &ends {
        if let [only] = members[..] {
            let chain = &mut free[chain_of[only]];
            chain.0 += 1;
            chain.1 &= outline.point_near(k.map(|c| c as f64 * 2.0 * tol), 3.0 * tol);
        }
    }
    loose.into_iter().zip(chain_of).filter(|&(_, chain)| matches!(free[chain], (2.., true))).map(|(piece, _)| piece).collect()
}
