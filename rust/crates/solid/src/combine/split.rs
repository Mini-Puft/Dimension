//! Divides a face along the edges that were found to lie in it.
//!
//! In the parameters of the surface the border and the new edges make a net. Walked so that at every corner the next
//! edge to the left is taken, it falls into loops that each go round one piece of the face, or round a hole in one.

use rustc_hash::{FxHashMap, FxHashSet};

use super::arrange::{Arrangement, NodeId, Piece, PieceId};
use super::loops::{Half, Loops};
use crate::curve::Curve;
use crate::math::*;
use crate::surface::Surface;
use crate::topology::*;
use crate::track::Track;

/// All edges of the result so far, with the nodes as vertices: pieces keep their numbers.
/// A piece of a face.
#[derive(Debug, Clone)]
pub struct Sheet {
    pub of: FaceId,
    pub wires: Vec<Wire>,
    /// Whether its loops were walked anew, or are those of the face.
    pub divided: bool,
}

pub struct Net<'a, 'b> {
    pub plan: &'b mut Arrangement<'a>,
    pub made: Shape,
}

impl<'a, 'b> Net<'a, 'b> {
    pub fn new(plan: &'b mut Arrangement<'a>) -> Self {
        let made = Shape {
            vertices: plan.nodes.iter().map(|n| n.at).collect(),
            edges: plan.pieces.iter().map(|p| Edge { curve: p.curve.clone(), range: p.range, ends: p.ends }).collect(),
            ..Shape::default()
        };
        Net { plan, made }
    }

    fn ends(&self, h: &Half) -> [NodeId; 2] {
        let [a, b] = self.made.edges[h.piece].ends;
        if h.reversed { [b, a] } else { [a, b] }
    }

    /// The piece that stands for this one, and whether it runs the other way.
    fn standing(&self, p: PieceId) -> (PieceId, bool) {
        self.plan.twin.get(&p).copied().unwrap_or((p, false))
    }

    /// The border of a face in its pieces, wire by wire. Each half comes with its place in the order of counting.
    fn border(&self, f: FaceId) -> Vec<Vec<(Half, usize)>> {
        let shape = self.plan.shape;
        let face = &shape.faces[f];
        let mut wires = Vec::with_capacity(face.wires.len());
        for wire in &face.wires {
            let mut rank = vec![0; wire.coedges.len()];
            for (place, i) in wire.listing.clone().unwrap_or_else(|| (0..wire.coedges.len()).collect()).into_iter().enumerate() {
                rank[i] = place;
            }
            let mut halves = Vec::with_capacity(wire.coedges.len());
            for (c, rank) in wire.coedges.iter().zip(rank) {
                let parts = &self.plan.parts[c.edge];
                let curve = shape.edges[c.edge].curve.as_ref();
                let mut here = Vec::with_capacity(parts.len());
                for (k, &p) in parts.iter().enumerate() {
                    let old = &self.made.edges[p];
                    let track = if parts.len() == 1 { c.track.clone() } else { c.track.cut(&face.surface, curve, old.range) };
                    let (id, flipped) = self.standing(p);
                    let track = if id == p { track } else { self.follow(&face.surface, id, &track, flipped) };
                    // Pieces are counted in the direction of the curve.
                    here.push((Half { piece: id, reversed: c.reversed != flipped, track }, rank * 4096 + k));
                }
                if c.reversed {
                    here.reverse();
                }
                halves.extend(here);
            }
            wires.push(halves);
        }
        wires
    }

    /// The track of a piece on a surface, next to the track of its twin.
    fn follow(&self, surface: &Surface, id: PieceId, beside: &Track, flipped: bool) -> Track {
        let edge = &self.made.edges[id];
        let Some(curve) = &edge.curve else { return beside.clone() };
        let mut track = Track::trace(surface, curve, edge.range);
        let target = if flipped { beside.last() } else { beside.first() };
        let from = track.first();
        for (axis, period) in surface.periods().into_iter().enumerate() {
            if let Some(period) = period {
                let to = close_to(from[axis], target[axis], period);
                if to != from[axis] {
                    track.shift(axis, to - from[axis]);
                }
            }
        }
        track
    }

