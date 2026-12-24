//! Boundary representations of a STEP file: solids and shells down to their vertices.

use rustc_hash::FxHashMap;

use super::exchange::{Exchange, Id, Value};
use super::geometry::{Geometry, Units};
use crate::border::{Builder, Loop};
use crate::curve::Curve;
use crate::math::*;
use crate::topology::*;

/// Reads the topology of one file. Things that several faces or solids name are made once.
pub struct Solids<'a> {
    geometry: Geometry<'a>,
    pub builder: Builder,
    /// What went wrong on the way, in plain words.
    pub notes: Vec<String>,
    /// All tables also hold for one choice of units only; a file that mixes units gets them cleared.
    vertices: FxHashMap<Id, VertexId>,
    /// The edge, and whether its curve runs against it.
    edges: FxHashMap<Id, Option<(EdgeId, bool)>>,
    /// Straight edges of facets, by the points they join.
    facets: FxHashMap<(Id, Id), EdgeId>,
    faces: FxHashMap<Id, Option<FaceId>>,
    shells: FxHashMap<Id, ShellId>,
}

impl<'a> Solids<'a> {
    pub fn new(file: &'a Exchange) -> Self {
        Solids {
            geometry: Geometry { file, units: Units::PLAIN },
            builder: Builder::default(),
            notes: Vec::new(),
            vertices: FxHashMap::default(),
            edges: FxHashMap::default(),
            facets: FxHashMap::default(),
            faces: FxHashMap::default(),
            shells: FxHashMap::default(),
        }
    }

    /// The solids and shells of a representation item, if it is one that has any.
    pub fn items(&mut self, id: Id, units: Units) -> Vec<Item> {
        if units != self.geometry.units {
            self.geometry.units = units;
            self.vertices.clear();
            self.edges.clear();
            self.facets.clear();
            self.faces.clear();
            self.shells.clear();
        }
        let Some(record) = self.geometry.file.get(id) else { return Vec::new() };
        // Boundary representations may be complex instances; the part with the shells is the one that counts.
        let part = |k: &str| record.part(k).and_then(<[Value]>::last).cloned();
        let shells: Vec<Id> = if let Some(v) = record.part("BREP_WITH_VOIDS") {
            let from = usize::from(record.parts.len() == 1);
            let outer = record.part("MANIFOLD_SOLID_BREP").and_then(<[Value]>::last).or(v.get(from)).and_then(Value::reference);
            outer.into_iter().chain(v.last().into_iter().flat_map(Value::references)).collect()
        } else if let Some(v) = part("MANIFOLD_SOLID_BREP").or_else(|| part("FACETED_BREP")) {
            v.reference().into_iter().collect()
        } else {
            let Some(v) = part("SHELL_BASED_SURFACE_MODEL").or_else(|| part("FACE_BASED_SURFACE_MODEL")) else { return Vec::new() };
            let ids: Vec<Id> = v.references().collect();
            return ids.into_iter().filter_map(|s| self.shell(s)).map(Item::Shell).collect();
        };
        let shells: Vec<ShellId> = shells.into_iter().filter_map(|s| self.shell(s)).collect();
        if shells.is_empty() {
            self.notes.push(format!("Solid #{id} has no faces that could be read."));
            return Vec::new();
        }
        self.builder.shape.solids.push(Solid { shells });
        vec![Item::Solid(self.builder.shape.solids.len() - 1)]
    }

    fn shell(&mut self, id: Id) -> Option<ShellId> {
        if let Some(&known) = self.shells.get(&id) {
            return Some(known);
        }
        let record = self.geometry.file.get(id)?;
        let faces = if let Some(v) = record.part("ORIENTED_CLOSED_SHELL").or_else(|| record.part("ORIENTED_OPEN_SHELL")) {
            let inner = self.shell(v.get(2)?.reference()?)?;
            let flip = !v.get(3)?.is_true();
            self.builder.shape.shells[inner].faces.iter().map(|u| FaceUse { flipped: u.flipped != flip, ..*u }).collect()
        } else {
            let list: Vec<Id> = record.parts.iter().find_map(|p| p.1.last().filter(|v| v.list().is_some()))?.references().collect();
            let mut faces = Vec::with_capacity(list.len());
            for f in list {
                match self.face(f) {
                    Some(face) => faces.push(face),
                    None => self.notes.push(format!("Face #{f} could not be read and is missing.")),
                }
            }
            faces
        };
        if faces.is_empty() {
            return None;
        }
        self.builder.shape.shells.push(Shell { faces });
        let made = self.builder.shape.shells.len() - 1;
        self.shells.insert(id, made);
        Some(made)
    }

