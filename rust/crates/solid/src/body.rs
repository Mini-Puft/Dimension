//! The shape as plain records, with the numbers OpenCascade gives for the same file, so that older drawings find their features.

use crate::curve::Curve;
use crate::math::*;
use crate::parallel::all_in_parallel;
use crate::surface::Surface;
use crate::topology::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceKind {
    Plane,
    Cylinder,
    Cone,
    Torus,
    Sphere,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurveKind {
    Line,
    Circle,
    Ellipse,
    Other,
}

/// A face as the kernel stores it. `id` counts from 1 in the order the kernel visits the faces of the shape.
#[derive(Debug, Clone)]
pub struct FaceRaw {
    pub id: usize,
    pub kind: SurfaceKind,
    /// Zero when the shape has more faces than `heavy_faces`.
    pub area: f64,
    pub centroid: Vec3,
    pub u: [f64; 2],
    pub v: [f64; 2],
    pub reversed: bool,
    pub origin: Vec3,
    pub axis: Vec3,
    pub xdir: Vec3,
    /// Cylinder and sphere radius, cone reference radius, torus minor radius.
    pub radius: f64,
    /// Cone half angle, torus major radius.
    pub second: f64,
    /// Edges round the face in walking order, seams twice.
    pub edges: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct EdgeRaw {
    pub id: usize,
    pub kind: CurveKind,
    pub u: [f64; 2],
    pub p0: Vec3,
    pub p1: Vec3,
    pub mid: Vec3,
    /// 25 points at equal parameter steps (empty for a line).
    pub samples: Vec<Vec3>,
    pub center: Vec3,
    pub axis: Vec3,
    pub radius: f64,
}

/// The faces, edges and solids of a shape. Seams and point-like edges are left out, but keep their numbers.
#[derive(Debug, Clone, Default)]
pub struct BodyRaw {
    pub face_count: usize,
    pub edge_count: usize,
    pub faces: Vec<FaceRaw>,
    pub edges: Vec<EdgeRaw>,
    /// Faces of each solid.
    pub solids: Vec<Vec<usize>>,
}

impl Shape {
    /// Reads the shape into plain records. Above `heavy_faces` faces the areas are left out, which saves time.
    pub fn body(&self, heavy_faces: usize) -> BodyRaw {
        let heavy = self.faces.len() > heavy_faces;
        let mut hidden: Vec<bool> = self.edges.iter().map(|e| e.curve.is_none()).collect();
        let mut turned: Vec<Option<bool>> = vec![None; self.faces.len()];
        for (f, reversed) in self.face_uses() {
            turned[f].get_or_insert(reversed);
        }
        // Free-form faces take a while, so they are measured side by side.
        let sizes = if heavy { Vec::new() } else { all_in_parallel(self.faces.len(), 6, |i| self.face_area(i)) };
        let mut faces = Vec::with_capacity(self.faces.len());
        for (i, face) in self.faces.iter().enumerate() {
            for c in face.wires.iter().flat_map(|w| &w.coedges) {
                if self.is_seam(face, c.edge) {
                    hidden[c.edge] = true;
                }
            }
            faces.push(self.face_record(i, turned[i].unwrap_or(face.reversed), sizes.get(i).copied()));
        }
        let edges = (0..self.edges.len()).filter(|&i| !hidden[i]).filter_map(|i| edge_record(i + 1, &self.edges[i])).collect();
        let solid = |s: SolidId| self.solids[s].shells.iter().flat_map(|&k| &self.shells[k].faces).map(|u| u.face + 1).collect();
        BodyRaw { face_count: self.faces.len(), edge_count: self.edges.len(), faces, edges, solids: self.solid_items().map(solid).collect() }
    }

    fn face_record(&self, id: FaceId, reversed: bool, size: Option<(f64, Vec3)>) -> FaceRaw {
        let face = &self.faces[id];
        let [mut u, mut v] = self.parameter_range(id);
        let (area, centroid) = size.unwrap_or_else(|| (0.0, face.surface.point([(u[0] + u[1]) / 2.0, (v[0] + v[1]) / 2.0])));
        let (kind, frame, radius, second) = match &face.surface {
            Surface::Plane { frame } => (SurfaceKind::Plane, Some(frame), 0.0, 0.0),
            Surface::Cylinder { frame, radius } => (SurfaceKind::Cylinder, Some(frame), *radius, 0.0),
            // A radius below zero stands for the far side of a cone or ring; reported is what the file says.
            Surface::Cone { frame, radius, angle } => (SurfaceKind::Cone, Some(frame), radius.abs(), *angle),
            Surface::Sphere { frame, radius } => (SurfaceKind::Sphere, Some(frame), *radius, 0.0),
            Surface::Torus { frame, major, minor } => (SurfaceKind::Torus, Some(frame), *minor, major.abs()),
            _ => (SurfaceKind::Other, None, 0.0, 0.0),
        };
        // Such a face counts its parameters the other way round.
        let far = matches!(face.surface, Surface::Cone { radius: r, .. } | Surface::Torus { major: r, .. } if r < 0.0);
        let [origin, axis, xdir] = frame.map_or([[0.0; 3]; 3], |f| if far { [f.o, mul(f.z, -1.0), mul(f.x, -1.0)] } else { [f.o, f.z, f.x] });
        let mut reversed = reversed;
        if far {
            let turn = std::f64::consts::TAU;
            u = [turn - u[1], turn - u[0]];
            if let Surface::Torus { .. } = face.surface {
                v = v.map(|v| v + turn / 2.0);
                reversed = !reversed;
            } else {
                v = [-v[1], -v[0]];
            }
        }
        let edges = face.wires.iter().flat_map(Wire::listed).map(|c| c.edge + 1).collect();
        FaceRaw { id: id + 1, kind, area, centroid, u, v, reversed, origin, axis, xdir, radius, second, edges }
    }

    /// The boundary of a face (numbered from 1) as closed rings of points, the outer one first.
    pub fn face_loops(&self, face: usize) -> Option<Vec<Vec<Vec3>>> {
        let id = face.checked_sub(1)?;
        let face = self.faces.get(id)?;
        let mut rings: Vec<(f64, Vec<Vec3>)> = Vec::new();
        for wire in &face.wires {
            let mut ring: Vec<Vec3> = Vec::new();
            // The walk begins with the edge that is counted first and keeps the material on its left seen from outside,
            // so on a face that looks against its surface it goes round the other way.
            let first = wire.listing.as_ref().map_or(0, |l| l[0]);
            let n = wire.coedges.len();
            for c in (0..n).map(|k| &wire.coedges[(if face.reversed { first + n - k } else { first + k }) % n]) {
                let edge = &self.edges[c.edge];
                let [a, b] = edge.range;
                let mut part: Vec<Vec3> = match &edge.curve {
                    Some(Curve::Line { origin, dir }) => [a, b].map(|t| along(*origin, *dir, t)).to_vec(),
                    Some(curve) => smooth_points(curve, [a, b]),
                    None => vec![self.vertices[edge.ends[0]]; 33],
                };
                if c.reversed != face.reversed {
                    part.reverse();
                }
                ring.extend(part.into_iter().skip(usize::from(!ring.is_empty())));
            }
            if ring.len() >= 3 {
                rings.push((wire.turn().abs(), ring));
            }
        }
        let outer = (0..rings.len()).max_by(|&a, &b| rings[a].0.total_cmp(&rings[b].0))?;
        let ring = rings.remove(outer);
        rings.insert(0, ring);
        Some(rings.into_iter().map(|r| r.1).collect())
    }
}

/// Points along a curve, close enough together that the straight pieces between them pass for the curve on paper.
fn smooth_points(curve: &Curve, [a, b]: [f64; 2]) -> Vec<Vec3> {
    let points = |n: usize| -> Vec<Vec3> { (0..=n).map(|k| curve.point(a + (b - a) * k as f64 / n as f64)).collect() };
    let (mut n, mut coarse) = (32, points(32));
    while n < 1024 {
        let fine = points(2 * n);
        let size = coarse.iter().map(|&p| norm(sub(p, coarse[0]))).fold(0.0, f64::max);
        let off = coarse.windows(2).zip(fine.iter().skip(1).step_by(2)).map(|(w, &p)| norm(sub(p, mul(add(w[0], w[1]), 0.5)))).fold(0.0, f64::max);
        if off <= (size * 1e-4).clamp(0.002, 0.02) {
            break;
        }
        (n, coarse) = (2 * n, fine);
    }
    coarse
}

fn edge_record(id: usize, edge: &Edge) -> Option<EdgeRaw> {
    let curve = edge.curve.as_ref()?;
    let u = edge.range;
    let (kind, center, axis, radius) = match curve {
        Curve::Line { .. } => (CurveKind::Line, [0.0; 3], [0.0; 3], 0.0),
        Curve::Circle { frame, radius } => (CurveKind::Circle, frame.o, frame.z, *radius),
        Curve::Ellipse { frame, major, .. } => (CurveKind::Ellipse, frame.o, frame.z, *major),
        _ => (CurveKind::Other, [0.0; 3], [0.0; 3], 0.0),
    };
    let samples = if kind == CurveKind::Line { Vec::new() } else { (0..=24).map(|k| curve.point(u[0] + (u[1] - u[0]) * k as f64 / 24.0)).collect() };
    Some(EdgeRaw { id, kind, u, p0: curve.point(u[0]), p1: curve.point(u[1]), mid: curve.point((u[0] + u[1]) * 0.5), samples, center, axis, radius })
}
