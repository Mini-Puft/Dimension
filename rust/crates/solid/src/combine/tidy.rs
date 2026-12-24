//! Makes one of faces that continue each other on one surface, and of edges that continue each other on one curve.
//!
//! Neighbours are laid beside each other in the parameters of one of them. An edge between them whose two sides fall
//! on each other there divides nothing and goes; one whose sides lie a whole turn apart is where the surface closes on
//! itself, and stays as the seam.

use std::f64::consts::TAU;

use rustc_hash::{FxHashMap, FxHashSet};

use super::loops::{Half, Loops};
use super::meet::{Meet, Scope, meet};
use crate::curve::Curve;
use crate::math::*;
use crate::surface::Surface;
use crate::topology::*;
use crate::track::Track;

/// Surfaces and curves closer than this are one, in millimetres.
const SAME: f64 = 1e-5;

pub fn tidy(shape: &Shape) -> Shape {
    let mut made = shape.clone();
    for s in 0..made.shells.len() {
        join_faces(&mut made, s);
    }
    join_edges(&mut made);
    let items: Vec<(Item, usize)> = made.items.iter().map(|&i| (i, 0)).collect();
    Shape::gather(&made, &items, &[Placement::IDENTITY])
}

fn join_faces(made: &mut Shape, shell: ShellId) {
    let faces: Vec<FaceId> = made.shells[shell].faces.iter().map(|u| u.face).collect();
    let mut users: FxHashMap<EdgeId, Vec<FaceId>> = FxHashMap::default();
    for &f in &faces {
        for c in made.faces[f].wires.iter().flat_map(|w| w.listed()) {
            users.entry(c.edge).or_default().push(f);
        }
    }
    let mut gone: FxHashSet<FaceId> = FxHashSet::default();
    let mut seen: FxHashSet<FaceId> = FxHashSet::default();
    for &first in &faces {
        if !seen.insert(first) {
            continue;
        }
        let surface = made.faces[first].surface.clone();
        let mut group = vec![first];
        let mut halves = as_halves(&made.faces[first]);
        // Where the surface's own count begins comes last, so that a seam that must stay is left there.
        let (mut i, mut everywhere) = (0, false);
        while i < halves.len() || !everywhere {
            if i == halves.len() {
                (i, everywhere) = (0, true);
            }
            let here = halves[i].clone();
            i += 1;
            if !everywhere && at_begin(&surface, &here.track) {
                continue;
            }
            let Some([a, b]) = users.get(&here.piece).and_then(|u| <[FaceId; 2]>::try_from(u.as_slice()).ok()) else { continue };
            let Some(other) = [a, b].into_iter().find(|f| !group.contains(f)) else { continue };
            if seen.contains(&other) || !group.iter().any(|f| *f == a || *f == b) || !continues(made, first, other, here.piece) {
                continue;
            }
            if let Some(beside) = laid_beside(made, &surface, first, other, &here) {
                seen.insert(other);
                group.push(other);
                halves.extend(beside);
            }
        }
        if group.len() > 1
            && let Some(wires) = joined(made, &surface, halves)
        {
            made.faces[first].wires = wires;
            made.faces[first].range = Remembered::default();
            gone.extend(&group[1..]);
        }
    }
    made.shells[shell].faces.retain(|u| !gone.contains(&u.face));
}

/// Whether an edge runs where the first parameter of a round surface begins.
fn at_begin(surface: &Surface, track: &Track) -> bool {
    let Some(period) = surface.periods()[0] else { return false };
    track.uv.iter().all(|uv| (uv[0] - (uv[0] / period).round() * period).abs() < 1e-6)
}

fn as_halves(face: &Face) -> Vec<Half> {
    face.wires.iter().flat_map(|w| &w.coedges).map(|c| Half { piece: c.edge, reversed: c.reversed, track: c.track.clone() }).collect()
}

/// Whether two faces lie on one surface and look the same way at the edge between them.
fn continues(made: &Shape, a: FaceId, b: FaceId, edge: EdgeId) -> bool {
    let (f, g) = (&made.faces[a], &made.faces[b]);
    let Some(curve) = &made.edges[edge].curve else { return false };
    let [lo, hi] = made.edges[edge].range;
    let p = curve.point(lo + (hi - lo) * 0.47);
    let scope = Scope { middle: p, size: curve.length([lo, hi]).max(1.0), same: SAME };
    if std::mem::discriminant(&f.surface) != std::mem::discriminant(&g.surface) || !matches!(meet(&f.surface, &g.surface, scope), Meet::Same) {
        return false;
    }
    if let (Some(x), Some(y)) = (axis(&f.surface), axis(&g.surface))
        && norm(cross(x, y)) > 1e-7
    {
        return false;
    }
    let out = |f: &Face| mul(f.surface.foot(p, None).normal, if f.reversed { -1.0 } else { 1.0 });
    dot(out(f), out(g)) > 0.9
}

