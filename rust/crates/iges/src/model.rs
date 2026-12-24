//! What is read from a file before it goes on as STEP: faces on surfaces, bounded by loops of edges.

use crate::curve::Curve;
use crate::maths::*;
use crate::surface::Surface;

pub type VertexId = usize;
pub type EdgeId = usize;
pub type FaceId = usize;

#[derive(Debug, Clone)]
pub struct Edge {
    pub curve: Curve,
    /// Where the curve starts and where it ends.
    pub ends: [VertexId; 2],
}

/// An edge in a loop, and whether it is walked against its curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub edge: EdgeId,
    pub back: bool,
}

/// Edges in the order of the file, which is the one they are numbered in.
#[derive(Debug, Clone, Default)]
pub struct Loop {
    pub steps: Vec<Step>,
    /// Whether the border is walked the other way round to have the material on its left, looked at against the normal
    /// of the surface.
    pub against: bool,
}

#[derive(Debug, Clone)]
pub struct Face {
    pub surface: Surface,
    pub loops: Vec<Loop>,
}

/// A face as part of a shell. `flipped` when it looks out of the material against the normal of its surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Use {
    pub face: FaceId,
    pub flipped: bool,
}

#[derive(Debug, Clone)]
pub enum Item {
    /// The outer shell and those of the hollows.
    Solid(Vec<Vec<Use>>),
    Shell(Vec<Use>),
}

#[derive(Debug, Clone, Default)]
pub struct Model {
    pub vertices: Vec<V3>,
    pub edges: Vec<Edge>,
    pub faces: Vec<Face>,
    pub items: Vec<Item>,
}

impl Model {
    pub fn vertex(&mut self, p: V3) -> VertexId {
        self.vertices.push(p);
        self.vertices.len() - 1
    }

    pub fn edge(&mut self, curve: Curve, ends: [VertexId; 2]) -> EdgeId {
        self.edges.push(Edge { curve, ends });
        self.edges.len() - 1
    }

    pub fn face(&mut self, face: Face) -> FaceId {
        self.faces.push(face);
        self.faces.len() - 1
    }
}
