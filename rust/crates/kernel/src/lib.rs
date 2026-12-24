//! OpenCascade as a geometry kernel, to compare our own with: see the crate `dimension-shape`.
//!
//! Every operation the program asks of a kernel is here. Each call goes to OpenCascade through `cpp/kernel.cpp`.
//! Lengths are millimetres, angles radians.

mod ffi;

use std::ffi::CString;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::{PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

pub type Vec3 = [f64; 3];
pub type Pt2 = [f64; 2];
pub type Polyline = Vec<Pt2>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KernelError(pub String);

impl std::fmt::Display for KernelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for KernelError {}

pub type Result<T> = std::result::Result<T, KernelError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Step,
    Iges,
    /// The kernel's own text form, used to hand a shape to a helper process.
    Native,
}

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

/// The faces, edges and solids of a shape. Seams, degenerate edges and unreadable items are left out.
#[derive(Debug, Clone, Default)]
pub struct BodyRaw {
    pub face_count: usize,
    pub edge_count: usize,
    pub faces: Vec<FaceRaw>,
    pub edges: Vec<EdgeRaw>,
    /// Faces of each solid.
    pub solids: Vec<Vec<usize>>,
}

#[derive(Debug, Clone, Default)]
pub struct Lines<T> {
    pub visible: Vec<T>,
    pub hidden: Vec<T>,
    /// Visible edges between faces that run smoothly into each other; only when asked for.
    pub smooth: Vec<T>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Inside,
    Outside,
    OnSurface,
    Unknown,
}

/// Shapes share their faces: a copy, a cut piece and the part it came from may hold the same face underneath. The few
/// calls that write to a face (the mesh is stored on it, a cut may widen its tolerance) or that use the readers' common
/// tables therefore run alone; all others run side by side.
static FACES: RwLock<()> = RwLock::new(());

fn reading() -> RwLockReadGuard<'static, ()> {
    FACES.read().unwrap_or_else(PoisonError::into_inner)
}

fn writing() -> RwLockWriteGuard<'static, ()> {
    FACES.write().unwrap_or_else(PoisonError::into_inner)
}

/// A solid, a group of solids, or a tool body.
pub struct Shape(NonNull<ffi::ShapePtr>);

// SAFETY: a shape is a counted reference to geometry. The calls that change that geometry hold `FACES` alone, the
// calls that read it hold it together with other readers. The reference count is atomic.
unsafe impl Send for Shape {}
unsafe impl Sync for Shape {}

impl Drop for Shape {
    fn drop(&mut self) {
        unsafe { ffi::dk_free(self.0.as_ptr()) }
    }
}

impl Clone for Shape {
    fn clone(&self) -> Self {
        Shape(NonNull::new(unsafe { ffi::dk_clone(self.0.as_ptr()) }).expect("out of memory"))
    }
}

fn c_path(path: &Path) -> Result<CString> {
    let text = path.to_str().ok_or_else(|| KernelError(format!("The file name {} cannot be read as text.", path.display())))?;
    CString::new(text).map_err(|_| KernelError("The file name holds a zero character.".into()))
}

fn v3(f: &[f64]) -> Vec3 {
    [f[0], f[1], f[2]]
}

impl Shape {
    fn made(raw: *mut ffi::ShapePtr, out: &ffi::Out) -> Result<Shape> {
        NonNull::new(raw).map(Shape).ok_or_else(|| out.error())
    }

    pub fn read(path: &Path, kind: FileKind) -> Result<Shape> {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (code, label) = match kind {
            FileKind::Step => (0, "STEP"),
            FileKind::Iges => (1, "IGES"),
            FileKind::Native => (2, "BREP"),
        };
        let file = c_path(path)?;
        let _faces = writing();
        let out = ffi::Out::new();
        let raw = unsafe { ffi::dk_read(file.as_ptr(), code, out.ptr()) };
        Shape::made(raw, &out).map_err(|e| match e.0.as_str() {
            "status" => KernelError(format!("{name} could not be read as {label}. Export it again from the CAD system.")),
            "empty" => KernelError(format!("{name} contains no solid.")),
            other => KernelError(format!("{name} could not be read as {label}: {other}")),
        })
    }

