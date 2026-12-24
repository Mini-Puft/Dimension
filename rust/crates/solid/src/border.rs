//! Builds faces from the loops of a file and closes their borders in the parameters of the surface.
//!
//! Files differ in how they bound a surface that closes on itself. Some write the seam, some give a tube as nothing but
//! its two rims, some a whole ball as a single point. Everything after this step may rely on wires that are closed in
//! the parameters, so missing seams and the point-like edges at poles are put in here. Where they go, and which edges
//! are divided for them, decides the numbering of all later edges; the places follow what OpenCascade was seen to do.

use std::sync::Arc;

use rustc_hash::FxHashMap;

use crate::curve::Curve;
use crate::math::*;
use crate::spline::{Knots, SplineCurve};
use crate::surface::Surface;
use crate::topology::*;
use crate::track::Track;

/// Points closer than this are the same point, in millimetres.
const SAME: f64 = 1e-6;

/// One boundary of a face as the file gives it.
#[derive(Debug, Clone)]
pub enum Loop {
    /// Edges in walking order, and whether each is walked against its curve. `turned` when the file lists them the
    /// other way round, with the bound itself marked as turned.
    Edges { walk: Vec<(EdgeId, bool)>, turned: bool },
    /// A boundary shrunk to a point: a pole, or a mark on a surface that needs no boundary.
    Point,
}

/// How the edges of a boundary are counted.
#[derive(Clone, Copy)]
struct Count {
    /// On a flat face the edges are counted as the file lists them, elsewhere as they are walked.
    flat: bool,
    /// The file lists them against the walk.
    backwards: bool,
}

/// A shape in the making.
#[derive(Default)]
pub struct Builder {
    pub shape: Shape,
    /// The pieces of edges that were divided, in the direction of the curve.
    pieces: FxHashMap<EdgeId, [EdgeId; 2]>,
    /// Faces each edge is part of.
    used_by: FxHashMap<EdgeId, Vec<FaceId>>,
}

/// A coedge on its way into a wire, with its place in the order of counting.
#[derive(Clone)]
struct Step {
    coedge: Coedge,
    rank: usize,
}

impl Builder {
    pub fn vertex(&mut self, p: Vec3) -> VertexId {
        self.shape.vertices.push(p);
        self.shape.vertices.len() - 1
    }

    pub fn edge(&mut self, edge: Edge) -> EdgeId {
        self.shape.edges.push(edge);
        self.shape.edges.len() - 1
    }

    /// Adds an edge between two vertices along a curve. `None` when the curve does not lead from one to the other.
    pub fn edge_between(&mut self, curve: Curve, ends: [VertexId; 2]) -> Option<EdgeId> {
        let [a, b] = ends.map(|v| self.shape.vertices[v]);
        let period = curve.period();
        let mut range = [curve.project(a), curve.project(b)];
        let domain = curve.domain();
        // On a closed spline the start may have been found at the far end, and the end at the near one.
        if let (Some(period), Curve::Spline(_)) = (period, &curve) {
            let slack = period * 1e-9;
            if range[0] > domain[1] - slack {
                range[0] = domain[0];
            }
            if range[1] < domain[0] + slack {
                range[1] = domain[1];
            }
        }
        if ends[0] == ends[1] || dist(a, b) < 1e-9 {
            range[1] = range[0] + period?;
        } else if range[1] <= range[0] + 1e-12 {
            range[1] += period?;
        }
        Some(self.edge(Edge { curve: Some(curve), range, ends }))
    }

    /// Adds a face. `reversed` when it looks against the surface normal; the loops run as the file has them, the
    /// material on the left seen from outside.
    pub fn face(&mut self, surface: Surface, reversed: bool, loops: &[Loop]) -> FaceId {
        let (surface, reversed) = match self.beyond(&surface, loops) {
            Some((other, turned)) => (other, reversed != turned),
            None => (surface, reversed),
        };
        let mut lists: Vec<Vec<(EdgeId, bool)>> = Vec::new();
        let mut turned_lists = Vec::new();
        for l in loops {
            if let Loop::Edges { walk: edges, turned } = l {
                turned_lists.push(*turned);
                lists.push(if reversed { edges.iter().rev().map(|&(e, r)| (e, !r)).collect() } else { edges.clone() });
            }
        }
        self.divide_at_poles(&surface, &lists);
        let flat = matches!(surface, Surface::Plane { .. });
        let mut wires: Vec<Vec<Step>> = lists.iter().zip(turned_lists).map(|(l, t)| self.steps(&surface, l, Count { flat, backwards: reversed != t })).collect();
        for w in &mut wires {
            chain(&surface, w);
        }
        let edges = self.shape.edges.len();
        // A point as a boundary beside others: the file means the whole ball with its own seam.
        let marked = loops.iter().position(|l| matches!(l, Loop::Point)).filter(|_| !lists.is_empty());
        self.close(&surface, &mut wires, marked);
        let as_given = self.shape.edges.len() == edges;
        settle(&surface, reversed, as_given, &mut wires);
        let id = self.shape.faces.len();
        for w in &mut wires {
            self.fill_poles(&surface, w);
            for s in w.iter() {
                self.used_by.entry(s.coedge.edge).or_default().push(id);
            }
        }
        self.shape.faces.push(Face { surface, reversed, wires: wires.into_iter().map(finish).collect(), range: Remembered::default() });
        id
    }

