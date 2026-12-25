//! Hidden-line projection, and the 2D features a view offers for dimensioning.
//!
//! A camera is three unit vectors: `eye` points from the part toward the viewer, `right` and `up` are the paper axes.
//! View coordinates are millimetres at model scale, measured from the projection of the body centre, so views of one
//! part line up when their sheet centres line up.

mod entity;
mod hatch;
mod helper;
mod hlr;
mod part_views;
mod raster;
mod section;

use std::f64::consts::TAU;
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

pub use entity::{Ent2, EntKind, Entities, Orientation, Seen, Source};
pub use hatch::{CutFace, HATCH_STYLES, HatchStyle, hatch_lines, hatch_styles, rings_touch};
#[cfg(feature = "occt")]
pub use helper::GUARD_FACES;
pub use helper::{EXACT_TIMEOUT, ExactHelper, hlr_worker};
pub use hlr::{Polyline, ViewLines, ensure_mesh, exact_lines, fast_lines, mesh_deflection, tessellate};
pub use part_views::{AlignedGeom, Geom, SliceGeom};
pub use raster::Mask;
pub use section::{Cut, Knife, Leaves, Step, Swing, Window, cut_body, kernel};
pub(crate) use section::{left_out_note, section_body};

use crate::body::{Body, Edge3, EdgeKind, Face3, FaceKind};
use crate::error::{Error, Result};
use crate::geom2d::{self as g, Box2, Pt, SegGrid};
use crate::num::{self, general, key_nd, modulo};
use crate::vec::{Vec3, add, cross, dot, mul, sub, unit};
use raster::{DepthMap, Facet, MANY_TRIANGLES, Tone};
use rustc_hash::FxHashMap;

pub const STANDARD_VIEWS: [&str; 6] = ["front", "back", "top", "bottom", "right", "left"];
pub const ISO_VIEWS: [&str; 4] = ["iso", "iso_left", "iso_back", "iso_bottom"];

/// The direction of a main axis: `+X`, `-X`, `+Y`, `-Y`, `+Z` or `-Z`.
pub fn axis_named(name: &str) -> Option<Vec3> {
    Some(match name {
        "+X" => [1.0, 0.0, 0.0],
        "-X" => [-1.0, 0.0, 0.0],
        "+Y" => [0.0, 1.0, 0.0],
        "-Y" => [0.0, -1.0, 0.0],
        "+Z" => [0.0, 0.0, 1.0],
        "-Z" => [0.0, 0.0, -1.0],
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
}

impl Camera {
    /// Equal for cameras that agree to six decimals.
    pub fn key(&self) -> [i64; 6] {
        let (e, u) = (self.eye, self.up);
        [e[0], e[1], e[2], u[0], u[1], u[2]].map(|c| key_nd(c, 6))
    }
}

/// `up_hint` need not be square to `eye`; along it, some upright direction is chosen.
pub fn make_camera(eye: Vec3, up_hint: Vec3) -> Camera {
    let eye = unit(eye);
    let mut right = cross(up_hint, eye);
    if dot(right, right) < 1e-12 {
        right = cross(if eye[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] }, eye);
    }
    let right = unit(right);
    Camera { eye, right, up: unit(cross(eye, right)) }
}

/// Camera for a named view. `front` is where the viewer stands for the front view.
pub fn standard_camera(name: &str, front: &str, up: &str) -> Result<Camera> {
    let (Some(f), Some(u)) = (axis_named(front), axis_named(up)) else {
        return Err(Error::new("Orientation axes must be one of +X, -X, +Y, -Y, +Z, -Z."));
    };
    if dot(f, u).abs() > 1e-9 {
        return Err(Error::new("The front direction and the up direction must be different axes."));
    }
    let r = cross(u, f);
    let neg = |v| mul(v, -1.0);
    let corner = |a, b, c| add(add(a, b), c);
    Ok(match name {
        "front" => make_camera(f, u),
        "back" => make_camera(neg(f), u),
        "right" => make_camera(r, u),
        "left" => make_camera(neg(r), u),
        "top" => make_camera(u, neg(f)),
        "bottom" => make_camera(neg(u), f),
        "iso" => make_camera(corner(f, r, u), u),
        "iso_left" => make_camera(corner(f, neg(r), u), u),
        "iso_back" => make_camera(corner(neg(f), r, u), u),
        "iso_bottom" => make_camera(corner(f, r, neg(u)), u),
        _ => {
            let known: Vec<&str> = STANDARD_VIEWS.into_iter().chain(ISO_VIEWS).collect();
            return Err(Error::new(format!("Unknown view direction '{name}'. Use one of: {}.", known.join(", "))));
        }
    })
}

/// A stretch left out of a broken view: along `axis` (0 across, 1 up) from `from` to `to`, drawn as a gap this wide.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct Break {
    pub axis: usize,
    pub from: f64,
    pub to: f64,
    pub gap: f64,
}

