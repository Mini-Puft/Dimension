//! Views that show less than a whole cut part: only the cut face, or an aligned section.
//!
//! What such a view holds (its lines, its size, the features to dimension) is answered for what it shows; everything
//! else is asked of the view of the whole cut part, `Geom::whole`.

use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

use super::entity::{Ent2, Entities, Seen, Source};
use super::hatch::CutFace;
use super::{Polyline, ViewGeom, cell_size, line_grids, visibility};
use crate::body::FaceKind;
use crate::geom2d::{self as g, Box2, Pt, SegGrid};
use crate::vec::dot;

/// What a removed or revolved section shows: only the cut face itself.
pub struct SliceGeom {
    pub whole: Arc<ViewGeom>,
    pub loops: Vec<CutFace>,
    /// Where the cutting plane lies along the line of sight.
    pub depths: Vec<f64>,
    pub visible: Vec<Polyline>,
    pub bbox: Box2,
    boxes: Vec<Box2>,
    entities: OnceLock<Entities>,
    grid: OnceLock<SegGrid>,
}

impl SliceGeom {
    pub fn new(whole: Arc<ViewGeom>, loops: Vec<CutFace>, depths: Vec<f64>) -> SliceGeom {
        let closed = |ring: &Vec<Pt>| ring.iter().chain(ring.first()).copied().collect();
        let visible: Vec<Polyline> = loops.iter().flatten().map(closed).collect();
        let bbox = if visible.is_empty() { whole.bbox } else { g::box_of(visible.iter().flatten()) };
        let boxes = loops.iter().map(|rings| g::box_of(&rings[0])).collect();
        SliceGeom { whole, loops, depths, visible, bbox, boxes, entities: OnceLock::new(), grid: OnceLock::new() }
    }

    /// The cut faces whose outer boundary goes round the point.
    fn faces_round(&self, p: Pt) -> impl Iterator<Item = &CutFace> {
        self.loops.iter().zip(&self.boxes).filter(move |(rings, bx)| g::box_contains(**bx, p, 0.0) && g::point_in_poly(p, &rings[0])).map(|(rings, _)| rings)
    }

    pub fn on_material(&self, p: Pt) -> bool {
        self.faces_round(p).any(|rings| !rings[1..].iter().any(|hole| g::point_in_poly(p, hole)))
    }

    /// Inside the outer boundary of a cut face (on its material or in one of its openings).
    pub fn within(&self, p: Pt) -> bool {
        self.faces_round(p).next().is_some()
    }

    /// Radius of the opening of a cut face that `p` is the centre of (a hole or bore the plane cuts across), or None.
    pub fn opening_radius(&self, p: Pt) -> Option<f64> {
        let near = self.loops.iter().zip(&self.boxes).filter(|(_, bx)| g::box_contains(**bx, p, 0.0));
        let hole = near.flat_map(|(rings, _)| &rings[1..]).find(|hole| g::point_in_poly(p, hole))?;
        let (lo, hi) = hole.iter().map(|&q| g::dist(p, q)).fold((f64::INFINITY, 0f64), |(lo, hi), d| (lo.min(d), hi.max(d)));
        (lo > 0.5 * hi).then_some(lo)
    }

    pub fn entities(&self) -> &Entities {
        self.entities.get_or_init(|| {
            // The edges that bound the faces lying in the cutting plane (seen square on, all at one depth).
            let (body, eye) = (&self.whole.body, self.whole.camera.eye);
            let mut on_face: HashSet<&str> = HashSet::new();
            for face in body.faces.values().filter(|f| f.kind == FaceKind::Plane) {
                let square = face.normal.is_some_and(|n| (dot(n, eye).abs() - 1.0).abs() <= 1e-6);
                let far = |d: &f64| (dot(face.centroid, eye) - d).abs() > 1e-5 * body.size().max(1.0);
                if !square || (!self.depths.is_empty() && self.depths.iter().all(far)) {
                    continue;
                }
                let ring: Vec<Pt> = face.edges.iter().filter_map(|e| body.edges.get(e)).map(|e| self.whole.project(e.mid)).collect();
                let center = self.whole.project(face.centroid);
                let in_box = |&q: &Pt| self.boxes.iter().any(|&bx| g::box_contains(bx, q, 1e-3));
                if !ring.is_empty() && ring.iter().chain([&center]).all(in_box) && self.on_rings(&ring) {
                    on_face.extend(face.edges.iter().map(String::as_str));
                }
            }
            let mut out = Entities::default();
            for ent in self.whole.entities().by_id.values() {
                if std::iter::once(&ent.id).chain(&ent.same).any(|id| on_face.contains(id.as_str())) {
                    out.insert(ent.clone());
                }
            }
            out
        })
    }