    /// A cone goes on past its tip, and a ring whose tube is thicker than it is wide has an inner skin: there the
    /// radius of the file's formula is below zero. A face on that part gets the surface that describes the same points
    /// with a radius above zero, so that nothing after this need know of it. Also whether its normal is the opposite.
    fn beyond(&self, surface: &Surface, loops: &[Loop]) -> Option<(Surface, bool)> {
        let turned = |f: &Frame| Frame { x: mul(f.x, -1.0), z: mul(f.z, -1.0), ..*f };
        let other = match surface {
            Surface::Cone { frame, radius, angle } => Surface::Cone { frame: turned(frame), radius: -radius, angle: *angle },
            Surface::Torus { frame, major, minor } if minor > major => Surface::Torus { frame: turned(frame), major: -major, minor: *minor },
            _ => return None,
        };
        let mut points = Vec::new();
        for &(e, _) in loops.iter().flat_map(|l| if let Loop::Edges { walk, .. } = l { walk.as_slice() } else { &[] }) {
            let Edge { curve: Some(curve), range: [a, b], .. } = &self.shape.edges[e] else { continue };
            points.extend([0.0, 0.31, 0.5, 0.83].map(|k| curve.point(a + (b - a) * k)));
        }
        let off = |s: &Surface| points.iter().map(|&p| dist(s.point(s.invert(p, None)), p)).fold(0.0, f64::max);
        let far = off(surface);
        if far < 1e-3 || off(&other) > far * 0.1 {
            return None;
        }
        // The file's normal is taken where its own formula has the point.
        let p = *points.get(1)?;
        let uv = other.invert(p, None);
        let own = if matches!(surface, Surface::Cone { .. }) { [-uv[0], -uv[1]] } else { [-uv[0], uv[1] + std::f64::consts::PI] };
        Some((other.clone(), dot(surface.normal(own), other.normal(uv)) < 0.0))
    }

    /// The pieces an edge now consists of.
    fn leaves(&self, edge: EdgeId, out: &mut Vec<EdgeId>) {
        match self.pieces.get(&edge) {
            Some(&[a, b]) => {
                self.leaves(a, out);
                self.leaves(b, out);
            }
            None => out.push(edge),
        }
    }

    fn steps(&self, surface: &Surface, list: &[(EdgeId, bool)], count: Count) -> Vec<Step> {
        let mut steps = Vec::with_capacity(list.len());
        // Where an edge was divided for a neighbour and the file lists it against its curve, the count follows the
        // walk on flat faces too, and begins behind the first piece when that edge is the first.
        let divided = list.iter().find(|e| self.pieces.contains_key(&e.0)).filter(|_| list.len() > 2);
        let against = divided.is_some_and(|e| e.1 != count.backwards);
        let as_walked = against || divided.is_some() && !count.flat;
        let backwards = count.flat && count.backwards && !against;
        for (i, &(edge, reversed)) in list.iter().enumerate() {
            let mut parts = Vec::new();
            self.leaves(edge, &mut parts);
            // Room for the pieces of a divided edge between two neighbours.
            let base = if backwards { list.len() - 1 - i } else { i } * 4096;
            let mut numbered: Vec<(usize, EdgeId)> = parts.into_iter().enumerate().collect();
            // Pieces are counted along the curve, but walked in the direction of the coedge.
            if reversed {
                numbered.reverse();
            }
            for (k, part) in numbered {
                let e = &self.shape.edges[part];
                let Some(curve) = &e.curve else { continue };
                steps.push(Step { coedge: Coedge { edge: part, reversed, track: Track::trace(surface, curve, e.range) }, rank: base + k });
            }
        }
        if as_walked {
            rank_as_walked(&mut steps);
            if against && self.pieces.contains_key(&list[0].0) {
                steps[0].rank = steps.len();
            }
        }
        steps
    }

    /// An edge that runs through a pole changes its u there at once; it is divided at that point.
    fn divide_at_poles(&mut self, surface: &Surface, lists: &[Vec<(EdgeId, bool)>]) {
        for tip in surface.tips() {
            let at = surface.point([surface.domain()[0][0], tip]);
            for &(edge, _) in lists.iter().flatten() {
                let mut parts = Vec::new();
                self.leaves(edge, &mut parts);
                for part in parts {
                    let e = &self.shape.edges[part];
                    let Some(curve) = &e.curve else { continue };
                    let ends = e.ends.map(|v| self.shape.vertices[v]);
                    if ends.iter().any(|&p| dist(p, at) < SAME) {
                        continue;
                    }
                    let t = curve.nearest_within(at, e.range);
                    if t > e.range[0] && t < e.range[1] && dist(curve.point(t), at) < SAME {
                        self.divide(part, t, false);
                    }
                }
            }
        }
    }

