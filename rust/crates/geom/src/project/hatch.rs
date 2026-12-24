//! Section lining.

use indexmap::IndexMap;

use crate::geom2d::{self as g, Box2, Pt};
use crate::num;

/// The outline of a cut face followed by its openings, in view coordinates. Rings are not closed.
pub type CutFace = Vec<Vec<Pt>>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HatchStyle {
    /// Degrees.
    pub angle: f64,
    /// Spacing as a multiple of the drawing's usual one.
    pub factor: f64,
}

const fn style(angle: f64, factor: f64) -> HatchStyle {
    HatchStyle { angle, factor }
}

/// Section lining of an assembly (ASME Y14.3, 3.6.3 / ISO 128-3): adjacent parts are lined in different directions,
/// and where that is not enough at a different spacing. In the order they are used: the directions first, because a
/// change of spacing alone cannot be seen on a narrow face such as a tube wall.
pub const HATCH_STYLES: [HatchStyle; 10] = [
    style(45.0, 1.0),
    style(135.0, 1.0),
    style(60.0, 1.0),
    style(120.0, 1.0),
    style(30.0, 1.0),
    style(150.0, 1.0),
    style(45.0, 0.6),
    style(135.0, 0.6),
    style(45.0, 1.5),
    style(135.0, 1.5),
];

fn sides(ring: &[Pt]) -> impl Iterator<Item = (Pt, Pt)> + '_ {
    ring.iter().zip(ring.iter().cycle().skip(1)).map(|(&p, &q)| (p, q))
}

/// Do the boundaries of two cut faces meet (share a stretch of outline, a corner, or cross)?
pub fn rings_touch(a: &CutFace, b: &CutFace, tol: f64) -> bool {
    a.iter().any(|ra| {
        let box_a = g::box_of(ra);
        b.iter().filter(|rb| g::box_overlap(box_a, g::box_of(*rb), tol)).any(|rb| {
            let others: Vec<(Pt, Pt, Box2)> = sides(rb).map(|(u, v)| (u, v, g::box_of(&[u, v]))).collect();
            sides(ra).any(|(p, q)| {
                let own = g::box_of(&[p, q]);
                others.iter().any(|&(u, v, other)| {
                    g::box_overlap(own, other, tol)
                        && (g::point_seg_dist(p, u, v) <= tol
                            || g::point_seg_dist(q, u, v) <= tol
                            || g::point_seg_dist(u, p, q) <= tol
                            || g::point_seg_dist(v, p, q) <= tol
                            || g::seg_intersection(p, q, u, v).is_some())
                })
            })
        })
    })
}

fn area(face: &CutFace) -> f64 {
    num::sum(sides(&face[0]).map(|(p, q)| p[0] * q[1] - q[0] * p[1])).abs() / 2.0
}

/// About half the width of a strip-like face: its area over the length of its outline.
fn width(face: &CutFace) -> f64 {
    let around = num::sum(sides(&face[0]).map(|(p, q)| g::dist(q, p)));
    if around > 1e-12 { area(face) / around } else { 0.0 }
}

/// The lining of each cut face: one style for each part, and no two parts that touch alike. `parts` names the part
/// each face belongs to; without it, or with one part only, every face gets the plain lining.
///
/// A colouring of the graph whose nodes are the parts and whose edges join parts with touching cut faces: each part,
/// the largest first, takes the first style that none of its neighbours has.
pub fn hatch_styles(loops: &[CutFace], parts: &[usize]) -> Vec<HatchStyle> {
    let mut faces: IndexMap<usize, Vec<&CutFace>> = IndexMap::new();
    if parts.len() == loops.len() {
        for (face, &part) in loops.iter().zip(parts) {
            faces.entry(part).or_default().push(face);
        }
    }
    if faces.len() < 2 {
        return vec![HATCH_STYLES[0]; loops.len()];
    }
    let faces_of: Vec<&Vec<&CutFace>> = faces.values().collect();
    let boxes: Vec<Vec<Box2>> = faces_of.iter().map(|group| group.iter().map(|f| g::box_of(&f[0])).collect()).collect();
    let span = boxes.iter().flatten().map(|b| (b[2] - b[0]).max(b[3] - b[1])).fold(0.0, f64::max);
    let near = 1e-3 * span.max(1.0);
    let count = faces_of.len();
    let mut touching: Vec<Vec<usize>> = vec![Vec::new(); count];
    for a in 0..count {
        for b in a + 1..count {
            let meet = faces_of[a].iter().zip(&boxes[a]).any(|(fa, &box_a)| faces_of[b].iter().zip(&boxes[b]).any(|(fb, &box_b)| g::box_overlap(box_a, box_b, near) && rings_touch(fa, fb, near)));
            if meet {
                touching[a].push(b);
                touching[b].push(a);
            }
        }
    }
    // The narrowest faces first (a tube wall, a sheet): only a change of direction by a right angle can be seen on
    // them, so they and what they touch take 45 and 135 degrees before the wide faces, where 60 or 30 degrees still
    // read as different, take what is left.
    let size: Vec<f64> = faces_of.iter().map(|group| num::sum(group.iter().map(|f| area(f)))).collect();
    let narrowest: Vec<f64> = faces_of.iter().map(|group| group.iter().map(|f| width(f)).fold(f64::INFINITY, f64::min)).collect();
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by(|&a, &b| num::order(&(narrowest[a], -size[a]), &(narrowest[b], -size[b])));
    let mut chosen: Vec<Option<usize>> = vec![None; count];
    for part in order {
        let taken: Vec<usize> = touching[part].iter().filter_map(|&o| chosen[o]).collect();
        let all = 0..HATCH_STYLES.len();
        let free = |n: &usize| !taken.contains(n);
        // A style whose direction no neighbour has, before one that differs in spacing only; with more neighbours
        // than styles, the style fewest of them have.
        let new_direction = |n: &usize| free(n) && taken.iter().all(|&t| HATCH_STYLES[t].angle != HATCH_STYLES[*n].angle);
        chosen[part] = all.clone().find(new_direction).or_else(|| all.clone().find(free)).or_else(|| all.min_by_key(|n| taken.iter().filter(|t| *t == n).count()));
    }
    let mut styles: Vec<HatchStyle> = chosen.into_iter().map(|n| HATCH_STYLES[n.unwrap_or(0)]).collect();
    // The largest part keeps the plain 45 degree lining: when it came out leaning the other way, every direction is
    // mirrored, which leaves all the differences as they are.
    let largest = num::max_by(0..count, |&k| size[k]).unwrap_or(0);
    if styles[largest].angle > 90.0 {
        for s in &mut styles {
            s.angle = 180.0 - s.angle;
        }
    }
    parts.iter().map(|part| faces.get_index_of(part).map_or(HATCH_STYLES[0], |n| styles[n])).collect()
}