    pub fn write_step(&self, path: &Path) -> Result<()> {
        let _faces = writing();
        let (file, out) = (c_path(path)?, ffi::Out::new());
        if unsafe { ffi::dk_write_step(self.0.as_ptr(), file.as_ptr(), out.ptr()) } { Ok(()) } else { Err(KernelError(format!("STEP write failed for {}.", path.display()))) }
    }

    pub fn write_native(&self, path: &Path) -> Result<()> {
        let _faces = reading();
        let (file, out) = (c_path(path)?, ffi::Out::new());
        if unsafe { ffi::dk_write_brep(self.0.as_ptr(), file.as_ptr(), out.ptr()) } { Ok(()) } else { Err(out.error()) }
    }

    /// Tight box: xmin, ymin, zmin, xmax, ymax, zmax.
    pub fn bbox(&self) -> Result<[f64; 6]> {
        let _faces = writing();
        let (mut b, out) = ([0.0; 6], ffi::Out::new());
        out.check(unsafe { ffi::dk_bbox(self.0.as_ptr(), b.as_mut_ptr(), out.ptr()) })?;
        Ok(b)
    }

    pub fn volume(&self) -> f64 {
        let _faces = reading();
        let out = ffi::Out::new();
        unsafe { ffi::dk_volume(self.0.as_ptr(), out.ptr()) }
    }

    /// Reads the shape into plain records. Above `heavy_faces` faces the areas are left out, which saves time.
    pub fn body(&self, heavy_faces: usize) -> Result<BodyRaw> {
        let _faces = reading();
        const FACE: usize = 25;
        const EDGE: usize = 94;
        let out = ffi::Out::new();
        out.check(unsafe { ffi::dk_body(self.0.as_ptr(), heavy_faces as i64, out.ptr()) })?;
        let (f, n) = (out.f(), out.n());
        let (face_count, edge_count, solid_count) = (n[0] as usize, n[1] as usize, n[2] as usize);
        let flags = &n[3..3 + edge_count];
        let mut at = 3 + edge_count;
        let mut list = || {
            let count = n[at] as usize;
            let items: Vec<usize> = n[at + 1..at + 1 + count].iter().map(|&k| k as usize).collect();
            at += 1 + count;
            items
        };
        let mut body = BodyRaw { face_count, edge_count, ..Default::default() };
        for (i, r) in f[..face_count * FACE].as_chunks::<FACE>().0.iter().enumerate() {
            let edges = list();
            let kind = match r[0] as i64 {
                0 => SurfaceKind::Plane,
                1 => SurfaceKind::Cylinder,
                2 => SurfaceKind::Cone,
                3 => SurfaceKind::Torus,
                4 => SurfaceKind::Sphere,
                5 => SurfaceKind::Other,
                _ => continue,
            };
            body.faces.push(FaceRaw {
                id: i + 1,
                kind,
                area: r[1],
                centroid: v3(&r[2..]),
                u: [r[5], r[6]],
                v: [r[7], r[8]],
                reversed: r[9] != 0.0,
                origin: v3(&r[10..]),
                axis: v3(&r[13..]),
                xdir: v3(&r[16..]),
                radius: r[19],
                second: r[20],
                edges,
            });
        }
        body.solids = (0..solid_count).map(|_| list()).collect();
        for (i, r) in f[face_count * FACE..].as_chunks::<EDGE>().0.iter().enumerate() {
            let kind = match r[0] as i64 {
                0 => CurveKind::Line,
                1 => CurveKind::Circle,
                2 => CurveKind::Ellipse,
                3 => CurveKind::Other,
                _ => continue,
            };
            if flags[i] != 0 {
                continue;
            }
            body.edges.push(EdgeRaw {
                id: i + 1,
                kind,
                u: [r[1], r[2]],
                p0: v3(&r[3..]),
                p1: v3(&r[6..]),
                mid: v3(&r[9..]),
                samples: if kind == CurveKind::Line { Vec::new() } else { r[12..87].as_chunks::<3>().0.to_vec() },
                center: v3(&r[87..]),
                axis: v3(&r[90..]),
                radius: r[93],
            });
        }
        Ok(body)
    }

