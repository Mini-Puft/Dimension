//! Holes and how they are laid out.

use std::collections::HashSet;
use std::f64::consts::TAU;

use indexmap::IndexMap;

use super::find::{Finder, axis_key, plus_zero};
use super::*;
use crate::body::{Face3, canon_dir, perpendicular};
use crate::geom2d::{self as g, Pt};
use crate::num::{self, general, key_nd, modulo};
use crate::vec::{add, cross, dot, mul, norm, sub};

/// A cylinder or cone of a hole between two heights on its axis, put together from its faces.
#[derive(Clone)]
struct Piece {
    kind: FaceKind,
    t0: f64,
    t1: f64,
    r0: f64,
    r1: f64,
    span: f64,
    faces: Vec<String>,
    half: f64,
    keyway: Option<Keyway>,
    after_gap: bool,
}

/// What interrupts a bore.
enum Gap {
    /// Two flat sides and no floor.
    Slit,
    Keyway(Keyway),
}

impl Finder<'_> {
    pub(super) fn holes(&mut self) {
        let body = self.body;
        let mut groups: IndexMap<_, Vec<&Face3>> = IndexMap::new();
        for face in body.faces.values().filter(|f| f.internal) {
            if let Some(s) = face.axis_span() {
                groups.entry(axis_key(s.a0, s.axis)).or_default().push(face);
            }
        }
        let mut raw: Vec<Hole> = Vec::new();
        for faces in groups.values() {
            let Some(first) = faces[0].axis_span() else { continue };
            let d = canon_dir(first.axis);
            let base = sub(first.a0, mul(d, dot(first.a0, d)));
            for chain in self.chains(self.pieces(faces, base, d), d) {
                if chain.iter().any(|s| s.kind == FaceKind::Cylinder)
                    && let Some(hole) = self.hole_from_chain(&chain, base, d)
                {
                    self.used.extend(hole.faces.iter().cloned());
                    raw.push(hole);
                }
            }
        }
        raw.sort_by_key(|h| (key_nd(h.diameter, 3), h.entry.map(|c| key_nd(c, 3))));
        for (i, hole) in raw.iter_mut().enumerate() {
            hole.id = format!("{}H{}", body.prefix, i + 1);
        }
        self.found.holes = raw;
    }

    /// Merges the pieces of each cylinder or cone (a hole split by a seam or a slot), lowest first.
    fn pieces(&self, faces: &[&Face3], base: Vec3, d: Vec3) -> Vec<Piece> {
        let mut merged: IndexMap<_, Piece> = IndexMap::new();
        for face in faces {
            let Some(s) = face.axis_span() else { continue };
            let (mut t0, mut t1, mut r0, mut r1) = (dot(s.a0, d), dot(s.a1, d), s.r0, s.r1);
            if t0 > t1 {
                (t0, t1, r0, r1) = (t1, t0, r1, r0);
            }
            let key = (face.kind, [t0, t1, r0, r1].map(|v| key_nd(v, 3)));
            let piece = merged.entry(key).or_insert_with(|| Piece {
                kind: face.kind,
                t0,
                t1,
                r0,
                r1,
                span: 0.0,
                faces: Vec::new(),
                half: face.half_angle.unwrap_or(0.0),
                keyway: None,
                after_gap: false,
            });
            piece.span += face.span;
            piece.faces.push(face.id.clone());
        }
        let mut kept = Vec::new();
        for mut piece in merged.into_values().filter(|p| p.t1 - p.t0 > self.tol) {
            if piece.span >= 0.95 * TAU {
                kept.push(piece);
            } else if piece.kind == FaceKind::Cylinder && piece.span >= 0.6 * TAU {
                // Most of a round with a parallel-sided gap: a bore with a keyway (or a slit) is still a hole.
                match self.gap(&piece, base, d) {
                    None => continue,
                    Some(Gap::Slit) => {}
                    Some(Gap::Keyway(keyway)) => piece.keyway = Some(keyway),
                }
                kept.push(piece);
            }
        }
        kept.sort_by(|a, b| num::order(&(a.t0, a.t1), &(b.t0, b.t1)));
        kept
    }

    /// Puts pieces that follow each other on one axis into holes.
    fn chains(&self, pieces: Vec<Piece>, d: Vec3) -> Vec<Vec<Piece>> {
        let mut chains: Vec<Vec<Piece>> = Vec::new();
        for mut piece in pieces {
            if let Some(chain) = chains.last_mut()
                && let Some(before) = chain.last()
            {
                if (piece.t0 - before.t1).abs() <= self.near() {
                    chain.push(piece);
                    continue;
                }
                if self.same_drilling(before, &piece, d) {
                    // One hole that passes through another hole or a chamber inside the part: its pieces are one drilling.
                    piece.after_gap = true;
                    chain.push(piece);
                    continue;
                }
            }
            chains.push(vec![piece]);
        }
        chains
    }

    /// The parallel-sided gap in an interrupted bore: two flat sides either side of the axis, and a floor if it has
    /// one. None when the gap is not of that kind.
    fn gap(&self, piece: &Piece, base: Vec3, d: Vec3) -> Option<Gap> {
        let body = self.body;
        let mut sides: Vec<(&Face3, Vec3, Vec3)> = Vec::new();
        for other in piece.faces.iter().filter_map(|id| body.faces.get(id)).flat_map(|f| body.neighbours(f)) {
            if let (Some(normal), Some(origin)) = (other.plane_normal(), other.origin)
                && !piece.faces.contains(&other.id)
                && dot(normal, d).abs() <= 1e-6
                && sides.iter().all(|s| s.0.id != other.id)
            {
                sides.push((other, normal, origin));
            }
        }
        let radius = piece.r0;
        for (i, &(a, na, oa)) in sides.iter().enumerate() {
            for &(b, nb, ob) in &sides[i + 1..] {
                if dot(na, nb) > -1.0 + 1e-6 {
                    continue; // the two sides of a keyway face each other
                }
                // Each side faces the middle of the gap, so it lies behind the axis by half the width.
                let (da, db) = (dot(sub(oa, base), na), dot(sub(ob, base), nb));
                let width = -(da + db);
                if (da - db).abs() > self.near() || da >= 0.0 || width >= 2.0 * radius - self.tol {
                    continue;
                }
                let beside_b = body.neighbours(b);
                for floor in body.neighbours(a) {
                    let (Some(normal), Some(origin)) = (floor.plane_normal(), floor.origin) else { continue };
                    if dot(normal, d).abs() > 1e-6 || dot(normal, na).abs() > 1e-6 || beside_b.iter().all(|f| f.id != floor.id) {
                        continue;
                    }
                    let rel = sub(origin, base);
                    let reach = -dot(sub(rel, mul(d, dot(rel, d))), normal); // the floor faces the axis
                    if reach > radius + self.tol {
                        return Some(Gap::Keyway(Keyway {
                            width: round_nd(width, 4),
                            depth: round_nd(reach - radius, 4),
                            bore_plus_keyway: round_nd(reach + radius, 4),
                            direction: plus_zero(round4(mul(normal, -1.0))),
                        }));
                    }
                }
                return Some(Gap::Slit);
            }
        }
        None
    }

    /// Two pieces of one diameter on one axis with a gap between: one hole, when the gap is another hole or a chamber.
    ///
    /// The facing ends of both pieces must run out into concave faces (the wall of what the hole crosses). Two lugs
    /// with open air between them end on flat faces, and stay two holes.
    fn same_drilling(&self, before: &Piece, after: &Piece, d: Vec3) -> bool {
        before.kind == FaceKind::Cylinder
            && after.kind == FaceKind::Cylinder
            && (before.r0 - after.r0).abs() <= self.near()
            && after.t0 > before.t1
            && self.runs_into_cavity(before, before.t1, 1.0, d)
            && self.runs_into_cavity(after, after.t0, -1.0, d)
    }

    fn runs_into_cavity(&self, piece: &Piece, end: f64, sign: f64, d: Vec3) -> bool {
        let body = self.body;
        let own = |id: &String| piece.faces.contains(id);
        let mut met = false;
        for edge in piece.faces.iter().filter_map(|id| body.faces.get(id)).flat_map(|f| &f.edges).filter_map(|e| body.edges.get(e)) {
            let reach = edge.samples.iter().map(|&p| sign * dot(p, d)).fold(f64::NEG_INFINITY, f64::max);
            if edge.faces.iter().all(own) || reach < sign * end - self.near() {
                continue; // a seam, or an edge of the other end
            }
            for other in edge.faces.iter().filter(|id| !own(id)).filter_map(|id| body.faces.get(id)) {
                if other.kind == FaceKind::Plane || !other.internal {
                    return false;
                }
                met = true;
            }
        }
        met
    }

    fn hole_from_chain(&self, chain: &[Piece], base: Vec3, d: Vec3) -> Option<Hole> {
        let (body, tol) = (self.body, self.tol);
        let (bottom, top) = (chain.first()?, chain.last()?);
        let (t_lo, t_hi) = (bottom.t0, top.t1);
        let eps = (body.size() * 1e-4).max(1e-3);
        let owner = Some(bottom.faces[0].as_str());
        let open = |t: f64| !body.is_inside(add(base, mul(d, t)), owner);
        let (open_lo, open_hi) = (open(t_lo - eps), open(t_hi + eps));
        if !open_lo && !open_hi {
            return None; // a closed cavity
        }
        let through = open_lo && open_hi;
        // A through hole is entered from its wider end, a blind one where it opens.
        let flip = if through { top.r0.max(top.r1) > bottom.r0.max(bottom.r1) + tol } else { open_hi };
        let (ordered, direction, entry_t, entry) = if flip {
            let turned = |(i, s): (usize, &Piece)| Piece { t0: -s.t1, t1: -s.t0, r0: s.r1, r1: s.r0, after_gap: chain.get(i + 1).is_some_and(|next| next.after_gap), ..s.clone() };
            (chain.iter().enumerate().rev().map(turned).collect(), mul(d, -1.0), -t_hi, add(base, mul(d, t_hi)))
        } else {
            (chain.to_vec(), d, t_lo, add(base, mul(d, t_lo)))
        };
        let (main_at, main) = num::min_by(ordered.iter().enumerate().filter(|(_, s)| s.kind == FaceKind::Cylinder), |(_, s)| s.r0)?;
        let diameter = 2.0 * main.r0;
        let first = &ordered[0];
        let mut hole = Hole {
            id: String::new(),
            diameter,
            through,
            depth: None,
            entry,
            direction,
            length: t_hi - t_lo,
            cbore: None,
            csk: None,
            edge_break: None,
            bottom: None,
            steps: Vec::new(),
            faces: ordered.iter().flat_map(|s| s.faces.iter().cloned()).collect(),
            thread_hint: None,
            clearance_hint: None,
            pattern: None,
            keyway: ordered.iter().find_map(|s| s.keyway.clone()),
        };
        let depth = first.t1 - first.t0;
        if first.kind == FaceKind::Cone && first.r0 > first.r1 + tol && ordered.len() > 1 {
            let major = 2.0 * first.r0;
            if (major - diameter) / diameter > 0.15 {
                hole.csk = Some(Countersink { diameter: round_nd(major, 4), angle: round_nd((2.0 * first.half).to_degrees(), 2) });
            } else {
                hole.edge_break = Some(round_nd(depth, 4));
            }
        } else if first.kind == FaceKind::Cylinder && main_at != 0 && first.r0 > main.r0 + tol {
            // Shallow against its diameter and against the seat it leaves: a spotface, cut only to clean up.
            let spotface = main_at == 1 && depth <= 0.1 * 2.0 * first.r0 && depth <= 0.5 * (first.r0 - main.r0);
            hole.cbore = Some(Counterbore { diameter: round_nd(2.0 * first.r0, 4), depth: round_nd(depth, 4), spotface });
        }
        hole.steps = ordered
            .iter()
            .map(|s| HoleStep {
                kind: s.kind,
                from: round_nd(s.t0 - entry_t, 4),
                to: round_nd(s.t1 - entry_t, 4),
                d0: round_nd(2.0 * s.r0, 4),
                d1: round_nd(2.0 * s.r1, 4),
                after_gap: s.after_gap,
            })
            .collect();
        if !through {
            let last = &ordered[ordered.len() - 1];
            hole.bottom = Some(if last.kind == FaceKind::Cone && last.r1 < last.r0 { Bottom::Cone } else { Bottom::Flat });
            hole.depth = Some(round_nd(main.t1 - entry_t, 4));
        }
        for m in METRIC_COARSE {
            if (diameter - m.tap_drill).abs() <= 0.06 {
                hole.thread_hint = Some(format!("{}x{}", m.size, general(m.pitch)));
            }
            if (diameter - m.clearance).abs() <= 0.11 {
                hole.clearance_hint = Some(m.size.to_string());
            }
        }
        if hole.thread_hint.is_none() {
            hole.thread_hint = UNIFIED.iter().rfind(|(_, drill)| (diameter - drill * 25.4).abs() <= 0.03).map(|(name, _)| name.to_string());
        }
        Some(hole)
    }

    pub(super) fn patterns(&mut self) {
        let mut groups: IndexMap<_, Vec<usize>> = IndexMap::new();
        for (n, hole) in self.found.holes.iter().enumerate() {
            let d = canon_dir(hole.direction);
            let key = (
                (key_nd(hole.diameter, 3), hole.through, hole.depth.map(|v| key_nd(v, 2))),
                hole.cbore.as_ref().map(|c| (key_nd(c.diameter, 2), key_nd(c.depth, 2))),
                hole.csk.as_ref().map(|c| (key_nd(c.diameter, 2), key_nd(c.angle, 1))),
                d.map(|c| key_nd(c, 3)),
                key_nd(dot(hole.entry, d), 2), // holes that start on the same face
            );
            groups.entry(key).or_default().push(n);
        }
        for (serial, members) in groups.values().enumerate() {
            let holes: Vec<&Hole> = members.iter().map(|&n| &self.found.holes[n]).collect();
            let mut pattern = Pattern {
                id: format!("{}P{}", self.body.prefix, serial + 1),
                holes: holes.iter().map(|h| h.id.clone()).collect(),
                count: holes.len(),
                kind: if holes.len() == 1 { PatternKind::Single } else { PatternKind::Group },
                bolt_circle: None,
                center: None,
                equally_spaced: false,
                angles: None,
                angles_between: None,
                angle_reference: None,
                columns: None,
                rows: None,
                pitch: None,
                directions: None,
            };
            if holes.len() >= 3 {
                arrange(&self.found.diameters, &mut pattern, &holes, self.tol);
            }
            for &n in members {
                self.found.holes[n].pattern = Some(pattern.id.clone());
            }
            self.found.patterns.push(pattern);
        }
    }
}

