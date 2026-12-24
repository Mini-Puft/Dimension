//! Finds everything two solids have in common on their skins: points, stretches of edges, and new edges where faces
//! cross.
//!
//! Points come first. Every point at which an edge of one solid passes through a face of the other is found once and
//! then has one number, whichever edge or face is asked about it. The curves in which faces meet are cut only at such
//! points, so all pieces fit together end to end without comparing positions again.

use rustc_hash::{FxHashMap, FxHashSet};

use super::meet::{Meet, Scope, meet};
use super::trace::trace;
use crate::curve::Curve;
use crate::inside::{curve_stops, line_through, touches, zeros};
use crate::math::*;
use crate::parallel::{all_in_parallel, in_parallel};
use crate::region::{Region, Side};
use crate::surface::Surface;
use crate::topology::*;

/// Points closer than this are one point, in millimetres. Edges read from files may lie further off their faces; what
/// they are off is added.
pub const SAME: f64 = 1e-6;

pub type NodeId = usize;
pub type PieceId = usize;

#[derive(Debug, Clone, Copy)]
pub struct Node {
    pub at: Vec3,
    /// How far the edges that end here may be from the point.
    pub slack: f64,
    /// How far a curve on a face may pass from the point. Where an edge that lies a little off its faces runs nearly
    /// along the other solid, their crossings are found a good deal further on than that of the edge.
    wide: f64,
}

/// A stretch of an edge between two neighbouring nodes, or a new edge.
#[derive(Debug, Clone)]
pub struct Piece {
    pub curve: Option<Curve>,
    pub range: [f64; 2],
    pub ends: [NodeId; 2],
    /// The edge it is a part of; `None` for a new one.
    pub of: Option<EdgeId>,
    pub slack: f64,
}

impl Piece {
    pub fn point(&self, k: f64) -> Option<Vec3> {
        self.curve.as_ref().map(|c| c.point(self.range[0] + (self.range[1] - self.range[0]) * k))
    }
}

/// The two solids lie one behind the other in one shape; `faces` and `edges` tell where the second begins.
pub struct Arrangement<'a> {
    pub shape: &'a Shape,
    second: [usize; 2],
    cracks: Vec<f64>,
    face_box: Vec<Bounds>,
    edge_box: Vec<Bounds>,
    regions: Vec<Option<Region<'a>>>,
    used_by: Vec<Vec<FaceId>>,
    pub nodes: Vec<Node>,
    /// The node that stands for each vertex.
    vertex_node: Vec<NodeId>,
    /// Nodes on each edge, with their parameters.
    stops: Vec<Vec<(f64, NodeId)>>,
    /// Nodes on each face, those of its border not included.
    on: Vec<FxHashSet<NodeId>>,
    /// Vertices found to lie off a face.
    off: FxHashSet<(NodeId, FaceId)>,
    pub pieces: Vec<Piece>,
    /// The pieces of each edge, in the direction of its curve.
    pub parts: Vec<Vec<PieceId>>,
    /// Pieces that lie inside each face, away from its border.
    pub inner: Vec<Vec<PieceId>>,
    /// A piece of the second solid that is also one of the first: which, and whether it runs the other way.
    pub twin: FxHashMap<PieceId, (PieceId, bool)>,
    /// New edges along which faces only touch, or in which two faces of one solid do: they may end in the open.
    pub shared: FxHashSet<PieceId>,
    /// Pieces of a border of one solid along which a face of the other passes.
    beside: Vec<(FaceId, PieceId)>,
    /// Crossings of two faces too short to tell whether they lie inside both.
    doubtful: Vec<(FaceId, FaceId, Piece)>,
    /// Faces of the one and the other solid on the same surface.
    pub level: FxHashSet<(FaceId, FaceId)>,
}

/// How many times its own looseness a corner may be from a crossing it stands for.
const FAR_CORNER: f64 = 30.0;

/// The least sine of an angle that is reckoned with. At a flatter one places are not known at all.
const FLATTEST: f64 = 0.02;

/// Closed curves shorter than this, in millimetres, are left out: there a face only just touches the other. What such a
/// ring cuts off is far too small to see, and too small for its inside to be found.
const LEAST_RING: f64 = 3e-3;

/// Shares of a stretch at which it is looked at. Uneven, because a helix comes back to a plane at even steps.
const LOOKS: [f64; 8] = [0.0, 0.090_17, 0.236_07, 0.381_97, 0.527_86, 0.618_03, 0.854_1, 1.0];