/// A triangle of the shaded view with its grey tone, 0 to 250.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shade {
    /// Reaches a little under a nearer face, so it is painted first.
    pub under: bool,
    pub points: [Pt; 3],
    pub depth: f64,
    pub tone: u8,
}

#[derive(Debug, Clone, Default)]
pub struct ViewOptions<'a> {
    /// Also draw visible edges between faces that run smoothly into each other.
    pub tangent_edges: bool,
    /// The point drawn at the view's origin; the body's own centre when not given.
    pub center: Option<Vec3>,
    /// Lines from a fine mesh instead of the exact method.
    pub fast: bool,
    pub breaks: &'a [Break],
    /// Where a big part's exact projection may run with a time limit. Without it, it runs here, however long it takes.
    pub helper: Option<&'a ExactHelper>,
}

/// Everything one camera sees of one body.
pub struct ViewGeom {
    pub body: Arc<Body>,
    pub camera: Camera,
    pub center3: Vec3,
    /// The lines come from a mesh.
    pub fast: bool,
    pub breaks: Vec<Break>,
    /// The zigzags on both sides of each gap.
    pub break_lines: Vec<Polyline>,
    /// How far a drawn curve may lie off the true one.
    pub deflection: f64,
    pub visible: Vec<Polyline>,
    pub hidden: Vec<Polyline>,
    pub bbox: Box2,
    pub vis_grid: SegGrid,
    pub hid_grid: SegGrid,
    /// Something whoever is drawing should know, such as the exact method having run out of time.
    pub note: Option<String>,
    entities: OnceLock<Entities>,
    shades: OnceLock<Vec<Shade>>,
    mask: OnceLock<Option<Mask>>,
    facing: OnceLock<Option<Mask>>,
    outline: OnceLock<Vec<Polyline>>,
}

/// The pictures of a view: pixels to the millimetre, and the most there may be across.
const SHADOW: (f64, f64) = (40.0, 1400.0);
/// Coarser, as it is filled triangle by triangle.
const FACE_MAP: (f64, f64) = (16.0, 520.0);

impl ViewGeom {
    pub fn new(body: Arc<Body>, camera: Camera, options: &ViewOptions) -> Result<ViewGeom> {
        let center3 = options.center.unwrap_or_else(|| body.center());
        let tangent = options.tangent_edges;
        let (mut fast, mut note) = (options.fast, None);
        let mut deflection = if fast { mesh_deflection(&body) } else { (body.size() * 2e-5).clamp(0.002, 0.02) };
        let exact = if fast { None } else { helper::lines_in_time(&body, &camera, deflection, tangent, options.helper)? };
        let lines = match exact {
            Some(lines) => lines,
            None => {
                if !fast {
                    fast = true;
                    deflection = mesh_deflection(&body);
                    note = Some(format!("A view took longer than {} s with the exact method and was drawn with the fast method instead.", general(helper::limit(options.helper))));
                }
                fast_lines(&body, &camera, tangent)?
            }
        };
        let origin = [dot(center3, camera.right), dot(center3, camera.up)];
        let shifted = |polys: Vec<Polyline>| polys.into_iter().map(|poly| poly.into_iter().map(|p| g::sub(p, origin)).collect()).collect();
        let mut breaks = options.breaks.to_vec();
        breaks.sort_by(num::order);
        let mut view = ViewGeom {
            body,
            camera,
            center3,
            fast,
            breaks,
            break_lines: Vec::new(),
            deflection,
            visible: shifted(lines.visible),
            hidden: shifted(lines.hidden),
            bbox: [0.0; 4],
            vis_grid: SegGrid::new(1.0),
            hid_grid: SegGrid::new(1.0),
            note,
            entities: OnceLock::new(),
            shades: OnceLock::new(),
            mask: OnceLock::new(),
            facing: OnceLock::new(),
            outline: OnceLock::new(),
        };
        if !view.breaks.is_empty() {
            view.apply_breaks();
        }
        view.bbox = lines_box(&view.visible).unwrap_or([0.0; 4]);
        (view.vis_grid, view.hid_grid) = line_grids(view.bbox, &view.visible, &view.hidden);
        Ok(view)
    }

