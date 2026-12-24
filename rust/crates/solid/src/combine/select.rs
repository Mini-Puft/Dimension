//! Chooses the pieces of faces that bound the result and joins them to closed shells and solids.

use rustc_hash::{FxHashMap, FxHashSet};

use super::arrange::{Arrangement, PieceId};
use super::split::{Net, Sheet};
use crate::inside::Place;
use crate::math::*;
use crate::parallel::in_parallel;
use crate::region::Side;
use crate::surface::Surface;
use crate::topology::*;

/// Faces of a group that are asked where they lie: so many answers are wanted, and so many tries made for them.
const WITNESSES: usize = 6;
const TRIES: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Cut,
    Common,
    Fuse,
}

/// Where a piece of a face of one solid lies in regard of the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stand {
    In,
    Out,
    /// On its skin, looking the same way or against it.
    Level { same: bool },
}

/// A face of the result: its number in the net, and whether it is turned over.
#[derive(Debug, Clone, Copy)]
pub struct Chosen {
    pub sheet: usize,
    pub flipped: bool,
}

pub struct Selection {
    pub net: Shape,
    pub shells: Vec<Vec<Chosen>>,
    /// Shells of each solid, the outer one first.
    pub solids: Vec<Vec<usize>>,
    /// The first solid is left as it was.
    pub untouched: bool,
}

