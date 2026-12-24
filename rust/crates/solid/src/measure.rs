//! Area, centre and volume.
//!
//! Green's theorem turns the integral over a face into one along its border: with `F` the integral of `f` over u from a
//! fixed start, the integral of `f` over the region is that of `F dv` round the border. For the everyday surfaces `F` is
//! known in closed form, so only the border itself is integrated by rule, to near rounding.

use crate::math::*;
use crate::parallel::all_in_parallel;
use crate::surface::Surface;
use crate::topology::*;

/// Integrals over a face: 1, the three coordinates, and the coordinates times the surface normal (three times the
/// volume between the face and the reference point).
#[derive(Debug, Clone, Copy, Default)]
pub struct FaceSums {
    pub area: f64,
    pub moment: Vec3,
    pub flux: f64,
}

/// The five numbers of `FaceSums`, and how far v rose on the way.
type Sums = [f64; 6];

struct Rules {
    coarse: Gauss<8>,
    fine: Gauss<12>,
}

fn scaled(s: Sums, k: f64) -> Sums {
    s.map(|v| v * k)
}

fn added(a: Sums, b: Sums) -> Sums {
    std::array::from_fn(|i| a[i] + b[i])
}

/// The integral over u from `from` to `uv[0]` at the fixed v of `uv`, coordinates taken from `about`.
fn over_u(surface: &Surface, from: f64, uv: Vec2, about: Vec3, rules: &Rules) -> Sums {
    let [u, v] = uv;
    if let Surface::Plane { frame } = surface {
        let du = u - from;
        let start = sub(frame.point([0.0, v, 0.0]), about);
        let m = along(mul(start, du), frame.x, (u * u - from * from) / 2.0);
        let n = cross(frame.x, frame.y);
        return [du, m[0], m[1], m[2], dot(start, n) * du, 1.0];
    }
    if let Some((frame, ring)) = surface.ring(v) {
        let ((s1, c1), (s0, c0)) = (u.sin_cos(), from.sin_cos());
        // Integral of the direction away from the axis.
        let e = frame.vector([s1 - s0, c0 - c1, 0.0]);
        let j = ring.radius * ring.step;
        let c = sub(ring.centre, about);
        let m = mul(along(mul(c, u - from), e, ring.radius), j);
        let flux = ring.out * dot(c, e) + (ring.up * dot(c, frame.z) + ring.radius * ring.out) * (u - from);
        let side = if frame.right_handed() { 1.0 } else { -1.0 };
        return [j * (u - from), m[0], m[1], m[2], flux * j * side, 1.0];
    }
    let mut sum = [0.0; 6];
    let (lo, hi, sign) = if from <= u { (from, u, 1.0) } else { (u, from, -1.0) };
    for w in surface.stops(0, [lo, hi]).windows(2) {
        rules.fine.each(w[0], w[1], |x, k| {
            let (p, du, dv) = surface.d1([x, v]);
            let (p, n) = (sub(p, about), cross(du, dv));
            let j = norm(n) * k;
            sum = added(sum, [j, p[0] * j, p[1] * j, p[2] * j, dot(p, n) * k, 0.0]);
        });
    }
    let mut sum = scaled(sum, sign);
    sum[5] = 1.0;
    sum
}