/// Say how three or more like holes are laid out: on a circle (equally spaced or not), or on a rectangular grid.
fn arrange(diameters: &[OutsideDiameter], pattern: &mut Pattern, holes: &[&Hole], tol: f64) {
    let d = canon_dir(holes[0].direction);
    // Angles on a circle are counted from the first main direction square to the holes, counter-clockwise seen against d.
    let main = [("+X", [1.0, 0.0, 0.0]), ("+Y", [0.0, 1.0, 0.0]), ("+Z", [0.0, 0.0, 1.0])];
    let (name, u) = main.into_iter().find(|(_, a)| dot(*a, d).abs() < 1e-6).unwrap_or_else(|| ("", perpendicular(d)));
    let v = cross(d, u);
    let flat: Vec<Pt> = holes.iter().map(|h| sub(h.entry, mul(d, dot(h.entry, d)))).map(|p| [dot(p, u), dot(p, v)]).collect();
    let ring = circle(&flat).and_then(|(center, radius)| {
        let off = flat.iter().map(|&p| (g::dist(p, center) - radius).abs()).fold(0.0, f64::max);
        (radius > tol && off < (radius * 1e-4).max(1e-3)).then_some((center, radius))
    });
    let round = ring.map(|(c, radius)| {
        let centre = add(mul(u, c[0]), mul(v, c[1])).map(|x| round_nd(x, 9) + 0.0);
        let turn = |p: Pt| (p[1] - c[1]).atan2(p[0] - c[0]);
        let mut order: Vec<usize> = (0..flat.len()).collect();
        order.sort_by(|&a, &b| num::order(&modulo(turn(flat[a]), TAU), &modulo(turn(flat[b]), TAU)));
        let angles: Vec<f64> = order.iter().map(|&i| modulo(turn(flat[i]).to_degrees(), 360.0)).collect();
        let steps = steps_round(&angles);
        let even = 360.0 / flat.len() as f64;
        let equal = steps.iter().all(|step| (step - even).abs() < 0.05);
        // A round flange or boss about the centre of the circle, larger than it, that the holes are drilled in.
        let ends: Vec<f64> = holes.iter().flat_map(|h| [dot(h.entry, d), dot(add(h.entry, mul(h.direction, h.length)), d)]).collect();
        let (t_lo, t_hi) = (ends.iter().copied().fold(f64::INFINITY, f64::min), ends.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        let round_seat = diameters.iter().any(|o| {
            let (a, b) = (dot(o.a0, d), dot(o.a1, d));
            let about = (dot(o.axis, d).abs() - 1.0).abs() <= 1e-6 && norm(sub(sub(o.a0, mul(d, dot(o.a0, d))), centre)) < (radius * 1e-4).max(1e-3);
            about && o.diameter / 2.0 > radius && a.max(b).min(t_hi) - a.min(b).max(t_lo) > -1e-6
        });
        (centre, radius, order, angles, steps, equal, round_seat)
    });
    let on_round_seat = round.as_ref().is_some_and(|r| r.6);
    if let Some(grid) = Grid::of(&flat)
        && !(grid.count == [2, 2] && on_round_seat)
    {
        // Rows and columns. Four holes in a rectangle on a round flange are a bolt circle instead; four in a square
        // pad are a rectangular pattern, located by its two pitches.
        let in_space = |way: Pt| canon_dir(add(mul(u, way[0]), mul(v, way[1])));
        let mut ways = [(in_space(grid.way), grid.count[0], grid.pitch[0]), (in_space(g::perp(grid.way)), grid.count[1], grid.pitch[1])];
        ways.sort_by_key(|w| w.0.map(|c| -key_nd(c, 6)));
        pattern.kind = PatternKind::Rectangular;
        (pattern.columns, pattern.rows) = (Some(ways[0].1), Some(ways[1].1));
        pattern.pitch = Some([round_nd(ways[0].2, 4), round_nd(ways[1].2, 4)]);
        pattern.directions = Some([plus_zero(round4(ways[0].0)), plus_zero(round4(ways[1].0))]);
        return;
    }
    let Some((centre, radius, order, angles, steps, equal, round_seat)) = round else { return };
    // Three or four points always lie on some circle: it is a bolt circle when the holes are equally spaced on it, or
    // when it is the circle of a round flange or boss they are drilled in. (A bore at the centre is not enough: three
    // corners of a rectangle about a bore lie on a circle too.)
    if equal || holes.len() >= 5 || round_seat {
        pattern.kind = PatternKind::Circular;
        pattern.bolt_circle = Some(round_nd(2.0 * radius, 4));
        pattern.center = Some(centre);
        pattern.equally_spaced = equal;
        if !equal {
            let round3 = |list: Vec<f64>| Some(list.into_iter().map(|a| round_nd(a, 3)).collect());
            pattern.holes = order.iter().map(|&i| holes[i].id.clone()).collect();
            pattern.angles = round3(angles);
            pattern.angles_between = round3(steps);
            let from = if name.is_empty() { format!("{:?}", round4(u)) } else { name.to_string() };
            pattern.angle_reference = Some(format!("{from}, counter-clockwise looking against {:?}", round4(d)));
        }
    }
}

/// From each direction to the next, all the way round (degrees).
pub(super) fn steps_round(angles: &[f64]) -> Vec<f64> {
    angles.iter().zip(angles.iter().cycle().skip(1)).map(|(a, b)| modulo(b - a, 360.0)).collect()
}

/// The circle through three or more points (least squares), or None when they lie on a line.
fn circle(flat: &[Pt]) -> Option<(Pt, f64)> {
    let n = flat.len() as f64;
    let (mx, my) = (num::sum(flat.iter().map(|p| p[0])) / n, num::sum(flat.iter().map(|p| p[1])) / n);
    let (mut suu, mut suv, mut svv, mut suuu, mut svvv, mut suvv, mut svuu) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for p in flat {
        let (a, b) = (p[0] - mx, p[1] - my);
        suu += a * a;
        suv += a * b;
        svv += b * b;
        suuu += a * a * a;
        svvv += b * b * b;
        suvv += a * b * b;
        svuu += b * a * a;
    }
    let det: f64 = suu * svv - suv * suv;
    let spread: f64 = suu + svv;
    if det.abs() < 1e-9 * (spread * spread).max(1.0) {
        return None;
    }
    let (ra, rb) = (0.5 * (suuu + suvv), 0.5 * (svvv + svuu));
    let (ca, cb) = ((ra * svv - rb * suv) / det, (rb * suu - ra * suv) / det);
    Some(([mx + ca, my + cb], (ca * ca + cb * cb + spread / n).sqrt()))
}

/// Points that fill a rectangular grid of at least 2 x 2 at even pitches.
struct Grid {
    /// Points along `way`, and square to it.
    count: [usize; 2],
    pitch: [f64; 2],
    way: Pt,
}

impl Grid {
    fn of(flat: &[Pt]) -> Option<Grid> {
        let n = flat.len();
        if n < 4 {
            return None;
        }
        let near = num::min_by(flat[1..].iter().copied(), |&p| g::dist(p, flat[0]))?;
        let length = g::dist(near, flat[0]);
        if length < 1e-9 {
            return None;
        }
        let way = [(near[0] - flat[0][0]) / length, (near[1] - flat[0][1]) / length];
        let eps = (length * 1e-4).max(1e-3);
        let lines = [way, g::perp(way)].map(|d| {
            let mut values: Vec<f64> = flat.iter().map(|&p| g::dot(p, d)).collect();
            values.sort_by(f64::total_cmp);
            let mut levels: Vec<f64> = Vec::new();
            for value in values {
                if levels.last().is_none_or(|last| value - last > eps) {
                    levels.push(value);
                }
            }
            (d, levels)
        });
        let count = [lines[0].1.len(), lines[1].1.len()];
        if count[0] < 2 || count[1] < 2 || count[0] * count[1] != n {
            return None;
        }
        let place = |p: Pt| lines.each_ref().map(|(d, levels)| num::min_by(0..levels.len(), |&i| (levels[i] - g::dot(p, *d)).abs()));
        if flat.iter().map(|&p| place(p)).collect::<HashSet<_>>().len() != n {
            return None;
        }
        let pitch = lines.each_ref().map(|(_, levels)| (levels[levels.len() - 1] - levels[0]) / (levels.len() - 1) as f64);
        let even = lines.iter().zip(pitch).all(|((_, levels), pitch)| levels.windows(2).all(|w| ((w[1] - w[0]) - pitch).abs() <= 10.0 * eps));
        even.then_some(Grid { count, pitch, way })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hole(id: usize, x: f64, y: f64) -> Hole {
        Hole {
            id: format!("H{id}"),
            diameter: 6.6,
            through: true,
            depth: None,
            entry: [x, y, 0.0],
            direction: [0.0, 0.0, 1.0],
            length: 10.0,
            cbore: None,
            csk: None,
            edge_break: None,
            bottom: None,
            steps: Vec::new(),
            faces: Vec::new(),
            thread_hint: None,
            clearance_hint: None,
            pattern: None,
            keyway: None,
        }
    }

    fn laid_out(points: &[Pt], diameters: &[OutsideDiameter]) -> Pattern {
        let holes: Vec<Hole> = points.iter().enumerate().map(|(i, p)| hole(i + 1, p[0], p[1])).collect();
        let mut pattern = Pattern {
            id: "P1".into(),
            holes: holes.iter().map(|h| h.id.clone()).collect(),
            count: holes.len(),
            kind: PatternKind::Group,
            bolt_circle: None,
            center: None,
            equally_spaced: false,
            angles: None,
            angles_between: None,
            angle_reference: None,
            columns: None,
            rows: None,
            pitch: None,
            directions: None,
        };
        arrange(diameters, &mut pattern, &holes.iter().collect::<Vec<_>>(), 1e-4);
        pattern
    }

    fn flange(diameter: f64) -> OutsideDiameter {
        OutsideDiameter { id: "D1".into(), diameter, a0: [0.0; 3], a1: [0.0, 0.0, 10.0], length: 10.0, axis: [0.0, 0.0, 1.0], faces: Vec::new(), pieces: None, flats: None, spline: None }
    }

    #[test]
    fn a_circle_is_found_and_a_line_is_not() {
        let (c, r) = circle(&[[11.0, 5.0], [1.0, 15.0], [-9.0, 5.0], [1.0, -5.0]]).unwrap();
        assert!(g::dist(c, [1.0, 5.0]) < 1e-9 && (r - 10.0).abs() < 1e-9);
        assert!(circle(&[[0.0, 0.0], [1.0, 1.0], [5.0, 5.0]]).is_none());
    }

    #[test]
    fn a_grid_has_rows_and_columns() {
        let points: Vec<Pt> = (0..3).flat_map(|i| (0..2).map(move |j| [i as f64 * 20.0, j as f64 * 35.0])).collect();
        let p = laid_out(&points, &[]);
        assert_eq!((p.kind, p.columns, p.rows, p.pitch), (PatternKind::Rectangular, Some(3), Some(2), Some([20.0, 35.0])));
        assert_eq!(p.directions, Some([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]));
    }

    #[test]
    fn four_in_a_square_are_a_bolt_circle_only_on_a_round_flange() {
        let square = [[15.0, 15.0], [-15.0, 15.0], [-15.0, -15.0], [15.0, -15.0]];
        assert_eq!(laid_out(&square, &[]).kind, PatternKind::Rectangular);
        let round = laid_out(&square, &[flange(60.0)]);
        assert_eq!((round.kind, round.bolt_circle, round.equally_spaced), (PatternKind::Circular, Some(42.4264), true));
    }

    #[test]
    fn unequal_angles_are_told() {
        let points: Vec<Pt> = [0.0, 30.0, 120.0, 200.0, 300.0].iter().map(|&a| g::polar([0.0; 2], 25.0, a)).collect();
        let p = laid_out(&points, &[]);
        assert_eq!((p.kind, p.equally_spaced, p.bolt_circle), (PatternKind::Circular, false, Some(50.0)));
        assert_eq!(p.angles_between, Some(vec![30.0, 90.0, 80.0, 100.0, 60.0]));
        assert_eq!(p.angle_reference.as_deref(), Some("+X, counter-clockwise looking against [0.0, 0.0, 1.0]"));
    }
}