impl<'a> Arrangement<'a> {
    pub fn new(shape: &'a Shape, second: [usize; 2]) -> Self {
        let cracks = shape.cracks();
        let mut slack = shape.corner_gaps();
        slack.iter_mut().for_each(|s| *s += SAME);
        let bounds = all_in_parallel(shape.edges.len(), 64, |e| shape.edge_bounds(e));
        let edge_box = bounds.iter().zip(&cracks).map(|(b, crack)| b.grown(SAME + crack)).collect();
        let mut used_by = vec![Vec::new(); shape.edges.len()];
        for (f, face) in shape.faces.iter().enumerate() {
            for c in face.wires.iter().flat_map(|w| &w.coedges) {
                if used_by[c.edge].last() != Some(&f) {
                    used_by[c.edge].push(f);
                }
            }
        }
        let face_box = all_in_parallel(shape.faces.len(), 16, |f| shape.face_bounds(f).grown(SAME));
        Arrangement {
            shape,
            second,
            face_box,
            edge_box,
            regions: (0..shape.faces.len()).map(|_| None).collect(),
            used_by,
            nodes: shape.vertices.iter().zip(&slack).map(|(&at, &slack)| Node { at, slack, wide: slack }).collect(),
            vertex_node: (0..shape.vertices.len()).collect(),
            stops: shape.edges.iter().map(|e| vec![(e.range[0], e.ends[0]), (e.range[1], e.ends[1])]).collect(),
            on: vec![FxHashSet::default(); shape.faces.len()],
            off: FxHashSet::default(),
            pieces: Vec::new(),
            parts: vec![Vec::new(); shape.edges.len()],
            inner: vec![Vec::new(); shape.faces.len()],
            twin: FxHashMap::default(),
            shared: FxHashSet::default(),
            beside: Vec::new(),
            doubtful: Vec::new(),
            level: FxHashSet::default(),
            cracks,
        }
    }

    pub fn run(&mut self) {
        let [faces, _] = self.second;
        let pairs: Vec<(FaceId, FaceId)> = (0..faces).flat_map(|a| (faces..self.shape.faces.len()).map(move |b| (a, b))).filter(|&(a, b)| meets(&self.face_box[a], &self.face_box[b])).collect();
        for &(a, b) in &pairs {
            for f in [a, b] {
                if self.regions[f].is_none() {
                    self.regions[f] = Some(self.shape.region_with(f, &self.cracks));
                }
            }
        }
        self.join_vertices(&pairs);
        // Which edges of the one have to do with which faces of the other.
        let mut strikes: Vec<(EdgeId, FaceId)> = Vec::new();
        let mut seen: FxHashSet<(EdgeId, FaceId)> = FxHashSet::default();
        for &(a, b) in &pairs {
            for (f, g) in [(a, b), (b, a)] {
                for e in self.border(f) {
                    if meets(&self.edge_box[e], &self.face_box[g]) && seen.insert((e, g)) {
                        strikes.push((e, g));
                    }
                }
            }
        }
        for &(e, f) in &strikes {
            self.ends_on(e, f);
        }
        // Loose corners come first: whether one stands for a crossing must not hang on which of its edges is asked first.
        for &(e, f) in &strikes {
            if self.ends_loosely(e, f) {
                self.strike(e, f, true);
            }
        }
        for &(e, f) in &strikes {
            self.strike(e, f, false);
        }
        for e in 0..self.shape.edges.len() {
            self.divide(e);
        }
        let mut known: Vec<Meet> = pairs.iter().map(|&(a, b)| self.meeting(a, b)).collect();
        // Following a curve takes long enough to be worth a thread.
        let open: Vec<usize> = (0..pairs.len()).filter(|&i| matches!(known[i], Meet::Unknown)).collect();
        for (i, (curves, at)) in in_parallel(&open, 2, |i| self.traced(pairs[i].0, pairs[i].1)) {
            known[i] = Meet::Crossing(curves, at);
        }
        for (&(a, b), found) in pairs.iter().zip(known) {
            self.cross(a, b, found);
        }
        for &(e, f) in &strikes {
            self.lay(e, f);
        }
        for (f, p) in std::mem::take(&mut self.beside) {
            if !self.inner[f].contains(&p) && !self.twin.contains_key(&p) {
                self.inner[f].push(p);
            }
        }
        self.close_gaps();
        self.settle();
    }

    fn border(&self, f: FaceId) -> Vec<EdgeId> {
        let mut all: Vec<EdgeId> = self.shape.faces[f].wires.iter().flat_map(|w| &w.coedges).map(|c| c.edge).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    fn region(&self, f: FaceId) -> &Region<'a> {
        self.regions[f].as_ref().expect("made for every face that is asked about")
    }