impl Shape {
    fn face_sums(&self, face: &Face, about: Vec3, rules: &Rules) -> FaceSums {
        let mut total = [0.0; 6];
        // The sums cannot be more exact than the places on the border are, and those are only as good as the size of the
        // numbers allows. Asking for more would halve the pieces for ever.
        let reach = face.wires.iter().flat_map(|w| &w.coedges).flat_map(|c| &c.track.uv).map(|&uv| dist(face.surface.point(uv), about)).fold(0.0, f64::max);
        let trust = Trust { floor: 1e-13 * (1.0 + reach * reach), pieces: std::cell::Cell::new(MOST_PIECES) };
        let from = face.wires.iter().flat_map(|w| &w.coedges).map(|c| c.track.first()[0]).fold(f64::INFINITY, f64::min);
        for c in face.wires.iter().flat_map(|w| &w.coedges) {
            let edge = &self.edges[c.edge];
            let at = |t: f64| -> Sums {
                let uv = c.track.at(&face.surface, edge.curve.as_ref(), t);
                let rise = match &edge.curve {
                    None => c.track.last()[1] - c.track.first()[1],
                    Some(curve) => {
                        // The slope of v along the edge: the part of the curve's direction that du cannot give.
                        let (_, du, dv) = face.surface.d1(uv);
                        let d = curve.d1(t).1;
                        let (a, b, e) = (dot(du, du), dot(du, dv), dot(dv, dv));
                        let det = a * e - b * b;
                        if det > 1e-14 * a * e { (dot(d, dv) * a - dot(d, du) * b) / det } else { dot(d, dv) / e.max(1e-300) }
                    }
                };
                if rise == 0.0 { [0.0; 6] } else { scaled(over_u(&face.surface, from, uv, about, rules), rise) }
            };
            let sign = if c.reversed { -1.0 } else { 1.0 };
            let stops = edge.curve.as_ref().map_or_else(|| vec![0.0, 1.0], |curve| curve.stops(edge.range));
            // An edge that lies a little off the surface rises along it not quite as its own direction says. What is
            // missing would leave the border open and the area hang on where u is counted from. It is made up stretch by
            // stretch, in short ones where it counts: in one sum for the whole edge, the parts of a divided edge would not
            // add up to the edge.
            let place = |t: f64| c.track.at(&face.surface, edge.curve.as_ref(), t);
            let mut sums = [0.0; 6];
            let mut start = c.track.first()[1];
            let mut left: Vec<(f64, f64, u32)> = stops.windows(2).rev().map(|w| (w[0], w[1], 0)).collect();
            while let Some((a, b, halved)) = left.pop() {
                let part = piece(&at, a, b, rules, &trust, 0);
                let end = if left.is_empty() { c.track.last()[1] } else { place(b)[1] };
                let missing = end - start - part[5];
                let mut more = [0.0; 6];
                if missing != 0.0 && missing.abs() < 1e-2 {
                    more = scaled(over_u(&face.surface, from, place((a + b) / 2.0), about, rules), missing);
                }
                if more[0].abs() > LUMP && halved < 3 {
                    left.extend([((a + b) / 2.0, b, halved + 1), (a, (a + b) / 2.0, halved + 1)]);
                    continue;
                }
                start = end;
                sums = added(sums, added(part, more));
            }
            total = added(total, scaled(sums, sign));
        }
        // Edges read from files end a hair apart, and those of a flat cut a little more. The gaps are closed, or each would
        // count with the whole width of the face. A leap by a whole turn, along a seam, is none.
        let small = face.surface.periods().map(|p| p.map_or(f64::INFINITY, |p| p / 8.0));
        for w in &face.wires {
            for (i, c) in w.coedges.iter().enumerate() {
                let next = &w.coedges[(i + 1) % w.coedges.len()];
                let (a, b) = (c.end(), next.start());
                let rise = b[1] - a[1];
                if rise != 0.0 && rise.abs() < small[1] && (b[0] - a[0]).abs() < small[0] {
                    total = added(total, scaled(over_u(&face.surface, from, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], about, rules), rise));
                }
            }
        }
        FaceSums { area: total[0], moment: [total[1], total[2], total[3]], flux: total[4] }
    }

    /// Area and centre of one face.
    pub fn face_area(&self, face: FaceId) -> (f64, Vec3) {
        let face = &self.faces[face];
        // Working from a point near the face keeps small faces far from the origin exact.
        let about = self.near_point(face);
        let rules = Rules { coarse: Gauss::new(), fine: Gauss::new() };
        let sums = self.face_sums(face, about, &rules);
        let centre = if sums.area.abs() > 1e-300 { along(about, sums.moment, 1.0 / sums.area) } else { about };
        (sums.area.abs(), centre)
    }

    /// The area of a face, below zero when its border goes round it the wrong way.
    pub(crate) fn signed_area(&self, face: FaceId) -> f64 {
        let face = &self.faces[face];
        self.face_sums(face, self.near_point(face), &Rules { coarse: Gauss::new(), fine: Gauss::new() }).area
    }

    fn near_point(&self, face: &Face) -> Vec3 {
        let uv = face.wires.iter().flat_map(|w| &w.coedges).map(|c| c.start()).next().unwrap_or([0.0; 2]);
        face.surface.point(uv)
    }

    /// The volume inside the shells. Without closed shells it is that of the cones from the middle of the faces, which
    /// says little; so it does in every kernel.
    pub fn volume(&self) -> f64 {
        self.volume_within(self.face_uses())
    }

    /// The hollows of a solid take away from it. Some files describe them inside out; those are turned over.
    pub(crate) fn turn_hollows(&mut self) {
        let hollows: Vec<ShellId> = self.solids.iter().flat_map(|s| s.shells.iter().skip(1).copied()).collect();
        for shell in hollows {
            let uses = self.shells[shell].faces.iter().map(|u| (u.face, self.faces[u.face].reversed != u.flipped));
            if self.volume_within(uses) > 0.0 {
                self.shells[shell].faces.iter_mut().for_each(|u| u.flipped = !u.flipped);
            }
        }
    }

    /// What the faces, each with whether it looks against its normal, enclose together.
    fn volume_within(&self, uses: impl Iterator<Item = (FaceId, bool)>) -> f64 {
        let rules = Rules { coarse: Gauss::new(), fine: Gauss::new() };
        let mut middle = [0.0; 3];
        let uses: Vec<(FaceId, bool)> = uses.collect();
        for &(i, _) in &uses {
            let [u, v] = self.parameter_range(i);
            middle = along(middle, self.faces[i].surface.point([(u[0] + u[1]) / 2.0, (v[0] + v[1]) / 2.0]), 1.0 / uses.len() as f64);
        }
        let sums = all_in_parallel(uses.len(), 6, |i| {
            let (f, reversed) = uses[i];
            self.face_sums(&self.faces[f], middle, &rules).flux * if reversed { -1.0 } else { 1.0 }
        });
        sums.into_iter().sum::<f64>() / 3.0
    }
}

