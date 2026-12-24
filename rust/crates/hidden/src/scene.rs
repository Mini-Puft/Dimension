//! One look at a shape: every edge and outline cut into pieces that keep to one side of each face, and every face
//! split into the sheets that face the viewer.
//!
//! All sheets round a piece use that same piece as their border, so in the view there are no cracks between them, even
//! where the file leaves cracks between the faces.

use std::sync::Arc;
use std::time::Instant;

use crate::form::{Branch, Form, ON_OUTLINE, free_branches};
use crate::many::each_until;
use crate::model::{Course, Kind, Model, Use};
use crate::path::*;
use crate::roots::crossings;
use crate::trace::Net;
use crate::vec::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Edge(usize),
    /// The outline of a face.
    Outline(usize),
}

/// How a piece is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Line,
    /// Only on request, and only where it is seen.
    Tangent,
    None,
}

pub struct Piece<'a> {
    pub origin: Origin,
    pub path: Path<'a>,
    pub t: [f64; 2],
    pub look: Look,
    pub chords: Vec<Chord>,
    pub arcs: Vec<Arc2>,
    pub lo: V3,
    pub hi: V3,
    pub role: Role,
    /// The sheets it borders.
    pub sheets: Vec<usize>,
    /// How many more sheets lie to its left than to its right. Zero where the cover does not change across it.
    pub step: i32,
    /// How far the place of the curve is in doubt.
    pub loose: f64,
    pub solid: usize,
    /// The first piece after a turn where the curve only doubles back in the view; not a place to divide a drawn line.
    pub soft: bool,
}

/// The part of a face that shows its front (or its back) to the viewer.
pub struct Sheet<'a> {
    pub face: usize,
    pub form: Form,
    pub net: Option<Arc<Net<'a>>>,
    /// 1 when the form's normal points to the viewer.
    pub side: f64,
    /// Piece, arc, and whether the sheet lies to its left.
    pub border: Vec<(usize, usize, bool)>,
    pub lo: V2,
    pub hi: V2,
    pub top: f64,
    pub solid: usize,
}

pub struct Scene<'a> {
    pub model: &'a Model<'a>,
    pub view: View,
    pub pieces: Vec<Piece<'a>>,
    pub sheets: Vec<Sheet<'a>>,
}

struct Seen<'a> {
    form: Form,
    edge_on: bool,
    net: Option<Arc<Net<'a>>>,
}

/// A piece as one face sees it.
#[derive(Clone, Copy)]
struct Lean {
    /// 1 when the form's normal points to the viewer next to the piece, -1 when away, 0 when the face is edge-on.
    side: f64,
    /// The piece itself is part of the outline of the face.
    on_outline: bool,
}

struct Builder<'a> {
    model: &'a Model<'a>,
    view: View,
    faces: Vec<Seen<'a>>,
    nodes: Vec<V3>,
    pieces: Vec<Piece<'a>>,
    ends: Vec<[usize; 2]>,
    /// The pieces of each edge, and for each piece one entry per use of the edge.
    of_edge: Vec<std::ops::Range<usize>>,
    leans: Vec<Vec<Lean>>,
}

/// Points and pieces of one edge or one face, worked out beside the others. New points are numbered on from those the
/// builder has; `take` gives them their place.
struct Made<'a> {
    first: usize,
    nodes: Vec<V3>,
    pieces: Vec<Piece<'a>>,
    ends: Vec<[usize; 2]>,
    leans: Vec<Vec<Lean>>,
}

impl Made<'_> {
    fn node(&mut self, p: V3) -> usize {
        self.nodes.push(p);
        self.first + self.nodes.len() - 1
    }
}

