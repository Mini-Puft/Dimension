//! The solid model: vertices, edges, faces, shells and solids, each stored once and named by its place in a list.
//!
//! The lists are always in the order in which a walk through the shape first meets the things: solid by solid, shell
//! by shell, face by face, wire by wire. The numbers shown to the outside are these places plus one, and they are the
//! ones OpenCascade gives for the same file.

use std::collections::HashMap;

use rustc_hash::FxHashMap;

use crate::curve::Curve;
use crate::math::*;
use crate::surface::Surface;
use crate::track::Track;

pub type VertexId = usize;
pub type EdgeId = usize;
pub type FaceId = usize;
pub type ShellId = usize;
pub type SolidId = usize;

#[derive(Debug, Clone)]
pub struct Edge {
    /// `None` for the point-like edge a face has at a pole.
    pub curve: Option<Curve>,
    /// Always rising; the edge runs with its curve.
    pub range: [f64; 2],
    pub ends: [VertexId; 2],
}

/// An edge as part of a wire.
#[derive(Debug, Clone)]
pub struct Coedge {
    pub edge: EdgeId,
    /// Walked against the direction of the curve.
    pub reversed: bool,
    pub track: Track,
}

impl Coedge {
    pub fn start(&self) -> Vec2 {
        self.track.start(self.reversed)
    }

    pub fn end(&self) -> Vec2 {
        self.track.end(self.reversed)
    }
}

/// A closed walk along the border of a face, with the material on its left when looked at against the surface normal.
#[derive(Debug, Clone, Default)]
pub struct Wire {
    /// In walking order; the end of each is the start of the next, in the parameters as well.
    pub coedges: Vec<Coedge>,
    /// The order in which the edges are counted, where it is not the walking order.
    pub listing: Option<Vec<usize>>,
}

impl Wire {
    pub fn listed(&self) -> impl Iterator<Item = &Coedge> {
        (0..self.coedges.len()).map(|i| &self.coedges[self.listing.as_ref().map_or(i, |l| l[i])])
    }

    /// Area in the parameters, positive for a border and negative for the edge of a hole.
    pub fn turn(&self) -> f64 {
        let mut sum = 0.0;
        for c in &self.coedges {
            let sign = if c.reversed { -0.5 } else { 0.5 };
            sum += c.track.uv.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>() * sign;
        }
        sum
    }
}

#[derive(Debug, Clone)]
pub struct Face {
    pub surface: Surface,
    /// Whether the face looks out of the material against the surface normal, as the wall of a hole does.
    pub reversed: bool,
    pub wires: Vec<Wire>,
    pub(crate) range: Remembered,
}

/// How far a face reaches in u and v, worked out when first asked for. A copy starts afresh, as it may be changed;
/// whoever changes a face in place clears it.
#[derive(Debug, Default)]
pub(crate) struct Remembered(pub std::sync::OnceLock<[[f64; 2]; 2]>);

impl Clone for Remembered {
    fn clone(&self) -> Self {
        Remembered::default()
    }
}

/// A face as part of a shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaceUse {
    pub face: FaceId,
    /// Turned over against the face itself, for a face two shells share from both sides.
    pub flipped: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Shell {
    pub faces: Vec<FaceUse>,
}

#[derive(Debug, Clone, Default)]
pub struct Solid {
    /// The outer shell, then those of the hollows.
    pub shells: Vec<ShellId>,
}

/// What a shape is made of at the top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Item {
    Solid(SolidId),
    Shell(ShellId),
}

/// A solid, a group of solids, or loose shells.
#[derive(Debug, Clone, Default)]
pub struct Shape {
    pub vertices: Vec<Vec3>,
    pub edges: Vec<Edge>,
    pub faces: Vec<Face>,
    pub shells: Vec<Shell>,
    pub solids: Vec<Solid>,
    pub items: Vec<Item>,
}

/// Copies parts of a shape into a new one, in walking order.
struct Copier<'a> {
    from: &'a Shape,
    by: Placement,
    made: Shape,
    /// Old and new numbers of what this placement has copied so far.
    vertices: FxHashMap<usize, usize>,
    edges: FxHashMap<usize, usize>,
    faces: FxHashMap<usize, usize>,
    shells: FxHashMap<usize, usize>,
    solids: FxHashMap<usize, usize>,
}

fn once(known: &mut FxHashMap<usize, usize>, id: usize, make: impl FnOnce() -> usize) -> usize {
    if let Some(&at) = known.get(&id) {
        return at;
    }
    let at = make();
    known.insert(id, at);
    at
}

fn push<T>(list: &mut Vec<T>, item: T) -> usize {
    list.push(item);
    list.len() - 1
}

