//! What is known about a shape before anyone looks at it: the form of each face and edge, which faces meet at an edge
//! and whether they run smoothly into each other there.

use std::f64::consts::PI;
use std::sync::OnceLock;

use dimension_solid::Shape;

use crate::form::Form;
use crate::path::Path;
use crate::vec::*;

/// One side of an edge: the face, and the edge's place in its border.
#[derive(Clone, Copy, Debug)]
pub struct Use {
    pub face: usize,
    pub wire: usize,
    pub place: usize,
    /// The border walks the edge against its curve.
    pub reversed: bool,
}

/// What kind of line an edge is on a drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The faces meet at an angle: always drawn.
    Sharp,
    /// The faces have the same normal there but bend differently: a tangent edge.
    Smooth,
    /// The surface goes on as if there were no edge: a seam, or a face divided in two.
    Within,
}

#[derive(Clone, Debug)]
pub enum Course {
    Line { o: V3, d: V3 },
    Round { c: V3, a: V3, b: V3 },
    Free,
    /// The point-like edge at a tip or pole.
    Point,
}

pub struct EdgeFacts {
    pub course: Course,
    pub uses: Vec<Use>,
    pub kind: Kind,
    /// How far the edge may lie off its faces: files keep the line where two curved faces meet as a fitted spline.
    pub loose: f64,
}

pub struct FaceFacts {
    pub form: Form,
    /// 1 when the surface's own normal is the form's, -1 when it is the opposite.
    pub natural: f64,
    /// For each time the face is used: 1 when the form's normal points out of the material, else -1.
    pub outward: Vec<f64>,
    /// Part of a shell that does not belong to a solid; it may be seen from both sides.
    pub open: bool,
    pub solid: usize,
    /// The rectangle its border takes up in the parameters, on first need: it takes long to work out.
    range: OnceLock<[[f64; 2]; 2]>,
}

/// A shape made ready for looking at it, from as many sides as wanted.
pub struct Model<'a> {
    pub shape: &'a Shape,
    pub(crate) edges: Vec<EdgeFacts>,
    pub(crate) faces: Vec<FaceFacts>,
    /// How many solids and loose shells there are.
    pub(crate) bodies: usize,
}

/// Up to this angle between the normals two faces count as running smoothly into each other. It is what OpenCascade
/// goes by, as prisms whose walls turn by 0.00999 and 0.01001 show.
const SMOOTH: f64 = 0.01;
/// Below this angle the two parts of a divided plane, cylinder and so on are one face to the reader of the drawing.
const ONE: f64 = 1e-7;

impl<'a> Model<'a> {
    pub fn new(shape: &'a Shape) -> Model<'a> {
        let mut faces: Vec<FaceFacts> = (0..shape.faces.len())
            .map(|f| {
                let (form, natural) = form(shape, f);
                FaceFacts { form, natural, outward: Vec::new(), open: false, solid: 0, range: OnceLock::new() }
            })
            .collect();
        for (f, reversed) in shape.face_uses() {
            let side = if reversed { -faces[f].natural } else { faces[f].natural };
            if !faces[f].outward.contains(&side) {
                faces[f].outward.push(side);
            }
        }
        let mut closed = vec![false; shape.shells.len()];
        for (k, solid) in shape.solids.iter().enumerate() {
            for &s in &solid.shells {
                closed[s] = true;
                shape.shells[s].faces.iter().for_each(|u| faces[u.face].solid = k);
            }
        }
        for (s, shell) in shape.shells.iter().enumerate().filter(|(s, _)| !closed[*s]) {
            for u in &shell.faces {
                faces[u.face].open = true;
                faces[u.face].solid = shape.solids.len() + s;
            }
        }
        let mut edges: Vec<EdgeFacts> = shape
            .edges
            .iter()
            .enumerate()
            .map(|(e, _)| EdgeFacts { course: course(shape, e), uses: Vec::new(), kind: Kind::Sharp, loose: 0.0 })
            .collect();
        for (face, f) in shape.faces.iter().enumerate() {
            for (wire, w) in f.wires.iter().enumerate() {
                for (place, c) in w.coedges.iter().enumerate() {
                    edges[c.edge].uses.push(Use { face, wire, place, reversed: c.reversed });
                }
            }
        }
        let mut model = Model { shape, edges, faces, bodies: shape.solids.len() + closed.iter().filter(|c| !**c).count() };
        for e in 0..model.edges.len() {
            model.edges[e].kind = model.kind(e);
            if matches!(model.edges[e].course, Course::Free) {
                model.edges[e].loose = model.off_faces(e);
            }
        }
        model
    }

    /// The edge as a path in view coordinates.
    pub(crate) fn path(&self, edge: usize, view: &View) -> Path<'a> {
        match self.edges[edge].course {
            Course::Line { o, d } => Path::Line { o: view.turn(o), d: view.turn(d) },
            Course::Round { c, a, b } => Path::Round { c: view.turn(c), a: view.turn(a), b: view.turn(b) },
            _ => Path::Edge { shape: self.shape, edge, view: *view },
        }
    }

