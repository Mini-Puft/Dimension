//! Hands a model on as STEP text, the form in which `dimension-solid` takes shapes.

use std::fmt::Write as _;

use rustc_hash::FxHashMap;

use crate::curve::Curve;
use crate::maths::*;
use crate::model::*;
use crate::spline::{Knots, Pole, place};
use crate::surface::Surface;

#[derive(Default)]
struct Writer {
    text: String,
    count: usize,
    vertices: FxHashMap<VertexId, usize>,
    edges: FxHashMap<EdgeId, usize>,
    faces: FxHashMap<FaceId, (usize, bool)>,
}

fn list<T>(items: impl IntoIterator<Item = T>, write: impl Fn(&mut String, T)) -> String {
    let mut out = String::from("(");
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write(&mut out, item);
    }
    out.push(')');
    out
}

fn refs(ids: &[usize]) -> String {
    list(ids, |out, id| {
        let _ = write!(out, "#{id}");
    })
}

/// Written so that reading gives the very same number.
fn numbers(values: impl IntoIterator<Item = f64>) -> String {
    list(values, |out, v| {
        let _ = write!(out, "{v:e}");
    })
}

fn yes(b: bool) -> &'static str {
    if b { ".T." } else { ".F." }
}

impl Writer {
    fn put(&mut self, record: &str) -> usize {
        self.count += 1;
        let _ = writeln!(self.text, "#{}={record};", self.count);
        self.count
    }

    fn point(&mut self, p: V3) -> usize {
        self.put(&format!("CARTESIAN_POINT('',{})", numbers(p)))
    }

    fn direction(&mut self, d: V3) -> usize {
        self.put(&format!("DIRECTION('',{})", numbers(d)))
    }

    fn frame(&mut self, f: &Frame) -> usize {
        let (o, z, x) = (self.point(f.o), self.direction(f.z()), self.direction(f.x));
        self.put(&format!("AXIS2_PLACEMENT_3D('',#{o},#{z},#{x})"))
    }

    fn line(&mut self, from: V3, way: V3) -> usize {
        let (o, d) = (self.point(from), self.direction(unit(way).unwrap_or([0.0, 0.0, 1.0])));
        let v = self.put(&format!("VECTOR('',#{d},1.)"));
        self.put(&format!("LINE('',#{o},#{v})"))
    }

    /// The parts of a spline entity that describe its knots.
    fn knots(k: &Knots) -> (String, String) {
        let all = k.distinct();
        let counts = list(&all, |out, k| {
            let _ = write!(out, "{}", k.1);
        });
        (counts, numbers(all.iter().map(|k| k.0)))
    }

    fn weights(poles: &[Pole]) -> Option<String> {
        let first = poles[0][3];
        poles.iter().any(|p| (p[3] - first).abs() > first * 1e-12).then(|| numbers(poles.iter().map(|p| p[3])))
    }

    fn curve(&mut self, c: &Curve) -> usize {
        match c {
            Curve::Line { from, to } => self.line(*from, sub(*to, *from)),
            Curve::Round { frame, major, minor, .. } => {
                let f = self.frame(frame);
                if major == minor { self.put(&format!("CIRCLE('',#{f},{major:e})")) } else { self.put(&format!("ELLIPSE('',#{f},{major:e},{minor:e})")) }
            }
            Curve::Parabola { frame, focal, .. } => {
                let f = self.frame(frame);
                self.put(&format!("PARABOLA('',#{f},{focal:e})"))
            }
            Curve::Hyperbola { frame, major, minor, .. } => {
                let f = self.frame(frame);
                self.put(&format!("HYPERBOLA('',#{f},{major:e},{minor:e})"))
            }
            Curve::Spline(s) => {
                let poles: Vec<usize> = s.poles.iter().map(|&p| self.point(place(p))).collect();
                let (poles, degree, (counts, knots)) = (refs(&poles), s.knots.degree, Self::knots(&s.knots));
                match Self::weights(&s.poles) {
                    None => self.put(&format!("B_SPLINE_CURVE_WITH_KNOTS('',{degree},{poles},.UNSPECIFIED.,.F.,.F.,{counts},{knots},.UNSPECIFIED.)")),
                    Some(w) => self.put(&format!(
                        "(BOUNDED_CURVE()B_SPLINE_CURVE({degree},{poles},.UNSPECIFIED.,.F.,.F.)B_SPLINE_CURVE_WITH_KNOTS({counts},{knots},.UNSPECIFIED.)\
                         CURVE()GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_CURVE({w})REPRESENTATION_ITEM(''))"
                    )),
                }
            }
        }
    }