    /// The dimensionable features. They are worked out the first time something asks for them, so a view that is only
    /// looked at (an isometric, a general arrangement) costs nothing extra.
    pub fn entities(&self) -> &Entities {
        self.entities.get_or_init(|| self.find_entities())
    }

    pub fn entity(&self, id: &str) -> Option<&Ent2> {
        self.entities().get(id)
    }

    /// Only the visible lines that bound the part's shadow: its outside shape and its through openings.
    pub fn outline(&self) -> &[Polyline] {
        self.outline.get_or_init(|| {
            let (width, height) = (self.bbox[2] - self.bbox[0], self.bbox[3] - self.bbox[1]);
            let mut step = (self.deflection * 4.0).max(0.05).max(width.max(height) / 1500.0);
            let pictorial = self.camera.eye.iter().all(|c| c.abs() < 0.999);
            // At least a pixel and a half of the picture looked at, for a pixel counts as covered when the part only begins
            // in it. (Drawings made with OpenCascade keep what they had: there the outline of a flat view has gaps.)
            if pictorial {
                step = step.max(1.6 / FACE_MAP.0.min(FACE_MAP.1 / width.max(height).max(1e-6)));
            } else if cfg!(not(feature = "occt")) {
                step = step.max(1.6 / SHADOW.0.min(SHADOW.1 / width.max(height).max(1e-6)));
            }
            let mut kept = Vec::new();
            for poly in &self.visible {
                let mut run: Polyline = Vec::new();
                for w in poly.windows(2) {
                    let (a, b) = (w[0], w[1]);
                    let d = g::sub(b, a);
                    let length = g::length(d);
                    if length < 1e-9 {
                        continue;
                    }
                    let n = [-d[1] / length * step, d[0] / length * step];
                    let m = g::lerp(a, b, 0.5);
                    let (one, other) = (g::add(m, n), g::sub(m, n));
                    // Seen at an angle, the outline alone is a flat hexagon. Also keep the edges where the surface
                    // turns from one main direction to another: a block then reads as a block, while repeated edges
                    // within one face (laminations, slots) stay left out.
                    let edge = if pictorial { self.face_class(one) != self.face_class(other) } else { self.on_material(one) != self.on_material(other) };
                    if edge {
                        if run.is_empty() {
                            run.push(a);
                        }
                        run.push(b);
                    } else if !run.is_empty() {
                        kept.push(std::mem::take(&mut run));
                    }
                }
                if !run.is_empty() {
                    kept.push(run);
                }
            }
            kept
        })
    }

    /// Which way the surface seen at this view point faces: 0 for no part there, else 1, 2 or 3 for the model axis its normal is nearest to.
    fn face_class(&self, p: Pt) -> u8 {
        match self.facing.get_or_init(|| self.facing_mask()) {
            Some(mask) => mask.at(p),
            None => u8::from(self.on_material(p)),
        }
    }

