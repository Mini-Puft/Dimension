//! Dimension's own kernel. A shape never changes; what is worked out about it is kept beside it, so that all views of
//! a part share it.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use dimension_hidden::{FastModel, Model};
pub use dimension_hidden::{Lines, Polyline};
use dimension_solid::{Mesh, Shape as Solid};
pub use dimension_solid::{BodyRaw, CurveKind, EdgeRaw, FaceRaw, Place, Result, SolidError as KernelError, SurfaceKind, Vec3};

pub type Pt2 = [f64; 2];

/// Above these sizes views are drawn from a mesh. An assembly of 23,000 faces takes 2 to 8 s for an exact view.
pub const FAST_FACES: usize = 25_000;
pub const FAST_BODIES: usize = 1000;
/// Seconds allowed for one view by the exact method.
pub const EXACT_TIMEOUT: f64 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Step,
    Iges,
}

/// The shape in a file, and what of the file could not be read, in plain words.
pub fn read(path: &Path, kind: FileKind) -> Result<(Shape, Vec<String>)> {
    let (solid, notes) = match kind {
        FileKind::Step => Solid::read_step_with_notes(path)?,
        FileKind::Iges => read_iges(path)?,
    };
    Ok((solid.into(), notes))
}

/// Most IGES files hold nothing but faces. They are joined where they meet, for only a solid can be cut.
fn read_iges(path: &Path) -> Result<(Solid, Vec<String>)> {
    let (solid, mut notes) = dimension_iges::read_as(path, dimension_iges::LooseFaces::Joined)?;
    let held: usize = (0..solid.solid_count()).filter_map(|k| solid.solid(k)).map(|s| s.faces.len()).sum();
    let all = solid.faces.len();
    if solid.solid_count() == 0 {
        notes.push("The faces in the file do not close to a solid. Views can be made of them, sections cannot. For sections export the part as STEP or as a solid.".into());
    } else if held < all {
        notes.push(format!("{} of the {all} faces in the file belong to no solid. They are drawn, but sections leave them out.", all - held));
    }
    Ok((solid, notes))
}

self_cell::self_cell!(
    /// What is known about a shape before anyone looks at it.
    struct Facts {
        owner: Arc<Solid>,
        #[covariant]
        dependent: Model,
    }
);

self_cell::self_cell!(
    struct Asked {
        owner: Arc<Solid>,
        #[covariant]
        dependent: Walls,
    }
);

type Walls<'a> = dimension_solid::Classifier<'a>;

struct Kept {
    solid: Arc<Solid>,
    facts: OnceLock<Facts>,
    /// The mesh with the distance it may leave the shape.
    mesh: OnceLock<(Mesh, f64)>,
    fast: OnceLock<FastModel>,
}

/// A solid, a group of solids, or a tool body.
#[derive(Clone)]
pub struct Shape(Arc<Kept>);

impl From<Solid> for Shape {
    fn from(solid: Solid) -> Shape {
        Shape(Arc::new(Kept { solid: Arc::new(solid), facts: OnceLock::new(), mesh: OnceLock::new(), fast: OnceLock::new() }))
    }
}

impl Shape {
    pub fn solid_shape(&self) -> &Solid {
        &self.0.solid
    }