fn axis(s: &Surface) -> Option<Vec3> {
    match s {
        Surface::Cylinder { frame, .. } | Surface::Cone { frame, .. } | Surface::Sphere { frame, .. } | Surface::Torus { frame, .. } => Some(frame.z),
        _ => None,
    }
}

/// The border of `other` in the parameters of the surface of `first`, moved by whole turns to where `here` is.
fn laid_beside(made: &Shape, surface: &Surface, first: FaceId, other: FaceId, here: &Half) -> Option<Vec<Half>> {
    let face = &made.faces[other];
    let mirrored = face.reversed != made.faces[first].reversed;
    // Which way the first parameter runs against that of the other face.
    let turned = axis(surface).zip(axis(&face.surface)).is_some_and(|(x, y)| dot(x, y) < 0.0);
    let mut all: Vec<Half> = Vec::new();
    let mut shift: Option<Vec2> = None;
    let mut wires: Vec<Vec<Half>> = Vec::new();
    for wire in &face.wires {
        let mut list: Vec<&Coedge> = wire.coedges.iter().collect();
        if mirrored {
            list.reverse();
        }
        let start = list.iter().position(|c| made.edges[c.edge].curve.is_some())?;
        list.rotate_left(start);
        let mut laid: Vec<Half> = Vec::new();
        for c in list {
            let reversed = c.reversed != mirrored;
            let before = laid.last().map(Half::end);
            let track = match &made.edges[c.edge].curve {
                Some(curve) => {
                    let mut track = Track::trace(surface, curve, made.edges[c.edge].range);
                    if let Some(to) = before {
                        bring(surface, &mut track, reversed, to);
                    }
                    track
                }
                None => {
                    let sign = if turned { -1.0 } else { 1.0 };
                    let run = minus(c.track.last(), c.track.first()).map(|x| x * sign);
                    let from = before?;
                    let to = if reversed { minus(from, run) } else { [from[0] + run[0], from[1] + run[1]] };
                    if reversed { Track::along_pole(to, from) } else { Track::along_pole(from, to) }
                }
            };
            laid.push(Half { piece: c.edge, reversed, track });
        }
        wires.push(laid);
    }
    for wire in &mut wires {
        if let Some(same) = wire.iter().find(|h| h.piece == here.piece && h.reversed != here.reversed) {
            shift = Some(turns(surface, same.track.first(), here.track.first()));
        }
    }
    let shift = shift?;
    for mut wire in wires {
        // Holes go along with the wire that has the edge; where they belong a turn further, the walk finds them out.
        for h in &mut wire {
            (0..2).filter(|&k| shift[k] != 0.0).for_each(|k| h.track.shift(k, shift[k]));
        }
        all.extend(wire);
    }
    all.iter().any(|h| falls_on(h, here)).then_some(all)
}

fn minus(a: Vec2, b: Vec2) -> Vec2 {
    [a[0] - b[0], a[1] - b[1]]
}

/// Whole turns that bring `from` next to `to`.
fn turns(surface: &Surface, from: Vec2, to: Vec2) -> Vec2 {
    let periods = surface.periods();
    std::array::from_fn(|k| periods[k].map_or(0.0, |p| ((to[k] - from[k]) / p).round() * p))
}

fn bring(surface: &Surface, track: &mut Track, reversed: bool, to: Vec2) {
    let by = turns(surface, track.start(reversed), to);
    (0..2).filter(|&k| by[k] != 0.0).for_each(|k| track.shift(k, by[k]));
}

/// Whether two halves are the two sides of one edge at one place in the parameters.
fn falls_on(a: &Half, b: &Half) -> bool {
    let near = |p: Vec2, q: Vec2| (0..2).all(|k| (p[k] - q[k]).abs() < 1e-4);
    let middle = |t: &Track| t.uv[t.uv.len() / 2];
    a.piece == b.piece && a.reversed != b.reversed && !a.track.straight && near(a.track.first(), b.track.first()) && near(a.track.last(), b.track.last()) && (a.track.uv.len() != b.track.uv.len() || near(middle(&a.track), middle(&b.track)))
}