    fn facing_mask(&self) -> Option<Mask> {
        let tris = tessellate(&self.body);
        if tris.len() > MANY_TRIANGLES {
            return None; // too many faces to map one by one: the plain outline is used
        }
        let mut mask = Mask::new(self.bbox, FACE_MAP.0, FACE_MAP.1);
        let mut depths = DepthMap::new(mask.width, mask.height);
        for t in tris {
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0])).map(f64::abs);
            if n.iter().all(|&c| c < 1e-12) {
                continue;
            }
            let axis = if n[0] >= n[1] && n[0] >= n[2] { 1 } else if n[1] >= n[2] { 2 } else { 3 };
            let px = t.map(|q| mask.to_pixels(self.project(q)));
            depths.lay(px, t.map(|q| self.depth(q)), |at| mask.pixels[at] = axis);
        }
        Some(mask)
    }

    // ---- coordinates -------------------------------------------------

    pub fn project(&self, point: Vec3) -> Pt {
        let d = sub(point, self.center3);
        let p = [dot(d, self.camera.right), dot(d, self.camera.up)];
        if self.breaks.is_empty() { p } else { self.squash(p) }
    }

    pub fn unproject(&self, p: Pt) -> Vec3 {
        let p = if self.breaks.is_empty() { p } else { self.true_point(p) };
        add(self.center3, add(mul(self.camera.right, p[0]), mul(self.camera.up, p[1])))
    }

    pub fn depth(&self, point: Vec3) -> f64 {
        dot(point, self.camera.eye)
    }

    // ---- broken views ------------------------------------------------

    /// True view position to drawn position: each broken stretch shrinks to its gap.
    pub fn squash(&self, p: Pt) -> Pt {
        squash(&self.breaks, p)
    }

    /// Drawn position back to the true view position (inside a gap: spread over the stretch left out).
    pub fn true_point(&self, p: Pt) -> Pt {
        true_point(&self.breaks, p)
    }

    /// Is this drawn point inside the gap of a break (where nothing of the part is shown)?
    pub fn in_gap(&self, p: Pt) -> bool {
        in_gap(&self.breaks, p)
    }

    fn apply_breaks(&mut self) {
        let true_box = lines_box(&self.visible).unwrap_or([0.0; 4]);
        // Across the view, from where to where the part is cut at this position: the break line spans that and little more.
        let width_at = |axis: usize, edge: f64| -> (f64, f64) {
            let other = 1 - axis;
            let hits = self.visible.iter().flat_map(|poly| poly.windows(2)).filter_map(|w| {
                let (a, b) = (w[0], w[1]);
                ((a[axis] - edge) * (b[axis] - edge) <= 0.0 && (b[axis] - a[axis]).abs() > 1e-12)
                    .then(|| a[other] + (b[other] - a[other]) * (edge - a[axis]) / (b[axis] - a[axis]))
            });
            let (lo, hi) = hits.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), h| (lo.min(h), hi.max(h)));
            if hi - lo > 1e-9 { (lo, hi) } else { (true_box[other], true_box[other + 2]) }
        };
        let widths: Vec<[(f64, f64); 2]> = self.breaks.iter().map(|b| [width_at(b.axis, b.from), width_at(b.axis, b.to)]).collect();
        self.visible = cut_out(&self.visible, &self.breaks);
        self.hidden = cut_out(&self.hidden, &self.breaks);
        // Break lines: a zigzag across the part on each side of the gap.
        for (b, ends) in self.breaks.iter().zip(widths) {
            for (edge, sign, (lo, hi)) in [(b.from, 1.0, ends[0]), (b.to, -1.0, ends[1])] {
                // A break line runs a little past the outline it cuts (about 2.5 mm on paper), not across the whole view.
                let (span0, span1) = (lo - b.gap * 0.6, hi + b.gap * 0.6);
                let mid = (span0 + span1) / 2.0;
                let amp = (b.gap * 0.35).min(2.0);
                let corners = [(span0, 0.0), (mid - amp, 0.0), (mid - amp / 2.0, sign * amp), (mid + amp / 2.0, -sign * amp), (mid + amp, 0.0), (span1, 0.0)];
                let zigzag = corners.map(|(c, off)| {
                    let mut q = [c; 2];
                    q[b.axis] = edge - sign * 1e-9;
                    let mut d = squash(&self.breaks, q);
                    d[b.axis] += off;
                    d
                });
                self.break_lines.push(zigzag.to_vec());
            }
        }
    }

    // ---- features ----------------------------------------------------

    fn find_entities(&self) -> Entities {
        let mut found: Vec<Ent2> = self.body.edges.values().filter_map(|e| self.edge_entity(e)).collect();
        for face in self.body.faces.values() {
            self.silhouettes(face, &mut found);
        }
        let tol = self.deflection * 3.0 + 0.01;
        let seen = |ent: &Ent2| visibility(ent, tol, &self.vis_grid, &self.hid_grid);
        Entities::choose(found.into_iter().filter_map(|mut ent| {
            let seen = seen(&ent);
            ent.visible = seen.unwrap_or(Seen::Hidden);
            (seen.is_some() || ent.source == Source::Edge).then_some((ent, seen))
        }))
    }

    /// The outline of a round face seen from the side, which is no edge of the part but can be dimensioned like one.
    fn silhouettes(&self, face: &Face3, found: &mut Vec<Ent2>) {
        if let (FaceKind::Sphere, Some(origin), Some(radius)) = (face.kind, face.origin, face.radius) {
            // A ball looks the same from every side: its outline is a circle of the ball's own radius.
            if radius != 0.0 {
                let c = self.project(origin);
                let start = [c[0] + radius, c[1]];
                found.push(Ent2::new(format!("{}.s1", face.id), EntKind::Circle, start, start).round(c, radius, 0.0, 360.0).at_depth(self.depth(origin)).silhouette());
            }
            return;
        }
        let (Some(axis), Some(xdir), Some(radius)) = (face.axis, face.xdir, face.radius) else { return };
        if dot(axis, self.camera.eye).abs() > 1e-6 {
            return;
        }
        let across = unit(cross(axis, self.camera.eye));
        let ydir = cross(axis, xdir);
        for (sign, name) in [(1.0, "s1"), (-1.0, "s2")] {
            let side = mul(across, sign);
            let angle = dot(side, ydir).atan2(dot(side, xdir));
            if face.span < TAU - 1e-6 && modulo(angle - face.u0, TAU) > face.span + 1e-6 {
                continue; // the face does not reach round to this side
            }
            let id = format!("{}.{name}", face.id);
            if let (FaceKind::Torus, Some(origin), Some(major)) = (face.kind, face.origin, face.major_radius) {
                // A fillet on a turned part shows as an arc on each side of the axis.
                let center3 = add(origin, mul(side, major));
                let at = |v: f64| self.project(add(center3, add(mul(side, radius * v.cos()), mul(axis, radius * v.sin()))));
                let c = self.project(center3);
                let ends = [at(face.v0), at((face.v0 + face.v1) / 2.0), at(face.v1)];
                found.push(Ent2::arc(id, c, radius, ends).at_depth(self.depth(center3)).silhouette());
            } else if let Some(s) = face.axis_span() {
                // The two outlines of a cylinder; or the sloping ones of a chamfer or taper on a turned part, so they
                // can be picked for an angle, a chamfer callout or a taper.
                let a = self.project(add(s.a0, mul(side, s.r0)));
                let b = self.project(add(s.a1, mul(side, s.r1)));
                if g::dist(a, b) >= 1e-6 {
                    found.push(Ent2::new(id, EntKind::Line, a, b).at_depth(self.depth(s.a0)).silhouette());
                }
            }
        }
    }

    fn edge_entity(&self, edge: &Edge3) -> Option<Ent2> {
        let pts: Vec<Pt> = edge.samples.iter().map(|&p| self.project(p)).collect();
        let depth = num::sum(edge.samples.iter().map(|&p| self.depth(p))) / edge.samples.len() as f64;
        let thin = 1e-6 * self.body.size().max(1e-9) + 1e-7;
        let bx = g::box_of(&pts);
        if (bx[2] - bx[0]).max(bx[3] - bx[1]) < thin {
            return None; // seen end-on
        }
        let id = edge.id.clone();
        if let (true, Some(axis), Some(center), Some(radius)) = (edge.kind.is_round(), edge.axis, edge.center, edge.radius)
            && (dot(axis, self.camera.eye).abs() - 1.0).abs() < 1e-9
        {
            let c = self.project(center);
            if edge.kind == EdgeKind::Circle {
                let start = g::polar(c, radius, 0.0);
                return Some(Ent2::new(id, EntKind::Circle, start, start).round(c, radius, 0.0, 360.0).at_depth(depth));
            }
            return Some(Ent2::arc(id, c, radius, [edge.p0, edge.mid, edge.p1].map(|p| self.project(p))).at_depth(depth));
        }
        // Straight in this view? Take the two extreme points along the main direction.
        let (first, last) = (*pts.first()?, *pts.last()?);
        let far = num::max_by(pts.iter().copied(), |&p| g::dist(p, first))?;
        let direction = g::unit(g::sub(far, first));
        let normal = g::perp(direction);
        if pts.iter().all(|&p| g::dot(g::sub(p, first), normal).abs() < thin) {
            let lo = num::min_by(pts.iter().copied(), |&p| g::dot(p, direction))?;
            let hi = num::max_by(pts.iter().copied(), |&p| g::dot(p, direction))?;
            let mut ent = Ent2::new(id, EntKind::Line, lo, hi).at_depth(depth);
            if edge.kind.is_round() {
                ent.true_radius = edge.radius;
            }
            return Some(ent);
        }
        let mut ent = Ent2::new(id, EntKind::Curve, first, last).at_depth(depth);
        ent.pts = pts;
        Some(ent)
    }

    // ---- shading and material test -----------------------------------

    /// Front-facing triangles, far to near, each with a grey tone, for the shaded view.
    pub fn triangles(&self) -> &[Shade] {
        self.shades.get_or_init(|| {
            let cam = &self.camera;
            let light = unit(add(add(mul(cam.right, -0.35), mul(cam.up, 0.75)), mul(cam.eye, 0.55)));
            let tris = tessellate(&self.body);
            let smooth = smooth_normals(tris);
            let bright = |normal: Vec3| 120.0 + 125.0 * dot(normal, light).max(0.0);
            let facets = tris.iter().enumerate().filter_map(|(k, &t)| {
                let normal = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let n = dot(normal, normal).sqrt();
                if n < 1e-12 {
                    return None;
                }
                let normal = mul(normal, 1.0 / n);
                if dot(normal, cam.eye) < 0.02 {
                    return None;
                }
                let dz = t.map(|q| self.depth(q));
                let p = t.map(|q| self.project(q));
                let tone = smooth.get(k).map_or_else(|| Tone::even(bright(normal)), |corners| Tone::across(p, corners.map(bright)));
                Some(Facet { p, dz, under: false, depth: (dz[0] + dz[1] + dz[2]) / 3.0, tone })
            });
            let mut out: Vec<Shade> = vec![];
            raster::seen(facets.collect()).iter().for_each(|facet| facet.shades(&mut out));
            out.sort_by(|a, b| b.under.cmp(&a.under).then(num::order(&a.depth, &b.depth)));
            out
        })
    }

    /// Does this view point fall on the part (inside its outline, not in a through opening)?
    pub fn on_material(&self, p: Pt) -> bool {
        match self.material_mask() {
            Some(mask) => mask.at(p) > 0,
            None => g::box_contains(self.bbox, p, 0.0),
        }
    }

    /// The shadow of the part. None when no mesh of it could be made.
    pub fn material_mask(&self) -> Option<&Mask> {
        self.mask
            .get_or_init(|| {
                let tris = tessellate(&self.body);
                if tris.is_empty() {
                    return None;
                }
                let mut mask = Mask::new(self.bbox, SHADOW.0, SHADOW.1);
                for t in tris {
                    let corners = t.map(|q| mask.to_pixels(self.project(q)));
                    mask.fill_triangle(corners, 255);
                }
                Some(mask)
            })
            .as_ref()
    }
}