    /// Divides an edge at `t`, in all faces that have it already. With `wrap`, the pieces of a round edge both start
    /// within the first turn.
    fn divide(&mut self, edge: EdgeId, t: f64, wrap: bool) -> [EdgeId; 2] {
        let old = self.shape.edges[edge].clone();
        let point = old.curve.as_ref().map_or([0.0; 3], |c| c.point(t));
        let middle = self.vertex(point);
        let ranges = [[old.range[0], t], [t, old.range[1]]];
        let turns = ranges.map(|r| match &old.curve {
            Some(c @ (Curve::Circle { .. } | Curve::Ellipse { .. })) if wrap => c.period().map_or(0.0, |p| r[0] - into_period(r[0], p)),
            _ => 0.0,
        });
        let first = self.edge(Edge { range: ranges[0].map(|t| t - turns[0]), ends: [old.ends[0], middle], ..old.clone() });
        let second = self.edge(Edge { range: ranges[1].map(|t| t - turns[1]), ends: [middle, old.ends[1]], ..old.clone() });
        self.pieces.insert(edge, [first, second]);
        for id in self.used_by.remove(&edge).unwrap_or_default() {
            let face = &mut self.shape.faces[id];
            face.range = Remembered::default();
            for wire in &mut face.wires {
                if wire.coedges.iter().any(|c| c.edge == edge) {
                    divide_in_wire(&face.surface, wire, edge, &old, t, [first, second], turns);
                }
            }
            for part in [first, second] {
                self.used_by.entry(part).or_default().push(id);
            }
        }
        [first, second]
    }

    /// Makes wires that go round a closed surface into closed ones, and bounds a closed surface that has only holes.
    fn close(&mut self, surface: &Surface, wires: &mut Vec<Vec<Step>>, marked: Option<usize>) {
        let periods = surface.periods();
        for (axis, period) in periods.into_iter().enumerate() {
            let Some(period) = period else { continue };
            let turns = |w: &[Step]| w.first().zip(w.last()).map_or(0.0, |(a, b)| ((b.coedge.end()[axis] - a.coedge.start()[axis]) / period).round());
            let open_at_pole = |w: &[Step]| w.last().is_some_and(|s| surface.pole(s.coedge.end()).is_some());
            let round: Vec<usize> = (0..wires.len()).filter(|&i| turns(&wires[i]) != 0.0 && !open_at_pole(&wires[i])).collect();
            match round[..] {
                [] => {}
                [only] => {
                    if axis == 0 {
                        self.cap(surface, &mut wires[only], period);
                    }
                }
                [first, next, ..] => {
                    let way = turns(&wires[first]);
                    let second = round[1..].iter().find(|&&i| turns(&wires[i]) == -way);
                    let mut other = wires.remove(*second.unwrap_or(&next));
                    if second.is_none() {
                        // Two rims that go round the same way bound nothing; one of them is written backwards.
                        other.reverse();
                        other.iter_mut().for_each(|s| s.coedge.reversed ^= true);
                        chain(surface, &mut other);
                    }
                    self.bridge(surface, &mut wires[first], other, axis, period);
                }
            }
        }
        let whole = whole_domain(surface);
        if let Some(domain) = whole {
            // A border that walks a seam up and down lies round its face whichever way it runs, for the seam itself lies in
            // the face. Some files have it run the wrong way; that does not make a hole of it.
            for w in wires.iter_mut() {
                let seam = w.iter().enumerate().any(|(i, s)| w[i + 1..].iter().any(|o| o.coedge.edge == s.coedge.edge && o.coedge.reversed != s.coedge.reversed));
                if seam && finish_view(w).turn() < 0.0 {
                    w.reverse();
                    w.iter_mut().for_each(|s| s.coedge.reversed ^= true);
                    rank_as_walked(w);
                    chain(surface, w);
                }
            }
            let area: f64 = wires.iter().map(|w| finish_view(w).turn()).sum();
            if area < 0.0 || wires.iter().all(|w| w.is_empty()) {
                wires.retain(|w| !w.is_empty());
                if marked.is_none_or(|first| !self.own_seam(surface, domain, wires, first == 0)) {
                    let wire = self.natural(surface, domain, wires);
                    wires.push(wire);
                }
            }
        }
    }

    /// A seam between the two rims of a tube. It starts from the vertex nearest to where the parameter begins; the
    /// rim that has no vertex there is divided.
    fn bridge(&mut self, surface: &Surface, first: &mut Vec<Step>, mut second: Vec<Step>, axis: usize, period: f64) {
        let place = nearest_to_begin(first.iter().chain(&second).map(|s| s.coedge.start()[axis]), period);
        let i = self.vertex_at(surface, first, axis, [place, period], true);
        let j = self.vertex_at(surface, &mut second, axis, [place, period], true);
        second.rotate_left(j);
        let from = first[i % first.len()].coedge.clone();
        let to = second[0].coedge.clone();
        let ends = [self.start_vertex(&from), self.start_vertex(&to)];
        let (a, b) = (from.start()[1 - axis], to.start()[1 - axis]);
        // The rims may be a period apart in the other parameter; the material lies on their left.
        let other = surface.periods()[1 - axis];
        let up = (first[first.len() - 1].coedge.end()[axis] > first[0].coedge.start()[axis]) == (axis == 0);
        let b = match other {
            Some(p) if up => a + into_period(b - a, p),
            Some(p) => a - into_period(a - b, p),
            None => b,
        };
        let seam = self.iso_edge(surface, axis, place, [a, b], ends);
        let out = b < a;
        let mut joined: Vec<Step> = first[..i].to_vec();
        joined.push(self.step(surface, seam, out));
        joined.extend(second);
        joined.push(self.step(surface, seam, !out));
        joined.extend_from_slice(&first[i..]);
        *first = joined;
        rank_as_walked(first);
        chain(surface, first);
    }