    fn surface(&mut self, s: &Surface) -> usize {
        match s {
            Surface::Plane { frame } => {
                let f = self.frame(frame);
                self.put(&format!("PLANE('',#{f})"))
            }
            Surface::Cylinder { frame, radius } => {
                let f = self.frame(frame);
                self.put(&format!("CYLINDRICAL_SURFACE('',#{f},{radius:e})"))
            }
            Surface::Cone { frame, radius, angle } => {
                let f = self.frame(frame);
                self.put(&format!("CONICAL_SURFACE('',#{f},{radius:e},{angle:e})"))
            }
            Surface::Sphere { frame, radius } => {
                let f = self.frame(frame);
                self.put(&format!("SPHERICAL_SURFACE('',#{f},{radius:e})"))
            }
            Surface::Torus { frame, major, minor } => {
                let f = self.frame(frame);
                self.put(&format!("TOROIDAL_SURFACE('',#{f},{major:e},{minor:e})"))
            }
            Surface::Swept { curve, way } => {
                let (c, d) = (self.curve(curve), self.direction(unit(*way).unwrap_or([0.0, 0.0, 1.0])));
                let v = self.put(&format!("VECTOR('',#{d},1.)"));
                self.put(&format!("SURFACE_OF_LINEAR_EXTRUSION('',#{c},#{v})"))
            }
            Surface::Turned { curve, frame, .. } => {
                let (c, o, z) = (self.curve(curve), self.point(frame.o), self.direction(frame.z()));
                let axis = self.put(&format!("AXIS1_PLACEMENT('',#{o},#{z})"));
                self.put(&format!("SURFACE_OF_REVOLUTION('',#{c},#{axis})"))
            }
            Surface::Free(p) => {
                let width = p.v.flat.len() - 1 - p.v.degree;
                let ids: Vec<usize> = p.poles.iter().map(|&q| self.point(place(q))).collect();
                let rows: Vec<String> = ids.chunks(width).map(refs).collect();
                let net = list(&rows, |out, r| out.push_str(r));
                let ((mu, ku), (mv, kv)) = (Self::knots(&p.u), Self::knots(&p.v));
                let (du, dv) = (p.u.degree, p.v.degree);
                if Self::weights(&p.poles).is_none() {
                    return self.put(&format!("B_SPLINE_SURFACE_WITH_KNOTS('',{du},{dv},{net},.UNSPECIFIED.,.F.,.F.,.F.,{mu},{mv},{ku},{kv},.UNSPECIFIED.)"));
                }
                let weights = list(p.poles.chunks(width), |out, row| out.push_str(&numbers(row.iter().map(|p| p[3]))));
                self.put(&format!(
                    "(BOUNDED_SURFACE()B_SPLINE_SURFACE({du},{dv},{net},.UNSPECIFIED.,.F.,.F.,.F.)B_SPLINE_SURFACE_WITH_KNOTS({mu},{mv},{ku},{kv},.UNSPECIFIED.)\
                     GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_SURFACE({weights})REPRESENTATION_ITEM('')SURFACE())"
                ))
            }
        }
    }