/// How a feature shows among the drawn lines; None when it is not drawn at all.
fn visibility(ent: &Ent2, tol: f64, visible: &SegGrid, hidden: &SegGrid) -> Option<Seen> {
    let poly = ent.polyline();
    let total = g::polyline_length(&poly);
    if total < 1e-9 {
        return None;
    }
    let mut samples = Vec::with_capacity(5);
    for frac in [0.12, 0.31, 0.5, 0.69, 0.88] {
        let target = total * frac;
        let mut run = 0.0;
        for w in poly.windows(2) {
            let step = g::dist(w[0], w[1]);
            if run + step >= target && step > 0.0 {
                let at = (target - run) / step;
                // The corners of a curve's polyline lie on the curve; between them it can be further off than `tol`,
                // and whether it then counts as drawn is chance. (Drawings made with OpenCascade keep what they had.)
                let on_curve = ent.kind == EntKind::Curve && cfg!(not(feature = "occt"));
                samples.push(if on_curve { w[usize::from(at > 0.5)] } else { g::lerp(w[0], w[1], at) });
                break;
            }
            run += step;
        }
    }
    let near = |grid: &SegGrid| samples.iter().filter(|&&p| grid.point_near(p, tol)).count();
    let seen = near(visible);
    // Any visible piece of a silhouette will do; of an edge, most of it.
    if seen >= 3 || (ent.source == Source::Silhouette && seen >= 1) {
        Some(Seen::Visible)
    } else if seen + near(hidden) >= 3 {
        Some(Seen::Hidden)
    } else {
        None
    }
}