    /// Makes one node of vertices of both solids at the same place.
    fn join_vertices(&mut self, pairs: &[(FaceId, FaceId)]) {
        let mut near: [Vec<VertexId>; 2] = [Vec::new(), Vec::new()];
        for &(a, b) in pairs {
            for (side, f, g) in [(0, a, b), (1, b, a)] {
                for e in self.border(f) {
                    near[side].extend(self.shape.edges[e].ends.iter().filter(|&&v| self.face_box[g].grown(self.nodes[v].slack).holds(self.nodes[v].at)));
                }
            }
        }
        for list in &mut near {
            list.sort_unstable();
            list.dedup();
        }
        for &w in &near[1] {
            let (at, slack) = (self.nodes[w].at, self.nodes[w].slack);
            let same = near[0].iter().map(|&v| (dist(self.nodes[v].at, at), v)).filter(|&(d, v)| d <= slack + self.nodes[v].slack).min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((d, v)) = same {
                self.vertex_node[w] = v;
                self.nodes[v].slack = self.nodes[v].slack.max(d + slack);
            }
        }
        for stops in &mut self.stops {
            for stop in stops {
                stop.1 = self.vertex_node[stop.1];
            }
        }
    }

    /// Whether the node is known to be on the face or its border.
    fn is_on(&self, n: NodeId, f: FaceId) -> bool {
        self.on[f].contains(&n) || self.shape.faces[f].wires.iter().flat_map(|w| &w.coedges).any(|c| self.stops[c.edge].iter().any(|s| s.1 == n))
    }

    /// Tests the vertices of an edge against a face of the other solid.
    fn ends_on(&mut self, e: EdgeId, f: FaceId) {
        for v in self.shape.edges[e].ends {
            let n = self.vertex_node[v];
            if self.off.contains(&(n, f)) || self.is_on(n, f) {
                continue;
            }
            let Node { at, slack, .. } = self.nodes[n];
            if !self.place(n, at, slack, f) {
                self.off.insert((n, f));
            }
        }
    }

    /// Puts a node on a face if it is there: on the edge of its border that passes, or inside.
    fn place(&mut self, n: NodeId, at: Vec3, slack: f64, f: FaceId) -> bool {
        let surface = &self.shape.faces[f].surface;
        if surface.is_plain() && surface.foot(at, None).off.abs() > slack {
            return false;
        }
        let uv = surface.invert(at, None);
        if dist(surface.point(uv), at) > slack {
            return false;
        }
        if let Some((e, t)) = self.edge_near(at, slack, f) {
            self.stops[e].push((t, n));
            return true;
        }
        if self.region(f).side(uv) == Side::Out {
            return false;
        }
        self.on[f].insert(n);
        true
    }

    /// The edge of the border of a face that passes nearest to a point, if one is as near as `slack` and its own width
    /// allow, and the parameter there.
    fn edge_near(&self, at: Vec3, slack: f64, f: FaceId) -> Option<(EdgeId, f64)> {
        let mut best: Option<(f64, EdgeId, f64)> = None;
        for e in self.border(f) {
            let Some(curve) = &self.shape.edges[e].curve else { continue };
            let reach = slack + 3.0 * self.cracks[e];
            if !self.edge_box[e].grown(reach).holds(at) {
                continue;
            }
            let t = curve.nearest_within(at, self.shape.edges[e].range);
            let d = dist(curve.point(t), at);
            if d <= reach && best.is_none_or(|b| d < b.0) {
                best = Some((d, e, t));
            }
        }
        best.map(|b| (b.1, b.2))
    }

    /// Whether an end of the edge is known badly and lies near the surface of the face.
    fn ends_loosely(&self, e: EdgeId, f: FaceId) -> bool {
        self.shape.edges[e].ends.iter().map(|&v| self.nodes[self.vertex_node[v]]).any(|n| n.slack > 10.0 * SAME && self.shape.faces[f].surface.foot(n.at, None).off.abs() < 3.0 * n.slack)
    }