    fn facts(&self) -> &Model<'_> {
        self.0.facts.get_or_init(|| Facts::new(self.0.solid.clone(), |solid| Model::new(solid))).borrow_dependent()
    }

    /// Tight box: xmin, ymin, zmin, xmax, ymax, zmax.
    pub fn bbox(&self) -> Result<[f64; 6]> {
        Ok(self.0.solid.bbox())
    }

    pub fn volume(&self) -> f64 {
        self.0.solid.volume()
    }

    /// Reads the shape into plain records. Above `heavy_faces` faces the areas are left out, which saves time.
    pub fn body(&self, heavy_faces: usize) -> Result<BodyRaw> {
        Ok(self.0.solid.body(heavy_faces))
    }

    /// How many solids the shape holds.
    pub fn solid_count(&self) -> usize {
        self.0.solid.solid_count()
    }

    /// Solid number `index`, counted from 0 as in `BodyRaw::solids`.
    pub fn solid(&self, index: usize) -> Option<Shape> {
        self.0.solid.solid(index).map(Shape::from)
    }

    /// Exact hidden lines seen from `eye` (a direction from the part to the viewer) with `right` across the paper.
    pub fn hidden_lines(&self, eye: Vec3, right: Vec3, deflection: f64, smooth: bool) -> Result<Lines<Polyline>> {
        self.hidden_lines_within(eye, right, deflection, smooth, None).map(Option::unwrap_or_default)
    }

    /// The same, given up when it takes longer than `limit`: then there are none.
    pub fn hidden_lines_within(&self, eye: Vec3, right: Vec3, deflection: f64, smooth: bool, limit: Option<Duration>) -> Result<Option<Lines<Polyline>>> {
        let until = limit.and_then(|limit| Instant::now().checked_add(limit));
        let lines = self.facts().lines_until(eye, right, deflection, smooth, until).map_err(|e| KernelError(e.0))?;
        let points = |lines: Vec<dimension_hidden::Line>| lines.into_iter().map(|l| l.points).collect();
        Ok(lines.map(|l| Lines { visible: points(l.visible), hidden: points(l.hidden), smooth: points(l.smooth) }))
    }

    /// Makes the mesh for `hidden_lines_fast` and `triangles`. The first one asked for stays.
    pub fn mesh(&self, deflection: f64, angular: f64) -> Result<()> {
        self.0.mesh.get_or_init(|| (self.0.solid.mesh(deflection, angular), deflection));
        Ok(())
    }

    fn meshed(&self) -> Result<&(Mesh, f64)> {
        self.0.mesh.get().ok_or_else(|| KernelError("The shape has no mesh yet.".into()))
    }

    /// Hidden lines worked out from the mesh, as separate straight pieces. Call `mesh` first.
    pub fn hidden_lines_fast(&self, eye: Vec3, right: Vec3, smooth: bool) -> Result<Lines<[Pt2; 2]>> {
        let (mesh, deflection) = self.meshed()?;
        let fast = self.0.fast.get_or_init(|| FastModel::of(self.facts(), mesh.clone(), *deflection));
        fast.lines(eye, right, smooth).map_err(|e| KernelError(e.0))
    }

    /// Triangles of the mesh with the normal pointing out of the part. Call `mesh` first.
    pub fn triangles(&self) -> Result<Vec<[Vec3; 3]>> {
        Ok(self.meshed()?.0.triangles())
    }

    /// Everything on the `towards` side of a plane, or on the other side when `towards` is false.
    pub fn half_space(at: Vec3, normal: Vec3, reach: f64, towards: bool) -> Result<Shape> {
        Solid::half_space(at, normal, reach, towards).map(Shape::from)
    }

    /// A box from `origin`: `size[0]` along `x`, `size[1]` along `z` cross `x`, `size[2]` along `z`.
    pub fn block(origin: Vec3, z: Vec3, x: Vec3, size: Vec3) -> Result<Shape> {
        Solid::block(origin, z, x, size).map(Shape::from)
    }

    pub fn cut(&self, tool: &Shape) -> Result<Shape> {
        self.0.solid.cut(&tool.0.solid).map(Shape::from)
    }

    pub fn common(&self, tool: &Shape) -> Result<Shape> {
        self.0.solid.common(&tool.0.solid).map(Shape::from)
    }

    /// Joined, with faces and edges that continue each other made one.
    pub fn fuse(&self, other: &Shape) -> Result<Shape> {
        self.0.solid.fuse(&other.0.solid).map(Shape::from)
    }

    /// Turned by `angle` about the axis through `at`, then moved by `offset`.
    pub fn moved(&self, at: Vec3, axis: Vec3, angle: f64, offset: Vec3) -> Result<Shape> {
        Ok(self.0.solid.moved(at, axis, angle, offset).into())
    }

    pub fn compound(parts: &[Shape]) -> Result<Shape> {
        // Copied one after the other into one list; the parts themselves stay as they are.
        let parts: Vec<Solid> = parts.iter().map(|p| Solid::clone(&p.0.solid)).collect();
        Ok(Solid::compound(&parts).into())
    }

    /// The boundary of a face (numbered from 1) as closed rings of points, the outer one first.
    pub fn face_loops(&self, face: usize) -> Result<Vec<Vec<Vec3>>> {
        Ok(self.0.solid.face_loops(face).unwrap_or_default())
    }

    pub fn classifier(&self) -> Result<Classifier> {
        Ok(Classifier(Asked::new(self.0.solid.clone(), |solid| solid.classifier())))
    }
}

/// Answers whether points lie in the material of one shape.
pub struct Classifier(Asked);

impl Classifier {
    pub fn place(&mut self, point: Vec3, tolerance: f64) -> Place {
        self.0.borrow_dependent().place(point, tolerance)
    }
}
