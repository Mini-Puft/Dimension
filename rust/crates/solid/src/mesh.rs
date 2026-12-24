//! Triangles that stand in for a shape, for fast pictures.
//!
//! Every edge is divided once and all faces that meet there use the same points, so the mesh has no cracks. Each face
//! is triangulated in its parameters, stretched so that lengths there are about those in space, and gets more points
//! inside until no triangle side leaves the surface by more than the deflection.

use rustc_hash::{FxHashMap, FxHashSet};
use spade::handles::FixedVertexHandle;
use spade::{ConstrainedDelaunayTriangulation, HasPosition, Point2, PositionInTriangulation, Triangulation};

use crate::curve::Curve;
use crate::math::*;
use crate::parallel::in_parallel;
use crate::surface::Surface;
use crate::topology::*;

#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub points: Vec<Vec3>,
    /// Corners of the triangles, turning so that the normal points out of the part.
    pub corners: Vec<[usize; 3]>,
    /// The face each triangle belongs to, numbered from 1.
    pub faces: Vec<usize>,
    /// Faces that could not be triangulated, numbered from 1.
    pub failed: Vec<usize>,
}

impl Mesh {
    pub fn triangles(&self) -> Vec<[Vec3; 3]> {
        self.corners.iter().map(|t| t.map(|i| self.points[i])).collect()
    }

    pub fn volume(&self) -> f64 {
        let o = self.points.first().copied().unwrap_or_default();
        self.triangles().iter().map(|[a, b, c]| dot(sub(*a, o), cross(sub(*b, o), sub(*c, o)))).sum::<f64>() / 6.0
    }

    /// Whether every side of a triangle is met by as many sides that run the other way: no gaps, nothing turned over.
    pub fn is_closed(&self) -> bool {
        let mut sides: FxHashMap<[usize; 2], i32> = FxHashMap::default();
        for t in &self.corners {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                *sides.entry([a.min(b), a.max(b)]).or_default() += if a < b { 1 } else { -1 };
            }
        }
        sides.values().all(|&n| n == 0)
    }
}

/// Curved edges get at least this many pieces for a whole turn, whatever the angle asked for.
const COARSEST: f64 = std::f64::consts::FRAC_PI_2;
/// Rounds of putting points into a face before it is taken as it is.
const ROUNDS: usize = 24;
/// Rounds of dividing edges further, when their straight pieces cross in the parameters of a face.
const ATTEMPTS: usize = 10;
/// An edge in more pieces than this is not divided further: its border is damaged, not tight.
const MOST_PIECES: usize = 2000;

/// Places of one vertex in a face that lie closer than this, in millimetres, are one. Edges read from files end a hair
/// apart, which must not make their pieces cross.
const NEAR: f64 = 1e-3;

/// More points than this are not put into one face, however rough it stays: a ball of 4 m needs so many for 0.2 mm.
/// Damaged files ask for millions.
const MOST_POINTS: usize = 30_000;

#[derive(Clone, Copy)]
struct Limits {
    deflection: f64,
    angular: f64,
}

/// A corner in the stretched parameters.
struct Corner {
    at: Point2<f64>,
    id: usize,
}

impl HasPosition for Corner {
    type Scalar = f64;
    fn position(&self) -> Point2<f64> {
        self.at
    }
}

type Net = ConstrainedDelaunayTriangulation<Corner>;