    /// Finds where an edge passes through a face of the other solid; with `corners`, only what its ends stand for.
    fn strike(&mut self, e: EdgeId, f: FaceId, corners: bool) {
        let shape = self.shape;
        let edge = &shape.edges[e];
        let Some(curve) = &edge.curve else { return };
        let surface = &shape.faces[f].surface;
        let slack = SAME + self.cracks[e];
        let ends = edge.ends.map(|v| self.vertex_node[v]);
        let mut range = edge.range;
        if let Curve::Line { origin, dir } = curve {
            // Of a long line only the part beside the face matters.
            let b = self.face_box[f].grown(0.01);
            for k in 0..3 {
                if dir[k].abs() > 1e-12 {
                    let (s, t) = ((b.min[k] - origin[k]) / dir[k], (b.max[k] - origin[k]) / dir[k]);
                    range = [range[0].max(s.min(t)), range[1].min(s.max(t))];
                }
            }
            if range[0] >= range[1] {
                return;
            }
        }
        let hint = std::cell::Cell::new(None);
        let off = |t: f64| {
            let foot = surface.foot(curve.point(t), hint.get());
            hint.set(foot.uv);
            foot.off
        };
        let mut at = if matches!((curve, surface), (Curve::Line { .. }, Surface::Plane { .. })) { range.to_vec() } else { curve_stops(curve, range) };
        let mut through = Vec::new();
        if let Surface::Spline(s) = surface {
            // A long surface, such as a thread, may be passed many times.
            if let Curve::Line { origin, dir } = curve {
                through = line_through(surface, *origin, *dir).unwrap_or_default();
                through.retain(|t| *t > range[0] && *t < range[1]);
            }
            let more = (s.poles.len() / 64).clamp(1, 8);
            at = at.windows(2).flat_map(|w| (0..more).map(|k| w[0] + (w[1] - w[0]) * k as f64 / more as f64)).chain([range[1]]).collect();
        }
        if at.windows(2).all(|w| off(w[0]).abs() <= slack && off((w[0] + w[1]) / 2.0).abs() <= slack) && off(range[1]).abs() <= slack {
            return;
        }
        let mut roots = zeros(&at, off);
        roots.sort_by(f64::total_cmp);
        // A place where the edge only touches counts as one point, whether rounding makes it none or two.
        let mut places = touches(&at, slack, off);
        places.extend(roots);
        places.extend(through);
        for t in places {
            // A crossing that a known point leads up to without leaving the surface is that point.
            // A corner may be known less well than its edge, and then speaks for a crossing some way off.
            let known = self.stops[e].iter().filter(|s| self.is_on(s.1, f)).any(|s| {
                let Node { at, slack: loose, .. } = self.nodes[s.1];
                let reach = if dist(at, curve.point(t)) <= FAR_CORNER * loose { slack.max(loose).max(surface.foot(at, None).off.abs() + SAME) } else { slack };
                LOOKS.iter().all(|k| off(s.0 + (t - s.0) * k).abs() <= reach)
            });
            if known {
                continue;
            }
            let p = curve.point(t);
            // However far the edge lies off its faces halfway, near its corners it is as exact as they are.
            let own = self.stops[e].iter().find(|s| {
                let slack = if ends.contains(&s.1) { SAME } else { slack };
                dist(self.nodes[s.1].at, p) <= slack + self.nodes[s.1].slack || dist(curve.point(s.0), p) <= slack
            });
            let own = own.map(|s| s.1);
            if let Some(n) = own {
                self.place(n, p, slack + self.nodes[n].slack, f);
                continue;
            }
            if corners || surface.away(p) > slack {
                continue;
            }
            let wide = close_by(curve, range, t, slack, off);
            // On the border of the face the edges of both cross, and may have been found to do so from the other side.
            if let Some((g, s)) = self.edge_near(p, slack, f) {
                let there = self.stops[g].iter().filter(|x| (x.0 - s).abs() < 1e-9 || dist(self.nodes[x.1].at, p) <= slack + self.nodes[x.1].slack).min_by(|x, y| (x.0 - s).abs().total_cmp(&(y.0 - s).abs())).map(|x| x.1);
                let n = there.unwrap_or_else(|| {
                    let n = self.node(p, slack.max(SAME + self.cracks[g]), wide);
                    self.stops[g].push((s, n));
                    n
                });
                self.stops[e].push((t, n));
            } else if self.region(f).side(surface.invert(p, None)) != Side::Out {
                let n = self.node(p, slack, wide);
                self.stops[e].push((t, n));
                self.on[f].insert(n);
            }
        }
    }

    fn node(&mut self, at: Vec3, slack: f64, wide: f64) -> NodeId {
        self.nodes.push(Node { at, slack, wide });
        self.nodes.len() - 1
    }

    /// Cuts an edge at its nodes.
    fn divide(&mut self, e: EdgeId) {
        let edge = &self.shape.edges[e];
        let mut stops = std::mem::take(&mut self.stops[e]);
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        // The ends of the edge stay what they are, wherever a point next to them came to lie.
        let ends = edge.ends.map(|v| self.vertex_node[v]);
        let mut kept: Vec<(f64, NodeId)> = vec![(edge.range[0], ends[0])];
        for s in stops {
            if s.1 != ends[0] && s.1 != ends[1] && s.0 > edge.range[0] && s.0 < edge.range[1] && kept.iter().all(|k| k.1 != s.1) {
                kept.push(s);
            }
        }
        kept.push((edge.range[1], ends[1]));
        for w in kept.windows(2) {
            self.parts[e].push(self.pieces.len());
            self.pieces.push(Piece { curve: edge.curve.clone(), range: [w[0].0, w[1].0], ends: [w[0].1, w[1].1], of: Some(e), slack: self.cracks[e] });
        }
        self.stops[e] = kept;
    }