/// The wires of one face within the borders of several. `None` when they do not make exactly one.
fn joined(made: &mut Shape, surface: &Surface, halves: Vec<Half>) -> Option<Vec<Wire>> {
    let left: Vec<Half> = halves.iter().filter(|h| !halves.iter().any(|o| falls_on(h, o))).cloned().collect();
    let slack = vec![0.0; made.edges.len()];
    let mut loops = Loops { made, slack: &slack }.walk(surface, &left, &FxHashMap::default())?;
    for walked in &mut loops {
        join_poles(made, walked);
    }
    let slack = vec![0.0; made.edges.len()];
    let mut faces = Loops { made, slack: &slack }.nest(surface, loops, &FxHashMap::default());
    (faces.len() == 1).then(|| faces.remove(0))
}

/// Point-like edges that follow each other at a pole become one.
fn join_poles(made: &mut Shape, walked: &mut Vec<Half>) {
    if let Some(start) = walked.iter().position(|h| !h.track.straight) {
        walked.rotate_left(start);
    }
    let mut i = 0;
    while i + 1 < walked.len() {
        let (a, b) = (&walked[i], &walked[i + 1]);
        if a.track.straight && b.track.straight {
            let (from, to) = (a.start(), b.end());
            let edge = made.edges[a.piece].clone();
            let reversed = a.reversed;
            made.edges.push(edge);
            let track = if reversed { Track::along_pole(to, from) } else { Track::along_pole(from, to) };
            walked[i] = Half { piece: made.edges.len() - 1, reversed, track };
            walked.remove(i + 1);
        } else {
            i += 1;
        }
    }
}

/// Joins edges at corners where nothing else ends.
fn join_edges(made: &mut Shape) {
    let used: Vec<FaceId> = {
        let mut seen = FxHashSet::default();
        made.face_uses().map(|u| u.0).filter(|f| seen.insert(*f)).collect()
    };
    let mut at: FxHashMap<VertexId, Vec<EdgeId>> = FxHashMap::default();
    let mut faces_of: FxHashMap<EdgeId, Vec<FaceId>> = FxHashMap::default();
    let mut corners: Vec<VertexId> = Vec::new();
    let mut known: FxHashSet<EdgeId> = FxHashSet::default();
    for &f in &used {
        for c in made.faces[f].wires.iter().flat_map(|w| w.listed()) {
            let faces = faces_of.entry(c.edge).or_default();
            if !faces.contains(&f) {
                faces.push(f);
            }
            if known.insert(c.edge) {
                for v in made.edges[c.edge].ends {
                    let list = at.entry(v).or_default();
                    if list.is_empty() {
                        corners.push(v);
                    }
                    list.push(c.edge);
                }
            }
        }
    }
    for v in corners {
        let Ok([a, b]) = <[EdgeId; 2]>::try_from(at[&v].as_slice()) else { continue };
        if a == b {
            continue;
        }
        let Some(one) = continued(&made.edges[a], &made.edges[b], v) else { continue };
        let faces = faces_of[&a].clone();
        let new: Option<Vec<(FaceId, Vec<Wire>)>> = faces.iter().map(|&f| Some((f, replaced(&made.faces[f], a, b, &one)?))).collect();
        let Some(new) = new else { continue };
        for (f, wires) in new {
            made.faces[f].wires = wires;
            made.faces[f].range = Remembered::default();
        }
        // The joined edge takes the place of the first.
        let far = if made.edges[b].ends[0] == v { made.edges[b].ends[1] } else { made.edges[b].ends[0] };
        made.edges[a] = one;
        if let Some(list) = at.get_mut(&far) {
            list.iter_mut().filter(|e| **e == b).for_each(|e| *e = a);
        }
        at.insert(v, Vec::new());
    }
}