    fn on_rings(&self, pts: &[Pt]) -> bool {
        let grid = self.grid.get_or_init(|| {
            let mut grid = SegGrid::new(cell_size(self.bbox, self.visible.iter().map(Vec::len).sum()));
            for poly in &self.visible {
                grid.add_polyline(poly, ());
            }
            grid
        });
        let tol = 0.01 * (self.bbox[2] - self.bbox[0]).max(self.bbox[3] - self.bbox[1]).max(1.0) * 0.5 + 0.02;
        pts.iter().all(|&q| grid.point_near(q, tol))
    }
}

/// What an aligned section shows: the cut face of the part with one half swung into line, and beyond the plane what a
/// flat cut shows (ASME Y14.3, 3.8).
///
/// The drawn lines are worked out by the view on the sheet. The features on offer are the edges that are drawn: those
/// of the swung body that kept their lines, and of the body cut straight through (`flat`) those that show behind the
/// swung half (named with that body's own prefix). Everything else is the swung body's.
pub struct AlignedGeom {
    pub whole: Arc<ViewGeom>,
    pub flat: Option<Arc<ViewGeom>>,
    pub visible: Vec<Polyline>,
    pub hidden: Vec<Polyline>,
    pub vis_grid: SegGrid,
    pub hid_grid: SegGrid,
    entities: OnceLock<Entities>,
}

impl AlignedGeom {
    pub fn new(whole: Arc<ViewGeom>, flat: Option<Arc<ViewGeom>>, visible: Vec<Polyline>, hidden: Vec<Polyline>) -> AlignedGeom {
        let (vis_grid, hid_grid) = line_grids(whole.bbox, &visible, &hidden);
        AlignedGeom { whole, flat, visible, hidden, vis_grid, hid_grid, entities: OnceLock::new() }
    }

    pub fn entities(&self) -> &Entities {
        self.entities.get_or_init(|| {
            let tol = self.whole.deflection * 3.0 + 0.01;
            let mut out = Entities::default();
            let mut keys = HashSet::new();
            for ent in self.whole.entities().by_id.values() {
                // An edge of the swung half that no flat cut shows is not drawn, and so not offered.
                let Some(visible) = visibility(ent, tol, &self.vis_grid, &self.hid_grid) else { continue };
                keys.insert(ent.key());
                out.insert(Ent2 { visible, ..ent.clone() });
            }
            for ent in self.flat.iter().flat_map(|flat| flat.entities().by_id.values()) {
                if out.by_id.contains_key(&ent.id) || ent.visible != Seen::Visible || keys.contains(&ent.key()) {
                    continue;
                }
                // Here even a silhouette must be seen for most of its length.
                let strict = Ent2 { source: Source::Edge, ..ent.clone() };
                if visibility(&strict, tol, &self.vis_grid, &self.hid_grid) == Some(Seen::Visible) {
                    keys.insert(ent.key());
                    out.by_id.insert(ent.id.clone(), ent.clone());
                }
            }
            out
        })
    }
}

/// What a view on a sheet shows of the model.
#[derive(Clone)]
pub enum Geom {
    Whole(Arc<ViewGeom>),
    Slice(Arc<SliceGeom>),
    Aligned(Arc<AlignedGeom>),
}

impl Geom {
    /// The view of the whole (cut) part: its camera, its coordinates, its body, its shading.
    pub fn whole(&self) -> &Arc<ViewGeom> {
        match self {
            Geom::Whole(v) => v,
            Geom::Slice(s) => &s.whole,
            Geom::Aligned(a) => &a.whole,
        }
    }

    pub fn visible(&self) -> &[Polyline] {
        match self {
            Geom::Whole(v) => &v.visible,
            Geom::Slice(s) => &s.visible,
            Geom::Aligned(a) => &a.visible,
        }
    }

    pub fn hidden(&self) -> &[Polyline] {
        match self {
            Geom::Whole(v) => &v.hidden,
            Geom::Slice(_) => &[],
            Geom::Aligned(a) => &a.hidden,
        }
    }

    pub fn bbox(&self) -> Box2 {
        match self {
            Geom::Slice(s) => s.bbox,
            other => other.whole().bbox,
        }
    }

    pub fn vis_grid(&self) -> &SegGrid {
        match self {
            Geom::Aligned(a) => &a.vis_grid,
            other => &other.whole().vis_grid,
        }
    }

    pub fn hid_grid(&self) -> &SegGrid {
        match self {
            Geom::Aligned(a) => &a.hid_grid,
            other => &other.whole().hid_grid,
        }
    }

    pub fn entities(&self) -> &Entities {
        match self {
            Geom::Whole(v) => v.entities(),
            Geom::Slice(s) => s.entities(),
            Geom::Aligned(a) => a.entities(),
        }
    }

    pub fn entity(&self, id: &str) -> Option<&Ent2> {
        self.entities().get(id)
    }

    pub fn outline(&self) -> &[Polyline] {
        match self {
            Geom::Slice(s) => &s.visible,
            other => other.whole().outline(),
        }
    }

    pub fn on_material(&self, p: Pt) -> bool {
        match self {
            Geom::Slice(s) => s.on_material(p),
            other => other.whole().on_material(p),
        }
    }
}