fn lines_box(polys: &[Polyline]) -> Option<Box2> {
    polys.iter().any(|p| !p.is_empty()).then(|| g::box_of(polys.iter().flatten()))
}

/// Grid cell size: finer when a view holds many line pieces, so lookups stay quick.
pub(crate) fn cell_size(bx: Box2, count: usize) -> f64 {
    let span = (bx[2] - bx[0]).max(bx[3] - bx[1]).max(1e-6);
    (span / 400.0).max((span / 60.0).max(1.0).min(span / 60f64.max((count as f64).sqrt() / 2.0)))
}

fn line_grids(bbox: Box2, visible: &[Polyline], hidden: &[Polyline]) -> (SegGrid, SegGrid) {
    let cell = cell_size(bbox, visible.iter().chain(hidden).map(Vec::len).sum());
    let grid = |polys: &[Polyline]| {
        let mut grid = SegGrid::new(cell);
        for poly in polys {
            grid.add_polyline(poly, ());
        }
        grid
    };
    (grid(visible), grid(hidden))
}

fn squash(breaks: &[Break], p: Pt) -> Pt {
    let mut out = p;
    for (axis, slot) in out.iter_mut().enumerate() {
        let (mut c, mut shift) = (*slot, 0.0);
        for b in breaks.iter().filter(|b| b.axis == axis) {
            if c >= b.to {
                shift += (b.to - b.from) - b.gap;
            } else if c > b.from {
                c = b.from + (c - b.from) / (b.to - b.from) * b.gap;
                break;
            }
        }
        *slot = c - shift;
    }
    out
}