    /// Closes a rim over the tip of the surface with a seam up to the tip.
    fn cap(&mut self, surface: &Surface, rim: &mut Vec<Step>, period: f64) {
        let rising = rim[rim.len() - 1].coedge.end()[0] > rim[0].coedge.start()[0];
        let level = rim[0].coedge.start()[1];
        let mut tips = surface.tips();
        tips.retain(|&v| if rising { v > level } else { v < level });
        let Some(&tip) = tips.first() else { return };
        // On a ball the seam is where the longitude begins; elsewhere it comes from the nearest vertex.
        let place = if matches!(surface, Surface::Sphere { .. }) {
            0.0
        } else {
            nearest_to_begin(rim.iter().map(|s| s.coedge.start()[0]), period)
        };
        let i = self.vertex_at(surface, rim, 0, [place, period], false);
        let from = rim[i % rim.len()].coedge.clone();
        let pole = self.vertex(surface.point([place, tip]));
        let seam = self.iso_edge(surface, 0, place, [from.start()[1], tip], [self.start_vertex(&from), pole]);
        let down = tip < from.start()[1];
        let mut joined: Vec<Step> = rim[..i].to_vec();
        joined.push(self.step(surface, seam, down));
        joined.push(self.step(surface, seam, !down));
        joined.extend_from_slice(&rim[i..]);
        *rim = joined;
        rank_as_walked(rim);
        chain(surface, rim);
    }

    /// The border of a whole ball or ring, round holes that lie in it.
    fn natural(&mut self, surface: &Surface, domain: [[f64; 2]; 2], holes: &[Vec<Step>]) -> Vec<Step> {
        let [[u0, u1], [v0, v1]] = domain;
        let period = u1 - u0;
        let place = self.widest_gap(surface, holes, 0, period).unwrap_or(u0);
        let tips = [surface.pole([place, v0]).is_some(), surface.pole([place, v1]).is_some()];
        // A ring has a seam across as well.
        let high = v1 - v0;
        let v0 = if tips == [false; 2] { self.widest_gap(surface, holes, 1, high).unwrap_or(v0) } else { v0 };
        let v1 = v0 + high;
        let low = self.vertex(surface.point([place, v0]));
        let high = if tips == [false; 2] { low } else { self.vertex(surface.point([place, v1])) };
        let seam = self.iso_edge(surface, 0, place, [v0, v1], [low, high]);
        let mut wire = vec![self.step(surface, seam, true), self.step(surface, seam, false)];
        if tips == [false; 2] {
            let across = self.iso_edge(surface, 1, v0, [place, place + period], [low, low]);
            wire.insert(1, self.step(surface, across, false));
            wire.push(self.step(surface, across, true));
        }
        rank_as_walked(&mut wire);
        chain(surface, &mut wire);
        // Here the walk begins with the seam; the last pole comes last.
        self.fill_poles(surface, &mut wire);
        if self.shape.edges[wire[0].coedge.edge].curve.is_none() {
            wire.rotate_left(1);
            rank_as_walked(&mut wire);
        }
        wire
    }

