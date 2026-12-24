//! A solid read into plain records: every edge and face gets an id and its exact geometry.
//!
//! Edges are `E1, E2, ...` and faces `F1, F2, ...` in the order the kernel visits them, which is the same every time
//! the same file is read. A revised file numbers differently, so anything saved against an edge also keeps a
//! geometric signature (see `signature`) that is matched again after a re-import.

use std::collections::HashMap;
use std::f64::consts::TAU;
use std::sync::{Mutex, OnceLock, PoisonError};

use dimension_shape::{Classifier, CurveKind, EdgeRaw, FaceRaw, KernelError, Place, Shape, SurfaceKind};
use indexmap::IndexMap;
use rustc_hash::FxBuildHasher;
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::Result;
use crate::num::{self, round_nd};
use crate::vec::{Vec3, add, cross, dot, mul, norm, sub, unit};

/// Above this many faces their areas are left out, to keep the import quick.
pub const HEAVY_FACES: usize = 20000;

/// Records by id, in the order they were found.
pub type ById<T> = IndexMap<String, T, FxBuildHasher>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeKind {
    Line,
    Circle,
    Arc,
    Ellipse,
    Curve,
}

impl EdgeKind {
    pub fn name(self) -> &'static str {
        match self {
            EdgeKind::Line => "line",
            EdgeKind::Circle => "circle",
            EdgeKind::Arc => "arc",
            EdgeKind::Ellipse => "ellipse",
            EdgeKind::Curve => "curve",
        }
    }

    /// Round: a full circle or a part of one.
    pub fn is_round(self) -> bool {
        matches!(self, EdgeKind::Circle | EdgeKind::Arc)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FaceKind {
    Plane,
    Cylinder,
    Cone,
    Torus,
    Sphere,
    Other,
}

impl FaceKind {
    pub fn name(self) -> &'static str {
        match self {
            FaceKind::Plane => "plane",
            FaceKind::Cylinder => "cylinder",
            FaceKind::Cone => "cone",
            FaceKind::Torus => "torus",
            FaceKind::Sphere => "sphere",
            FaceKind::Other => "other",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Edge3 {
    pub id: String,
    pub kind: EdgeKind,
    pub p0: Vec3,
    pub p1: Vec3,
    pub mid: Vec3,
    pub length: f64,
    pub center: Option<Vec3>,
    pub radius: Option<f64>,
    pub axis: Option<Vec3>,
    pub faces: Vec<String>,
    pub samples: Vec<Vec3>,
}

impl Edge3 {
    pub fn signature(&self) -> Value {
        let mut sig = json!({"kind": self.kind, "p0": round4(self.p0), "p1": round4(self.p1), "mid": round4(self.mid), "length": round_nd(self.length, 4)});
        if let Some(center) = self.center {
            sig["center"] = json!(round4(center));
            sig["radius"] = json!(round_nd(self.radius.unwrap_or(0.0), 4));
            sig["axis"] = json!(round4(self.axis.unwrap_or([0.0, 0.0, 1.0])));
        }
        sig
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Face3 {
    pub id: String,
    /// The kernel's number of the face.
    #[serde(skip)]
    pub number: usize,
    pub kind: FaceKind,
    pub area: f64,
    pub centroid: Vec3,
    /// Concave: material is on the outside of a cylinder, cone or torus.
    pub internal: bool,
    /// Plane: outward normal.
    pub normal: Option<Vec3>,
    /// A point on the plane, or on the axis.
    pub origin: Option<Vec3>,
    pub axis: Option<Vec3>,
    /// Cylinder radius, torus minor radius, larger end radius of a cone.
    pub radius: Option<f64>,
    /// Torus.
    pub major_radius: Option<f64>,
    /// Cone, radians.
    pub half_angle: Option<f64>,
    /// Axis points at the ends of a cylinder or cone, and the radius there.
    pub a0: Option<Vec3>,
    pub a1: Option<Vec3>,
    pub r0: Option<f64>,
    pub r1: Option<f64>,
    /// Angle the face sweeps around its axis, starting `u0` from `xdir`.
    pub span: f64,
    pub xdir: Option<Vec3>,
    pub u0: f64,
    /// Torus: sweep of the small circle.
    pub v0: f64,
    pub v1: f64,
    pub edges: Vec<String>,
}

/// The part of a cylinder's or cone's axis that a face covers.
#[derive(Debug, Clone, Copy)]
pub struct AxisSpan {
    pub axis: Vec3,
    pub a0: Vec3,
    pub a1: Vec3,
    pub r0: f64,
    pub r1: f64,
}

impl Face3 {
    pub fn signature(&self) -> Value {
        let mut sig = json!({"kind": self.kind, "centroid": round4(self.centroid), "area": round_nd(self.area, 3)});
        for (name, value) in [("normal", self.normal), ("axis", self.axis), ("a0", self.a0), ("a1", self.a1)] {
            if let Some(v) = value {
                sig[name] = json!(round4(v));
            }
        }
        if let Some(radius) = self.radius {
            sig["radius"] = json!(round_nd(radius, 4));
        }
        sig
    }

    /// The outward normal of a flat face.
    pub fn plane_normal(&self) -> Option<Vec3> {
        if self.kind == FaceKind::Plane { self.normal } else { None }
    }

    /// Set for cylinders and cones.
    pub fn axis_span(&self) -> Option<AxisSpan> {
        Some(AxisSpan { axis: self.axis?, a0: self.a0?, a1: self.a1?, r0: self.r0?, r1: self.r1? })
    }
}

/// One solid, or one cut solid for a section view. `prefix` keeps ids apart.
pub struct Body {
    pub shape: Shape,
    pub prefix: String,
    /// xmin, ymin, zmin, xmax, ymax, zmax
    pub bbox: [f64; 6],
    /// How many solids the shape holds (an assembly file holds many).
    pub solids: usize,
    /// Which solid each face belongs to, counted from 0.
    pub face_solid: HashMap<String, usize>,
    pub edges: ById<Edge3>,
    pub faces: ById<Face3>,
    /// Of a cut assembly: how many bodies could not be cut and are missing.
    pub left_out: usize,
    /// Of a cut body: how many of its bodies could only be cut a hair beside the plane.
    pub retried: usize,
    /// Of a cut body, for each cut face: the part it belongs to, so the parts of an assembly can be lined differently.
    pub loop_parts: Vec<usize>,
    /// By solid; the entry for no solid answers for the whole shape.
    classifiers: Mutex<HashMap<Option<usize>, Option<Classifier>>>,
    /// The mesh is made when first asked for, see `project::ensure_mesh`.
    pub(crate) meshed: OnceLock<std::result::Result<(), KernelError>>,
    pub(crate) triangles: OnceLock<Vec<[Vec3; 3]>>,
}

impl Body {
    pub fn new(shape: Shape, prefix: &str) -> Result<Body> {
        let bbox = shape.bbox()?;
        let raw = shape.body(HEAVY_FACES)?;
        let mut faces: ById<Face3> = raw.faces.iter().map(|f| face_record(f, format!("{prefix}F{}", f.id))).map(|f| (f.id.clone(), f)).collect();
        // Which faces meet at each edge, found by walking each face once.
        let mut owners: HashMap<usize, Vec<String>> = HashMap::new();
        for face in &raw.faces {
            let id = format!("{prefix}F{}", face.id);
            for &edge in &face.edges {
                let list = owners.entry(edge).or_default();
                if list.last() != Some(&id) {
                    list.push(id.clone());
                }
            }
        }
        let mut face_solid = HashMap::new();
        for (n, solid) in raw.solids.iter().enumerate() {
            for face in solid {
                face_solid.entry(format!("{prefix}F{face}")).or_insert(n);
            }
        }
        let mut edges: ById<Edge3> = ById::default();
        for raw_edge in &raw.edges {
            let Some(mut rec) = edge_record(raw_edge, format!("{prefix}E{}", raw_edge.id)) else { continue };
            rec.faces = owners.remove(&raw_edge.id).unwrap_or_default();
            for id in &rec.faces {
                if let Some(face) = faces.get_mut(id) {
                    face.edges.push(rec.id.clone());
                }
            }
            edges.insert(rec.id.clone(), rec);
        }
        Ok(Body { shape, prefix: prefix.to_string(), bbox, solids: raw.solids.len(), face_solid, edges, faces, left_out: 0, retried: 0, loop_parts: Vec::new(), classifiers: Mutex::default(), meshed: OnceLock::new(), triangles: OnceLock::new() })
    }

    pub fn center(&self) -> Vec3 {
        let b = self.bbox;
        [(b[0] + b[3]) / 2.0, (b[1] + b[4]) / 2.0, (b[2] + b[5]) / 2.0]
    }

    /// Length of the diagonal of the bounding box.
    pub fn size(&self) -> f64 {
        let b = self.bbox;
        ((b[3] - b[0]).powi(2) + (b[4] - b[1]).powi(2) + (b[5] - b[2]).powi(2)).sqrt()
    }

    /// Is the point in material? Tested against the one solid that owns `face`, or against everything.
    pub fn is_inside(&self, point: Vec3, face: Option<&str>) -> bool {
        let solid = face.and_then(|f| self.face_solid.get(f)).copied();
        let mut cache = self.classifiers.lock().unwrap_or_else(PoisonError::into_inner);
        let classifier = cache.entry(solid).or_insert_with(|| match solid {
            Some(n) => self.shape.solid(n)?.classifier().ok(),
            None => self.shape.classifier().ok(),
        });
        // A point the kernel cannot place counts as outside.
        classifier.as_mut().is_some_and(|c| matches!(c.place(point, 1e-6), Place::Inside | Place::OnSurface))
    }

    /// Faces that share an edge with this one, in the order its edges lead to them.
    pub fn neighbours(&self, face: &Face3) -> Vec<&Face3> {
        dimension_shape::limit::check();
        let mut out: Vec<&Face3> = Vec::new();
        for id in face.edges.iter().filter_map(|e| self.edges.get(e)).flat_map(|e| &e.faces) {
            if let Some(other) = self.faces.get(id)
                && other.id != face.id
                && out.iter().all(|o| o.id != other.id)
            {
                out.push(other);
            }
        }
        out
    }
}

/// Coordinates to four decimals, as saved signatures and summaries hold them.
pub fn round4(v: Vec3) -> Vec3 {
    v.map(|c| round_nd(c, 4))
}

fn edge_record(raw: &EdgeRaw, id: String) -> Option<Edge3> {
    let &EdgeRaw { p0, p1, mid, .. } = raw;
    let chord = norm(sub(p1, p0));
    let plain = |kind, length, samples| Edge3 { id: id.clone(), kind, p0, p1, mid, length, center: None, radius: None, axis: None, faces: Vec::new(), samples };
    if raw.kind == CurveKind::Line {
        return (chord >= 1e-7).then(|| plain(EdgeKind::Line, chord, vec![p0, p1]));
    }
    let round = |kind, length| Edge3 { center: Some(raw.center), radius: Some(raw.radius), axis: Some(canon_dir(raw.axis)), ..plain(kind, length, raw.samples.clone()) };
    if raw.kind == CurveKind::Circle {
        let sweep = (raw.u[1] - raw.u[0]).abs();
        let kind = if (sweep - TAU).abs() < 1e-6 { EdgeKind::Circle } else { EdgeKind::Arc };
        return Some(round(kind, sweep * raw.radius));
    }
    let length = num::sum(raw.samples.windows(2).map(|w| norm(sub(w[1], w[0]))));
    if length < 1e-7 {
        return None;
    }
    if raw.kind == CurveKind::Ellipse {
        return Some(round(EdgeKind::Ellipse, length));
    }
    // A spline that is really straight (common in exported sheet parts) is a line.
    if chord > 1e-7 && (length - chord).abs() < 1e-6 * chord.max(1.0) {
        return Some(plain(EdgeKind::Line, chord, vec![p0, p1]));
    }
    Some(plain(EdgeKind::Curve, length, raw.samples.clone()))
}

fn face_record(raw: &FaceRaw, id: String) -> Face3 {
    let [vmin, vmax] = raw.v;
    let mut rec = Face3 {
        id,
        number: raw.id,
        kind: FaceKind::Other,
        area: raw.area,
        centroid: raw.centroid,
        internal: false,
        normal: None,
        origin: None,
        axis: None,
        radius: None,
        major_radius: None,
        half_angle: None,
        a0: None,
        a1: None,
        r0: None,
        r1: None,
        span: 0.0,
        xdir: None,
        u0: 0.0,
        v0: 0.0,
        v1: 0.0,
        edges: Vec::new(),
    };
    if raw.kind != SurfaceKind::Other {
        rec.origin = Some(raw.origin);
    }
    if matches!(raw.kind, SurfaceKind::Cylinder | SurfaceKind::Cone | SurfaceKind::Torus) {
        rec.axis = Some(unit(raw.axis));
        rec.xdir = Some(raw.xdir);
        rec.span = (raw.u[1] - raw.u[0]).abs().min(TAU);
        rec.u0 = raw.u[0];
        rec.internal = raw.reversed;
    }
    let along = |t: f64| Some(add(raw.origin, mul(unit(raw.axis), t)));
    match raw.kind {
        SurfaceKind::Plane => {
            rec.kind = FaceKind::Plane;
            rec.normal = Some(unit(if raw.reversed { mul(raw.axis, -1.0) } else { raw.axis }));
        }
        SurfaceKind::Cylinder => {
            rec.kind = FaceKind::Cylinder;
            rec.radius = Some(raw.radius);
            (rec.a0, rec.a1) = (along(vmin), along(vmax));
            (rec.r0, rec.r1) = (rec.radius, rec.radius);
        }
        SurfaceKind::Cone => {
            let half = raw.second;
            rec.kind = FaceKind::Cone;
            rec.half_angle = Some(half.abs());
            (rec.a0, rec.a1) = (along(vmin * half.cos()), along(vmax * half.cos()));
            let (r0, r1) = ((raw.radius + vmin * half.sin()).abs(), (raw.radius + vmax * half.sin()).abs());
            (rec.r0, rec.r1) = (Some(r0), Some(r1));
            rec.radius = Some(r0.max(r1));
        }
        SurfaceKind::Torus => {
            rec.kind = FaceKind::Torus;
            rec.radius = Some(raw.radius);
            rec.major_radius = Some(raw.second);
            (rec.v0, rec.v1) = (vmin, vmax);
        }
        SurfaceKind::Sphere => {
            rec.kind = FaceKind::Sphere;
            rec.radius = Some(raw.radius);
            rec.internal = raw.reversed;
        }
        SurfaceKind::Other => {}
    }
    rec
}

/// Of a direction and its opposite, always the same one.
pub fn canon_dir(d: Vec3) -> Vec3 {
    let d = unit(d);
    let flat = |c: f64| c.abs() < 1e-9;
    if d[0] < -1e-9 || (flat(d[0]) && d[1] < -1e-9) || (flat(d[0]) && flat(d[1]) && d[2] < 0.0) { mul(d, -1.0) } else { d }
}

/// The point of the line through `point` along `direction` nearest the origin.
pub fn axis_foot(point: Vec3, direction: Vec3) -> Vec3 {
    let direction = unit(direction);
    sub(point, mul(direction, dot(point, direction)))
}

pub fn perpendicular(direction: Vec3) -> Vec3 {
    let direction = unit(direction);
    let helper = if direction[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    unit(cross(direction, helper))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_direction_and_its_opposite_are_one() {
        assert_eq!(canon_dir([0.0, 0.0, -2.0]), [0.0, 0.0, 1.0]);
        assert_eq!(canon_dir([0.0, -1.0, 0.0]), canon_dir([0.0, 1.0, 0.0]));
        assert_eq!(canon_dir([1.0, -5.0, 2.0]), canon_dir([-1.0, 5.0, -2.0]));
    }

    #[test]
    fn foot_and_perpendicular() {
        assert_eq!(axis_foot([3.0, 4.0, 9.0], [0.0, 0.0, 1.0]), [3.0, 4.0, 0.0]);
        for d in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.3, 0.4, 0.5]] {
            assert!(dot(perpendicular(d), unit(d)).abs() < 1e-12);
        }
    }

    #[test]
    fn a_block_has_six_flat_faces_and_twelve_edges() {
        let body = Body::new(Shape::block([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [30.0, 20.0, 10.0]).unwrap(), "A:").unwrap();
        assert_eq!((body.faces.len(), body.edges.len(), body.solids), (6, 12, 1));
        assert!(body.faces.values().all(|f| f.kind == FaceKind::Plane && f.edges.len() == 4 && body.neighbours(f).len() == 4));
        assert!(body.edges.values().all(|e| e.id.starts_with("A:E") && e.faces.len() == 2));
        assert!(body.center().iter().zip([15.0, 10.0, 5.0]).all(|(a, b)| (a - b).abs() < 1e-9));
        assert!(body.is_inside([1.0, 1.0, 1.0], None) && body.is_inside([1.0, 1.0, 1.0], Some("A:F1")) && !body.is_inside([-1.0, 1.0, 1.0], None));
    }
}