impl<'a> Scene<'a> {
    /// `None` when it is not done in time.
    pub fn new(model: &'a Model<'a>, view: View, until: Option<Instant>) -> Option<Scene<'a>> {
        let faces = each_until(until, model.faces.len(), |i| {
            let form = model.faces[i].form.seen(&view);
            let net = matches!(form, Form::Free).then(|| Arc::new(Net::new(model, i, view)));
            Seen { edge_on: form.edge_on() || net.as_ref().is_some_and(|n| n.flat), form, net }
        })?;
        let mut b = Builder {
            model,
            view,
            faces,
            nodes: model.shape.vertices.iter().map(|&p| view.turn(p)).collect(),
            pieces: Vec::new(),
            ends: Vec::new(),
            of_edge: Vec::new(),
            leans: Vec::new(),
        };
        for made in each_until(until, model.edges.len(), |e| b.edge(e))? {
            let range = b.take(made);
            b.of_edge.push(range);
        }
        // Outlines in the order of the faces.
        let outlines: Vec<_> = each_until(until, model.faces.len(), |f| b.outlines(f))?.into_iter().map(|made| b.take(made)).collect();
        let sheets = b.sheets(&outlines);
        Some(Scene { model, view, pieces: b.pieces, sheets })
    }
}

impl<'a> Builder<'a> {
    fn nothing(&self) -> Made<'a> {
        Made { first: self.nodes.len(), nodes: Vec::new(), pieces: Vec::new(), ends: Vec::new(), leans: Vec::new() }
    }

    /// Takes in what was made and says which pieces those are now.
    fn take(&mut self, made: Made<'a>) -> std::ops::Range<usize> {
        let (first, on) = (self.pieces.len(), self.nodes.len() - made.first);
        self.nodes.extend(made.nodes);
        self.pieces.extend(made.pieces);
        self.ends.extend(made.ends.into_iter().map(|ends| ends.map(|n| if n < made.first { n } else { n + on })));
        self.leans.extend(made.leans);
        first..self.pieces.len()
    }

    fn push(&self, made: &mut Made<'a>, origin: Origin, path: Path<'a>, t: [f64; 2], ends: [usize; 2], solid: usize) {
        let look = Look::new(&path, t);
        let chords = chords(&path, t);
        let arcs = arcs(&path, &look, &chords, t, ends.map(|n| if n < made.first { self.nodes[n] } else { made.nodes[n - made.first] }));
        let [lo, hi] = reach(&path, &chords, t);
        made.pieces.push(Piece { origin, path, t, look, chords, arcs, lo, hi, role: Role::None, sheets: Vec::new(), step: 0, loose: 0.0, solid, soft: false });
        made.ends.push(ends);
    }

    /// How far a face leans towards the viewer at a point of an edge: the part of the form's normal towards him.
    fn lean(&self, edge: usize, side: &Use, path: &Path, t: f64) -> f64 {
        let seen = &self.faces[side.face];
        match &seen.net {
            Some(net) => net.leans(self.model.uv(edge, side, t)),
            None => seen.form.normal(path.at(t))[2],
        }
    }

    /// The same a little way into the face.
    fn lean_inside(&self, edge: usize, side: &Use, path: &Path, t: f64) -> f64 {
        let seen = &self.faces[side.face];
        let (p, d) = path.d1(t);
        let d = if side.reversed { mul(d, -1.0) } else { d };
        let natural = self.model.faces[side.face].natural;
        match &seen.net {
            Some(net) => {
                let uv = self.model.uv(edge, side, t);
                let (_, du, dv) = self.model.shape.faces[side.face].surface.d1(uv);
                let into = unit(cross(cross(du, dv), self.view.back(d)));
                let (a, b, c, f, g) = (dot(du, du), dot(du, dv), dot(dv, dv), dot(into, du), dot(into, dv));
                let det = (a * c - b * b).max(1e-300);
                let step = 1e-3 * dist(path.at(self.model.shape.edges[edge].range[0]), p).max(0.1);
                net.leans(along2(uv, [(f * c - g * b) / det, (g * a - f * b) / det], step))
            }
            None => {
                let n = mul(seen.form.normal(p), natural);
                seen.form.normal(along(p, unit(cross(n, d)), 1e-3 * seen.form.size(p)))[2]
            }
        }
    }

    fn edge(&self, e: usize) -> Made<'a> {
        let facts = &self.model.edges[e];
        let mut made = self.nothing();
        if matches!(facts.course, Course::Point) {
            return made;
        }
        let path = self.model.path(e, &self.view);
        let edge = &self.model.shape.edges[e];
        let t = edge.range;
        let mut cuts: Vec<(f64, bool)> = Vec::new();
        let mut on_outline = Vec::with_capacity(facts.uses.len());
        for side in &facts.uses {
            let seen = &self.faces[side.face];
            if seen.form.is_flat() || seen.edge_on {
                on_outline.push(seen.edge_on);
                continue;
            }
            let on = [0.06, 0.31, 0.5, 0.77, 0.94].iter().all(|k| self.lean(e, side, &path, t[0] + (t[1] - t[0]) * k).abs() < ON_OUTLINE);
            on_outline.push(on);
            let fine = || path.stops(t).windows(2).flat_map(|w| [w[0], (w[0] + w[1]) / 2.0]).chain([t[1]]).collect::<Vec<_>>();
            let found = if on {
                // The side the face lies on can change along the way where two outlines of a ring cross.
                if seen.form.single() { Vec::new() } else { crossings(&fine(), |t| self.lean_inside(e, side, &path, t)) }
            } else if seen.net.is_some() {
                crossings(&fine(), |t| self.lean(e, side, &path, t))
            } else {
                seen.form.turns(&path, t)
            };
            cuts.extend(found.into_iter().map(|t| (t, false)));
        }
        cuts.extend(turns_back(&path, t).into_iter().map(|t| (t, true)));
        // Cuts next to an end, or next to one another, are one and the same place.
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (a, b) = (path.at(t[0]), path.at(t[1]));
        let mut kept: Vec<(f64, V3, bool)> = Vec::new();
        for (t, soft) in cuts {
            let p = path.at(t);
            if dist(p, a) < SAME || dist(p, b) < SAME {
                // On a closed curve both ends are the start.
                continue;
            }
            match kept.last_mut() {
                Some(last) if dist(last.1, p) < SAME => last.2 &= soft,
                _ => kept.push((t, p, soft)),
            }
        }
        let solid = facts.uses.first().map_or(0, |u| self.model.faces[u.face].solid);
        let mut from = (t[0], edge.ends[0], false);
        let mut stops: Vec<_> = kept.into_iter().map(|(t, p, soft)| (t, made.node(p), soft)).collect();
        stops.push((t[1], edge.ends[1], false));
        for to in stops {
            let range = [from.0, to.0];
            self.push(&mut made, Origin::Edge(e), path.clone(), range, [from.1, to.1], solid);
            let middle = (range[0] + range[1]) / 2.0;
            let leans: Vec<Lean> = facts
                .uses
                .iter()
                .zip(&on_outline)
                .map(|(side, &on_outline)| {
                    let seen = &self.faces[side.face];
                    let lean = if seen.edge_on {
                        0.0
                    } else if on_outline {
                        self.lean_inside(e, side, &path, middle)
                    } else {
                        self.lean(e, side, &path, middle)
                    };
                    Lean { side: if lean == 0.0 { 0.0 } else { lean.signum() }, on_outline }
                })
                .collect();
            if let Some(piece) = made.pieces.last_mut() {
                (piece.loose, piece.soft, piece.role) = (facts.loose, from.2, self.role(facts.kind, &facts.uses, &leans));
            }
            made.leans.push(leans);
            from = to;
        }
        made
    }

    /// A tangent edge or a seam is drawn like a sharp one where it is the outline of its faces: the front of one of
    /// them ends there and does not go on in the other.
    fn role(&self, kind: Kind, uses: &[Use], leans: &[Lean]) -> Role {
        if kind == Kind::Sharp {
            return Role::Line;
        }
        let out = |i: usize| leans[i].side * self.model.faces[uses[i].face].outward.first().copied().unwrap_or(1.0);
        if out(0) != out(1) {
            Role::Line
        } else if kind == Kind::Smooth {
            Role::Tangent
        } else {
            Role::None
        }
    }

    /// Finds where the face is seen edge-on inside its border.
    fn outlines(&self, f: usize) -> Made<'a> {
        let seen = &self.faces[f];
        let mut made = self.nothing();
        if seen.form.is_flat() || seen.edge_on {
            return made;
        }
        let form = seen.form;
        let branches = match &seen.net {
            Some(net) => free_branches(net),
            None => form.branches(),
        };
        if branches.is_empty() {
            return made;
        }
        let mut stops: Vec<Vec<(f64, usize)>> = vec![Vec::new(); branches.len()];
        self.gates(f, &branches, &mut stops);
        for (branch, mut at) in branches.into_iter().zip(stops) {
            at.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (range, ends) in self.inside(&mut made, f, &branch, at) {
                self.outline(&mut made, f, form, &branch, range, ends);
            }
        }
        made
    }

    /// The places where the border of the face passes from front to back: there an outline begins or ends. An outline
    /// that runs over a seam ends and begins there at once.
    fn gates(&self, f: usize, branches: &[Branch], stops: &mut [Vec<(f64, usize)>]) {
        let face = &self.model.shape.faces[f];
        let mut open = |node: usize, border: [usize; 2], uv: Option<V2>| {
            let p = self.nodes[node];
            // Finding the nearest place takes long on a free-form face, so it is not done for branches that are too far away.
            let mut rough: Vec<(f64, usize)> = branches.iter().enumerate().map(|(i, b)| (b.at_least(p), i)).collect();
            rough.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut least = f64::INFINITY;
            let mut near: Vec<(f64, f64, usize)> = Vec::new();
            for (bound, i) in rough {
                if bound >= least + 1e-6 {
                    break;
                }
                let (t, d) = branches[i].locate(p);
                least = least.min(d);
                near.push((d, t, i));
            }
            near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)));
            // Where two outlines of a ring cross, it is the one that leads away from the border.
            near.retain(|n| n.0 < least + 1e-6);
            let along: Vec<V3> = border.iter().map(|&i| &self.pieces[i]).map(|b| (b, if dist(b.path.at(b.t[0]), p) < dist(b.path.at(b.t[1]), p) { b.t[0] } else { b.t[1] })).map(|(b, t)| unit(b.path.d1(t).1)).collect();
            let away = |n: &(f64, f64, usize)| {
                // An outline over a seam is two curves that meet there: this side of the border has the one beside it.
                if let (Some(uv), Path::Trace(trace)) = (uv, &branches[n.2].path) {
                    return -dist2(uv, trace.uv(n.1));
                }
                let d = unit(branches[n.2].path.d1(n.1).1);
                along.iter().map(|&a| norm(cross(a, d))).fold(f64::INFINITY, f64::min)
            };
            if let Some(&(_, t, i)) = near.iter().max_by(|a, b| away(a).total_cmp(&away(b))) {
                stops[i].push((t, node));
            }
        };
        for (w, wire) in face.wires.iter().enumerate() {
            // Start and end node, and side, of every piece of the border in walking order.
            let mut walk: Vec<([usize; 2], f64, usize, &Use)> = Vec::new();
            let mut tips: Vec<usize> = Vec::new();
            for (k, c) in wire.coedges.iter().enumerate() {
                let uses = &self.model.edges[c.edge].uses;
                let Some(n) = uses.iter().position(|u| u.face == f && u.wire == w && u.place == k) else { continue };
                let pieces = self.of_edge[c.edge].clone();
                if pieces.is_empty() {
                    if matches!(self.faces[f].form, Form::Cone { .. }) {
                        tips.push(walk.len());
                    }
                    continue;
                }
                let mut run: Vec<_> = pieces.map(|p| (self.ends[p], self.leans[p][n].side, p, &uses[n])).collect();
                if c.reversed {
                    run.reverse();
                    run.iter_mut().for_each(|r| r.0.swap(0, 1));
                }
                walk.extend(run);
            }
            for i in 0..walk.len() {
                let next = (i + 1) % walk.len();
                // At the tip of a cone the border turns on the spot, past any outline that ends there.
                if walk[i].1 != walk[next].1 && !tips.contains(&(i + 1)) && !(next == 0 && tips.contains(&0)) {
                    let (node, piece) = (walk[i].0[1], &self.pieces[walk[i].2]);
                    let uv = match piece.origin {
                        Origin::Edge(e) if self.faces[f].net.is_some() => {
                            let end = usize::from(dist(piece.path.at(piece.t[1]), self.nodes[node]) < dist(piece.path.at(piece.t[0]), self.nodes[node]));
                            Some(self.model.uv(e, walk[i].3, piece.t[end]))
                        }
                        _ => None,
                    };
                    open(node, [walk[i].2, walk[next].2], uv);
                }
            }
        }
        // Outlines that end at the tip of a cone.
        for c in face.wires.iter().flat_map(|w| &w.coedges) {
            if self.model.shape.edges[c.edge].curve.is_none() && matches!(self.faces[f].form, Form::Cone { .. }) {
                let (a, b) = (c.track.start(false)[0], c.track.end(false)[0]);
                let (a, b) = (a.min(b), a.max(b));
                for (branch, stops) in branches.iter().zip(stops.iter_mut()) {
                    let u = face.surface.invert(self.view.back(branch.path.at(1.0)), None)[0];
                    let u = crate::roots::turn_after(u, a + 1e-9);
                    if u < b - 1e-9 {
                        stops.push((0.0, self.model.shape.edges[c.edge].ends[0]));
                    }
                }
            }
        }
    }

    /// The stretches of a branch that lie in the face, from the gates on it.
    fn inside(&self, made: &mut Made, f: usize, branch: &Branch, at: Vec<(f64, usize)>) -> Vec<([f64; 2], [usize; 2])> {
        let holds = |t: f64| {
            let uv = match &branch.path {
                Path::Trace(trace) => trace.uv(t),
                path => self.model.shape.faces[f].surface.invert(self.view.back(path.at(t)), None),
            };
            self.model.holds(f, uv)
        };
        let middle = |g: &([f64; 2], [usize; 2])| (g.0[0] + g.0[1]) / 2.0;
        // Where an edge of the face runs along the outline, the edge itself is the outline.
        let on_edge_at = |t: f64| {
            let p = branch.path.at(t);
            self.model.shape.faces[f].wires.iter().flat_map(|w| &w.coedges).flat_map(|c| self.of_edge[c.edge].clone()).any(|i| {
                let uses = &self.model.edges[match self.pieces[i].origin {
                    Origin::Edge(e) => e,
                    Origin::Outline(_) => return false,
                }]
                .uses;
                uses.iter().zip(&self.leans[i]).any(|(u, l)| u.face == f && l.on_outline) && near_piece(&self.pieces[i], p)
            })
        };
        let on_edge = |g: &([f64; 2], [usize; 2])| on_edge_at(middle(g));
        // An outline without gates lies in the face altogether or not at all. Where a part of it is the border itself, as
        // when a ball is cut through its middle, the rest is outside: to come inside it would pass a gate.
        let holds_all = |length: f64| holds(length * 0.123) && !(0..16).any(|k| on_edge_at(length * (0.123 + f64::from(k) / 16.0) % length));
        let mut gaps: Vec<([f64; 2], [usize; 2])> = at.windows(2).map(|w| ([w[0].0, w[1].0], [w[0].1, w[1].1])).collect();
        let sure = at.len().is_multiple_of(2);
        if branch.closed {
            let whole = branch.period();
            match at[..] {
                [] => {
                    if !holds_all(whole) {
                        return Vec::new();
                    }
                    let start = made.node(branch.path.at(0.0));
                    return vec![([0.0, whole], [start, start])];
                }
                _ => {
                    let (first, last) = (at[0], at[at.len() - 1]);
                    gaps.push(([last.0, first.0 + whole], [last.1, first.1]));
                }
            }
        } else if at.is_empty() {
            if let Path::Trace(trace) = &branch.path
                && holds_all(trace.length())
            {
                let ends = [0.0, trace.length()];
                return vec![(ends, ends.map(|t| made.node(branch.path.at(t))))];
            }
            return Vec::new();
        }
        let long = |g: &([f64; 2], [usize; 2])| dist(branch.path.at(g.0[0]), branch.path.at(g.0[1])).max(dist(branch.path.at(g.0[0]), branch.path.at((g.0[0] + g.0[1]) / 2.0)));
        let marked: Vec<bool> = if sure {
            // Every gate changes between inside and outside, so one sure answer settles them all.
            let best = if branch.closed { (0..gaps.len()).filter(|&i| !on_edge(&gaps[i])).max_by(|&a, &b| long(&gaps[a]).total_cmp(&long(&gaps[b]))) } else { None };
            let phase = best.map_or(0, |i| if holds(middle(&gaps[i])) { i % 2 } else { (i + 1) % 2 });
            (0..gaps.len()).map(|i| i % 2 == phase).collect()
        } else {
            gaps.iter().map(|g| holds(middle(g))).collect()
        };
        gaps.iter().zip(marked).filter(|(g, inside)| *inside && long(g) > SAME && !on_edge(g)).map(|(g, _)| *g).collect()
    }

    fn outline(&self, made: &mut Made<'a>, f: usize, form: Form, branch: &Branch<'a>, range: [f64; 2], ends: [usize; 2]) {
        let net = self.faces[f].net.clone();
        let bend = |t: f64| match (&net, &branch.path) {
            (Some(_), Path::Trace(trace)) => trace.bend(t),
            _ => form.bend(branch.path.at(t)),
        };
        // Where the surface stops bending along the line of sight, its outline turns back in a cusp.
        let mut stops = vec![range[0]];
        if !form.single() {
            let fine: Vec<f64> = branch.path.stops(range).windows(2).flat_map(|w| [w[0], (w[0] + w[1]) / 2.0]).chain([range[1]]).collect();
            let ends = range.map(|t| branch.path.at(t));
            for t in crossings(&fine, bend) {
                let p = branch.path.at(t);
                if ends.iter().all(|&e| dist(p, e) > SAME) {
                    stops.push(t);
                }
            }
        }
        stops.push(range[1]);
        let mut from = ends[0];
        for (i, w) in stops.windows(2).enumerate() {
            let to = if i + 2 == stops.len() { ends[1] } else { made.node(branch.path.at(w[1])) };
            let t = [w[0], w[1]];
            self.push(made, Origin::Outline(f), branch.path.clone(), t, [from, to], self.model.faces[f].solid);
            let middle = (t[0] + t[1]) / 2.0;
            // Both the front and the back lie to the side from which the surface bends away.
            let (p, d) = branch.path.d1(middle);
            let n = match (&net, &branch.path) {
                (Some(_), Path::Trace(trace)) => self.view.turn(self.model.shape.faces[f].surface.normal(trace.uv(middle))),
                _ => form.normal(p),
            };
            let left = [-d[1], d[0]];
            let lies_left = dot2(left, flat(n)) * bend(middle) < 0.0;
            if let Some(piece) = made.pieces.last_mut() {
                (piece.role, piece.step) = (Role::Line, if lies_left { 1 } else { -1 });
            }
            from = to;
        }
    }

    fn sheets(&mut self, outlines: &[std::ops::Range<usize>]) -> Vec<Sheet<'a>> {
        // Until now `step` held the side on which the faces of an outline lie.
        let lies: Vec<i32> = self.pieces.iter().map(|p| p.step).collect();
        self.pieces.iter_mut().for_each(|p| p.step = 0);
        let mut out: Vec<Sheet> = Vec::new();
        for (f, facts) in self.model.faces.iter().enumerate() {
            let seen = &self.faces[f];
            if seen.edge_on {
                continue;
            }
            // Towards the viewer a solid always ends with a face that shows its outside; the insides need not be asked.
            let sides = if facts.open { vec![1.0, -1.0] } else { facts.outward.clone() };
            for side in sides {
                let mut sheet = Sheet {
                    face: f,
                    form: seen.form,
                    net: seen.net.clone(),
                    side,
                    border: Vec::new(),
                    lo: [f64::INFINITY; 2],
                    hi: [f64::NEG_INFINITY; 2],
                    top: f64::NEG_INFINITY,
                    solid: facts.solid,
                };
                let mut border: Vec<(usize, bool)> = Vec::new();
                for (w, wire) in self.model.shape.faces[f].wires.iter().enumerate() {
                    for (k, c) in wire.coedges.iter().enumerate() {
                        let uses = &self.model.edges[c.edge].uses;
                        let Some(n) = uses.iter().position(|u| u.face == f && u.wire == w && u.place == k) else { continue };
                        // The border is walked with the face on its left, seen from where the surface's normal points.
                        let left = (side * facts.natural > 0.0) != c.reversed;
                        border.extend(self.of_edge[c.edge].clone().filter(|&p| self.leans[p][n].side == side).map(|p| (p, left)));
                    }
                }
                border.extend(outlines[f].clone().map(|p| (p, lies[p] > 0)));
                if border.is_empty() {
                    continue;
                }
                let id = out.len();
                for (p, left) in border {
                    let piece = &mut self.pieces[p];
                    piece.step += if left { 1 } else { -1 };
                    if !piece.sheets.contains(&id) {
                        piece.sheets.push(id);
                    }
                    for k in 0..2 {
                        sheet.lo[k] = sheet.lo[k].min(piece.lo[k]);
                        sheet.hi[k] = sheet.hi[k].max(piece.hi[k]);
                    }
                    sheet.top = sheet.top.max(piece.hi[2]);
                    sheet.border.extend((0..piece.arcs.len()).map(|a| (p, a, left)));
                }
                // A seam is walked both ways and closes nothing off.
                let both: Vec<usize> = sheet.border.iter().filter(|b| sheet.border.contains(&(b.0, b.1, !b.2))).map(|b| b.0).collect();
                if !both.is_empty() {
                    sheet.border.retain(|b| !both.contains(&b.0));
                }
                // Surfaces that bulge may come nearer in the middle than anywhere on their border.
                match seen.form {
                    Form::Sphere { o, r } => sheet.top = o[2] + r,
                    Form::Torus { o, z, major, minor, .. } => sheet.top = o[2] + major * z[0].hypot(z[1]) + minor,
                    Form::Free => sheet.top = seen.net.as_ref().map_or(f64::INFINITY, |n| n.top()),
                    _ => {}
                }
                out.push(sheet);
            }
        }
        out
    }
}