    fn vertex(&mut self, model: &Model, id: VertexId) -> usize {
        if let Some(&known) = self.vertices.get(&id) {
            return known;
        }
        let p = self.point(model.vertices[id]);
        let made = self.put(&format!("VERTEX_POINT('',#{p})"));
        self.vertices.insert(id, made);
        made
    }

    fn edge(&mut self, model: &Model, id: EdgeId) -> usize {
        if let Some(&known) = self.edges.get(&id) {
            return known;
        }
        let edge = &model.edges[id];
        let (a, b, c) = (self.vertex(model, edge.ends[0]), self.vertex(model, edge.ends[1]), self.curve(&edge.curve));
        let made = self.put(&format!("EDGE_CURVE('',#{a},#{b},#{c},.T.)"));
        self.edges.insert(id, made);
        made
    }

    fn face(&mut self, model: &Model, used: Use) -> usize {
        // A face that looks against its surface is written so itself: solids are only cut right that way. Only where two
        // shells share one from either side does the second one turn it.
        let (made, turned) = match self.faces.get(&used.face) {
            Some(&known) => known,
            None => {
                let face = &model.faces[used.face];
                // On a curved face the edges are counted as they are walked. To have them counted as in the file where
                // the border runs the other way, the surface is turned over and the face with it.
                let over = if face.loops.first().is_some_and(|l| l.against) { face.surface.opposite() } else { None };
                let surface = self.surface(over.as_ref().unwrap_or(&face.surface));
                let mut bounds = Vec::new();
                for border in &face.loops {
                    let mut steps = Vec::with_capacity(border.steps.len());
                    for s in &border.steps {
                        let e = self.edge(model, s.edge);
                        steps.push(self.put(&format!("ORIENTED_EDGE('',*,*,#{e},{})", yes(!s.back))));
                    }
                    let l = self.put(&format!("EDGE_LOOP('',{})", refs(&steps)));
                    bounds.push(self.put(&format!("FACE_BOUND('',#{l},{})", yes(border.against == used.flipped))));
                }
                if bounds.is_empty() {
                    // The mark of a surface that needs no border.
                    let p = self.point(face.surface.point([0.0, 0.0]));
                    let v = self.put(&format!("VERTEX_POINT('',#{p})"));
                    let l = self.put(&format!("VERTEX_LOOP('',#{v})"));
                    bounds.push(self.put(&format!("FACE_BOUND('',#{l},.T.)")));
                }
                let made = self.put(&format!("ADVANCED_FACE('',{},#{surface},{})", refs(&bounds), yes(over.is_none() != used.flipped)));
                self.faces.insert(used.face, (made, used.flipped));
                (made, used.flipped)
            }
        };
        if used.flipped != turned { self.put(&format!("ORIENTED_FACE('',*,#{made},.F.)")) } else { made }
    }

    fn shell(&mut self, model: &Model, faces: &[Use], kind: &str) -> usize {
        let faces: Vec<usize> = faces.iter().map(|&f| self.face(model, f)).collect();
        self.put(&format!("{kind}('',{})", refs(&faces)))
    }
}

pub fn write(model: &Model) -> String {
    let mut w = Writer::default();
    let mut shown = Vec::new();
    for item in &model.items {
        shown.push(match item {
            Item::Solid(shells) => {
                let shells: Vec<usize> = shells.iter().map(|s| w.shell(model, s, "CLOSED_SHELL")).collect();
                match &shells[..] {
                    [outer] => w.put(&format!("MANIFOLD_SOLID_BREP('',#{outer})")),
                    [outer, hollows @ ..] => w.put(&format!("BREP_WITH_VOIDS('',#{outer},{})", refs(hollows))),
                    [] => continue,
                }
            }
            Item::Shell(faces) => {
                let shell = w.shell(model, faces, "OPEN_SHELL");
                w.put(&format!("SHELL_BASED_SURFACE_MODEL('',(#{shell}))"))
            }
        });
    }
    w.put(&format!("SHAPE_REPRESENTATION('',{},$)", refs(&shown)));
    format!("ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n", w.text)
}