/// The edge that `a` and `b` make together, running as `a` does; `None` when they do not continue each other at `v`.
fn continued(a: &Edge, b: &Edge, v: VertexId) -> Option<Edge> {
    let (c, d) = (a.curve.as_ref()?, b.curve.as_ref()?);
    if a.ends[0] == a.ends[1] || b.ends[0] == b.ends[1] {
        return None;
    }
    let onward = a.ends[1] == v;
    let from_start = b.ends[0] == v;
    let far = b.ends[usize::from(from_start)];
    let sweep = b.range[1] - b.range[0];
    let [lo, hi] = a.range;
    let sweep = match (c, d) {
        (Curve::Line { dir, .. }, Curve::Line { dir: other, .. }) => sweep * norm(*other) / norm(*dir),
        (Curve::Circle { .. }, Curve::Circle { .. }) => sweep,
        (Curve::Ellipse { .. }, Curve::Ellipse { .. }) => {
            let t = |k: f64| c.nearest_within(d.point(b.range[0] + sweep * k), [0.0, TAU]);
            // The two may count their angles from other ends of the long axis, but steps are equal.
            let step = (t(0.55) - t(0.45)).rem_euclid(TAU);
            let step = step.min(TAU - step);
            if (step - sweep * 0.1).abs() > 1e-6 {
                return None;
            }
            sweep
        }
        _ if c == d => sweep,
        _ => return None,
    };
    let range = if onward { [lo, hi + sweep] } else { [lo - sweep, hi] };
    // The second edge must lie on the curve of the first, where the sweep says.
    let fits = [0.13, 0.5, 0.77, 1.0].iter().all(|&k| {
        let own = if onward { hi + sweep * k } else { lo - sweep * k };
        let other = if from_start { b.range[0] + (b.range[1] - b.range[0]) * k } else { b.range[1] - (b.range[1] - b.range[0]) * k };
        dist(c.point(own), d.point(other)) < SAME
    });
    if !fits {
        return None;
    }
    let near = if onward { a.ends[0] } else { a.ends[1] };
    let closed = near == far;
    let range = if closed && matches!(c, Curve::Circle { .. } | Curve::Ellipse { .. }) { [range[0], range[0] + TAU] } else { range };
    Some(Edge { curve: a.curve.clone(), range, ends: if onward { [near, far] } else { [far, near] } })
}

/// The wires of a face with `one` in place of `a` and `b`; `None` when they do not follow each other everywhere.
fn replaced(face: &Face, a: EdgeId, b: EdgeId, one: &Edge) -> Option<Vec<Wire>> {
    let mut wires = face.wires.clone();
    for wire in &mut wires {
        while let Some(i) = wire.coedges.iter().position(|c| c.edge == b) {
            let n = wire.coedges.len();
            let (before, after) = ((i + n - 1) % n, (i + 1) % n);
            let forward = |c: &Coedge| (c.edge == a).then_some(c.reversed);
            // With `a` before it the joined edge starts where `a` does, otherwise where `b` does.
            let runs = |first: usize, second: usize| minus(wire.coedges[first].end(), wire.coedges[second].start()).iter().all(|d| d.abs() < 1e-3);
            let place = if forward(&wire.coedges[before]).is_some() && runs(before, i) && meets(one, &wire.coedges[before], true) {
                before
            } else if forward(&wire.coedges[after]).is_some() && runs(i, after) && meets(one, &wire.coedges[after], false) {
                after
            } else {
                return None;
            };
            let reversed = wire.coedges[place].reversed;
            let start = if place == before { wire.coedges[place].start() } else { wire.coedges[i].start() };
            let mut track = Track::trace(&face.surface, one.curve.as_ref()?, one.range);
            bring(&face.surface, &mut track, reversed, start);
            // Marked for now, so that the search for `b` ends.
            wire.coedges[place] = Coedge { edge: EdgeId::MAX, reversed, track };
            wire.coedges.remove(i);
            if let Some(listing) = &mut wire.listing {
                listing.retain(|&k| k != i);
                listing.iter_mut().filter(|k| **k > i).for_each(|k| *k -= 1);
            }
        }
        if wire.coedges.iter().any(|c| c.edge == a) {
            return None;
        }
        wire.coedges.iter_mut().filter(|c| c.edge == EdgeId::MAX).for_each(|c| c.edge = a);
    }
    Some(wires)
}

/// Whether the joined edge goes on past the end of the coedge of its first part (`ahead`), or before its start.
fn meets(one: &Edge, first: &Coedge, ahead: bool) -> bool {
    let old = [first.track.t[0], first.track.t[first.track.t.len() - 1]];
    let grows_at_end = one.range[1] - old[1] > old[0] - one.range[0];
    grows_at_end == (ahead != first.reversed)
}