fn true_point(breaks: &[Break], p: Pt) -> Pt {
    let mut out = p;
    for (axis, slot) in out.iter_mut().enumerate() {
        let (mut c, mut removed) = (*slot, 0.0);
        for b in breaks.iter().filter(|b| b.axis == axis) {
            let start = b.from - removed;
            if c >= start + b.gap {
                removed += (b.to - b.from) - b.gap;
            } else if c > start {
                c = b.from + (c - start) / b.gap * (b.to - b.from) - removed;
                break;
            } else {
                break;
            }
        }
        *slot = c + removed;
    }
    out
}

fn in_gap(breaks: &[Break], p: Pt) -> bool {
    (0..2).any(|axis| {
        let mut removed = 0.0;
        breaks.iter().filter(|b| b.axis == axis).any(|b| {
            let start = b.from - removed;
            removed += (b.to - b.from) - b.gap;
            start < p[axis] && p[axis] < start + b.gap
        })
    })
}

/// Takes the broken stretches out of lines and moves what is left together.
fn cut_out(polys: &[Polyline], breaks: &[Break]) -> Vec<Polyline> {
    let mut out = Vec::new();
    for poly in polys {
        let mut pieces = vec![poly.clone()];
        for b in breaks {
            let mut next = Vec::new();
            for piece in &pieces {
                let mut run: Polyline = Vec::new();
                for w in piece.windows(2) {
                    let (p, q) = (w[0], w[1]);
                    let (ca, cb) = (p[b.axis], q[b.axis]);
                    let mut ts = vec![0.0, 1.0];
                    if (cb - ca).abs() > 1e-12 {
                        ts.extend([(b.from - ca) / (cb - ca), (b.to - ca) / (cb - ca)].into_iter().filter(|t| 0.0 < *t && *t < 1.0));
                    }
                    ts.sort_by(f64::total_cmp);
                    for t in ts.windows(2) {
                        let m = ca + (cb - ca) * (t[0] + t[1]) / 2.0;
                        if b.from < m && m < b.to {
                            if run.len() >= 2 {
                                next.push(std::mem::take(&mut run));
                            }
                            run.clear();
                        } else {
                            if run.is_empty() {
                                run.push(g::lerp(p, q, t[0]));
                            }
                            run.push(g::lerp(p, q, t[1]));
                        }
                    }
                }
                if run.len() >= 2 {
                    next.push(run);
                }
            }
            pieces = next;
        }
        out.extend(pieces);
    }
    for p in out.iter_mut().flatten() {
        *p = squash(breaks, *p);
    }
    out
}