/// So many halvings are enough for the borders of one face; a border that needs more is damaged, and is taken as it is.
const MOST_PIECES: usize = 4000;

/// An area made up at one place of an edge, mm2, above which the edge is looked at in shorter stretches.
const LUMP: f64 = 1e-4;

/// When two results count as the same.
struct Trust {
    floor: f64,
    /// Halvings left for the face.
    pieces: std::cell::Cell<usize>,
}

/// Integrates over a piece, halving it until two rules agree.
fn piece(at: &impl Fn(f64) -> Sums, a: f64, b: f64, rules: &Rules, trust: &Trust, depth: usize) -> Sums {
    let (mut rough, mut good, mut size) = ([0.0; 6], [0.0; 6], [0.0; 6]);
    rules.coarse.each(a, b, |t, k| rough = added(rough, scaled(at(t), k)));
    rules.fine.each(a, b, |t, k| {
        let s = scaled(at(t), k);
        good = added(good, s);
        size = std::array::from_fn(|i| size[i] + s[i].abs());
    });
    let agree = (0..6).all(|i| (good[i] - rough[i]).abs() <= 1e-10 * size[i] + trust.floor);
    if agree || depth >= 12 || trust.pieces.get() == 0 {
        return good;
    }
    trust.pieces.set(trust.pieces.get() - 1);
    let m = (a + b) / 2.0;
    added(piece(at, a, m, rules, trust, depth + 1), piece(at, m, b, rules, trust, depth + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_is_not_taken_for_shape() {
        // An integral that is nothing but the rounding of places some 300 mm away.
        let asked = std::cell::Cell::new(0);
        let at = |t: f64| {
            asked.set(asked.get() + 1);
            [((t * 1e15) as i64 % 7) as f64 * 1e-10; 6]
        };
        let trust = Trust { floor: 1e-13 * (1.0 + 300.0 * 300.0), pieces: std::cell::Cell::new(MOST_PIECES) };
        piece(&at, 0.0, 1.0, &Rules { coarse: Gauss::new(), fine: Gauss::new() }, &trust, 0);
        assert_eq!(asked.get(), 20);
    }
}