/// Parallel hatch segments filling each region (outer loop minus its openings).
pub fn hatch_lines(loops: &[CutFace], spacing: f64, angle_deg: f64) -> Vec<(Pt, Pt)> {
    let mut out = Vec::new();
    if spacing.is_nan() || spacing <= 1e-6 {
        return out; // no spacing to step by
    }
    let (sin, cos) = (angle_deg.to_radians().sin(), angle_deg.to_radians().cos());
    let (d, n) = ([cos, sin], [-sin, cos]);
    for rings in loops {
        let edges: Vec<(Pt, Pt)> = rings.iter().flat_map(|ring| sides(ring)).collect();
        let (lo, hi) = edges.iter().map(|&(p, _)| g::dot(p, n)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), o| (lo.min(o), hi.max(o)));
        let mut k = (lo / spacing).floor() + 1.0;
        while k * spacing < hi {
            let c = k * spacing + 1e-7;
            let mut hits: Vec<(f64, Pt)> = Vec::new();
            for &(p, q) in &edges {
                let (dp, dq) = (g::dot(p, n) - c, g::dot(q, n) - c);
                if (dp < 0.0) != (dq < 0.0) {
                    let hit = g::lerp(p, q, dp / (dp - dq));
                    hits.push((g::dot(hit, d), hit));
                }
            }
            hits.sort_by(num::order);
            for pair in hits.as_chunks::<2>().0 {
                if g::dist(pair[0].1, pair[1].1) > 1e-6 {
                    out.push((pair[0].1, pair[1].1));
                }
            }
            k += 1.0;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> CutFace {
        vec![vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]]
    }

    /// As in tests/test_catalogue_round4.py: a tube wall between two plates, with a gusset in the corner. Every two
    /// touching parts differ in direction, and the narrow wall, where a small change cannot be seen, differs from both
    /// plates by a right angle.
    #[test]
    fn narrow_cut_faces_are_lined_square_to_what_they_touch() {
        let gusset = vec![vec![[24.0, 10.0], [80.0, 10.0], [24.0, 70.0]]];
        let loops = [rect(0.0, 0.0, 200.0, 10.0), rect(20.0, 10.0, 24.0, 150.0), rect(0.0, 150.0, 200.0, 160.0), gusset];
        let styles = hatch_styles(&loops, &[0, 1, 2, 3]);
        for (i, j) in [(0, 1), (1, 2), (0, 3), (1, 3)] {
            assert!(rings_touch(&loops[i], &loops[j], 1e-3));
            assert!((styles[i].angle - styles[j].angle).abs() > 1.0);
        }
        assert!(!rings_touch(&loops[0], &loops[2], 1e-3));
        assert_eq!((styles[1].angle - styles[0].angle).abs(), 90.0);
        assert_eq!((styles[1].angle - styles[2].angle).abs(), 90.0);
        assert_eq!(styles[0], HATCH_STYLES[0], "the largest part keeps the plain lining");
    }

    #[test]
    fn one_part_is_lined_plainly() {
        let loops = [rect(0.0, 0.0, 10.0, 10.0), rect(20.0, 0.0, 30.0, 10.0)];
        assert_eq!(hatch_styles(&loops, &[]), [HATCH_STYLES[0]; 2]);
        assert_eq!(hatch_styles(&loops, &[4, 4]), [HATCH_STYLES[0]; 2]);
        assert_eq!(hatch_styles(&loops, &[4, 5])[1], HATCH_STYLES[0], "parts that do not touch may look alike");
    }

    #[test]
    fn lines_leave_the_opening_free() {
        let mut face = rect(0.0, 0.0, 10.0, 10.0);
        face.extend(rect(4.0, 4.0, 6.0, 6.0));
        let lines = hatch_lines(&[face], 1.0, 0.0);
        assert_eq!(lines.iter().filter(|(p, _)| (p[1] - 5.0).abs() < 0.01).count(), 2);
        assert_eq!(lines.iter().filter(|(p, _)| (p[1] - 2.0).abs() < 0.01).count(), 1);
        assert!(hatch_lines(&[rect(0.0, 0.0, 1.0, 1.0)], 0.0, 45.0).is_empty());
    }
}