impl Shape {
    /// A mesh that leaves the shape by no more than `deflection` millimetres, and turns by no more than `angular`
    /// radians from one point of a curve to the next.
    pub fn mesh(&self, deflection: f64, angular: f64) -> Mesh {
        let limits = Limits { deflection: deflection.max(1e-6), angular: angular.clamp(1e-3, COARSEST) };
        let mut steps: Vec<Vec<f64>> = self.edges.iter().map(|e| divide(e, limits)).collect();
        // What each face gives: points of its own, and corners; numbers below the first refer to points of edges.
        let mut done: Vec<Option<FaceNet>> = (0..self.faces.len()).map(|_| None).collect();
        let mut last = false;
        for attempt in 1..=ATTEMPTS {
            last |= attempt == ATTEMPTS;
            let mut crossed: FxHashSet<EdgeId> = FxHashSet::default();
            let shared = Shared { first: first_ids(self, &steps), points: edge_points(self, &steps), steps: &steps };
            let open: Vec<FaceId> = (0..self.faces.len()).filter(|&i| done[i].is_none()).collect();
            for (i, net) in in_parallel(&open, 16, |i| self.face_net(&self.faces[i], &shared, limits, last)) {
                match net {
                    Ok(net) => done[i] = Some(net),
                    Err(edges) => crossed.extend(edges),
                }
            }
            if crossed.is_empty() || last {
                break;
            }
            let before = first_ids(self, &steps);
            last = true;
            for &e in &crossed {
                if steps[e].len() <= MOST_PIECES {
                    steps[e] = halved(&steps[e]);
                    last = false;
                }
            }
            let after = first_ids(self, &steps);
            for (i, face) in self.faces.iter().enumerate() {
                if face.wires.iter().flat_map(|w| &w.coedges).any(|c| crossed.contains(&c.edge)) {
                    done[i] = None;
                }
            }
            // The points of all edges were counted anew; faces that keep their triangles must speak of the new numbers.
            let shared = [before[self.edges.len()], after[self.edges.len()]];
            for id in done.iter_mut().flatten().flat_map(|net| &mut net.corners).flatten() {
                *id = if *id >= shared[0] {
                    *id - shared[0] + shared[1]
                } else if *id >= self.vertices.len() {
                    let e = before.partition_point(|&f| f <= *id) - 1;
                    *id - before[e] + after[e]
                } else {
                    *id
                };
            }
        }
        self.assemble(&steps, done)
    }

    fn assemble(&self, steps: &[Vec<f64>], nets: Vec<Option<FaceNet>>) -> Mesh {
        let first = first_ids(self, steps);
        let mut mesh = Mesh { points: self.vertices.clone(), ..Mesh::default() };
        for (edge, t) in self.edges.iter().zip(steps) {
            if let Some(curve) = &edge.curve {
                mesh.points.extend(t[1..t.len() - 1].iter().map(|&t| curve.point(t)));
            }
        }
        let shared = first[self.edges.len()];
        debug_assert_eq!(shared, mesh.points.len());
        let mut turned: Vec<Vec<bool>> = vec![Vec::new(); self.faces.len()];
        for (f, reversed) in self.face_uses() {
            turned[f].push(reversed);
        }
        for (i, net) in nets.into_iter().enumerate() {
            let Some(net) = net else {
                mesh.failed.push(i + 1);
                continue;
            };
            let begin = mesh.points.len();
            mesh.points.extend(net.points);
            for &reversed in &turned[i] {
                for t in &net.corners {
                    let mut t = t.map(|c| if c >= shared { c - shared + begin } else { c });
                    if reversed {
                        t.swap(1, 2);
                    }
                    mesh.corners.push(t);
                    mesh.faces.push(i + 1);
                }
            }
        }
        mesh
    }