    /// Where a point lies on a face, by its position.
    fn side(&self, f: FaceId, p: Vec3, slack: f64) -> Side {
        let surface = &self.shape.faces[f].surface;
        let uv = surface.invert(p, None);
        if dist(surface.point(uv), p) > slack { Side::Out } else { self.region(f).side(uv) }
    }

    /// Adds the new edges in which two faces cross.
    fn cross(&mut self, a: FaceId, b: FaceId, found: Meet) {
        let mut touching = false;
        let (curves, crossings) = match found {
            Meet::Same => {
                self.level.insert((a, b));
                return;
            }
            Meet::Curves(curves) => (curves, Vec::new()),
            Meet::Crossing(curves, at) => (curves, at),
            Meet::Touching(curve) => {
                touching = true;
                (vec![curve], Vec::new())
            }
            Meet::Unknown => return,
        };
        if curves.is_empty() {
            return;
        }
        let mut shared: Vec<NodeId> = {
            let mut all: Vec<NodeId> = self.nodes_of(a);
            let other: FxHashSet<NodeId> = self.nodes_of(b).into_iter().collect();
            all.retain(|n| other.contains(n));
            all.sort_unstable();
            all.dedup();
            all
        };
        for p in crossings {
            let known = shared.iter().any(|&n| dist(self.nodes[n].at, p) <= SAME + self.nodes[n].slack);
            if !known && [a, b].iter().all(|&f| self.side(f, p, SAME) == Side::In) {
                let n = self.node(p, SAME, SAME);
                self.on[a].insert(n);
                self.on[b].insert(n);
                shared.push(n);
            }
        }
        let first = self.pieces.len();
        for curve in curves {
            let curve = self.set_right(a, b, curve);
            self.cross_along(a, b, curve, &shared);
        }
        if touching {
            self.shared.extend(first..self.pieces.len());
        }
    }

    /// Where the surfaces of two faces meet, as far as a formula tells.
    fn meeting(&self, a: FaceId, b: FaceId) -> Meet {
        let (x, y) = (&self.face_box[a], &self.face_box[b]);
        let common = Bounds { min: std::array::from_fn(|k| x.min[k].max(y.min[k])), max: std::array::from_fn(|k| x.max[k].min(y.max[k])) };
        let scope = Scope { middle: mul(add(common.min, common.max), 0.5), size: common.diagonal(), same: SAME };
        meet(&self.shape.faces[a].surface, &self.shape.faces[b].surface, scope)
    }

    fn nodes_of(&self, f: FaceId) -> Vec<NodeId> {
        self.border(f).into_iter().flat_map(|e| self.stops[e].iter().map(|s| s.1)).chain(self.on[f].iter().copied()).collect()
    }

    fn traced(&self, a: FaceId, b: FaceId) -> (Vec<Curve>, Vec<Vec3>) {
        let surface = |f: FaceId| &self.shape.faces[f].surface;
        // The surface without a formula is the one to spread out; of two with one, the smaller face.
        let weight = |f: FaceId| (matches!(surface(f), Surface::Plane { .. }), surface(f).is_plain(), self.face_box[f].diagonal());
        let (wa, wb) = (weight(a), weight(b));
        let (a, b) = if (wb.0, wb.1) < (wa.0, wa.1) || (wb.0, wb.1) == (wa.0, wa.1) && wb.2 < wa.2 { (b, a) } else { (a, b) };
        let region = self.region(a);
        let (domain, periods) = (surface(a).domain(), surface(a).periods());
        let mut area = [region.u, region.v];
        for k in 0..2 {
            // A little beyond the border, so that the curve reaches it for sure.
            let by = (area[k][1] - area[k][0]) * 1e-3;
            let at = |x: f64| if k == 0 { [x, (region.v[0] + region.v[1]) / 2.0] } else { [(region.u[0] + region.u[1]) / 2.0, x] };
            if let Some(period) = periods[k] {
                if area[k][1] - area[k][0] + 2.0 * by < period {
                    area[k] = [area[k][0] - by, area[k][1] + by];
                }
            } else {
                let closed = area[k].map(|x| surface(a).pole(at(x)).is_some());
                area[k] = [if closed[0] { area[k][0] } else { (area[k][0] - by).max(domain[k][0]) }, if closed[1] { area[k][1] } else { (area[k][1] + by).min(domain[k][1]) }];
            }
        }
        trace(surface(a), area, surface(b))
    }

