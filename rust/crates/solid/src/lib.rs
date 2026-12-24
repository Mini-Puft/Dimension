//! The solid kernel of Dimension in Rust: STEP files in, exact shapes, the questions asked of them, and solids cut
//! and joined.
//!
//! It answers with the same records and the same numbering as the crate `dimension-kernel`, which it is to replace
//! call by call. Written from the mathematics of the curves and surfaces and from the public structure of ISO 10303;
//! OpenCascade is only the yardstick. Lengths are millimetres, angles radians.

mod body;
mod border;
mod combine;
mod curve;
mod inside;
pub mod limit;
mod math;
mod measure;
mod mesh;
mod parallel;
mod reach;
mod region;
mod spline;
mod step;
mod surface;
mod topology;
mod track;

pub use body::{BodyRaw, CurveKind, EdgeRaw, FaceRaw, SurfaceKind};
pub use curve::Curve;
pub use inside::{Classifier, Place};
pub use math::Vec3;
pub use mesh::Mesh;
pub use region::{Region, Side};
pub use surface::Surface;
pub use topology::Shape;

use math::Placement;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SolidError(pub String);

impl std::fmt::Display for SolidError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for SolidError {}

pub type Result<T> = std::result::Result<T, SolidError>;

impl Shape {
    /// Reads a STEP file: all solids it shows, placed where the assembly puts them.
    pub fn read_step(path: &std::path::Path) -> Result<Shape> {
        Shape::read_step_with_notes(path).map(|r| r.0)
    }

    /// The same, with what of the file could not be read, in plain words: faces that are missing from the shape.
    pub fn read_step_with_notes(path: &std::path::Path) -> Result<(Shape, Vec<String>)> {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let unreadable = || SolidError(format!("{name} could not be read as STEP. Export it again from the CAD system."));
        let text = std::fs::read(path).map_err(|_| unreadable())?;
        match step::parse(&text) {
            Ok(read) => Ok(read),
            Err(step::Failure::NotStep) => Err(unreadable()),
            Err(step::Failure::NoSolid) => Err(SolidError(format!("{name} contains no solid."))),
        }
    }

    /// The shape in the text of a STEP file, and what of the file could not be read, in plain words.
    pub fn parse_step(text: &[u8]) -> Result<(Shape, Vec<String>)> {
        step::parse(text).map_err(|e| match e {
            step::Failure::NotStep => SolidError("The text is not a STEP file.".into()),
            step::Failure::NoSolid => SolidError("The file contains no solid.".into()),
        })
    }

    /// Tight box: xmin, ymin, zmin, xmax, ymax, zmax.
    pub fn bbox(&self) -> [f64; 6] {
        let b = self.bounds();
        if b.is_empty() { [0.0; 6] } else { [b.min[0], b.min[1], b.min[2], b.max[0], b.max[1], b.max[2]] }
    }

    /// How many solids the shape holds.
    pub fn solid_count(&self) -> usize {
        self.solid_items().count()
    }

    /// Solid number `index`, counted from 0 as in `BodyRaw::solids`.
    pub fn solid(&self, index: usize) -> Option<Shape> {
        let id = self.solid_items().nth(index)?;
        Some(Shape::gather(self, &[(topology::Item::Solid(id), 0)], &[Placement::IDENTITY]))
    }

    /// Turned by `angle` about the axis through `at`, then moved by `offset`.
    pub fn moved(&self, at: Vec3, axis: Vec3, angle: f64, offset: Vec3) -> Shape {
        let items: Vec<_> = self.items.iter().map(|&i| (i, 0)).collect();
        Shape::gather(self, &items, &[Placement::turned(at, axis, angle, offset)])
    }

    /// Several shapes as one. Each keeps its own faces and edges, numbered in the order given.
    pub fn compound(parts: &[Shape]) -> Shape {
        parts.iter().fold(Shape::default(), |mut all, part| {
            all.append(part);
            all
        })
    }
}