pub fn select(shape: &Shape, second: [usize; 2], sides: [&Shape; 2], operation: Operation) -> Result<Selection, &'static str> {
    let mut plan = Arrangement::new(shape, second);
    plan.run();
    let level = plan.level.clone();
    let mut net = Net::new(&mut plan);
    let mut sheets: Vec<Sheet> = Vec::new();
    let mut of_face: Vec<Vec<usize>> = Vec::with_capacity(shape.faces.len());
    for f in 0..shape.faces.len() {
        let parts = match net.split(f)? {
            Some(parts) => parts,
            None => vec![whole(net.plan, f)],
        };
        if parts.is_empty() {
            return Err("a face fell into nothing");
        }
        of_face.push((sheets.len()..sheets.len() + parts.len()).collect());
        sheets.extend(parts);
    }
    let mut made = net.made;
    made.faces = sheets.iter().map(|s| Face { surface: shape.faces[s.of].surface.clone(), reversed: shape.faces[s.of].reversed, wires: s.wires.clone(), range: Remembered::default() }).collect();
    let divided: Vec<FaceId> = (0..shape.faces.len()).filter(|&f| sheets[of_face[f][0]].divided).collect();
    if !in_parallel(&divided, 2, |f| pieces_fill(shape, f, &made, &of_face[f])).iter().all(|p| p.1) {
        return Err("the pieces of a face are not the whole face");
    }
    let mut stands: Vec<Option<Stand>> = vec![None; sheets.len()];
    for &(a, b) in &level {
        for &s in &of_face[a] {
            let Some(uv) = made.inner_place(s) else { continue };
            let p = made.faces[s].surface.point(uv);
            for &t in &of_face[b] {
                let other = &made.faces[t];
                let at = other.surface.invert(p, None);
                if made.region(t).side(at) == Side::In {
                    let look = |f: &Face, uv: Vec2| mul(f.surface.normal(uv), if f.reversed { -1.0 } else { 1.0 });
                    let same = dot(look(&made.faces[s], uv), look(other, at)) > 0.0;
                    stands[s] = Some(Stand::Level { same });
                    stands[t] = Some(Stand::Level { same });
                }
            }
        }
    }
    // Pieces of edges on the skin of the other solid; elsewhere neighbours stand alike.
    let mut contact: FxHashSet<PieceId> = plan.inner.iter().flatten().copied().collect();
    contact.extend(plan.twin.iter().flat_map(|(a, b)| [*a, b.0]));
    let mut users: FxHashMap<PieceId, Vec<usize>> = FxHashMap::default();
    for (s, face) in made.faces.iter().enumerate() {
        for c in face.wires.iter().flat_map(|w| &w.coedges) {
            users.entry(c.edge).or_default().push(s);
        }
    }
    let mut asked = [None, None];
    for first in 0..sheets.len() {
        if stands[first].is_some() {
            continue;
        }
        let side = usize::from(sheets[first].of >= second[0]);
        let mut group = vec![first];
        let mut known: FxHashSet<usize> = [first].into_iter().collect();
        let mut i = 0;
        while i < group.len() {
            for c in made.faces[group[i]].wires.iter().flat_map(|w| &w.coedges).filter(|c| !contact.contains(&c.edge)) {
                for &other in &users[&c.edge] {
                    if stands[other].is_none() && usize::from(sheets[other].of >= second[0]) == side && known.insert(other) {
                        group.push(other);
                    }
                }
            }
            i += 1;
        }
        let ask = asked[side].get_or_insert_with(|| sides[1 - side].classifier());
        // One face tells for all of the group. That more are asked, those beside the cut first, finds a line of the cut that
        // is missing: then the group reaches from inside to outside, and the result would be wrong altogether.
        let stands_at = |s: usize, from: usize| match ask.place(made.faces[s].surface.point(made.inner_place_from(s, from)?), 1e-6) {
            Place::Inside => Some(Stand::In),
            Place::Outside => Some(Stand::Out),
            _ => None,
        };
        let (near, far): (Vec<usize>, Vec<usize>) = group.iter().partition(|&&s| sheets[s].divided);
        let answers: Vec<(usize, Stand)> = near.into_iter().chain(far).take(TRIES).filter_map(|s| Some((s, stands_at(s, 0)?))).take(WITNESSES).collect();
        let inside = answers.iter().filter(|a| a.1 == Stand::In).count();
        let stand = answers.first().map(|_| if inside * 2 > answers.len() { Stand::In } else { Stand::Out });
        // A face that says otherwise counts when it says so at other places too: beside a seam a single one may mislead.
        if answers.iter().filter(|a| Some(a.1) != stand).any(|&(s, says)| [1, 2].iter().all(|&from| stands_at(s, from).is_none_or(|other| other == says))) {
            return Err("a line of the cut is missing");
        }
        let Some(stand) = stand else { return Err("a piece of a face could not be placed") };
        for s in group {
            stands[s] = Some(stand);
        }
    }
    let chosen: Vec<Chosen> = (0..sheets.len())
        .filter_map(|s| {
            let is_second = sheets[s].of >= second[0];
            let (wanted, flipped) = match (operation, is_second, stands[s]?) {
                (Operation::Cut, false, Stand::Out | Stand::Level { same: false }) => (true, false),
                (Operation::Cut, true, Stand::In) => (true, true),
                (Operation::Common, false, Stand::In | Stand::Level { same: true }) => (true, false),
                (Operation::Common, true, Stand::In) => (true, false),
                (Operation::Fuse, false, Stand::Out | Stand::Level { same: true }) => (true, false),
                (Operation::Fuse, true, Stand::Out) => (true, false),
                _ => (false, false),
            };
            wanted.then_some(Chosen { sheet: s, flipped })
        })
        .collect();
    let shells = shells(&made, &chosen)?;
    let solids = solids(&made, &shells)?;
    let untouched = chosen.len() == second[0] && chosen.iter().all(|c| sheets[c.sheet].of < second[0] && !sheets[c.sheet].divided) && plan.parts[..second[1]].iter().all(|parts| parts.len() == 1);
    Ok(Selection { net: made, shells, solids, untouched })
}

/// Whether the pieces of a face together have its area. Loops that were walked wrongly, a hole that was lost or a corner
/// that jumped show here at once, and it takes a small part of the time of a cut.
pub(super) fn pieces_fill(shape: &Shape, f: FaceId, made: &Shape, pieces: &[usize]) -> bool {
    let areas: Vec<f64> = pieces.iter().map(|&s| made.signed_area(s)).collect();
    let (whole, sum) = (shape.signed_area(f), areas.iter().sum::<f64>());
    // On a plane the area is exact. On other surfaces edges that lie a little off them blur it.
    let share = if matches!(shape.faces[f].surface, Surface::Plane { .. }) { 1e-9 } else { 2e-5 };
    let allowed = 1e-3 + share * whole;
    (sum - whole).abs() <= allowed && areas.iter().all(|a| *a > -allowed)
}

/// A face nothing touches, with its edges by their new numbers.
fn whole(plan: &Arrangement, f: FaceId) -> Sheet {
    let mut wires = plan.shape.faces[f].wires.clone();
    wires.iter_mut().flat_map(|w| &mut w.coedges).for_each(|c| c.edge = plan.parts[c.edge][0]);
    Sheet { of: f, wires, divided: false }
}