    /// Lets a curve run along the product of the normals, first solid first. Lines and round curves keep the way their
    /// formula gives them.
    fn set_right(&self, a: FaceId, b: FaceId, curve: Curve) -> Curve {
        let t = match &curve {
            Curve::Hyperbola { .. } | Curve::Parabola { .. } => 0.0,
            Curve::Spline(s) => {
                let [lo, hi] = s.knots.domain();
                lo + (hi - lo) * 0.47
            }
            _ => return curve,
        };
        let (p, way) = curve.d1(t);
        let normal = |f: FaceId| self.shape.faces[f].surface.foot(p, None).normal;
        if dot(cross(normal(a), normal(b)), way) >= 0.0 {
            return curve;
        }
        let turned = |f: Frame| Frame { y: mul(f.y, -1.0), z: mul(f.z, -1.0), ..f };
        match curve {
            Curve::Hyperbola { frame, major, minor } => Curve::Hyperbola { frame: turned(frame), major, minor },
            Curve::Parabola { frame, focal } => Curve::Parabola { frame: turned(frame), focal },
            Curve::Spline(s) => Curve::Spline(std::sync::Arc::new(s.reversed())),
            other => other,
        }
    }

    fn cross_along(&mut self, a: FaceId, b: FaceId, curve: Curve, shared: &[NodeId]) {
        let shape = self.shape;
        let (sa, sb) = (&shape.faces[a].surface, &shape.faces[b].surface);
        let find = |curve: &Curve, nodes: &[Node]| -> Vec<(f64, NodeId)> {
            let mut found = Vec::new();
            for &n in shared {
                let Node { at, slack, wide } = nodes[n];
                let t = curve.project(at);
                // Where the surfaces meet at a flat angle, a point a hair off one of them is further off the curve.
                let sine = norm(cross(sa.foot(at, None).normal, sb.foot(at, None).normal)).max(FLATTEST);
                // A curve that was followed to the end of a face stops short of a corner that lies a little off it.
                let ends = matches!(curve, Curve::Spline(s) if curve.period().is_none() && s.knots.domain().iter().any(|end| (t - end).abs() < 1e-9));
                let share = if ends { FAR_CORNER / 3.0 } else { 3.0 };
                if dist(curve.point(t), at) <= SAME + (slack * share.max(3.0 / sine)).max(wide * 3.0) {
                    found.push((t, n));
                }
            }
            found.sort_by(|x, y| x.0.total_cmp(&y.0));
            found
        };
        let mut curve = curve;
        let mut stops = find(&curve, &self.nodes);
        let round = curve.period();
        if let (Some(_), Curve::Spline(s), Some(&(first, _))) = (round, &curve, stops.first()) {
            // A closed spline cannot run on over its end, so it is made to begin at a node.
            if let Some(turned) = s.restarted(first) {
                curve = Curve::Spline(std::sync::Arc::new(turned));
            }
            stops = find(&curve, &self.nodes);
        }
        stops.dedup_by_key(|s| s.1);
        if let (Some(period), Some(&first)) = (round, stops.first()) {
            if stops.len() > 1 && stops[stops.len() - 1].1 == first.1 {
                stops.pop();
            }
            stops.push((first.0 + period, first.1));
            if let Curve::Spline(s) = &curve {
                let [lo, hi] = s.knots.domain();
                stops[0].0 = lo;
                let last = stops.len() - 1;
                stops[last].0 = hi;
            }
        }
        let slack = SAME * 0.1;
        let within = |this: &Self, range: [f64; 2]| {
            for k in [0.5, 0.37, 0.71, 0.13, 0.9, 0.03, 0.98] {
                let p = curve.point(range[0] + (range[1] - range[0]) * k);
                let sides = [this.side(a, p, slack), this.side(b, p, slack)];
                if sides.contains(&Side::Out) {
                    return false;
                }
                if sides == [Side::In; 2] {
                    return true;
                }
            }
            // Too near the border all along to tell: a sliver of a face between edges that leave their surfaces a
            // little. The border as it is written decides.
            let exact = [a, b].map(|f| shape.region(f));
            let mut inside = false;
            for k in [0.5, 0.31, 0.77] {
                let p = curve.point(range[0] + (range[1] - range[0]) * k);
                let sides = [(sa, &exact[0]), (sb, &exact[1])].map(|(s, r)| r.side(s.invert(p, None)));
                if sides.contains(&Side::Out) {
                    return false;
                }
                inside |= sides == [Side::In; 2];
            }
            inside
        };
        if stops.is_empty() {
            if let Some(period) = round {
                let begin = if let Curve::Spline(s) = &curve { s.knots.domain()[0] } else { 0.0 };
                let range = [begin, begin + period];
                if curve.length(range) > LEAST_RING && within(self, range) {
                    let n = self.node(curve.point(begin), SAME, SAME);
                    self.add_inner(a, b, Piece { curve: Some(curve), range, ends: [n, n], of: None, slack: 0.0 });
                }
            }
            return;
        }
        for w in stops.windows(2) {
            let range = [w[0].0, w[1].0];
            let long = curve.length(range);
            // Between two nodes even the shortest piece counts, where a face is a mere sliver: the outline has a gap else.
            if long <= SAME && w[0].1 == w[1].1 {
                continue;
            }
            let piece = Piece { curve: Some(curve.clone()), range, ends: [w[0].1, w[1].1], of: None, slack: 0.0 };
            if long <= SAME * 1e-3 || !within(self, range) {
                if long <= SAME {
                    self.doubtful.push((a, b, piece));
                }
                continue;
            }
            // A seam lies inside its face, but it is an edge already. So is the border of one face where it runs along the
            // other: that one must hear of it, even if halfway the edge lies a hair too far off to be found there.
            let loose = self.loose(&piece);
            let known = |f: FaceId| self.border(f).into_iter().flat_map(|e| &self.parts[e]).copied().find(|&p| is_same(&piece, &self.pieces[p], loose));
            match (known(a), known(b)) {
                (None, None) => self.add_inner(a, b, piece),
                (Some(p), None) => self.beside.push((b, p)),
                (None, Some(p)) => self.beside.push((a, p)),
                (Some(_), Some(_)) => {}
            }
        }
    }