    /// Triangulates one face, or names the edges whose straight pieces cross others. On the last attempt pieces that
    /// cover each other are let pass.
    fn face_net(&self, face: &Face, all: &Shared, limits: Limits, last: bool) -> Result<FaceNet, FxHashSet<EdgeId>> {
        let surface = &face.surface;
        let Shared { first, steps, .. } = all;
        let stretch = stretch(face);
        let mut net = Net::new();
        // Straight pieces of the border and how often each is walked; a slit walked twice does not divide the face.
        let mut border: FxHashMap<[FixedVertexHandle; 2], (usize, EdgeId, bool)> = FxHashMap::default();
        let every: FxHashSet<EdgeId> = face.wires.iter().flat_map(|w| &w.coedges).map(|c| c.edge).collect();
        let mut known_corners: FxHashMap<usize, Vec<(Point2<f64>, FixedVertexHandle)>> = FxHashMap::default();
        for wire in &face.wires {
            let mut chain: Vec<(FixedVertexHandle, EdgeId)> = Vec::new();
            for c in &wire.coedges {
                let edge = &self.edges[c.edge];
                let t = &steps[c.edge];
                let id = |k: usize| match k {
                    0 => edge.ends[0],
                    _ if k == t.len() - 1 => edge.ends[1],
                    _ if edge.curve.is_none() => edge.ends[0],
                    _ => first[c.edge] + k - 1,
                };
                // The last point is the first of the next edge.
                for n in 0..t.len() - 1 {
                    let k = if c.reversed { t.len() - 1 - n } else { n };
                    let uv = c.track.at(surface, edge.curve.as_ref(), t[k]);
                    let (at, id) = (place(uv, stretch), id(k));
                    let known = known_corners.entry(id).or_default();
                    let handle = match known.iter().find(|k| (k.0.x - at.x).hypot(k.0.y - at.y) < NEAR) {
                        Some(k) => k.1,
                        None => net.insert(Corner { at, id }).map_err(|_| every.clone())?,
                    };
                    known.push((at, handle));
                    chain.push((handle, c.edge));
                }
            }
            for (i, &(a, edge)) in chain.iter().enumerate() {
                let b = chain[(i + 1) % chain.len()].0;
                if a != b {
                    border.entry([a.min(b), a.max(b)]).or_insert((0, edge, a < b)).0 += 1;
                }
            }
        }
        let mut crossed: FxHashSet<EdgeId> = FxHashSet::default();
        // Points of the face itself. The first are crossings of its border that no dividing could part: where edges
        // meet at a very flat angle in a corner that is known loosely. The mesh has a hair-thin gap there, but the face
        // is not missing.
        let own = std::cell::RefCell::new(Vec::new());
        for (&[a, b], &(_, edge, _)) in &border {
            if !net.can_add_constraint(a, b) {
                if last {
                    net.add_constraint_and_split(a, b, |at| {
                        let mut own = own.borrow_mut();
                        own.push(surface.point([at.x / stretch[0], at.y / stretch[1]]));
                        Corner { at, id: all.points.len() + own.len() - 1 }
                    });
                    continue;
                }
                crossed.insert(edge);
                if crossed.len() == every.len() {
                    break; // more cannot be found
                }
                // The piece it runs into must give way as well.
                for hit in spade::LineIntersectionIterator::new_from_handles(&net, a, b) {
                    if let spade::Intersection::EdgeIntersection(e) = hit {
                        let [p, q] = e.vertices().map(|v| v.fix());
                        crossed.extend(border.get(&[p.min(q), p.max(q)]).map(|b| b.1));
                    }
                }
                continue;
            }
            net.add_constraint(a, b);
        }
        if !crossed.is_empty() {
            // Straight edges on a flat face cannot be helped by dividing them; curved ones near them can.
            return Err(crossed);
        }
        let slits: FxHashSet<[FixedVertexHandle; 2]> = border.iter().filter(|(_, b)| b.0 % 2 == 0).map(|(k, _)| *k).collect();
        // The face lies to the left of its border. Where edges run close together their straight pieces may cover each
        // other or change sides; divided they part.
        if !last {
            let inside = inner_faces(&net, &slits);
            let bent = |e: EdgeId| self.edges[e].curve.as_ref().is_some_and(|c| !matches!(c, Curve::Line { .. }));
            let is_wrong = |[a, b]: [FixedVertexHandle; 2], forward: bool| {
                let [a, b] = if forward { [a, b] } else { [b, a] };
                net.get_edge_from_neighbors(a, b).is_none_or(|e| !e.face().as_inner().is_some_and(|f| inside[f.fix().index()]))
            };
            let wrong: FxHashSet<EdgeId> = border.iter().filter(|(k, b)| b.0 == 1 && is_wrong(**k, b.2)).map(|(_, b)| b.1).collect();
            // Of the two edges in conflict one at least is bent, and both are divided.
            if wrong.iter().any(|&e| bent(e)) {
                return Err(wrong);
            }
        }
        let mut points: Vec<Vec3> = own.into_inner();
        if !matches!(surface, Surface::Plane { .. }) {
            refine(surface, &mut net, stretch, &slits, limits, &mut points, &all.points);
        }
        let mut corners = Vec::new();
        let inside = inner_faces(&net, &slits);
        for f in net.inner_faces().filter(|f| inside[f.fix().index()]) {
            let t = f.vertices().map(|v| v.data().id);
            // At a pole several corners are one point.
            if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
                corners.push(t);
            }
        }
        Ok(FaceNet { points, corners })
    }
}