/// The direction the surface faces at the corners of each triangle: between triangles that belong to one curved face the
/// mean of theirs, at a real edge the triangle's own. Empty for a model with very many triangles.
fn smooth_normals(tris: &[[Vec3; 3]]) -> Vec<[Vec3; 3]> {
    /// The cosine of the largest turn between two triangles of one curved face; they are meshed at half of it.
    const ONE_FACE: f64 = 0.92;
    if tris.len() > MANY_TRIANGLES {
        return vec![];
    }
    let key = |p: Vec3| p.map(|c| (c * 1e4).round() as i64);
    let large: Vec<Vec3> = tris.iter().map(|t| cross(sub(t[1], t[0]), sub(t[2], t[0]))).collect();
    let mut at: FxHashMap<[i64; 3], Vec<usize>> = FxHashMap::default();
    for (k, t) in tris.iter().enumerate() {
        for &p in t {
            at.entry(key(p)).or_default().push(k);
        }
    }
    let size = |v: Vec3| dot(v, v).sqrt();
    let corner = |k: usize, p: Vec3| {
        let own = large[k];
        let near = at[&key(p)].iter().map(|&j| large[j]).filter(|&n| dot(own, n) > ONE_FACE * size(own) * size(n));
        // The larger triangle weighs more.
        let all = near.fold([0.0; 3], add);
        let n = size(all);
        if n < 1e-15 { own } else { mul(all, 1.0 / n) }
    };
    tris.iter().enumerate().map(|(k, t)| t.map(|p| corner(k, p))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BREAKS: [Break; 2] = [Break { axis: 0, from: 10.0, to: 40.0, gap: 5.0 }, Break { axis: 0, from: 60.0, to: 80.0, gap: 5.0 }];

    #[test]
    fn named_cameras() {
        let front = standard_camera("front", "-Y", "+Z").unwrap();
        assert_eq!((front.eye, front.right, front.up), ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]));
        let top = standard_camera("top", "-Y", "+Z").unwrap();
        assert_eq!((top.right, top.up), ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
        assert!(standard_camera("front", "+Z", "-Z").unwrap_err().0.contains("must be different axes"));
        assert!(standard_camera("front", "Z", "-Z").unwrap_err().0.contains("must be one of +X"));
        assert_eq!(standard_camera("side", "-Y", "+Z").unwrap_err().0, "Unknown view direction 'side'. Use one of: front, back, top, bottom, right, left, iso, iso_left, iso_back, iso_bottom.");
    }

    #[test]
    fn squashed_points_come_back() {
        assert_eq!(squash(&BREAKS, [50.0, 7.0]), [25.0, 7.0]);
        assert_eq!(squash(&BREAKS, [100.0, 7.0]), [60.0, 7.0]);
        for x in [-5.0, 9.0, 12.0, 25.0, 39.0, 41.0, 59.0, 70.0, 79.0, 95.0] {
            let back = true_point(&BREAKS, squash(&BREAKS, [x, 3.0]));
            assert!((back[0] - x).abs() < 1e-9 && back[1] == 3.0, "{x} came back as {}", back[0]);
        }
        assert!(in_gap(&BREAKS, [12.0, 0.0]) && !in_gap(&BREAKS, [16.0, 0.0]) && in_gap(&BREAKS, [36.0, 0.0]));
    }

    #[test]
    fn a_line_loses_its_broken_stretches() {
        let cut = cut_out(&[vec![[0.0, 0.0], [100.0, 0.0]], vec![[20.0, 0.0], [20.0, 9.0]]], &BREAKS);
        let xs: Vec<Vec<f64>> = cut.iter().map(|poly| poly.iter().map(|p| p[0]).collect()).collect();
        assert_eq!(xs, vec![vec![0.0, 10.0], vec![15.0, 35.0], vec![40.0, 60.0]]);
    }

    #[cfg(not(feature = "occt"))]
    #[test]
    fn the_outline_of_a_block_is_closed() {
        for size in [[30.0, 20.0, 10.0], [195.0, 30.0, 25.0], [1200.0, 40.0, 700.0]] {
            let shape = dimension_shape::Shape::block([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], size).unwrap();
            let body = Arc::new(Body::new(shape, "").unwrap());
            let view = ViewGeom::new(body, standard_camera("front", "-Y", "+Z").unwrap(), &ViewOptions::default()).unwrap();
            let length: f64 = view.outline().iter().map(|line| g::polyline_length(line)).sum();
            assert!((length - 2.0 * (size[0] + size[2])).abs() < 1e-6, "{length}");
        }
    }

    #[test]
    fn a_block_seen_from_the_front() {
        let shape = dimension_shape::Shape::block([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [30.0, 20.0, 10.0]).unwrap();
        let body = Arc::new(Body::new(shape, "").unwrap());
        let view = ViewGeom::new(body.clone(), standard_camera("front", "-Y", "+Z").unwrap(), &ViewOptions::default()).unwrap();
        assert_eq!(view.visible.len(), 4);
        assert!(view.hidden.is_empty());
        assert!(view.bbox.iter().zip([-15.0, -5.0, 15.0, 5.0]).all(|(a, b)| (a - b).abs() < 1e-6));
        // Four edges seen, four behind them known as the same ones.
        assert_eq!((view.entities().by_id.len(), view.entities().alias.len()), (4, 4));
        assert!(view.on_material([0.0, 0.0]) && !view.on_material([16.0, 0.0]));
        assert_eq!(view.outline().len(), 4);
        assert_eq!(view.triangles().len(), 2);
        let breaks = [Break { axis: 0, from: -5.0, to: 5.0, gap: 2.0 }];
        let broken = ViewGeom::new(body, view.camera, &ViewOptions { breaks: &breaks, ..Default::default() }).unwrap();
        assert!((broken.bbox[2] - broken.bbox[0] - 22.0).abs() < 1e-6);
        assert_eq!(broken.break_lines.len(), 2);
    }
}
