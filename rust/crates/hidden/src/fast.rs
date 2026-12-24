//! Hidden lines from a mesh: less exact, but quick for assemblies with many thousands of faces.
//!
//! Lines are the sharp edges of the mesh and the places where it turns from the viewer. Every line is cut where a
//! triangle in front of it begins and ends.

use dimension_solid::{Mesh, Shape};
use rustc_hash::FxHashMap;

use crate::form::Form;
use crate::grid::Grid;
use crate::many::each;
use crate::model::{Kind, Model};
use crate::vec::*;
use crate::{Lines, ViewError};

const NONE: u32 = u32::MAX;

struct Side {
    ends: [usize; 2],
    /// The triangles that meet here.
    of: [u32; 2],
    kind: Kind,
}

/// A mesh made ready for looking at it, from as many sides as wanted.
pub struct FastModel {
    points: Vec<V3>,
    corners: Vec<[usize; 3]>,
    /// By triangle: the solid it belongs to, and whether it can be seen from behind.
    solid: Vec<usize>,
    open: Vec<bool>,
    face: Vec<u32>,
    curved: Vec<bool>,
    /// By triangle: which way the shape itself points at its corners. On a cylinder the triangles lean a little, so
    /// that by themselves a wall seen end-on would be full of outlines.
    normals: Vec<[V3; 3]>,
    sides: Vec<Side>,
    /// How far the mesh may lie off the shape.
    deflection: f64,
}

struct Tri {
    p: [V2; 3],
    /// The depth at a place is `z[0] + z[1] x + z[2] y`.
    z: V3,
    top: f64,
    solid: usize,
    face: u32,
    /// How far it may lie in front or behind the shape along the sight: more, the steeper it is seen.
    off: f64,
}

/// Within one solid the mesh has no gaps, so a triangle need lie in front by no more than rounding.
const FRONT: f64 = 1e-4;
/// What a mesh may be off, in deflections: once for the line and once for the triangle, and a little to spare.
const OFF: f64 = 2.5;
/// Triangles seen steeper than this are not trusted any less.
const STEEP: f64 = 0.05;
/// Leaning by less than this a triangle is seen edge-on.
const LEAN: f64 = 1e-6;

impl FastModel {
    /// Meshes the shape: points leave it by no more than `deflection` millimetres, and curves turn by no more than
    /// `angular` radians between two points.
    pub fn new(shape: &Shape, deflection: f64, angular: f64) -> FastModel {
        FastModel::of(&Model::new(shape), shape.mesh(deflection, angular), deflection)
    }

    /// From a mesh already made of the shape with this deflection.
    pub fn of(model: &Model, mesh: Mesh, deflection: f64) -> FastModel {
        let shape = model.shape;
        // The edges between each pair of faces.
        let mut between: FxHashMap<[usize; 2], Vec<usize>> = FxHashMap::default();
        for (e, facts) in model.edges.iter().enumerate() {
            if let [a, b] = facts.uses[..] {
                between.entry([a.face.min(b.face), a.face.max(b.face)]).or_default().push(e);
            }
        }
        let mut at: FxHashMap<[usize; 2], usize> = FxHashMap::default();
        let mut sides: Vec<Side> = Vec::new();
        for (t, c) in mesh.corners.iter().enumerate() {
            for k in 0..3 {
                let ends = [c[k].min(c[(k + 1) % 3]), c[k].max(c[(k + 1) % 3])];
                let i = *at.entry(ends).or_insert_with(|| {
                    sides.push(Side { ends, of: [NONE; 2], kind: Kind::Sharp });
                    sides.len() - 1
                });
                let of = &mut sides[i].of;
                if of[0] == NONE {
                    of[0] = t as u32;
                } else {
                    of[1] = t as u32;
                }
            }
        }
        for side in sides.iter_mut().filter(|s| s.of[1] != NONE) {
            let [f, g] = side.of.map(|t| mesh.faces[t as usize] - 1);
            side.kind = if f == g {
                Kind::Within
            } else {
                let edges = between.get(&[f.min(g), f.max(g)]).map_or(&[][..], Vec::as_slice);
                let kinds = |k: usize| model.edges[edges[k]].kind;
                match edges.len() {
                    0 => Kind::Sharp,
                    n if (1..n).all(|k| kinds(k) == kinds(0)) => kinds(0),
                    // Two faces may meet smoothly here and sharply there: the nearest edge tells.
                    n => {
                        let middle = mul(add(mesh.points[side.ends[0]], mesh.points[side.ends[1]]), 0.5);
                        let far = |k: usize| {
                            let edge = &shape.edges[edges[k]];
                            let [a, b] = edge.range;
                            edge.curve.as_ref().map_or(f64::INFINITY, |c| (0..=40).map(|i| dist(c.point(a + (b - a) * i as f64 / 40.0), middle)).fold(f64::INFINITY, f64::min))
                        };
                        (0..n).min_by(|&a, &b| far(a).total_cmp(&far(b))).map_or(Kind::Sharp, kinds)
                    }
                }
            };
        }
        let normals = each(mesh.corners.len(), |t| {
            let q = mesh.corners[t].map(|i| mesh.points[i]);
            let face = mesh.faces[t] - 1;
            match model.faces[face].form {
                Form::Free => {
                    let surface = &shape.faces[face].surface;
                    q.map(|p| surface.normal(surface.invert(p, None)))
                }
                form => q.map(|p| form.normal(p)),
            }
        });
        FastModel {
            normals,
            solid: mesh.faces.iter().map(|&f| model.faces[f - 1].solid).collect(),
            open: mesh.faces.iter().map(|&f| model.faces[f - 1].open).collect(),
            face: mesh.faces.iter().map(|&f| f as u32).collect(),
            curved: mesh.faces.iter().map(|&f| !matches!(model.faces[f - 1].form, Form::Plane { .. })).collect(),
            points: mesh.points,
            corners: mesh.corners,
            sides,
            deflection,
        }
    }