/// Joins faces that meet at an edge. Where more than two meet, those belong together that hold the same material
/// between them.
fn shells(net: &Shape, chosen: &[Chosen]) -> Result<Vec<Vec<Chosen>>, &'static str> {
    struct Use {
        face: usize,
        /// Along the edge as its curve runs, seen from outside with the face on the left.
        forward: bool,
        reversed: bool,
    }
    let mut uses: FxHashMap<EdgeId, Vec<Use>> = FxHashMap::default();
    for (i, c) in chosen.iter().enumerate() {
        let face = &net.faces[c.sheet];
        for co in face.wires.iter().flat_map(|w| &w.coedges).filter(|co| net.edges[co.edge].curve.is_some()) {
            let turned = face.reversed != c.flipped;
            uses.entry(co.edge).or_default().push(Use { face: i, forward: co.reversed == turned, reversed: co.reversed });
        }
    }
    // The neighbours of each face, with the edge they are met at.
    let mut next: Vec<Vec<(EdgeId, usize)>> = vec![Vec::new(); chosen.len()];
    for (&e, list) in &uses {
        if list.iter().filter(|u| u.forward).count() * 2 != list.len() {
            return Err("the skin of the result has a gap");
        }
        let mut join = |a: usize, b: usize| {
            next[a].push((e, b));
            next[b].push((e, a));
        };
        if let [a, b] = &list[..] {
            join(a.face, b.face);
            continue;
        }
        let edge = &net.edges[e];
        let Some(curve) = &edge.curve else { continue };
        let (p, way) = curve.d1(edge.range[0] + (edge.range[1] - edge.range[0]) * 0.47);
        let Some(t) = unit(way) else { continue };
        let x = any_normal(t);
        let y = cross(t, x);
        // A little way off, so that faces that touch at the edge are told apart by their bend.
        let step = (curve.length(edge.range) * 0.05).min(0.05);
        // The angle at which each face leaves the edge, and whether the material follows it.
        let mut fan: Vec<(f64, bool, usize)> = list
            .iter()
            .map(|u| {
                let face = &net.faces[chosen[u.face].sheet];
                let n = face.surface.normal(face.surface.invert(p, None));
                let into = cross(n, if u.reversed { mul(t, -1.0) } else { t });
                let beside = along(p, into, step);
                let into = sub(face.surface.point(face.surface.invert(beside, None)), p);
                (one_turn(dot(into, y).atan2(dot(into, x))), !u.forward, u.face)
            })
            .collect();
        fan.sort_by(|a, b| a.0.total_cmp(&b.0));
        for i in 0..fan.len() {
            if fan[i].1 {
                let other = (1..fan.len()).map(|k| fan[(i + k) % fan.len()]).find(|o| !o.1);
                join(fan[i].2, other.ok_or("faces do not close at an edge")?.2);
            }
        }
    }
    let mut done = vec![false; chosen.len()];
    let mut shells = Vec::new();
    for first in 0..chosen.len() {
        if done[first] {
            continue;
        }
        done[first] = true;
        let mut shell = vec![first];
        let mut i = 0;
        while i < shell.len() {
            // Neighbours are counted as the edges of the face are.
            for e in counted(&net.faces[chosen[shell[i]].sheet]) {
                for &(_, n) in next[shell[i]].iter().filter(|n| n.0 == e) {
                    if !std::mem::replace(&mut done[n], true) {
                        shell.push(n);
                    }
                }
            }
            i += 1;
        }
        shells.push(shell.into_iter().map(|i| chosen[i]).collect());
    }
    Ok(shells)
}

/// The edges of a face in the order in which they are counted.
fn counted(face: &Face) -> Vec<EdgeId> {
    let mut all = Vec::new();
    for w in &face.wires {
        match &w.listing {
            Some(order) => all.extend(order.iter().map(|&i| w.coedges[i].edge)),
            None => all.extend(w.coedges.iter().map(|c| c.edge)),
        }
    }
    all
}