    /// The border of a ball whose seam runs where u begins. A hole that the seam meets is joined to it; `false` when
    /// there are several of these.
    fn own_seam(&mut self, surface: &Surface, domain: [[f64; 2]; 2], wires: &mut Vec<Vec<Step>>, seam_first: bool) -> bool {
        let [[place, end], tips] = domain;
        let period = end - place;
        if tips.iter().any(|&v| surface.pole([place, v]).is_none()) {
            return false;
        }
        let met: Vec<usize> = (0..wires.len()).filter(|&i| passes(&wires[i], place, period) > 0).collect();
        let mut wire = match met[..] {
            [] => {
                let ends = tips.map(|v| self.vertex(surface.point([place, v])));
                let seam = self.iso_edge(surface, 0, place, tips, ends);
                vec![self.step(surface, seam, false), self.step(surface, seam, true)]
            }
            [only] if passes(&wires[only], place, period) == 2 => {
                let mut wire = wires.remove(only);
                let mut i = 0;
                while i < wire.len() {
                    match self.passage(surface, &wire[i].coedge, 0, [place, period]) {
                        Some(t) => self.divide_step(surface, &mut wire, i, t, true),
                        None => i += 1,
                    }
                }
                let level = |s: &Step| s.coedge.start()[1];
                let on: Vec<usize> = (0..wire.len()).filter(|&i| (close_to(wire[i].coedge.start()[0], place, period) - place).abs() < 1e-7).collect();
                let Some(&low) = on.iter().min_by(|&&a, &&b| level(&wire[a]).total_cmp(&level(&wire[b]))) else { return false };
                let mut joined = Vec::with_capacity(wire.len() + 4);
                let mut up = 0;
                for (i, s) in wire.into_iter().enumerate() {
                    if on.contains(&i) {
                        let v = tips[usize::from(i != low)];
                        let pole = self.vertex(surface.point([place, v]));
                        let seam = self.iso_edge(surface, 0, place, [level(&s), v], [self.start_vertex(&s.coedge), pole]);
                        joined.push(self.step(surface, seam, i == low));
                        joined.push(self.step(surface, seam, i != low));
                        up = if i == low { joined.len() - 1 } else { up };
                    }
                    joined.push(s);
                }
                if seam_first {
                    joined.rotate_left(up);
                } else if on[0] == 0 {
                    // Seams at the start of the hole are counted last.
                    joined.rotate_left(2);
                }
                joined
            }
            _ => return false,
        };
        rank_as_walked(&mut wire);
        chain(surface, &mut wire);
        wires.insert(0, wire);
        true
    }

    /// The middle of the widest stretch of the first turn that no hole reaches into.
    fn widest_gap(&self, surface: &Surface, holes: &[Vec<Step>], axis: usize, period: f64) -> Option<f64> {
        let mut spans: Vec<[f64; 2]> = Vec::new();
        for hole in holes {
            let all = hole.iter().flat_map(|s| s.coedge.track.reach(surface, self.shape.edges[s.coedge.edge].curve.as_ref(), axis));
            let [lo, hi] = all.fold([f64::INFINITY, f64::NEG_INFINITY], |r, x| [r[0].min(x), r[1].max(x)]);
            let from = into_period(lo, period);
            spans.extend([[from, from + hi - lo], [from - period, from + hi - lo - period]]);
        }
        if spans.is_empty() {
            return None;
        }
        spans.push([period, period]);
        spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let (mut reach, mut best) = (0.0_f64, (0.0, 0.0));
        for s in &spans {
            if s[0].min(period) - reach > best.0 + 1e-9 {
                best = (s[0].min(period) - reach, (s[0].min(period) + reach) / 2.0);
            }
            reach = reach.max(s[1]);
        }
        Some(best.1)
    }

    /// The place in the wire of the step that starts where the parameter has the given value; divides an edge if no
    /// vertex is there.
    fn vertex_at(&mut self, surface: &Surface, wire: &mut Vec<Step>, axis: usize, [place, period]: [f64; 2], wrap: bool) -> usize {
        let away = |x: f64| (close_to(x, place, period) - place).abs();
        // The start of the wire comes last: a seam there leaves the order of the wire as it is.
        if let Some(i) = (1..=wire.len()).find(|&i| away(wire[i % wire.len()].coedge.start()[axis]) < 1e-7) {
            return i;
        }
        for i in 0..wire.len() {
            if let Some(t) = self.passage(surface, &wire[i].coedge, axis, [place, period]) {
                self.divide_step(surface, wire, i, t, wrap);
                return i + 1;
            }
        }
        wire.len()
    }

    /// Where, between its ends, an edge first passes the given value of a parameter.
    fn passage(&self, surface: &Surface, c: &Coedge, axis: usize, [place, period]: [f64; 2]) -> Option<f64> {
        let curve = self.shape.edges[c.edge].curve.as_ref()?;
        for k in 1..c.track.t.len() {
            let (mut a, mut b) = (c.track.t[k - 1], c.track.t[k]);
            let (ua, ub) = (c.track.uv[k - 1][axis], c.track.uv[k][axis]);
            let target = place + period * ((ua.min(ub) - place) / period).ceil();
            if target > ua.max(ub) || ua == ub {
                continue;
            }
            for _ in 0..80 {
                let m = (a + b) / 2.0;
                let below = c.track.at(surface, Some(curve), m)[axis] < target;
                if below == (ua < ub) { a = m } else { b = m }
            }
            let t = (a + b) / 2.0;
            let away = |uv: Vec2| (uv[axis] - target).abs() > 1e-7;
            if (away(c.track.first()) || t > c.track.t[1]) && (away(c.track.last()) || t < c.track.t[c.track.t.len() - 2]) {
                return Some(t);
            }
        }
        None
    }

    /// Divides the edge of one step of a wire.
    fn divide_step(&mut self, surface: &Surface, wire: &mut Vec<Step>, i: usize, t: f64, wrap: bool) {
        let c = wire[i].coedge.clone();
        let whole = [c.track.t[0], c.track.t[c.track.t.len() - 1]];
        let parts = self.divide(c.edge, t, wrap);
        let mut two: Vec<Step> = parts
            .into_iter()
            .zip([[whole[0], t], [t, whole[1]]])
            .map(|(edge, range)| {
                let part = &self.shape.edges[edge];
                let mut track = c.track.cut(surface, part.curve.as_ref(), range);
                let by = part.range[0] - range[0];
                track.t.iter_mut().for_each(|t| *t += by);
                Step { coedge: Coedge { edge, reversed: c.reversed, track }, rank: 0 }
            })
            .collect();
        if c.reversed {
            two.reverse();
        }
        wire.splice(i..=i, two);
        rank_as_walked(wire);
    }