    /// The lines of one view as separate short pieces, seen from `eye` with `right` across the paper.
    pub fn lines(&self, eye: V3, right: V3, smooth: bool) -> Result<Lines<[V2; 2]>, ViewError> {
        let view = View::new(eye, right).ok_or_else(ViewError::directions)?;
        let points: Vec<V3> = self.points.iter().map(|&p| view.turn(p)).collect();
        let leans = each(self.corners.len(), |t| {
            if self.normals[t].iter().all(|&n| dot(n, view.z).abs() <= LEAN * norm(n)) {
                return 0.0;
            }
            let q = self.corners[t].map(|i| points[i]);
            let n = cross(sub(q[1], q[0]), sub(q[2], q[0]));
            if n[2].abs() <= LEAN * norm(n) { 0.0 } else { n[2] }
        });
        let facing: Vec<bool> = leans.iter().map(|&l| l > 0.0).collect();
        // What can hide something: on a solid the triangles that face the viewer, of a loose shell all.
        let mut tris: Vec<Tri> = Vec::new();
        for (t, c) in self.corners.iter().enumerate() {
            let q = c.map(|i| points[i]);
            let n = cross(sub(q[1], q[0]), sub(q[2], q[0]));
            if facing[t] || (self.open[t] && leans[t] < 0.0) {
                let (b, c) = (-n[0] / n[2], -n[1] / n[2]);
                let mut p = q.map(flat);
                if n[2] < 0.0 {
                    p.swap(1, 2);
                }
                tris.push(Tri { p, z: [q[0][2] - b * q[0][0] - c * q[0][1], b, c], top: q[0][2].max(q[1][2]).max(q[2][2]), solid: self.solid[t], face: self.face[t], off: if self.curved[t] { OFF * self.deflection * norm(n) / n[2].abs().max(STEEP * norm(n)) } else { FRONT } });
            }
        }
        let boxes: Vec<[V2; 2]> = tris.iter().map(|t| [0, 1].map(|m| [0, 1].map(|k| if m == 0 { t.p[0][k].min(t.p[1][k]).min(t.p[2][k]) - 1e-6 } else { t.p[0][k].max(t.p[1][k]).max(t.p[2][k]) + 1e-6 }))).collect();
        let grid = Grid::new(&boxes);
        // Sharp edges first, then outlines, as the exact method has them.
        let front = |t: u32| t != NONE && facing[t as usize];
        let turns = |s: &Side| front(s.of[0]) != front(s.of[1]);
        let mut wanted: Vec<(&Side, bool)> = self.sides.iter().filter(|s| s.kind == Kind::Sharp).map(|s| (s, false)).collect();
        for s in self.sides.iter().filter(|s| s.kind != Kind::Sharp) {
            if turns(s) {
                wanted.push((s, false));
            } else if smooth && s.kind == Kind::Smooth {
                wanted.push((s, true));
            }
        }
        let cut = each(wanted.len(), |i| {
            let (side, _) = wanted[i];
            self.hidden(side, side.ends.map(|k| points[k]), &tris, &boxes, &grid)
        });
        let mut out = Lines::default();
        for (&(side, tangent), hidden) in wanted.iter().zip(cut) {
            let [p, q] = side.ends.map(|k| flat(points[k]));
            let mut put = |from: f64, to: f64, covered: bool| {
                let l = [from, to].map(|t| [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
                if (l[1][0] - l[0][0]).abs() + (l[1][1] - l[0][1]).abs() > 1e-6 {
                    match (tangent, covered) {
                        (true, true) => {}
                        (true, false) => out.smooth.push(l),
                        (false, true) => out.hidden.push(l),
                        (false, false) => out.visible.push(l),
                    }
                }
            };
            let mut from = 0.0;
            for [a, b] in hidden {
                put(from, a, false);
                put(a, b, true);
                from = b;
            }
            put(from, 1.0, false);
        }
        Ok(out)
    }

    /// The stretches of a line, from 0 to 1, that lie behind a triangle.
    fn hidden(&self, side: &Side, line: [V3; 2], tris: &[Tri], boxes: &[[V2; 2]], grid: &Grid) -> Vec<[f64; 2]> {
        let [p, q] = line;
        let solid = self.solid[side.of[0] as usize];
        let own = side.of.map(|t| if t == NONE { 0 } else { self.face[t as usize] });
        let (lo, hi) = ([0, 1].map(|k| p[k].min(q[k])), [0, 1].map(|k| p[k].max(q[k])));
        let length = dist2(flat(p), flat(q));
        let mut found: Vec<[f64; 2]> = Vec::new();
        let mut near = Vec::new();
        if length < 1e-7 {
            return found;
        }
        grid.meeting([lo, hi], &mut near);
        for &i in &near {
            let (t, b) = (&tris[i as usize], &boxes[i as usize]);
            if t.top <= p[2].min(q[2]) || (0..2).any(|k| b[0][k] > hi[k] || b[1][k] < lo[k]) {
                continue;
            }
            // Two bodies that touch are meshed apart from each other and may cross by as much as both are off. The same
            // goes for the line and its own faces: a chord along the border of a face can dip under the next triangles.
            let gap = if t.solid == solid && !own.contains(&t.face) { FRONT } else { t.off };
            let (mut from, mut to) = (0.0_f64, 1.0_f64);
            // Keeps the part where a value that runs evenly from `a` to `b` is not negative.
            let mut keep = |a: f64, b: f64| {
                if a < 0.0 && b < 0.0 {
                    to = -1.0;
                } else if a < 0.0 {
                    from = from.max(a / (a - b));
                } else if b < 0.0 {
                    to = to.min(a / (a - b));
                }
            };
            let above = |s: V3| t.z[0] + t.z[1] * s[0] + t.z[2] * s[1] - s[2] - gap;
            keep(above(p), above(q));
            for k in 0..3 {
                let (a, d) = (t.p[k], sub2(t.p[(k + 1) % 3], t.p[k]));
                // Counted in when it lies on the border, as with the exact method.
                let slack = 1e-7 * norm2(d);
                keep(cross2(d, sub2(flat(p), a)) + slack, cross2(d, sub2(flat(q), a)) + slack);
            }
            if to > from {
                found.push([from, to]);
            }
        }
        found.sort_by(|a, b| a[0].total_cmp(&b[0]));
        // Triangles side by side make one stretch; a crack between them is none.
        let crack = 1e-5 / length;
        let mut out: Vec<[f64; 2]> = Vec::new();
        for f in found {
            match out.last_mut() {
                Some(last) if f[0] <= last[1] + crack => last[1] = last[1].max(f[1]),
                _ => out.push(f),
            }
        }
        out.retain(|s| s[1] - s[0] > crack);
        out
    }
}

/// Lines from a mesh of the shape, see `FastModel`.
pub fn hidden_lines_fast(shape: &Shape, deflection: f64, angular: f64, eye: V3, right: V3, smooth: bool) -> Result<Lines<[V2; 2]>, ViewError> {
    FastModel::new(shape, deflection, angular).lines(eye, right, smooth)
}