/// Points closer than this, in millimetres, are one.
const SAME: f64 = 1e-7;

fn near_piece(piece: &Piece, p: V3) -> bool {
    let (lo, hi) = (piece.lo, piece.hi);
    let slack = 1e-4;
    if (0..3).any(|k| p[k] < lo[k] - slack || p[k] > hi[k] + slack) {
        return false;
    }
    piece.chords.iter().any(|c| {
        let d = sub(c.p[1], c.p[0]);
        let k = (dot(sub(p, c.p[0]), d) / dot(d, d).max(1e-300)).clamp(0.0, 1.0);
        if dist(p, along(c.p[0], d, k)) < slack + 2.0 * c.bulge + 0.02 * norm(d) * f64::from(c.bulge > 0.0) {
            return true;
        }
        // The bulge is what is seen of it. A circle seen edge-on is straight, but goes deep between its ends.
        let (e, w) = (flat(d), sub2(flat(p), flat(c.p[0])));
        let k = (dot2(w, e) / dot2(e, e).max(1e-300)).clamp(0.0, 1.0);
        if (w[0] - e[0] * k).hypot(w[1] - e[1] * k) > slack + 2.0 * c.bulge {
            return false;
        }
        let off = |t: f64| dist(piece.path.at(t), p);
        let step = (c.t[1] - c.t[0]) / 8.0;
        let near = (0..=8).map(|i| c.t[0] + step * f64::from(i)).min_by(|a, b| off(*a).total_cmp(&off(*b))).unwrap_or(c.t[0]);
        let (mut a, mut b) = ((near - step).max(c.t[0]), (near + step).min(c.t[1]));
        for _ in 0..40 {
            let (m, n) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
            if off(m) < off(n) { b = n } else { a = m }
        }
        off((a + b) / 2.0) < slack
    })
}