    fn start_vertex(&self, c: &Coedge) -> VertexId {
        self.shape.edges[c.edge].ends[usize::from(c.reversed)]
    }

    /// An edge along which one parameter stays the same.
    fn iso_edge(&mut self, surface: &Surface, axis: usize, place: f64, mut range: [f64; 2], mut ends: [VertexId; 2]) -> EdgeId {
        if range[0] > range[1] {
            range.reverse();
            ends.reverse();
        }
        self.edge(Edge { curve: Some(iso_curve(surface, axis, place)), range, ends })
    }

    fn step(&self, surface: &Surface, edge: EdgeId, reversed: bool) -> Step {
        let e = &self.shape.edges[edge];
        let track = e.curve.as_ref().map_or_else(|| Track::along_pole([0.0; 2], [0.0; 2]), |c| Track::trace(surface, c, e.range));
        Step { coedge: Coedge { edge, reversed, track }, rank: 0 }
    }

    /// Puts the point-like edges in where the wire turns on the spot at a pole.
    fn fill_poles(&mut self, surface: &Surface, wire: &mut Vec<Step>) {
        let n = wire.len();
        let mut done: Vec<Step> = Vec::with_capacity(n + 2);
        for i in 0..n {
            let before = &wire[(i + n - 1) % n].coedge;
            let (from, to) = (before.end(), wire[i].coedge.start());
            let gap = surface.pole(from).zip(surface.pole(to)).filter(|(a, b)| a == b && (from[a.free] - to[a.free]).abs() > 1e-9);
            if let Some((pole, _)) = gap {
                let vertex = self.start_vertex(&wire[i].coedge);
                let edge = self.edge(Edge { curve: None, range: [0.0, 1.0], ends: [vertex, vertex] });
                // It is stored the way its parameter rises.
                let reversed = from[pole.free] > to[pole.free];
                let track = if reversed { Track::along_pole(to, from) } else { Track::along_pole(from, to) };
                done.push(Step { coedge: Coedge { edge, reversed, track }, rank: 0 });
            }
            done.push(wire[i].clone());
        }
        if done.len() > n {
            rank_as_walked(&mut done);
        }
        *wire = done;
    }
}

fn rank_as_walked(wire: &mut [Step]) {
    for (i, s) in wire.iter_mut().enumerate() {
        s.rank = i;
    }
}

/// Moves the tracks by whole periods so that each starts where the one before it ends.
fn chain(surface: &Surface, wire: &mut [Step]) {
    let periods = surface.periods();
    let domain = surface.domain();
    for i in 0..wire.len() {
        let start = wire[i].coedge.start();
        let before = (i > 0).then(|| (wire[i - 1].coedge.end(), wire[i - 1].coedge.edge));
        for axis in 0..2 {
            let Some(period) = periods[axis] else { continue };
            let to = match before {
                None => domain[axis][0] + into_period(start[axis] - domain[axis][0], period),
                Some((end, edge)) => match surface.pole(end).filter(|p| p.free == axis && surface.pole(start).is_some()) {
                    // On the spot at a pole: the walk keeps the material on its left.
                    Some(pole) => {
                        let sign = if pole.rising { 1.0 } else { -1.0 };
                        let gap = into_period((start[axis] - end[axis]) * sign, period);
                        let gap = if gap.abs() < 1e-7 && edge == wire[i].coedge.edge { period } else { gap };
                        end[axis] + sign * gap
                    }
                    None => close_to(start[axis], end[axis], period),
                },
            };
            if to != start[axis] {
                wire[i].coedge.track.shift(axis, ((to - start[axis]) / period).round() * period);
            }
        }
    }
}