/// The faces of one shell as a shape of its own.
fn alone(net: &Shape, shells: &[&Vec<Chosen>]) -> Shape {
    let mut made = Shape { vertices: net.vertices.clone(), edges: net.edges.clone(), ..Shape::default() };
    let mut ids = Vec::new();
    for shell in shells {
        let first = made.faces.len();
        made.faces.extend(shell.iter().map(|c| Face { reversed: net.faces[c.sheet].reversed != c.flipped, ..net.faces[c.sheet].clone() }));
        ids.push(made.shells.len());
        made.shells.push(Shell { faces: (first..made.faces.len()).map(|face| FaceUse { face, flipped: false }).collect() });
    }
    made.solids.push(Solid { shells: ids });
    made.items.push(Item::Solid(0));
    made
}

fn solids(net: &Shape, shells: &[Vec<Chosen>]) -> Result<Vec<Vec<usize>>, &'static str> {
    if shells.len() < 2 {
        return Ok((0..shells.len()).map(|s| vec![s]).collect());
    }
    let volumes: Vec<f64> = shells.iter().map(|s| alone(net, &[s]).volume()).collect();
    let mut solids: Vec<Vec<usize>> = (0..shells.len()).filter(|&s| volumes[s] > 0.0).map(|s| vec![s]).collect();
    for hollow in (0..shells.len()).filter(|&s| volumes[s] <= 0.0) {
        let mut best: Option<(f64, usize)> = None;
        for (i, solid) in solids.iter().enumerate() {
            let outer = alone(net, &[&shells[solid[0]]]);
            let ask = outer.classifier();
            let inside = shells[hollow].iter().find_map(|c| match ask.place(net.faces[c.sheet].surface.point(net.inner_place(c.sheet)?), 1e-6) {
                Place::Inside => Some(true),
                Place::Outside => Some(false),
                _ => None,
            });
            if inside == Some(true) && best.is_none_or(|b| volumes[solid[0]] < b.0) {
                best = Some((volumes[solid[0]], i));
            }
        }
        solids[best.ok_or("a hollow lies in no solid")?.1].push(hollow);
    }
    Ok(solids)
}

impl Shape {
    /// A place well inside a face, by parameters.
    pub fn inner_place(&self, face: FaceId) -> Option<Vec2> {
        self.inner_place_from(face, 0)
    }

    /// The same, looked for from another edge of the face first: `from` thirds round it.
    fn inner_place_from(&self, face: FaceId, from: usize) -> Option<Vec2> {
        let f = &self.faces[face];
        let count: usize = f.wires.iter().map(|w| w.coedges.len()).sum();
        let region = self.region(face);
        let size = self.face_edges_size(f);
        for halving in 1..30 {
            let step = size / f64::from(2 << halving) * 1.3;
            for k in [0.47, 0.23, 0.81] {
                for c in f.wires.iter().flat_map(|w| &w.coedges).cycle().skip(count * from / 3).take(count) {
                    let Some(curve) = &self.edges[c.edge].curve else { continue };
                    let [a, b] = self.edges[c.edge].range;
                    let t = a + (b - a) * k;
                    let uv = c.track.at(&f.surface, Some(curve), t);
                    let (_, du, dv) = f.surface.d1(uv);
                    let way = mul(curve.d1(t).1, if c.reversed { -1.0 } else { 1.0 });
                    let Some(into) = unit(cross(cross(du, dv), way)) else { continue };
                    let (e, g, h) = (dot(du, du), dot(du, dv), dot(dv, dv));
                    let det = e * h - g * g;
                    if det <= 1e-20 {
                        continue;
                    }
                    let (x, y) = (dot(into, du), dot(into, dv));
                    let to = [uv[0] + step * (x * h - y * g) / det, uv[1] + step * (y * e - x * g) / det];
                    let domain = f.surface.domain();
                    let fits = (0..2).all(|k| f.surface.periods()[k].is_some() || (domain[k][0]..=domain[k][1]).contains(&to[k]));
                    if fits && region.side(to) == Side::In {
                        return Some(to);
                    }
                }
            }
        }
        None
    }

    fn face_edges_size(&self, f: &Face) -> f64 {
        let mut b = Bounds::EMPTY;
        for c in f.wires.iter().flat_map(|w| &w.coedges) {
            if let Some(curve) = &self.edges[c.edge].curve {
                let [s, t] = self.edges[c.edge].range;
                (0..5).for_each(|k| b.include(curve.point(s + (t - s) * f64::from(k) / 4.0)));
            }
        }
        b.diagonal()
    }
}