/// What the faces need to know of the divided edges.
struct Shared<'a> {
    steps: &'a [Vec<f64>],
    /// The number of the first inner point of each edge.
    first: Vec<usize>,
    points: Vec<Vec3>,
}

/// Puts points into the face where a side of a triangle or its middle is too far off the surface.
fn refine(surface: &Surface, net: &mut Net, stretch: Vec2, slits: &FxHashSet<[FixedVertexHandle; 2]>, limits: Limits, points: &mut Vec<Vec3>, known: &[Vec3]) {
    let shared = known.len();
    let back = |p: Point2<f64>| [p.x / stretch[0], p.y / stretch[1]];
    // Normals at the corners, and the sides and triangles that were close enough already.
    let mut normals: Vec<Vec3> = Vec::new();
    let mut good_sides: FxHashSet<[FixedVertexHandle; 2]> = FxHashSet::default();
    let mut good_triangles: FxHashSet<[FixedVertexHandle; 3]> = FxHashSet::default();
    for _ in 0..ROUNDS {
        normals.extend(net.vertices().skip(normals.len()).map(|v| surface.normal(back(v.position()))));
        let inside = inner_faces(net, slits);
        let mut divided = vec![false; inside.len()];
        let at = |id: usize| if id >= shared { points[id - shared] } else { known[id] };
        let mut wanted: Vec<(Vec2, Vec3)> = Vec::new();
        for e in net.undirected_edges() {
            let ends = key(e.vertices().map(|v| v.fix()));
            if good_sides.contains(&ends) || e.is_constraint_edge() && !slits.contains(&ends) {
                continue;
            }
            let sides = [e.as_directed().face(), e.as_directed().rev().face()];
            let sides = sides.map(|f| f.as_inner().map(|f| f.fix().index()).filter(|&i| inside[i]));
            if sides == [None; 2] || sides.iter().flatten().any(|&i| divided[i]) {
                continue;
            }
            let [a, b] = e.vertices().map(|v| (v.position(), v.data().id));
            let (pa, pb) = (at(a.1), at(b.1));
            let chord = sub(pb, pa);
            let size = norm(chord);
            let middle = back(Point2::new((a.0.x + b.0.x) / 2.0, (a.0.y + b.0.y) / 2.0));
            let p = surface.point(middle);
            let off = if size > 1e-12 { norm(cross(sub(p, pa), chord)) / size } else { dist(p, pa) };
            let turn = dot(normals[ends[0].index()], normals[ends[1].index()]);
            let bent = size > limits.deflection * 0.1 && turn < (limits.angular * 1.05).cos() - 1e-9;
            if off > limits.deflection || bent {
                for &i in sides.iter().flatten() {
                    divided[i] = true;
                }
                wanted.push((middle, p));
            } else {
                good_sides.insert(ends);
            }
        }
        for f in net.inner_faces().filter(|f| inside[f.fix().index()] && !divided[f.fix().index()]) {
            let name = f.vertices().map(|v| v.fix());
            if good_triangles.contains(&name) {
                continue;
            }
            let [a, b, c] = f.vertices().map(|v| (v.position(), at(v.data().id)));
            let Some(n) = unit(cross(sub(b.1, a.1), sub(c.1, a.1))) else { continue };
            let middle = back(Point2::new((a.0.x + b.0.x + c.0.x) / 3.0, (a.0.y + b.0.y + c.0.y) / 3.0));
            let p = surface.point(middle);
            if dot(sub(p, a.1), n).abs() > limits.deflection {
                wanted.push((middle, p));
            } else {
                good_triangles.insert(name);
            }
        }
        if wanted.is_empty() || points.len() > MOST_POINTS {
            break;
        }
        for (uv, p) in wanted {
            let id = shared + points.len();
            let place = place(uv, stretch);
            let taken = matches!(net.locate(place), PositionInTriangulation::OnVertex(_));
            if !taken && net.insert(Corner { at: place, id }).is_ok() {
                points.push(p);
            }
        }
    }
}