/// Chooses among the equal places a period apart. The holes go to where the outer border is. That one is put as
/// OpenCascade has it: with its middle in the first turn, unless seams were added, which start in the first turn.
/// Where the middle falls exactly on a whole turn, rounding decides there; here a rule does that is mostly right.
fn settle(surface: &Surface, reversed: bool, as_given: bool, wires: &mut [Vec<Step>]) {
    let span = |w: &[Step], axis: usize| {
        let all = w.iter().flat_map(|s| s.coedge.track.uv.iter().map(|uv| uv[axis]));
        all.fold([f64::INFINITY, f64::NEG_INFINITY], |r, x| [r[0].min(x), r[1].max(x)])
    };
    let middle = |w: &[Step], axis: usize| span(w, axis).iter().sum::<f64>() / 2.0;
    let size = |w: &[Step]| (0..2).map(|k| span(w, k)).map(|s| s[1] - s[0]).product::<f64>();
    let Some(outer) = (0..wires.len()).max_by(|&a, &b| size(&wires[a]).total_cmp(&size(&wires[b]))) else { return };
    for axis in 0..2 {
        let Some(period) = surface.periods()[axis] else { continue };
        let begin = surface.domain()[axis][0];
        if as_given {
            let w = &mut wires[outer];
            let mid = middle(w, axis) - begin;
            let mut by = into_period(mid, period) - mid;
            if (mid + by).abs() < period * 1e-9 {
                let begins_with_seam = w.first().is_some_and(|f| w[1..].iter().any(|s| s.coedge.edge == f.coedge.edge));
                let last_starts = w[w.len() - 1].coedge.track.first()[axis] + by - begin;
                if axis == 0 && reversed && begins_with_seam && last_starts < -period * 1e-9 {
                    by += period;
                }
            }
            w.iter_mut().for_each(|s| s.coedge.track.shift(axis, (by / period).round() * period));
        } else {
            let from = span(&wires[outer], axis)[0] - begin;
            let by = into_period(from, period) - from;
            wires[outer].iter_mut().for_each(|s| s.coedge.track.shift(axis, (by / period).round() * period));
        }
        let mid = middle(&wires[outer], axis);
        for (i, w) in wires.iter_mut().enumerate() {
            let own = middle(w, axis);
            let by = close_to(own, mid, period) - own;
            if i != outer && by != 0.0 {
                w.iter_mut().for_each(|s| s.coedge.track.shift(axis, (by / period).round() * period));
            }
        }
    }
}

/// How often a wire passes over the given u; touching it does not count.
fn passes(wire: &[Step], place: f64, period: f64) -> usize {
    let mut sides: Vec<f64> = Vec::new();
    for s in wire {
        let mut us: Vec<f64> = s.coedge.track.uv.iter().map(|uv| (uv[0] - place) / period).collect();
        if s.coedge.reversed {
            us.reverse();
        }
        sides.extend(us.into_iter().filter(|u| (u - u.round()).abs() > 1e-8).map(f64::floor));
    }
    (0..sides.len()).filter(|&i| sides[i] != sides[(i + 1) % sides.len()]).count()
}

fn finish(wire: Vec<Step>) -> Wire {
    let mut listing: Vec<usize> = (0..wire.len()).collect();
    listing.sort_by_key(|&i| wire[i].rank);
    let walked = listing.windows(2).all(|w| w[0] < w[1]);
    Wire { coedges: wire.into_iter().map(|s| s.coedge).collect(), listing: (!walked).then_some(listing) }
}

fn finish_view(wire: &[Step]) -> Wire {
    finish(wire.to_vec())
}

fn divide_in_wire(surface: &Surface, wire: &mut Wire, edge: EdgeId, old: &Edge, t: f64, parts: [EdgeId; 2], turns: [f64; 2]) {
    let mut steps: Vec<Step> = Vec::with_capacity(wire.coedges.len() + 1);
    let mut ranks: Vec<usize> = vec![0; wire.coedges.len()];
    for (place, i) in wire.listing.clone().unwrap_or_else(|| (0..wire.coedges.len()).collect()).into_iter().enumerate() {
        ranks[i] = place * 2;
    }
    for (c, rank) in std::mem::take(&mut wire.coedges).into_iter().zip(ranks) {
        if c.edge != edge {
            steps.push(Step { coedge: c, rank });
            continue;
        }
        let ranges = [[old.range[0], t], [t, old.range[1]]];
        let order = if c.reversed { [1, 0] } else { [0, 1] };
        for k in order {
            let mut track = c.track.cut(surface, old.curve.as_ref(), ranges[k]);
            track.t.iter_mut().for_each(|t| *t -= turns[k]);
            steps.push(Step { coedge: Coedge { edge: parts[k], reversed: c.reversed, track }, rank: rank + k });
        }
    }
    *wire = finish(steps);
}

/// The parameter rectangle of a surface that is closed all round, such as a ball or a ring.
fn whole_domain(surface: &Surface) -> Option<[[f64; 2]; 2]> {
    let [u, v] = surface.periods();
    let domain = surface.domain();
    let tips = surface.tips();
    (u.is_some() && (v.is_some() || tips.len() == 2)).then_some(domain)
}

/// The value that is nearest to a whole number of periods; the first of equals.
fn nearest_to_begin(values: impl Iterator<Item = f64>, period: f64) -> f64 {
    let mut best = (f64::INFINITY, 0.0);
    for u in values.map(|v| into_period(v, period)) {
        let away = u.min(period - u);
        if away < best.0 - 1e-9 {
            best = (away, u);
        }
    }
    best.1
}