    /// Adds the doubtful pieces that lead from one new edge that would end in the open to another.
    fn close_gaps(&mut self) {
        let doubtful = std::mem::take(&mut self.doubtful);
        let mut faces: Vec<FaceId> = doubtful.iter().flat_map(|d| [d.0, d.1]).collect();
        faces.sort_unstable();
        faces.dedup();
        let mut wanted = vec![false; doubtful.len()];
        for f in faces {
            let mut count: FxHashMap<NodeId, usize> = FxHashMap::default();
            let border = self.shape.faces[f].wires.iter().flat_map(|w| &w.coedges).flat_map(|c| &self.parts[c.edge]);
            self.inner[f].iter().chain(border).flat_map(|&p| self.pieces[p].ends).for_each(|n| *count.entry(n).or_default() += 1);
            let open = |n: NodeId| count.get(&n) == Some(&1);
            let here: Vec<usize> = (0..doubtful.len()).filter(|&i| doubtful[i].0 == f || doubtful[i].1 == f).collect();
            for start in here.iter().flat_map(|&i| doubtful[i].2.ends).filter(|&n| open(n)) {
                let (mut at, mut way) = (start, Vec::new());
                while let Some(&i) = here.iter().find(|i| !way.contains(*i) && doubtful[**i].2.ends.contains(&at)) {
                    let [a, b] = doubtful[i].2.ends;
                    at = if a == at { b } else { a };
                    way.push(i);
                    if open(at) {
                        way.iter().for_each(|&i| wanted[i] = true);
                        break;
                    }
                }
            }
        }
        for ((a, b, piece), _) in doubtful.into_iter().zip(wanted).filter(|d| d.1) {
            self.add_inner(a, b, piece);
        }
    }

    fn add_inner(&mut self, a: FaceId, b: FaceId, piece: Piece) {
        // Where two faces of one solid touch in a line, the other solid meets both in the same edge.
        let known = self.inner[a].iter().chain(&self.inner[b]).copied().find(|&other| is_same(&piece, &self.pieces[other], 0.0));
        let id = known.unwrap_or(self.pieces.len());
        if known.is_none() {
            self.pieces.push(piece);
        } else {
            self.shared.insert(id);
        }
        self.inner[a].push(id);
        self.inner[b].push(id);
    }

    /// Finds the pieces of an edge that lie in a face of the other solid, or along its border.
    fn lay(&mut self, e: EdgeId, f: FaceId) {
        let shape = self.shape;
        for id in self.parts[e].clone() {
            let piece = &self.pieces[id];
            if piece.curve.is_none() || !piece.ends.iter().all(|&n| self.is_on(n, f)) {
                continue;
            }
            let slack = SAME + piece.slack;
            let points: Vec<Vec3> = [0.5, 0.29, 0.77, 0.08, 0.93].iter().filter_map(|&k| piece.point(k)).collect();
            if points.iter().any(|&p| shape.faces[f].surface.away(p) > slack) {
                continue;
            }
            let along = self.border(f).into_iter().flat_map(|g| self.parts[g].iter().copied()).find(|&other| is_same(&self.pieces[id], &self.pieces[other], self.loose(&self.pieces[id])));
            if let Some(other) = along {
                let (first, second) = (id.min(other), id.max(other));
                let flipped = self.runs_against(first, second);
                self.twin.insert(second, (first, flipped));
                continue;
            }
            let sides: Vec<Side> = points.iter().map(|&p| self.side(f, p, slack)).collect();
            if !sides.contains(&Side::Out) && sides.contains(&Side::In) {
                self.inner[f].push(id);
            }
        }
    }