struct FaceNet {
    points: Vec<Vec3>,
    corners: Vec<[usize; 3]>,
}

/// Where a point of the face lies in the triangulation. That refuses numbers which are hardly but not quite zero, as
/// files have them from rounding.
fn place(uv: Vec2, stretch: Vec2) -> Point2<f64> {
    let [x, y] = [0, 1].map(|k| uv[k] * stretch[k]).map(|x| if x.abs() < 1e-30 { 0.0 } else { x });
    Point2::new(x, y)
}

fn key([a, b]: [FixedVertexHandle; 2]) -> [FixedVertexHandle; 2] {
    [a.min(b), a.max(b)]
}

/// The number of the first inner point of each edge; vertices come before. The last entry counts them all.
fn first_ids(shape: &Shape, steps: &[Vec<f64>]) -> Vec<usize> {
    let mut next = shape.vertices.len();
    let mut first = Vec::with_capacity(steps.len() + 1);
    for (edge, t) in shape.edges.iter().zip(steps) {
        first.push(next);
        next += if edge.curve.is_some() { t.len() - 2 } else { 0 };
    }
    first.push(next);
    first
}

fn edge_points(shape: &Shape, steps: &[Vec<f64>]) -> Vec<Vec3> {
    let mut points = shape.vertices.clone();
    for (edge, t) in shape.edges.iter().zip(steps) {
        if let Some(curve) = &edge.curve {
            points.extend(t[1..t.len() - 1].iter().map(|&t| curve.point(t)));
        }
    }
    points
}

/// The parameters at which an edge is divided.
fn divide(edge: &Edge, limits: Limits) -> Vec<f64> {
    let Some(curve) = &edge.curve else {
        // At a pole: as many steps as the widest circle nearby might need.
        let n = (std::f64::consts::TAU / limits.angular).ceil() as usize;
        return (0..=n).map(|k| k as f64 / n as f64).collect();
    };
    let even = |n: usize| (0..=n).map(|k| if k == n { edge.range[1] } else { edge.range[0] + (edge.range[1] - edge.range[0]) * k as f64 / n as f64 }).collect();
    match curve {
        Curve::Line { .. } => edge.range.to_vec(),
        Curve::Circle { radius, .. } => {
            let step = (2.0 * (1.0 - limits.deflection / radius).clamp(-1.0, 1.0).acos()).clamp(1e-3, limits.angular);
            even((((edge.range[1] - edge.range[0]) / step - 1e-9).ceil() as usize).max(1))
        }
        _ => {
            let mut made = vec![edge.range[0]];
            for w in curve.stops(edge.range).windows(2) {
                halve(curve, w[0], w[1], limits, 0, &mut made);
            }
            made
        }
    }
}

fn halve(curve: &Curve, a: f64, b: f64, limits: Limits, depth: usize, made: &mut Vec<f64>) {
    let ((pa, da), (pb, db)) = (curve.d1(a), curve.d1(b));
    let chord = sub(pb, pa);
    let size = norm(chord).max(1e-300);
    let off = |k: f64| norm(cross(sub(curve.point(a + (b - a) * k), pa), chord)) / size;
    let turn = dot(da, db) / (norm(da) * norm(db)).max(1e-300);
    if depth < 16 && (off(0.25).max(off(0.5)).max(off(0.75)) > limits.deflection || turn < limits.angular.cos()) {
        let m = (a + b) / 2.0;
        halve(curve, a, m, limits, depth + 1, made);
        halve(curve, m, b, limits, depth + 1, made);
    } else {
        made.push(b);
    }
}