    /// The pieces a face falls into; `None` when nothing touches it.
    pub fn split(&mut self, f: FaceId) -> Result<Option<Vec<Sheet>>, &'static str> {
        let shape = self.plan.shape;
        let face = &shape.faces[f];
        let border = self.border(f);
        let mut inner = self.plan.inner[f].clone();
        inner.retain(|p| !border.iter().flatten().any(|h| h.0.piece == *p));
        let touched = border.iter().flatten().any(|(h, _)| self.plan.pieces[h.piece].of.is_none_or(|e| self.plan.parts[e].len() > 1 || self.plan.is_second(f) != self.is_from_second(e)));
        if self.prune(&mut inner, &border) {
            return Err("a new edge ends inside a face");
        }
        if inner.is_empty() {
            if !touched {
                return Ok(None);
            }
            let wires = border.into_iter().map(relisted).collect();
            return Ok(Some(vec![Sheet { of: f, wires, divided: false }]));
        }
        let (order, kept) = self.counting(border.clone(), &inner);
        let mut halves: Vec<Half> = border.into_iter().flatten().map(|h| h.0).collect();
        for p in inner {
            let edge = &self.made.edges[p];
            let Some(curve) = &edge.curve else { continue };
            let mut track = Track::trace(&face.surface, curve, edge.range);
            if !self.bring_in(f, curve, &mut track) {
                self.bring_beside(&face.surface, p, &halves, &mut track);
            }
            for reversed in [false, true] {
                halves.push(Half { piece: p, reversed, track: track.clone() });
            }
        }
        self.divide_poles(face, &mut halves);
        let slack: Vec<f64> = self.plan.pieces.iter().map(|p| p.slack).collect();
        let walker = Loops { made: &self.made, slack: &slack };
        let Some(loops) = walker.walk(&face.surface, &halves, &order) else {
            return Err("the new edges do not close on a face");
        };
        Ok(Some(walker.nest(&face.surface, loops, &kept).into_iter().map(|wires| Sheet { of: f, wires, divided: true }).collect()))
    }

    fn is_from_second(&self, e: EdgeId) -> bool {
        self.plan.faces_of(e).first().is_some_and(|&f| self.plan.is_second(f))
    }

    /// Leaves out edges that end in the open, where an edge merely touches a face: they divide nothing. Where two faces
    /// pass through each other that cannot be, and the answer is true.
    fn prune(&self, inner: &mut Vec<PieceId>, border: &[Vec<(Half, usize)>]) -> bool {
        let mut broken = false;
        loop {
            let mut count: FxHashMap<NodeId, usize> = FxHashMap::default();
            for n in inner.iter().flat_map(|&p| self.made.edges[p].ends).chain(border.iter().flatten().flat_map(|h| self.made.edges[h.0.piece].ends)) {
                *count.entry(n).or_default() += 1;
            }
            let before = inner.len();
            inner.retain(|&p| {
                let held = self.made.edges[p].ends.iter().all(|n| count[n] > 1);
                broken |= !held && self.plan.pieces[p].of.is_none() && !self.plan.shared.contains(&p);
                held
            });
            if inner.len() == before {
                return broken;
            }
        }
    }

    /// Moves a track by whole turns to where the border of the face goes round it. The answer is whether that could be
    /// told: next to a border that leaves its surface a little it cannot.
    fn bring_in(&self, f: FaceId, curve: &Curve, track: &mut Track) -> bool {
        let surface = &self.plan.shape.faces[f].surface;
        if surface.periods() == [None, None] {
            return true;
        }
        let range = [track.t[0], track.t[track.t.len() - 1]];
        let region = self.plan.shape.region_with(f, self.plan.cracks());
        for k in [0.5, 0.37, 0.71, 0.13, 0.9, 0.03, 0.98] {
            let uv = track.at(surface, Some(curve), range[0] + (range[1] - range[0]) * k);
            if let Some(turn) = region.turn_of(uv) {
                for (axis, by) in turn.into_iter().enumerate() {
                    if by != 0.0 {
                        track.shift(axis, by);
                    }
                }
                return true;
            }
        }
        false
    }

    /// Moves a track by whole turns to the corner of the net at which it begins or ends. A corner on a seam lies on both
    /// sides of it: then to where most of the track is within the reach of the border.
    fn bring_beside(&self, surface: &Surface, p: PieceId, halves: &[Half], track: &mut Track) {
        let [a, b] = self.made.edges[p].ends;
        let (first, last) = (track.first(), track.last());
        let periods = surface.periods();
        let mut ways: Vec<Vec2> = Vec::new();
        let mut reach = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
        for h in halves.iter().filter(|h| !h.track.straight) {
            for uv in &h.track.uv {
                reach = [0, 1].map(|k| [reach[k][0].min(uv[k]), reach[k][1].max(uv[k])]);
            }
            let n = self.ends(h)[0];
            for from in [(a, first), (b, last)].into_iter().filter(|end| end.0 == n).map(|end| end.1) {
                ways.push([0, 1].map(|k| periods[k].map_or(0.0, |period| close_to(from[k], h.start()[k], period) - from[k])));
            }
        }
        let beyond = |by: &Vec2| (0..2).map(|k| (first[k] + last[k]) / 2.0 + by[k]).zip(reach).map(|(x, [lo, hi])| (lo - x).max(x - hi).max(0.0)).sum::<f64>();
        let Some(by) = ways.into_iter().min_by(|x, y| beyond(x).total_cmp(&beyond(y))) else { return };
        for (axis, by) in by.into_iter().enumerate().filter(|(_, by)| *by != 0.0) {
            track.shift(axis, by);
        }
    }

    /// The point-like edge at a pole is divided where other edges run into the pole.
    fn divide_poles(&mut self, face: &Face, halves: &mut Vec<Half>) {
        let mut done = Vec::with_capacity(halves.len());
        for h in halves.iter() {
            if !h.track.straight {
                done.push(h.clone());
                continue;
            }
            let (from, to) = (h.track.first(), h.track.last());
            let Some(pole) = face.surface.pole(from) else {
                done.push(h.clone());
                continue;
            };
            let axis = pole.free;
            let node = self.made.edges[h.piece].ends[0];
            let mut at: Vec<f64> = Vec::new();
            for other in halves.iter().filter(|o| !o.track.straight) {
                for (n, uv) in self.ends(other).into_iter().zip([other.start(), other.end()]) {
                    let x = uv[axis];
                    if n == node && (uv[1 - axis] - from[1 - axis]).abs() < 1e-6 && x > from[axis] + 1e-7 && x < to[axis] - 1e-7 && at.iter().all(|y| (y - x).abs() > 1e-7) {
                        at.push(x);
                    }
                }
            }
            if at.is_empty() {
                done.push(h.clone());
                continue;
            }
            at.sort_by(f64::total_cmp);
            at.insert(0, from[axis]);
            at.push(to[axis]);
            let mut parts: Vec<Half> = Vec::new();
            for w in at.windows(2) {
                let place = |x: f64| {
                    let mut uv = from;
                    uv[axis] = x;
                    uv
                };
                let piece = Piece { curve: None, range: [0.0, 1.0], ends: [node; 2], of: self.plan.pieces[h.piece].of, slack: 0.0 };
                self.made.edges.push(Edge { curve: None, range: piece.range, ends: piece.ends });
                self.plan.pieces.push(piece);
                parts.push(Half { piece: self.made.edges.len() - 1, reversed: h.reversed, track: Track::along_pole(place(w[0]), place(w[1])) });
            }
            if h.reversed {
                parts.reverse();
            }
            done.extend(parts);
        }
        *halves = done;
    }

    /// The order of the corners of a face: its edges are gone through from the first as they are counted, new ones
    /// last, each followed by those that meet it; the corners come as these edges name them. Borders that no new edge
    /// meets are listed in that order too, and come with it as the second answer.
    fn counting(&self, border: Vec<Vec<(Half, usize)>>, inner: &[PieceId]) -> (FxHashMap<NodeId, usize>, FxHashMap<PieceId, usize>) {
        let mut edges: Vec<PieceId> = Vec::new();
        for mut wire in border {
            wire.sort_by_key(|h| h.1);
            edges.extend(wire.iter().map(|h| h.0.piece));
        }
        edges.extend(inner);
        let mut at: FxHashMap<NodeId, Vec<PieceId>> = FxHashMap::default();
        for &p in &edges {
            for n in self.made.edges[p].ends {
                at.entry(n).or_default().push(p);
            }
        }
        let mut order: FxHashMap<NodeId, usize> = FxHashMap::default();
        let mut kept: FxHashMap<PieceId, usize> = FxHashMap::default();
        let mut done: FxHashSet<PieceId> = FxHashSet::default();
        for &first in &edges {
            if !done.insert(first) {
                continue;
            }
            let mut queue = vec![first];
            let mut i = 0;
            while i < queue.len() {
                for n in self.made.edges[queue[i]].ends {
                    let next = order.len();
                    order.entry(n).or_insert(next);
                    queue.extend(at[&n].iter().filter(|p| done.insert(**p)));
                }
                i += 1;
            }
            let simple = |p: &PieceId| !inner.contains(p) && self.made.edges[*p].ends.iter().all(|n| at[n].len() == 2);
            if queue.iter().all(simple) {
                kept.extend(queue.into_iter().enumerate().map(|(place, p)| (p, place)));
            }
        }
        (order, kept)
    }

}

/// The wire of a face whose edges were only divided or exchanged for equal ones.
fn relisted(halves: Vec<(Half, usize)>) -> Wire {
    let mut listing: Vec<usize> = (0..halves.len()).collect();
    listing.sort_by_key(|&i| halves[i].1);
    let walked = listing.windows(2).all(|w| w[0] < w[1]);
    let coedges = halves.into_iter().map(|(h, _)| Coedge { edge: h.piece, reversed: h.reversed, track: h.track }).collect();
    Wire { coedges, listing: (!walked).then_some(listing) }
}