    /// The parameters on a face of the point `t` of an edge.
    pub(crate) fn uv(&self, edge: usize, side: &Use, t: f64) -> V2 {
        let face = &self.shape.faces[side.face];
        face.wires[side.wire].coedges[side.place].track.at(&face.surface, self.shape.edges[edge].curve.as_ref(), t)
    }

    /// The unit normal, out of the material where the face has only one use, at the point `t` of an edge.
    fn outward(&self, edge: usize, side: &Use, t: f64) -> V3 {
        let facts = &self.faces[side.face];
        let sign = facts.outward.first().copied().unwrap_or(1.0);
        let n = match facts.form {
            Form::Free => self.shape.faces[side.face].surface.normal(self.uv(edge, side, t)),
            form => match &self.shape.edges[edge].curve {
                Some(curve) => form.normal(curve.point(t)),
                None => [0.0; 3],
            },
        };
        mul(n, sign)
    }

    fn kind(&self, edge: usize) -> Kind {
        let [a, b] = self.edges[edge].uses[..] else { return Kind::Sharp };
        if a.face == b.face {
            return Kind::Within;
        }
        let [t0, t1] = self.shape.edges[edge].range;
        let mut same_bend = true;
        for k in [0.001, 0.05, 0.15, 0.27, 0.39, 0.5, 0.61, 0.71, 0.84, 0.95, 0.999] {
            let t = t0 + (t1 - t0) * k;
            let (n, m) = (self.outward(edge, &a, t), self.outward(edge, &b, t));
            let angle = norm(cross(n, m));
            if angle > SMOOTH || dot(n, m) < 0.0 {
                return Kind::Sharp;
            }
            same_bend &= angle < ONE;
        }
        if same_bend && self.same_surface(a.face, b.face) { Kind::Within } else { Kind::Smooth }
    }

    /// Whether two faces lie on one surface.
    fn same_surface(&self, a: usize, b: usize) -> bool {
        let near = |p: V3, q: V3| dist(p, q) < 1e-7;
        let along = |z: V3, w: V3| norm(cross(z, w)) < ONE;
        let on_axis = |o: V3, p: V3, z: V3, r: f64| norm(cross(sub(p, o), z)) < ONE * (1.0 + r);
        match (self.faces[a].form, self.faces[b].form) {
            (Form::Plane { .. }, Form::Plane { .. }) => true,
            (Form::Cylinder { o, z, r }, Form::Cylinder { o: p, z: w, r: s }) => along(z, w) && on_axis(o, p, z, r) && (r - s).abs() < 1e-7,
            (Form::Cone { apex, z, angle }, Form::Cone { apex: p, z: w, angle: s }) => near(apex, p) && along(z, w) && (angle - s).abs() < 1e-9,
            (Form::Sphere { o, r }, Form::Sphere { o: p, r: s }) => near(o, p) && (r - s).abs() < 1e-7,
            (Form::Torus { o, z, major, minor, .. }, Form::Torus { o: p, z: w, major: m, minor: s, .. }) => {
                near(o, p) && along(z, w) && (major - m).abs() < 1e-7 && (minor - s).abs() < 1e-7
            }
            _ => false,
        }
    }

    fn off_faces(&self, edge: usize) -> f64 {
        let Some(curve) = &self.shape.edges[edge].curve else { return 0.0 };
        let [t0, t1] = self.shape.edges[edge].range;
        let sampled = |count: usize| {
            let mut off = 0.0_f64;
            for side in &self.edges[edge].uses {
                let surface = &self.shape.faces[side.face].surface;
                for k in 0..count {
                    let t = t0 + (t1 - t0) * (k as f64 + 0.37) / count as f64;
                    off = off.max(dist(surface.point(self.uv(edge, side, t)), curve.point(t)));
                }
            }
            off
        };
        // Most edges lie on their faces; one that does not is looked at closely, with something added for what lies
        // between the samples.
        match sampled(9) {
            off if off > 1e-6 => 1.3 * sampled(150),
            off => off,
        }
    }

    /// The rectangle the border of a face takes up in its parameters.
    pub(crate) fn range(&self, face: usize) -> [[f64; 2]; 2] {
        *self.faces[face].range.get_or_init(|| self.shape.parameter_range(face))
    }