    /// How many solids the shape holds.
    pub fn solid_count(&self) -> usize {
        unsafe { ffi::dk_solid_count(self.0.as_ptr()) as usize }
    }

    /// Solid number `index`, counted from 0 as in `BodyRaw::solids`.
    pub fn solid(&self, index: usize) -> Option<Shape> {
        NonNull::new(unsafe { ffi::dk_solid(self.0.as_ptr(), index as i64) }).map(Shape)
    }

    /// Exact hidden lines seen from `eye` (a direction from the part to the viewer) with `right` across the paper.
    pub fn hidden_lines(&self, eye: Vec3, right: Vec3, deflection: f64, smooth: bool) -> Result<Lines<Polyline>> {
        let _faces = reading();
        let out = ffi::Out::new();
        out.check(unsafe { ffi::dk_hlr(self.0.as_ptr(), eye.as_ptr(), right.as_ptr(), deflection, smooth, out.ptr()) })?;
        let (n, mut f) = (out.n(), out.f());
        let mut sizes = n[3..].iter();
        let mut take = |count: i64| -> Vec<Polyline> {
            sizes
                .by_ref()
                .take(count as usize)
                .map(|&points| {
                    let (head, rest) = f.split_at(points as usize * 2);
                    f = rest;
                    head.as_chunks::<2>().0.to_vec()
                })
                .collect()
        };
        Ok(Lines { visible: take(n[0]), hidden: take(n[1]), smooth: take(n[2]) })
    }

    /// Puts a mesh on the shape's faces, for `hidden_lines_fast` and `triangles`. Copies of the shape get it as well.
    pub fn mesh(&self, deflection: f64, angular: f64) -> Result<()> {
        let _faces = writing();
        let out = ffi::Out::new();
        out.check(unsafe { ffi::dk_mesh(self.0.as_ptr(), deflection, angular, out.ptr()) })
    }

    /// Hidden lines worked out from the mesh, as separate straight pieces. Call `mesh` first.
    pub fn hidden_lines_fast(&self, eye: Vec3, right: Vec3, smooth: bool) -> Result<Lines<[Pt2; 2]>> {
        let _faces = reading();
        let out = ffi::Out::new();
        out.check(unsafe { ffi::dk_hlr_poly(self.0.as_ptr(), eye.as_ptr(), right.as_ptr(), smooth, out.ptr()) })?;
        let mut pieces = out.f().as_chunks::<4>().0.iter().map(|s| [[s[0], s[1]], [s[2], s[3]]]);
        let mut take = |count: i64| pieces.by_ref().take(count as usize).collect();
        let n = out.n();
        Ok(Lines { visible: take(n[0]), hidden: take(n[1]), smooth: take(n[2]) })
    }

    /// Triangles of the mesh with the normal pointing out of the part. Call `mesh` first.
    pub fn triangles(&self) -> Result<Vec<[Vec3; 3]>> {
        let _faces = reading();
        let out = ffi::Out::new();
        out.check(unsafe { ffi::dk_triangles(self.0.as_ptr(), out.ptr()) })?;
        Ok(out.f().as_chunks::<9>().0.iter().map(|t| [v3(t), v3(&t[3..]), v3(&t[6..])]).collect())
    }

    /// Everything on the `towards` side of a plane, or on the other side when `towards` is false.
    pub fn half_space(at: Vec3, normal: Vec3, reach: f64, towards: bool) -> Result<Shape> {
        let out = ffi::Out::new();
        Shape::made(unsafe { ffi::dk_half_space(at.as_ptr(), normal.as_ptr(), reach, towards, out.ptr()) }, &out)
    }