fn halved(t: &[f64]) -> Vec<f64> {
    let mut made: Vec<f64> = t.windows(2).flat_map(|w| [w[0], (w[0] + w[1]) / 2.0]).collect();
    made.extend(t.last());
    made
}

/// Millimetres per unit of u and of v, in the middle of the face. A cylinder or cone is straight along v: made short in
/// that direction it gets long triangles along its lines, which shade evenly.
fn stretch(face: &Face) -> Vec2 {
    let mut sum = [0.0; 2];
    let mut count = 0.0;
    let mut reach = [f64::INFINITY, f64::NEG_INFINITY];
    for c in face.wires.iter().flat_map(|w| &w.coedges) {
        for &uv in &c.track.uv {
            let (_, du, dv) = face.surface.d1(uv);
            sum = [sum[0] + norm(du), sum[1] + norm(dv)];
            count += 1.0;
            reach = [reach[0].min(uv[1]), reach[1].max(uv[1])];
        }
    }
    let [u, v] = sum.map(|s| if s > 0.0 { s / count } else { 1.0 });
    if !matches!(face.surface, Surface::Cylinder { .. } | Surface::Cone { .. }) {
        return [u, v];
    }
    let step = 0.2 * u;
    [u, if v * (reach[1] - reach[0]) > step { step / (reach[1] - reach[0]) } else { v }]
}

/// Which triangles, by their number, belong to the face: a walk from outside changes sides whenever it steps over the
/// border.
fn inner_faces(net: &Net, slits: &FxHashSet<[FixedVertexHandle; 2]>) -> Vec<bool> {
    let mut known: Vec<Option<bool>> = vec![None; net.num_all_faces()];
    known[net.outer_face().fix().index()] = Some(false);
    let mut next: Vec<_> = Vec::new();
    // The outer face has no list of its sides; the hull gives them.
    for e in net.convex_hull() {
        let f = e.rev().face();
        let f = if f.is_outer() { e.face() } else { f };
        let counts = e.is_constraint_edge() && !slits.contains(&key(e.vertices().map(|v| v.fix())));
        if let Some(inner) = f.as_inner()
            && known[inner.fix().index()].replace(counts).is_none()
        {
            next.push(inner);
        }
    }
    while let Some(f) = next.pop() {
        let here = known[f.fix().index()] == Some(true);
        for e in f.adjacent_edges() {
            let Some(other) = e.rev().face().as_inner() else { continue };
            let place = &mut known[other.fix().index()];
            if place.is_none() {
                let counts = e.is_constraint_edge() && !slits.contains(&key(e.vertices().map(|v| v.fix())));
                *place = Some(here != counts);
                next.push(other);
            }
        }
    }
    known.into_iter().map(|k| k == Some(true)).collect()
}

impl Shape {
    /// The greatest distance found between the triangles and the faces they stand for, seen from ten places in each.
    pub fn mesh_error(&self, mesh: &Mesh) -> f64 {
        const PLACES: [[f64; 3]; 10] = [
            [0.5, 0.5, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5], [0.33, 0.33, 0.34], [0.6, 0.2, 0.2],
            [0.2, 0.6, 0.2], [0.2, 0.2, 0.6], [0.75, 0.25, 0.0], [0.0, 0.75, 0.25], [0.25, 0.0, 0.75],
        ];
        let mut worst = 0.0_f64;
        for (t, face) in mesh.triangles().iter().zip(&mesh.faces) {
            let surface = &self.faces[face - 1].surface;
            for k in PLACES {
                let p: Vec3 = std::array::from_fn(|i| (0..3).map(|c| t[c][i] * k[c]).sum());
                worst = worst.max(dist(surface.point(surface.invert(p, None)), p));
            }
        }
        worst
    }
}