impl Copier<'_> {
    fn vertex(&mut self, id: usize) -> usize {
        once(&mut self.vertices, id, || push(&mut self.made.vertices, self.by.point(self.from.vertices[id])))
    }

    fn edge(&mut self, id: usize) -> usize {
        if let Some(&at) = self.edges.get(&id) {
            return at;
        }
        let edge = &self.from.edges[id];
        let ends = edge.ends.map(|v| self.vertex(v));
        let made = match &edge.curve {
            Some(c) if !self.by.is_identity() => {
                let (curve, grown) = c.placed(&self.by);
                Edge { curve: Some(curve), range: edge.range.map(|t| t * grown), ends }
            }
            _ => Edge { ends, ..edge.clone() },
        };
        let at = push(&mut self.made.edges, made);
        self.edges.insert(id, at);
        at
    }

    fn face(&mut self, id: usize) -> usize {
        if let Some(&at) = self.faces.get(&id) {
            return at;
        }
        let face = &self.from.faces[id];
        let (surface, grown) = if self.by.is_identity() { (face.surface.clone(), [1.0; 2]) } else { face.surface.placed(&self.by) };
        // A mirrored surface has its normal on the other side.
        let mirrored = dot(cross(self.by.turn[0], self.by.turn[1]), self.by.turn[2]) < 0.0;
        let mut wires = Vec::with_capacity(face.wires.len());
        for wire in &face.wires {
            for c in wire.listed() {
                self.edge(c.edge);
            }
            let coedges = wire.coedges.iter().map(|c| {
                let mut track = c.track.clone();
                if grown != [1.0; 2] {
                    track.uv.iter_mut().for_each(|uv| *uv = [uv[0] * grown[0], uv[1] * grown[1]]);
                    track.bulge.iter_mut().for_each(|b| *b *= grown[0].max(grown[1]));
                }
                let grown_t = match (&self.from.edges[c.edge].curve, self.by.scale) {
                    (Some(curve), k) if k != 1.0 => curve.placed(&self.by).1,
                    _ => 1.0,
                };
                if grown_t != 1.0 {
                    track.t.iter_mut().for_each(|t| *t *= grown_t);
                }
                Coedge { edge: self.edges[&c.edge], reversed: c.reversed, track }
            });
            wires.push(Wire { coedges: coedges.collect(), listing: wire.listing.clone() });
        }
        let at = push(&mut self.made.faces, Face { surface, reversed: face.reversed != mirrored, wires, range: Remembered::default() });
        self.faces.insert(id, at);
        at
    }

    fn shell(&mut self, id: usize) -> usize {
        if let Some(&at) = self.shells.get(&id) {
            return at;
        }
        let faces = self.from.shells[id].faces.iter().map(|u| FaceUse { face: self.face(u.face), ..*u }).collect();
        let at = push(&mut self.made.shells, Shell { faces });
        self.shells.insert(id, at);
        at
    }

    fn solid(&mut self, id: usize) -> usize {
        if let Some(&at) = self.solids.get(&id) {
            return at;
        }
        let shells = self.from.solids[id].shells.iter().map(|&s| self.shell(s)).collect();
        let at = push(&mut self.made.solids, Solid { shells });
        self.solids.insert(id, at);
        at
    }
}

impl Shape {
    /// The given items of `from`, each moved by a placement. Items with the same placement number share what they
    /// share in `from`; different numbers make separate copies.
    pub fn gather(from: &Shape, items: &[(Item, usize)], placements: &[Placement]) -> Shape {
        let mut groups: HashMap<usize, [FxHashMap<usize, usize>; 5]> = HashMap::new();
        let mut made = Shape::default();
        for &(item, number) in items {
            let [vertices, edges, faces, shells, solids] = groups.remove(&number).unwrap_or_default();
            let mut copier = Copier { from, by: placements[number], made, vertices, edges, faces, shells, solids };
            let item = match item {
                Item::Solid(s) => Item::Solid(copier.solid(s)),
                Item::Shell(s) => Item::Shell(copier.shell(s)),
            };
            copier.made.items.push(item);
            groups.insert(number, [copier.vertices, copier.edges, copier.faces, copier.shells, copier.solids]);
            made = copier.made;
        }
        made
    }

    /// Adds everything of another shape behind what is there.
    pub fn append(&mut self, other: &Shape) {
        let [v, e, f, s, b] = [self.vertices.len(), self.edges.len(), self.faces.len(), self.shells.len(), self.solids.len()];
        self.vertices.extend(&other.vertices);
        self.edges.extend(other.edges.iter().map(|x| Edge { ends: x.ends.map(|i| i + v), ..x.clone() }));
        self.faces.extend(other.faces.iter().cloned().map(|mut x| {
            x.wires.iter_mut().flat_map(|w| &mut w.coedges).for_each(|c| c.edge += e);
            x
        }));
        self.shells.extend(other.shells.iter().map(|x| Shell { faces: x.faces.iter().map(|u| FaceUse { face: u.face + f, ..*u }).collect() }));
        self.solids.extend(other.solids.iter().map(|x| Solid { shells: x.shells.iter().map(|i| i + s).collect() }));
        self.items.extend(other.items.iter().map(|i| match i {
            Item::Solid(i) => Item::Solid(i + b),
            Item::Shell(i) => Item::Shell(i + s),
        }));
    }

    /// The solids in walking order, one entry for each time a solid is used.
    pub fn solid_items(&self) -> impl Iterator<Item = SolidId> {
        self.items.iter().filter_map(|i| if let Item::Solid(s) = i { Some(*s) } else { None })
    }

    /// Every use of a face, and whether it looks out of the material against the surface normal there.
    pub fn face_uses(&self) -> impl Iterator<Item = (FaceId, bool)> {
        let shells = self.items.iter().flat_map(|i| match i {
            Item::Solid(s) => self.solids[*s].shells.as_slice(),
            Item::Shell(s) => std::slice::from_ref(s),
        });
        shells.flat_map(|&s| &self.shells[s].faces).map(|u| (u.face, self.faces[u.face].reversed != u.flipped))
    }

    /// Whether the edge is walked twice by the face: the line along which a closed surface meets itself.
    pub fn is_seam(&self, face: &Face, edge: EdgeId) -> bool {
        self.edges[edge].curve.is_some() && face.wires.iter().flat_map(|w| &w.coedges).filter(|c| c.edge == edge).count() > 1
    }
}