/// The curve on the surface where u (axis 0) or v (axis 1) has the given value; its parameter is the other one.
pub fn iso_curve(surface: &Surface, axis: usize, at: f64) -> Curve {
    let line = |at: Vec3, dir: Vec3| Curve::Line { origin: at, dir };
    let turned = |f: &Frame| {
        let (s, c) = at.sin_cos();
        f.vector([c, s, 0.0])
    };
    if let (Some((frame, ring)), 1) = (surface.ring(at), axis) {
        return Curve::Circle { frame: Frame { o: ring.centre, ..*frame }, radius: ring.radius };
    }
    match surface {
        Surface::Plane { frame } if axis == 0 => line(frame.point([at, 0.0, 0.0]), frame.y),
        Surface::Plane { frame } => line(frame.point([0.0, at, 0.0]), frame.x),
        Surface::Cylinder { .. } | Surface::Cone { .. } => {
            let (origin, _, dir) = surface.d1([at, 0.0]);
            line(origin, dir)
        }
        Surface::Sphere { frame, radius } => {
            let x = turned(frame);
            Curve::Circle { frame: Frame { o: frame.o, x, y: frame.z, z: cross(x, frame.z) }, radius: *radius }
        }
        Surface::Torus { frame, major, minor } => {
            let x = turned(frame);
            Curve::Circle { frame: Frame { o: along(frame.o, x, *major), x, y: frame.z, z: cross(x, frame.z) }, radius: *minor }
        }
        Surface::Extrusion { curve, dir } if axis == 0 => line(curve.point(at), *dir),
        Surface::Extrusion { curve, dir } => curve.placed(&Placement { shift: mul(*dir, at), ..Placement::IDENTITY }).0,
        Surface::Revolution { curve, frame } if axis == 0 => curve.placed(&Placement::turned(frame.o, frame.z, at, [0.0; 3])).0,
        Surface::Revolution { curve, frame } => {
            let q = frame.local(curve.point(at));
            let x = frame.vector([q[0], q[1], 0.0]);
            let round = Frame::new(along(frame.o, frame.z, q[2]), frame.z, Some(x));
            Curve::Circle { frame: round, radius: q[0].hypot(q[1]) }
        }
        Surface::Spline(s) => {
            // Collapse the net along the fixed parameter: each new pole is a point of the curve its row makes.
            let (fixed, free) = if axis == 0 { (&s.u, &s.v) } else { (&s.v, &s.u) };
            let width = s.v.flat.len() - 1 - s.v.degree;
            let height = s.u.flat.len() - 1 - s.u.degree;
            let (count, across) = if axis == 0 { (width, height) } else { (height, width) };
            let pole = |i: usize, k: usize| if axis == 0 { s.poles[k * width + i] } else { s.poles[i * width + k] };
            let poles = (0..count).map(|i| fixed.blend(at, (0..across).map(|k| pole(i, k)))).collect();
            Curve::Spline(Arc::new(SplineCurve { knots: Knots::clone(free), poles }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI as HALF;

    fn circle(b: &mut Builder, z: f64, r: f64, from: f64) -> EdgeId {
        let frame = Frame { o: [0.0, 0.0, z], ..Frame::WORLD };
        let curve = Curve::Circle { frame, radius: r };
        let v = b.vertex(curve.point(from));
        b.edge_between(curve, [v, v]).unwrap()
    }

    #[test]
    fn a_tube_without_seam_gets_one_and_the_far_rim_is_divided() {
        let mut b = Builder::default();
        let (low, high) = (circle(&mut b, 0.0, 10.0, 0.0), circle(&mut b, 20.0, 10.0, 1.0));
        let s = Surface::Cylinder { frame: Frame::WORLD, radius: 10.0 };
        let f = b.face(s, false, &[Loop::Edges { walk: vec![(low, false)], turned: false }, Loop::Edges { walk: vec![(high, true)], turned: false }]);
        let wires = &b.shape.faces[f].wires;
        assert_eq!(wires.len(), 1);
        let c = &wires[0].coedges;
        assert_eq!(c.len(), 5);
        assert_eq!(c[1].edge, c[4].edge);
        assert!((wires[0].turn() - 20.0 * 2.0 * HALF).abs() < 1e-9);
    }

    #[test]
    fn a_dome_is_closed_over_its_pole() {
        let mut b = Builder::default();
        let rim = circle(&mut b, 0.0, 10.0, 0.0);
        let f = b.face(Surface::Sphere { frame: Frame::WORLD, radius: 10.0 }, false, &[Loop::Edges { walk: vec![(rim, false)], turned: false }]);
        let c = &b.shape.faces[f].wires[0].coedges;
        assert_eq!(c.len(), 4);
        assert!(b.shape.edges[c[2].edge].curve.is_none());
        assert!((b.shape.faces[f].wires[0].turn() - HALF * HALF).abs() < 1e-9);
    }

    #[test]
    fn a_whole_ring_is_bounded_by_two_seams() {
        let mut b = Builder::default();
        let f = b.face(Surface::Torus { frame: Frame::WORLD, major: 20.0, minor: 5.0 }, false, &[Loop::Point]);
        let c = &b.shape.faces[f].wires[0].coedges;
        assert_eq!(c.iter().map(|c| c.edge).collect::<Vec<_>>(), [c[0].edge, c[1].edge, c[0].edge, c[1].edge]);
        assert!((b.shape.faces[f].wires[0].turn() - 4.0 * HALF * HALF).abs() < 1e-9);
    }
}