    /// Whether a point of a face's surface, given by its parameters, lies within the border of the face. Points right
    /// on the border are not for this question.
    pub(crate) fn holds(&self, face: usize, uv: V2) -> bool {
        let f = &self.shape.faces[face];
        let [u, v] = self.range(face);
        let periods = f.surface.periods();
        let turns = |axis: usize, r: [f64; 2]| match periods[axis] {
            None => (0, 0, 0.0),
            Some(p) => (((r[0] - uv[axis]) / p - 1e-6).ceil() as i64, ((r[1] - uv[axis]) / p + 1e-6).floor() as i64, p),
        };
        let (iu, ju, pu) = turns(0, u);
        let (iv, jv, pv) = turns(1, v);
        let mut odd = false;
        for i in iu..=ju {
            for j in iv..=jv {
                let q = [uv[0] + i as f64 * pu, uv[1] + j as f64 * pv];
                let mut side = |a: V2, b: V2| {
                    if (a[1] <= q[1]) != (b[1] <= q[1]) && a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) > q[0] {
                        odd = !odd;
                    }
                };
                for w in &f.wires {
                    for (k, c) in w.coedges.iter().enumerate() {
                        c.track.uv.windows(2).for_each(|p| side(p[0], p[1]));
                        side(c.end(), w.coedges[(k + 1) % w.coedges.len()].start());
                    }
                }
            }
        }
        odd
    }
}

fn course(shape: &Shape, edge: usize) -> Course {
    let e = &shape.edges[edge];
    let Some(curve) = &e.curve else { return Course::Point };
    let [t0, t1] = e.range;
    let (p, d) = curve.d1(t0);
    let size = 1.0 + norm(p) + dist(p, curve.point(t1));
    let mids = [0.21, 0.48, 0.83, 1.0].map(|k| t0 + (t1 - t0) * k);
    if mids.iter().all(|&t| dist(curve.point(t), along(p, d, t - t0)) < 1e-12 * size) {
        return Course::Line { o: along(p, d, -t0), d };
    }
    if curve.domain()[0].is_finite() && curve.period().is_some_and(|p| (p - 2.0 * PI).abs() < 1e-12) {
        let [a, b, c] = [0.0, PI / 2.0, PI].map(|t| curve.point(t));
        let middle = mul(add(a, c), 0.5);
        let (a, b) = (sub(a, middle), sub(b, middle));
        let round = |t: f64| along(along(middle, a, t.cos()), b, t.sin());
        if mids.iter().chain(&[0.7, 2.2, 3.9, 5.8]).all(|&t| dist(curve.point(t), round(t)) < 1e-12 * size) {
            return Course::Round { c: middle, a, b };
        }
    }
    Course::Free
}

/// The form of a face's surface, and whether the surface's own normal agrees with the form's.
fn form(shape: &Shape, face: usize) -> (Form, f64) {
    let f = &shape.faces[face];
    let s = &f.surface;
    let track = f.wires.iter().flat_map(|w| &w.coedges).map(|c| &c.track).max_by_key(|t| t.uv.len());
    let uv = track.map_or([0.0; 2], |t| if t.uv.len() == 2 { [(t.uv[0][0] + t.uv[1][0]) / 2.0, (t.uv[0][1] + t.uv[1][1]) / 2.0] } else { t.uv[t.uv.len() / 2] });
    let here = s.point(uv);
    let form = match s.ring(0.0) {
        None => {
            // A plane has the same normal everywhere, and steps that do not change.
            let [_, du, dv] = [s.d1(uv).0, s.d1(uv).1, s.d1(uv).2];
            let even = [[1.0, 0.0], [0.0, 1.0], [-3.0, 7.0], [11.0, -5.0]].iter().all(|k| {
                let q = [uv[0] + k[0], uv[1] + k[1]];
                let [du_there, dv_there] = [s.d1(q).1, s.d1(q).2];
                dist(du, du_there) < 1e-13 && dist(dv, dv_there) < 1e-13
            });
            let endless = s.domain().iter().flatten().all(|x| x.is_infinite());
            if endless && even { Form::Plane { o: here, n: s.normal(uv) } } else { Form::Free }
        }
        Some((frame, ring)) => {
            let [_, vs] = s.domain();
            if s.periods()[1].is_some() {
                Form::Torus { o: frame.o, x: frame.x, y: frame.y, z: frame.z, major: ring.radius - ring.step, minor: ring.step }
            } else if vs[0].is_finite() {
                Form::Sphere { o: frame.o, r: ring.radius }
            } else if ring.up == 0.0 {
                Form::Cylinder { o: frame.o, z: frame.z, r: ring.radius }
            } else {
                // `radius + v sin(angle)` round the axis, `v cos(angle)` along it.
                let angle = (-ring.up).atan2(ring.out);
                let apex = along(frame.o, frame.z, -ring.radius / angle.tan());
                Form::Cone { apex, z: mul(frame.z, angle.signum()), angle: angle.abs() }
            }
        }
    };
    let natural = if matches!(form, Form::Free) || dot(form.normal(here), s.normal(uv)) > 0.0 { 1.0 } else { -1.0 };
    (form, natural)
}