    /// A box from `origin`: `size[0]` along `x`, `size[1]` along `z` cross `x`, `size[2]` along `z`.
    pub fn block(origin: Vec3, z: Vec3, x: Vec3, size: Vec3) -> Result<Shape> {
        let out = ffi::Out::new();
        Shape::made(unsafe { ffi::dk_box(origin.as_ptr(), z.as_ptr(), x.as_ptr(), size[0], size[1], size[2], out.ptr()) }, &out)
    }

    fn boolean(&self, other: &Shape, op: i32) -> Result<Shape> {
        let _faces = writing();
        let out = ffi::Out::new();
        Shape::made(unsafe { ffi::dk_boolean(self.0.as_ptr(), other.0.as_ptr(), op, out.ptr()) }, &out)
    }

    pub fn cut(&self, tool: &Shape) -> Result<Shape> {
        self.boolean(tool, 0)
    }

    pub fn common(&self, tool: &Shape) -> Result<Shape> {
        self.boolean(tool, 1)
    }

    /// Joined, with faces and edges that continue each other made one.
    pub fn fuse(&self, other: &Shape) -> Result<Shape> {
        self.boolean(other, 2)
    }

    /// Turned by `angle` about the axis through `at`, then moved by `offset`.
    pub fn moved(&self, at: Vec3, axis: Vec3, angle: f64, offset: Vec3) -> Result<Shape> {
        let _faces = reading();
        let out = ffi::Out::new();
        Shape::made(unsafe { ffi::dk_moved(self.0.as_ptr(), at.as_ptr(), axis.as_ptr(), angle, offset.as_ptr(), out.ptr()) }, &out)
    }

    pub fn compound(parts: &[Shape]) -> Result<Shape> {
        let out = ffi::Out::new();
        let raw: Vec<*const ffi::ShapePtr> = parts.iter().map(|p| p.0.as_ptr() as *const _).collect();
        Shape::made(unsafe { ffi::dk_compound(raw.as_ptr(), raw.len(), out.ptr()) }, &out)
    }

    /// The boundary of a face as closed rings of points, the outer one first.
    pub fn face_loops(&self, face: usize) -> Result<Vec<Vec<Vec3>>> {
        let _faces = reading();
        let out = ffi::Out::new();
        out.check(unsafe { ffi::dk_face_loops(self.0.as_ptr(), face as i64, out.ptr()) })?;
        let (mut points, mut rings) = (out.f().as_chunks::<3>().0.iter().copied(), Vec::new());
        for &count in out.n() {
            let ring = points.by_ref().take(count.unsigned_abs() as usize).collect();
            if count < 0 { rings.insert(0, ring) } else { rings.push(ring) }
        }
        Ok(rings)
    }

    pub fn classifier(&self) -> Result<Classifier> {
        let _faces = reading();
        let out = ffi::Out::new();
        NonNull::new(unsafe { ffi::dk_classifier(self.0.as_ptr(), out.ptr()) }).map(Classifier).ok_or_else(|| out.error())
    }
}

/// Answers whether points lie in the material of one shape.
pub struct Classifier(NonNull<ffi::ClassifierPtr>);

// SAFETY: owned by one thread at a time; asking changes its state, hence `&mut self` below and no Sync.
unsafe impl Send for Classifier {}

impl Drop for Classifier {
    fn drop(&mut self) {
        unsafe { ffi::dk_classifier_free(self.0.as_ptr()) }
    }
}

impl Classifier {
    pub fn place(&mut self, point: Vec3, tolerance: f64) -> Place {
        let _faces = reading();
        match unsafe { ffi::dk_classify(self.0.as_ptr(), point.as_ptr(), tolerance) } {
            0 => Place::Inside,
            1 => Place::Outside,
            2 => Place::OnSurface,
            _ => Place::Unknown,
        }
    }
}