    fn face(&mut self, id: Id) -> Option<FaceUse> {
        let record = self.geometry.file.get(id)?;
        if let Some(v) = record.part("ORIENTED_FACE") {
            let inner = self.face(v.get(2)?.reference()?)?;
            return Some(FaceUse { flipped: inner.flipped == v.get(3)?.is_true(), ..inner });
        }
        if let Some(&known) = self.faces.get(&id) {
            return known.map(|face| FaceUse { face, flipped: false });
        }
        let made = self.make_face(&record.parts[0].1);
        self.faces.insert(id, made);
        made.map(|face| FaceUse { face, flipped: false })
    }

    /// name, bounds, surface, whether the face looks the way of the surface normal
    fn make_face(&mut self, v: &[Value]) -> Option<FaceId> {
        let surface = self.geometry.surface(v.get(2)?.reference()?)?;
        let mut loops = Vec::new();
        for bound in v.get(1)?.references() {
            let bound = &self.geometry.file.get(bound)?.parts[0].1;
            let mut l = self.boundary(bound.get(1)?.reference()?)?;
            if let (Loop::Edges { walk, turned }, false) = (&mut l, bound.get(2)?.is_true()) {
                walk.reverse();
                walk.iter_mut().for_each(|e| e.1 = !e.1);
                *turned = true;
            }
            loops.push(l);
        }
        Some(self.builder.face(surface, !v.get(3)?.is_true(), &loops))
    }

    fn boundary(&mut self, id: Id) -> Option<Loop> {
        let file = self.geometry.file;
        let record = file.get(id)?;
        if record.is("VERTEX_LOOP") {
            return Some(Loop::Point);
        }
        let list = record.parts.iter().find_map(|p| p.1.iter().find(|v| v.list().is_some()))?;
        let mut edges = Vec::new();
        if record.is("POLY_LOOP") {
            let points: Vec<Id> = list.references().collect();
            for (i, &a) in points.iter().enumerate() {
                edges.push(self.facet_edge(a, points[(i + 1) % points.len()])?);
            }
        } else {
            for oriented in list.references() {
                let v = file.get(oriented)?.part("ORIENTED_EDGE")?;
                let (edge, against) = self.edge(v.get(3)?.reference()?)?;
                edges.push((edge, against == v.get(4)?.is_true()));
            }
        }
        Some(Loop::Edges { walk: edges, turned: false })
    }

    fn facet_edge(&mut self, a: Id, b: Id) -> Option<(EdgeId, bool)> {
        if let Some(&e) = self.facets.get(&(a, b)) {
            return Some((e, false));
        }
        if let Some(&e) = self.facets.get(&(b, a)) {
            return Some((e, true));
        }
        let ends = [self.vertex_at(a, a)?, self.vertex_at(b, b)?];
        let [p, q] = ends.map(|v| self.builder.shape.vertices[v]);
        let edge = self.builder.edge_between(Curve::Line { origin: p, dir: unit(sub(q, p))? }, ends)?;
        self.facets.insert((a, b), edge);
        Some((edge, false))
    }

    fn vertex_at(&mut self, id: Id, point: Id) -> Option<VertexId> {
        if let Some(&known) = self.vertices.get(&id) {
            return Some(known);
        }
        let made = self.builder.vertex(self.geometry.point(point)?);
        self.vertices.insert(id, made);
        Some(made)
    }

    fn vertex(&mut self, id: Id) -> Option<VertexId> {
        let point = self.geometry.file.get(id)?.part("VERTEX_POINT")?.last()?.reference()?;
        self.vertex_at(id, point)
    }

    fn edge(&mut self, id: Id) -> Option<(EdgeId, bool)> {
        if let Some(&known) = self.edges.get(&id) {
            return known;
        }
        let made = self.make_edge(id);
        if made.is_none() {
            self.notes.push(format!("Edge #{id} could not be read."));
        }
        self.edges.insert(id, made);
        made
    }

    /// name, start, end, curve, whether the curve runs from start to end
    fn make_edge(&mut self, id: Id) -> Option<(EdgeId, bool)> {
        let v = self.geometry.file.get(id)?.part("EDGE_CURVE")?;
        let mut ends = [self.vertex(v.get(1)?.reference()?)?, self.vertex(v.get(2)?.reference()?)?];
        let curve = self.geometry.curve(v.get(3)?.reference()?)?;
        let against = !v.get(4)?.is_true();
        if against {
            ends.reverse();
        }
        Some((self.builder.edge_between(curve, ends)?, against))
    }
}
