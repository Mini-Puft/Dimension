//! Which part of its surface a face covers, asked by parameters.

use std::cell::Cell;

use crate::math::*;
use crate::parallel::all_in_parallel;
use crate::topology::*;

/// A nearly straight piece of the border in the parameters.
struct Piece {
    a: Vec2,
    b: Vec2,
    t: [f64; 2],
    bulge: f64,
    /// Wire and place in the wire; `None` for a piece that only closes a tiny gap.
    of: Option<(usize, usize)>,
    /// Closer than this many millimetres, the answer is `Border`.
    near: f64,
}

/// The parameter region of one face, ready for many questions.
pub struct Region<'a> {
    shape: &'a Shape,
    pub face: &'a Face,
    pieces: Vec<Piece>,
    pub u: [f64; 2],
    pub v: [f64; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    In,
    Out,
    /// On the border, or too close to it to be sure.
    Border,
}

/// How close to an exact border the answer is `Border`, in millimetres.
const NEAR: f64 = 1e-7;
/// How often bent pieces of border are halved at most for one question, one after the other and within each other. Sound
/// borders need a few dozen; pieces that still count as bent then lie on a damaged surface and are taken as straight.
const HALVINGS: Halvings = Halvings { all: 400, deep: 40 };

struct Halvings {
    all: usize,
    deep: usize,
}

impl Shape {
    /// How far each edge lies off the surfaces that meet there, in millimetres. Files keep the line where two curved
    /// surfaces meet as a fitted spline, often a thousandth of a millimetre off; between the two faces there is then
    /// a crack of that width.
    pub fn cracks(&self) -> Vec<f64> {
        let found = all_in_parallel(self.faces.len(), 32, |f| {
            let face = &self.faces[f];
            let mut found = Vec::new();
            for c in face.wires.iter().flat_map(|w| &w.coedges) {
                let Some(curve) = &self.edges[c.edge].curve else { continue };
                for t in c.track.t.windows(2) {
                    for k in [0.0, 0.2, 0.5, 0.8] {
                        let t = t[0] + (t[1] - t[0]) * k;
                        let q = face.surface.point(c.track.at(&face.surface, Some(curve), t));
                        found.push((c.edge, dist(curve.point(t), q)));
                    }
                }
            }
            found
        });
        let mut widest = vec![0.0_f64; self.edges.len()];
        for (edge, off) in found.into_iter().flatten() {
            widest[edge] = widest[edge].max(off);
        }
        widest
    }

    /// How far each corner lies off the edges that end in it and the surfaces of its faces, in millimetres. An edge may
    /// lie well off its faces halfway and still end exactly in its corner, so this says more than the cracks do.
    pub fn corner_gaps(&self) -> Vec<f64> {
        let mut widest = vec![0.0_f64; self.vertices.len()];
        let mut take = |v: VertexId, off: f64| widest[v] = widest[v].max(off);
        for edge in &self.edges {
            if let Some(curve) = &edge.curve {
                (0..2).for_each(|k| take(edge.ends[k], dist(self.vertices[edge.ends[k]], curve.point(edge.range[k]))));
            }
        }
        let found = all_in_parallel(self.faces.len(), 32, |f| {
            let face = &self.faces[f];
            let corners = face.wires.iter().flat_map(|w| &w.coedges).flat_map(|c| [(c.edge, 0, c.track.first()), (c.edge, 1, c.track.last())]);
            corners.map(|(e, k, uv)| (self.edges[e].ends[k], uv)).map(|(v, uv)| (v, dist(self.vertices[v], face.surface.point(uv)))).collect::<Vec<_>>()
        });
        found.into_iter().flatten().for_each(|(v, off)| take(v, off));
        widest
    }

    pub fn region(&self, face: FaceId) -> Region<'_> {
        self.region_with(face, &[])
    }

    /// The region with a border as wide as the `cracks` along its edges.
    pub fn region_with(&self, face: FaceId, cracks: &[f64]) -> Region<'_> {
        self.region_of(&self.faces[face], cracks)
    }

    /// The region of a face that need not be part of the shape, only its edges.
    pub fn region_of<'a>(&'a self, f: &'a Face, cracks: &[f64]) -> Region<'a> {
        let mut pieces = Vec::new();
        for (w, wire) in f.wires.iter().enumerate() {
            for (k, c) in wire.coedges.iter().enumerate() {
                let track = &c.track;
                let near = NEAR + 3.0 * cracks.get(c.edge).copied().unwrap_or(0.0);
                for i in 0..track.bulge.len() {
                    pieces.push(Piece { a: track.uv[i], b: track.uv[i + 1], t: [track.t[i], track.t[i + 1]], bulge: track.bulge[i], of: Some((w, k)), near });
                }
                let (end, next) = (c.end(), wire.coedges[(k + 1) % wire.coedges.len()].start());
                if end != next {
                    pieces.push(Piece { a: end, b: next, t: [0.0, 1.0], bulge: 0.0, of: None, near: NEAR });
                }
            }
        }
        let [u, v] = self.range_of(f);
        Region { shape: self, face: f, pieces, u, v }
    }

    /// The least and greatest u and v on the border of a face.
    pub fn parameter_range(&self, face: FaceId) -> [[f64; 2]; 2] {
        self.range_of(&self.faces[face])
    }

    fn range_of(&self, f: &Face) -> [[f64; 2]; 2] {
        let reach = |axis: usize| {
            let mut out = [f64::INFINITY, f64::NEG_INFINITY];
            for c in f.wires.iter().flat_map(|w| &w.coedges) {
                let r = c.track.reach(&f.surface, self.edges[c.edge].curve.as_ref(), axis);
                out = [out[0].min(r[0]), out[1].max(r[1])];
            }
            out
        };
        *f.range.0.get_or_init(|| [reach(0), reach(1)])
    }
}

