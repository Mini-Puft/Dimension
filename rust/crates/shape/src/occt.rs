//! OpenCascade. Its hidden lines cannot be stopped once begun, so big parts are worked out in a process of their own.

use std::path::Path;

pub use dimension_kernel::{BodyRaw, Classifier, CurveKind, EdgeRaw, FaceRaw, FileKind, KernelError, Lines, Place, Polyline, Pt2, Result, Shape, SurfaceKind, Vec3};

/// Above these sizes the exact hidden lines take minutes, so views are drawn from a mesh.
pub const FAST_FACES: usize = 2500;
pub const FAST_BODIES: usize = 8;
/// Seconds allowed for one view by the exact method.
pub const EXACT_TIMEOUT: f64 = 90.0;

/// The shape in a file, and what of the file could not be read: OpenCascade does not say.
pub fn read(path: &Path, kind: FileKind) -> Result<(Shape, Vec<String>)> {
    Ok((Shape::read(path, kind)?, Vec::new()))
}