    /// How far the ends of a piece may be from their true places.
    fn loose(&self, p: &Piece) -> f64 {
        p.ends.iter().map(|&n| self.nodes[n].slack).fold(0.0, f64::max)
    }

    fn runs_against(&self, a: PieceId, b: PieceId) -> bool {
        let (p, q) = (&self.pieces[a], &self.pieces[b]);
        let (Some(c), Some(d)) = (&p.curve, &q.curve) else { return false };
        let t = (p.range[0] + p.range[1]) / 2.0;
        let (at, way) = c.d1(t);
        dot(way, d.d1(d.nearest_within(at, q.range)).1) < 0.0
    }

    /// Lets every face speak of the first of two equal pieces.
    fn settle(&mut self) {
        let old: FxHashSet<PieceId> = self.parts.iter().flatten().copied().collect();
        for f in 0..self.inner.len() {
            let mut list: Vec<PieceId> = std::mem::take(&mut self.inner[f]).into_iter().map(|p| self.twin.get(&p).map_or(p, |t| t.0)).collect();
            let mut seen = FxHashSet::default();
            list.retain(|p| seen.insert(*p));
            // Edges that were there before come first.
            list.sort_by_key(|p| !old.contains(p));
            self.inner[f] = list;
        }
    }

    /// The faces of an edge.
    pub fn faces_of(&self, e: EdgeId) -> &[FaceId] {
        &self.used_by[e]
    }

    /// Whether the face belongs to the second solid.
    pub fn is_second(&self, f: FaceId) -> bool {
        f >= self.second[0]
    }

    pub fn cracks(&self) -> &[f64] {
        &self.cracks
    }
}

/// How far from its crossing at `t` a curve is still within `slack` of the surface.
fn close_by(curve: &Curve, range: [f64; 2], t: f64, slack: f64, off: impl Fn(f64) -> f64) -> f64 {
    let p = curve.point(t);
    let side = |end: f64| {
        let within = |k: f64| off(t + (end - t) * k).abs() <= slack;
        // The first step out of it, then where that begins.
        let Some(out) = (0..24).map(|k| 0.5f64.powi(24 - k)).find(|&k| !within(k)) else { return dist(curve.point(t + (end - t) * 0.5), p) };
        let (mut a, mut b) = (out / 2.0, out);
        for _ in 0..8 {
            let m = (a + b) / 2.0;
            if within(m) { a = m } else { b = m }
        }
        dist(curve.point(t + (end - t) * b), p)
    };
    side(range[0]).max(side(range[1])).max(slack)
}

fn meets(a: &Bounds, b: &Bounds) -> bool {
    (0..3).all(|k| a.min[k] <= b.max[k] && b.min[k] <= a.max[k])
}

/// Whether two pieces between the same nodes are the same line, as well as the places of those are known (`corners`).
fn is_same(p: &Piece, q: &Piece, corners: f64) -> bool {
    let (mut x, mut y) = (p.ends, q.ends);
    x.sort_unstable();
    y.sort_unstable();
    let Some(curve) = q.curve.as_ref().filter(|_| x == y) else { return false };
    [0.5, 0.29, 0.77].iter().filter_map(|&k| p.point(k)).all(|m| dist(curve.point(curve.nearest_within(m, q.range)), m) <= SAME.max(corners) + p.slack + q.slack)
}

impl Shape {
    /// The box round an edge.
    pub(super) fn edge_bounds(&self, e: EdgeId) -> Bounds {
        let edge = &self.edges[e];
        let mut bounds = Bounds::EMPTY;
        edge.ends.iter().for_each(|&v| bounds.include(self.vertices[v]));
        if let Some(curve) = &edge.curve {
            for axis in 0..3 {
                let mut dir = [0.0; 3];
                dir[axis] = 1.0;
                let [lo, hi] = curve.reach(dir, edge.range);
                bounds.min[axis] = bounds.min[axis].min(lo);
                bounds.max[axis] = bounds.max[axis].max(hi);
            }
        }
        bounds
    }
}