impl Region<'_> {
    pub fn side(&self, uv: Vec2) -> Side {
        self.look(uv).0
    }

    /// The whole turns to add to `uv` to be where the border of the face goes round it; `None` when it is not inside.
    pub fn turn_of(&self, uv: Vec2) -> Option<Vec2> {
        self.look(uv).1
    }

    fn look(&self, uv: Vec2) -> (Side, Option<Vec2>) {
        let (_, du, dv) = self.face.surface.d1(uv);
        // Lengths in millimetres per unit of u and v, to judge nearness.
        let scale = [norm(du), norm(dv)];
        let left = Cell::new(HALVINGS.all);
        let mut odd = false;
        let mut turn = None;
        let periods = self.face.surface.periods();
        // A periodic parameter is looked up in every turn the face reaches into.
        let turns = |axis: usize, range: [f64; 2]| match periods[axis] {
            None => (0, 0, 0.0),
            Some(p) => (((range[0] - uv[axis]) / p - 1e-6).ceil() as i64, ((range[1] - uv[axis]) / p + 1e-6).floor() as i64, p),
        };
        let (iu, ju, pu) = turns(0, self.u);
        let (iv, jv, pv) = turns(1, self.v);
        for i in iu..=ju {
            for j in iv..=jv {
                let q = [uv[0] + i as f64 * pu, uv[1] + j as f64 * pv];
                let mut within = false;
                for piece in &self.pieces {
                    match self.crosses(piece, q, scale, &left, HALVINGS.deep) {
                        None => return (Side::Border, None),
                        Some(crossed) => within ^= crossed,
                    }
                }
                odd ^= within;
                if within {
                    turn = Some([i as f64 * pu, j as f64 * pv]);
                }
            }
        }
        if odd { (Side::In, turn) } else { (Side::Out, None) }
    }

    /// Whether the line from `q` towards greater u crosses the piece. `None` when `q` is on it.
    fn crosses(&self, piece: &Piece, q: Vec2, scale: [f64; 2], left: &Cell<usize>, deeper: usize) -> Option<bool> {
        let (a, b, bulge) = (piece.a, piece.b, piece.bulge);
        let slack = scale.map(|s| bulge + piece.near / s.max(1e-9));
        if q[1] < a[1].min(b[1]) - slack[1] || q[1] > a[1].max(b[1]) + slack[1] || q[0] > a[0].max(b[0]) + slack[0] {
            return Some(false);
        }
        let between = (a[1] <= q[1]) != (b[1] <= q[1]);
        if q[0] < a[0].min(b[0]) - slack[0] {
            return Some(between);
        }
        if left.get() > 0 && deeper > 0 && bulge * scale[0].max(scale[1]) > NEAR * 0.1 {
            left.set(left.get() - 1);
            // The true line decides: look at the two halves. How far each leaves its own chord is measured afresh,
            // because the halves of an S-bend are bent as much as the whole.
            let (w, k) = piece.of?;
            let c = &self.face.wires[w].coedges[k];
            let curve = self.shape.edges[c.edge].curve.as_ref();
            let [t0, t1] = piece.t;
            let at = |k: f64| c.track.at(&self.face.surface, curve, t0 + (t1 - t0) * k);
            let (m, t) = (at(0.5), (t0 + t1) / 2.0);
            let half = |a: Vec2, b: Vec2, t: [f64; 2], begin: f64| {
                let off = |k: f64| {
                    let p = at(begin + k / 2.0);
                    (p[0] - a[0] - (b[0] - a[0]) * k).abs().max((p[1] - a[1] - (b[1] - a[1]) * k).abs())
                };
                Piece { a, b, t, bulge: (2.0 * off(0.25).max(off(0.5)).max(off(0.75))).max(bulge / 32.0), ..*piece }
            };
            let first = self.crosses(&half(a, m, [t0, t], 0.0), q, scale, left, deeper - 1)?;
            let second = self.crosses(&half(m, b, [t, t1], 0.5), q, scale, left, deeper - 1)?;
            return Some(first != second);
        }
        let (along, off) = ([(b[0] - a[0]) * scale[0], (b[1] - a[1]) * scale[1]], [(q[0] - a[0]) * scale[0], (q[1] - a[1]) * scale[1]]);
        let k = ((along[0] * off[0] + along[1] * off[1]) / (along[0].powi(2) + along[1].powi(2)).max(1e-300)).clamp(0.0, 1.0);
        let seam_or_pole = piece.of.is_none_or(|(w, k)| self.is_inner(w, k));
        if !seam_or_pole && (off[0] - along[0] * k).hypot(off[1] - along[1] * k) < piece.near {
            return None;
        }
        Some(between && a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) > q[0])
    }

    /// Whether the piece is a seam or a pole, across which the face goes on.
    fn is_inner(&self, wire: usize, place: usize) -> bool {
        let edge = self.face.wires[wire].coedges[place].edge;
        self.shape.edges[edge].curve.is_none() || self.shape.is_seam(self.face, edge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_border_that_never_straightens_comes_to_an_end() {
        let block = Shape::block([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [10.0; 3]).unwrap();
        let region = block.region(0);
        let edge = region.pieces.iter().position(|p| p.of.is_some()).unwrap();
        let bent = Piece { bulge: 1e300, ..region.pieces[edge] };
        let left = Cell::new(HALVINGS.all);
        region.crosses(&bent, [5.0, 5.0], [1.0; 2], &left, HALVINGS.deep);
        assert_eq!(left.get(), 0);
    }
}
