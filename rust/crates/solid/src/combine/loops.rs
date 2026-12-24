//! Walks loops of edges round the pieces of a face and tells borders from holes.

use std::f64::consts::{PI, TAU};

use rustc_hash::FxHashMap;

use crate::math::*;
use crate::region::Side;
use crate::surface::Surface;
use crate::topology::*;
use crate::track::Track;

/// A piece walked in one direction along a face.
#[derive(Debug, Clone)]
pub struct Half {
    pub piece: EdgeId,
    pub reversed: bool,
    pub track: Track,
}

impl Half {
    pub fn start(&self) -> Vec2 {
        self.track.start(self.reversed)
    }

    pub fn end(&self) -> Vec2 {
        self.track.end(self.reversed)
    }
}

/// Ways that leave a corner within this angle, in radians, are told apart further on.
const BUNDLE: f64 = 1e-3;

/// A corner of the net: a node, and which of its places in the parameters is meant.
type Corner = (VertexId, usize);

pub struct Loops<'a> {
    /// Only its vertices and edges are asked.
    pub made: &'a Shape,
    /// How far each edge may lie off its faces.
    pub slack: &'a [f64],
}

impl Loops<'_> {
    fn ends(&self, h: &Half) -> [VertexId; 2] {
        let [a, b] = self.made.edges[h.piece].ends;
        if h.reversed { [b, a] } else { [a, b] }
    }

    /// Goes round all loops of the net, the face on the left. Each begins at the first corner in the order of
    /// counting from which a way was not taken yet.
    pub fn walk(&self, surface: &Surface, halves: &[Half], order: &FxHashMap<VertexId, usize>) -> Option<Vec<Vec<Half>>> {
        let periods = surface.periods();
        // The places of each node in the parameters. Several belong to a node on a seam or at a pole.
        let mut places: FxHashMap<VertexId, Vec<Vec2>> = FxHashMap::default();
        let mut corner = |n: VertexId, uv: Vec2| -> Corner {
            let known = places.entry(n).or_default();
            let pole = surface.pole(uv).map(|p| p.free);
            let same = |q: &Vec2| (0..2).all(|k| if pole == Some(k) { (q[k] - uv[k]).abs() < 1e-6 } else { periods[k].is_none_or(|p| (q[k] - uv[k]).abs() < p / 4.0) });
            let i = known.iter().position(same).unwrap_or_else(|| {
                known.push(uv);
                known.len() - 1
            });
            (n, i)
        };
        let corners: Vec<[Corner; 2]> = halves
            .iter()
            .map(|h| {
                let [a, b] = self.ends(h);
                [corner(a, h.start()), corner(b, h.end())]
            })
            .collect();
        let mut leaving: FxHashMap<Corner, Vec<usize>> = FxHashMap::default();
        for (i, c) in corners.iter().enumerate() {
            leaving.entry(c[0]).or_default().push(i);
        }
        // Where more than one way leads on, all ways of the corner are put in one order. Were each arrival to look for its
        // next way by itself, two could choose the same one where edges run closely side by side.
        let mut follows: FxHashMap<usize, usize> = FxHashMap::default();
        for (c, ways) in leaving.iter().filter(|(_, ways)| ways.len() > 1) {
            let arrivals: Vec<usize> = (0..halves.len()).filter(|&i| corners[i][1] == *c).collect();
            self.around(surface, halves, ways, &arrivals, &mut follows);
        }
        let mut starts: Vec<usize> = (0..halves.len()).collect();
        starts.sort_by_key(|&i| (order.get(&corners[i][0].0).copied().unwrap_or(usize::MAX), i));
        let mut done = vec![false; halves.len()];
        let mut loops = Vec::new();
        for first in starts {
            if done[first] {
                continue;
            }
            let mut walked = Vec::new();
            let mut at = first;
            loop {
                if done[at] {
                    // Not back at the start: the net has a gap.
                    return None;
                }
                done[at] = true;
                walked.push(halves[at].clone());
                let next = leaving.get(&corners[at][1])?;
                at = if next.len() == 1 { next[0] } else { *follows.get(&at)? };
                if at == first {
                    break;
                }
            }
            loops.push(walked);
        }
        Some(loops)
    }

    /// Finds for each half that arrives at a corner the way on that is farthest to the left. The ways and the ways back
    /// along the arrivals are sorted round the corner; the next way on, clockwise, is the one.
    fn around(&self, surface: &Surface, halves: &[Half], ways: &[usize], arrivals: &[usize], follows: &mut FxHashMap<usize, usize>) {
        struct Ray {
            half: Half,
            /// The way that leaves here, or the half that arrives, or both: an edge inside the face is walked both ways.
            out: Option<usize>,
            back_of: Option<usize>,
            angle: f64,
        }
        let mut rays: Vec<Ray> = ways.iter().map(|&i| Ray { half: halves[i].clone(), out: Some(i), back_of: None, angle: self.heading(surface, &halves[i], None, None) }).collect();
        for &i in arrivals {
            let back = Half { reversed: !halves[i].reversed, ..halves[i].clone() };
            let same = rays.iter_mut().find(|r| r.back_of.is_none() && r.half.piece == back.piece && r.half.reversed == back.reversed && r.half.start() == back.start());
            match same {
                Some(ray) => ray.back_of = Some(i),
                None => {
                    let angle = self.heading(surface, &back, None, None);
                    rays.push(Ray { half: back, out: None, back_of: Some(i), angle });
                }
            }
        }
        rays.sort_by(|a, b| a.angle.total_cmp(&b.angle));
        // The order begins after the widest gap, so that no bundle of edges is parted by the end of the count.
        let gap = |i: usize| (rays[i].angle - rays[(i + rays.len() - 1) % rays.len()].angle).rem_euclid(TAU);
        let first = (0..rays.len()).max_by(|&a, &b| gap(a).total_cmp(&gap(b))).unwrap_or(0);
        rays.rotate_left(first);
        let mut from = 0;
        while from < rays.len() {
            let mut to = from + 1;
            while to < rays.len() && (rays[to].angle - rays[to - 1].angle).rem_euclid(TAU) < BUNDLE {
                to += 1;
            }
            if to - from > 1 {
                // Edges that leave in one direction part further on.
                let bundle = &mut rays[from..to];
                let least = bundle.iter().map(|r| self.length(r.half.piece)).filter(|l| *l > 0.0).fold(f64::INFINITY, f64::min);
                let start = bundle[0].angle;
                let corner = self.made.vertices[self.ends(&bundle[0].half)[0]];
                let mut order = |reach: f64, eye: Option<Vec3>| {
                    let turned = |r: &Ray| (self.heading(surface, &r.half, Some(reach), eye) - start + PI).rem_euclid(TAU);
                    bundle.iter_mut().for_each(|r| r.angle = turned(r));
                    bundle.sort_by(|a, b| a.angle.total_cmp(&b.angle));
                    bundle.windows(2).all(|w| w[1].angle - w[0].angle > 1e-9)
                };
                // Side by side all along, from a corner that is a little off them: as they are seen from the corner.
                if !order(least * 0.1, None) {
                    order(least * 0.5, Some(corner));
                }
            }
            from = to;
        }
        // New edges lie in the face, between its border going out and its border coming in. One that seems to lie outside
        // runs so close to a border that the looseness of both hides on which side.
        let borders = |r: &Ray| (r.out.is_none() || r.back_of.is_none(), r.out.is_some());
        let ends: Vec<usize> = (0..rays.len()).filter(|&i| borders(&rays[i]).0).collect();
        if let [a, b] = ends[..]
            && borders(&rays[a]).1 != borders(&rays[b]).1
        {
            let going = if borders(&rays[a]).1 { a } else { b };
            rays.rotate_left(going);
            let coming = (a + b + 2 * rays.len() - 2 * going) % rays.len();
            let turn = |r: &Ray| (r.angle - rays[0].angle).rem_euclid(TAU);
            let wedge = turn(&rays[coming]);
            // Those beyond the border coming in go to the side they are nearer to.
            let split = (coming + 1..rays.len()).find(|&i| turn(&rays[i]) > (wedge + TAU) / 2.0).unwrap_or(rays.len());
            let tail = rays.split_off(split);
            let ghost = rays.remove(coming);
            rays.push(ghost);
            rays.splice(1..1, tail);
        }
        for (i, ray) in rays.iter().enumerate() {
            let next = (1..=rays.len()).find_map(|k| rays[(i + rays.len() - k) % rays.len()].out);
            if let (Some(arrival), Some(next)) = (ray.back_of, next) {
                follows.insert(arrival, next);
            }
        }
    }

    fn length(&self, p: EdgeId) -> f64 {
        let e = &self.made.edges[p];
        e.curve.as_ref().map_or(0.0, |c| c.length(e.range))
    }

    /// The angle at which a half leaves its start, seen against the normal of the surface: that of its slope, or of the
    /// point at some distance, seen from its beginning or from `eye`.
    fn heading(&self, surface: &Surface, h: &Half, reach: Option<f64>, eye: Option<Vec3>) -> f64 {
        let uv = h.start();
        let edge = &self.made.edges[h.piece];
        if let Some(pole) = surface.pole(uv) {
            // On the spot at a pole only the parameters tell directions.
            let other = h.end();
            let d = if h.track.straight {
                let mut d = [0.0; 2];
                d[pole.free] = (other[pole.free] - uv[pole.free]).signum();
                d
            } else {
                let n = h.track.uv.len();
                let inside = if h.reversed { h.track.uv[n - 2] } else { h.track.uv[1] };
                let mut d = [0.0; 2];
                d[1 - pole.free] = (inside[1 - pole.free] - uv[1 - pole.free]).signum();
                d
            };
            return d[1].atan2(d[0]);
        }
        let Some(curve) = &edge.curve else { return 0.0 };
        let (begin, end) = if h.reversed { (edge.range[1], edge.range[0]) } else { (edge.range[0], edge.range[1]) };
        let d = match reach {
            None => mul(curve.d1(begin).1, (end - begin).signum()),
            Some(reach) => {
                let from = curve.point(begin);
                let (mut a, mut b) = (0.0, 0.5);
                for _ in 0..40 {
                    let m = (a + b) / 2.0;
                    if dist(curve.point(begin + (end - begin) * m), from) < reach { a = m } else { b = m }
                }
                sub(curve.point(begin + (end - begin) * a), eye.unwrap_or(from))
            }
        };
        let (_, du, dv) = surface.d1(uv);
        let n = cross(du, dv);
        let Some(x) = unit(du) else { return 0.0 };
        let Some(y) = unit(cross(n, x)) else { return 0.0 };
        dot(d, y).atan2(dot(d, x))
    }

    /// Area of a loop in the parameters, close enough to know a hole from a border even where it is as thin as a hair.
    fn turn(&self, surface: &Surface, walked: &[Half]) -> f64 {
        let mut sum = 0.0;
        // Counted from a corner of the loop, so that no large numbers are taken from each other.
        let o = walked[0].start();
        for h in walked {
            let points = self.outline(surface, h);
            let part: f64 = points.windows(2).map(|w| (w[0][0] - o[0]) * (w[1][1] - o[1]) - (w[0][1] - o[1]) * (w[1][0] - o[0])).sum();
            sum += if h.reversed { -part / 2.0 } else { part / 2.0 };
        }
        sum
    }

    /// Points along a half in the parameters of the face, close enough for its shape.
    fn outline(&self, surface: &Surface, h: &Half) -> Vec<Vec2> {
        let curve = self.made.edges[h.piece].curve.as_ref();
        let mut points: Vec<Vec2> = vec![h.track.uv[0]];
        for i in 0..h.track.bulge.len() {
            if h.track.bulge[i] > 0.0 {
                points.extend((1..8).map(|k| h.track.at(surface, curve, h.track.t[i] + (h.track.t[i + 1] - h.track.t[i]) * f64::from(k) / 8.0)));
            }
            points.push(h.track.uv[i + 1]);
        }
        points
    }

    /// The box round a loop in the parameters.
    fn spread(&self, surface: &Surface, walked: &[Half]) -> [[f64; 2]; 2] {
        let mut spread = [[f64::MAX, f64::MIN]; 2];
        let mut take = |k: usize, x: f64| spread[k] = [spread[k][0].min(x), spread[k][1].max(x)];
        for h in walked {
            let edge = &self.made.edges[h.piece];
            if let (Surface::Plane { frame }, Some(curve)) = (surface, &edge.curve) {
                for (k, dir) in [frame.x, frame.y].into_iter().enumerate() {
                    curve.reach(dir, edge.range).iter().for_each(|x| take(k, *x));
                }
            } else {
                self.outline(surface, h).iter().for_each(|p| (0..2).for_each(|k| take(k, p[k])));
            }
        }
        spread
    }

    /// Holes in the order of a curve that winds through the whole face: the box round all of them in the parameters
    /// is divided into 1024 steps each way, and the digits of the steps of a hole's middle, taken in turns, make its
    /// place.
    fn along_curve<'l>(&self, surface: &Surface, holes: &'l [(f64, Vec<Half>)]) -> Vec<&'l Vec<Half>> {
        let boxes: Vec<[[f64; 2]; 2]> = holes.iter().map(|(_, h)| self.spread(surface, h)).collect();
        let all = [0, 1].map(|k| boxes.iter().fold([f64::MAX, f64::MIN], |all: [f64; 2], b| [all[0].min(b[k][0]), all[1].max(b[k][1])]));
        let place = |b: &[[f64; 2]; 2]| {
            (0..2).fold(0u32, |sum, k| {
                let size = (all[k][1] - all[k][0]).max(1e-12);
                let step = (((b[k][0] + b[k][1]) / 2.0 - all[k][0]) / size * 1024.0 + 1e-7).clamp(0.0, 1023.0) as u32;
                (0..10).fold(sum, |sum, bit| sum | (step >> bit & 1) << (2 * bit + k))
            })
        };
        let mut order: Vec<usize> = (0..holes.len()).collect();
        order.sort_by_key(|&i| place(&boxes[i]));
        order.into_iter().map(|i| &holes[i].1).collect()
    }

    /// Makes the wires of faces of the loops: each border with the holes that lie in it.
    pub fn nest(&self, surface: &Surface, loops: Vec<Vec<Half>>, kept: &FxHashMap<EdgeId, usize>) -> Vec<Vec<Wire>> {
        let sized: Vec<(f64, Vec<Half>)> = loops
            .into_iter()
            .map(|l| (self.turn(surface, &l), l))
            .collect();
        let (borders, holes): (Vec<_>, Vec<_>) = sized.into_iter().partition(|l| l.0 > 0.0);
        let mut faces: Vec<Vec<Wire>> = borders.iter().map(|b| vec![wire(&b.1, kept)]).collect();
        for hole in self.along_curve(surface, &holes) {
            let mut best: Option<(f64, usize)> = None;
            for (i, (size, border)) in borders.iter().enumerate() {
                // The other side of the same edges is the island in the hole.
                if border.iter().any(|b| hole.iter().any(|h| h.piece == b.piece)) && border.len() == hole.len() {
                    continue;
                }
                let trial = Face { surface: surface.clone(), reversed: false, wires: vec![wire(border, kept)], range: Remembered::default() };
                let region = self.made.region_of(&trial, self.slack);
                let inside = hole.iter().flat_map(|h| [0.5, 0.21, 0.83].map(|k| (h, k))).find_map(|(h, k)| {
                    let (a, b) = (h.track.t[0], h.track.t[h.track.t.len() - 1]);
                    match region.side(h.track.at(surface, self.made.edges[h.piece].curve.as_ref(), a + (b - a) * k)) {
                        Side::Border => None,
                        side => Some(side == Side::In),
                    }
                });
                if inside == Some(true) && best.is_none_or(|b| *size < b.0) {
                    best = Some((*size, i));
                }
            }
            if let Some((_, i)) = best {
                faces[i].push(wire(hole, kept));
            }
        }
        faces
    }
}

/// A wire of the halves of a loop. It is counted against the walk, or as `kept` says.
fn wire(halves: &[Half], kept: &FxHashMap<EdgeId, usize>) -> Wire {
    let mut listing: Vec<usize> = (0..halves.len()).rev().collect();
    if halves.iter().all(|h| kept.contains_key(&h.piece)) {
        listing.sort_by_key(|&i| kept[&halves[i].piece]);
    }
    Wire { coedges: halves.iter().map(|h| Coedge { edge: h.piece, reversed: h.reversed, track: h.track.clone() }).collect(), listing: Some(listing) }
}
