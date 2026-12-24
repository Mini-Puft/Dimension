//! Joins loose faces whose borders lie on each other, and makes solids of those that close.
//!
//! Files of trimmed surfaces draw every border once for each face it belongs to. Borders are first cut where a corner
//! of another one lies on them, so that afterwards they lie on each other whole or not at all.

use rustc_hash::FxHashMap;

use crate::curve::Curve;
use crate::maths::*;
use crate::model::*;

/// One place where a face runs along an edge.
#[derive(Debug, Clone, Copy)]
struct Side {
    /// Place of the face in the list of loose faces.
    face: usize,
    back: bool,
}

/// Points less than `tolerance` apart as one.
#[derive(Default)]
struct Spots {
    cells: FxHashMap<[i64; 3], Vec<usize>>,
    points: Vec<V3>,
}

impl Spots {
    fn cell(p: V3, size: f64) -> [i64; 3] {
        p.map(|x| (x / size).floor() as i64)
    }

    fn find(&mut self, p: V3, tolerance: f64) -> usize {
        let [x, y, z] = Self::cell(p, tolerance);
        let around = (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| (-1..=1).map(move |k| [x.saturating_add(i), y.saturating_add(j), z.saturating_add(k)])));
        let near = around.filter_map(|c| self.cells.get(&c)).flatten().copied().min_by(|&i, &j| dist(self.points[i], p).total_cmp(&dist(self.points[j], p)));
        if let Some(i) = near.filter(|&i| dist(self.points[i], p) <= tolerance) {
            return i;
        }
        self.points.push(p);
        self.cells.entry([x, y, z]).or_default().push(self.points.len() - 1);
        self.points.len() - 1
    }
}

/// Takes the loose faces of a model and gives them back joined. Solids stay as they are.
///
/// Gaps differ from file to file, and a wide tolerance swallows narrow faces. So a narrow one is tried first and widened
/// only as long as that leaves fewer faces loose.
pub fn join(model: &mut Model, widest: f64) {
    let mut best: Option<(usize, Model)> = None;
    for tolerance in [1e-5, 1e-4, 1e-3, 1e-2, 1e-1].into_iter().filter(|&t| t < widest).chain([widest]) {
        let mut tried = model.clone();
        sew(&mut tried, tolerance);
        let loose = tried.items.iter().map(|item| if let Item::Shell(faces) = item { faces.len() } else { 0 }).sum();
        if best.as_ref().is_none_or(|b| loose < b.0) {
            best = Some((loose, tried));
        }
        if loose == 0 {
            break;
        }
    }
    if let Some((_, joined)) = best {
        *model = joined;
    }
}

fn sew(model: &mut Model, tolerance: f64) {
    let mut faces: Vec<Use> = Vec::new();
    model.items.retain(|item| match item {
        Item::Shell(uses) => {
            faces.extend(uses);
            false
        }
        Item::Solid(_) => true,
    });
    join_corners(model, &faces, tolerance);
    split_edges(model, &faces, tolerance);
    let same = same_edges(model, &faces, tolerance);
    let mut sides: Vec<Vec<Side>> = vec![Vec::new(); model.edges.len()];
    for (i, used) in faces.iter().enumerate() {
        for l in &mut model.faces[used.face].loops {
            for s in &mut l.steps {
                let (edge, against) = same[s.edge];
                *s = Step { edge, back: s.back != against };
                sides[edge].push(Side { face: i, back: s.back != l.against });
            }
        }
    }
    separate(model, &faces, &mut sides);
    collect(model, &faces, &sides);
}

fn edges_of(model: &Model, faces: &[Use]) -> Vec<EdgeId> {
    let mut all: Vec<EdgeId> = faces.iter().flat_map(|u| &model.faces[u.face].loops).flat_map(|l| &l.steps).map(|s| s.edge).collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// Lets edges end in common vertices, and leaves edges out that are no longer than the tolerance.
fn join_corners(model: &mut Model, faces: &[Use], tolerance: f64) {
    let mut spots = Spots::default();
    let first = model.vertices.len();
    let mut short = vec![false; model.edges.len()];
    for id in edges_of(model, faces) {
        let edge = &mut model.edges[id];
        edge.ends = edge.ends.map(|v| first + spots.find(model.vertices[v], tolerance));
        short[id] = edge.ends[0] == edge.ends[1] && edge.curve.is_point(tolerance);
    }
    model.vertices.extend(spots.points);
    for used in faces {
        let loops = &mut model.faces[used.face].loops;
        for l in loops.iter_mut() {
            // A border of nothing but short edges is a hole of its own size; it has no edge to share, but is there.
            if l.steps.iter().any(|s| !short[s.edge]) {
                l.steps.retain(|s| !short[s.edge]);
            }
        }
    }
}

/// Cuts edges where the corner of another one lies on them.
fn split_edges(model: &mut Model, faces: &[Use], tolerance: f64) {
    let edges = edges_of(model, faces);
    let mut corners: Vec<VertexId> = edges.iter().flat_map(|&e| model.edges[e].ends).collect();
    corners.sort_by(|&a, &b| model.vertices[a][0].total_cmp(&model.vertices[b][0]).then(a.cmp(&b)));
    corners.dedup();
    let mut pieces: FxHashMap<EdgeId, Vec<EdgeId>> = FxHashMap::default();
    for id in edges {
        let Edge { curve, ends } = &model.edges[id];
        let (ends, curve) = (*ends, curve.clone());
        let trail = Trail::new(&curve);
        let [low, high] = trail.reach;
        let from = corners.partition_point(|&c| model.vertices[c][0] < low[0] - tolerance);
        let mut cuts: Vec<(f64, VertexId)> = Vec::new();
        for &c in corners[from..].iter().take_while(|&&c| model.vertices[c][0] <= high[0] + tolerance) {
            let p = model.vertices[c];
            if ends.contains(&c) || (1..3).any(|k| p[k] < low[k] - tolerance || p[k] > high[k] + tolerance) {
                continue;
            }
            let (t, off) = trail.nearest(p);
            if off <= tolerance {
                cuts.push((t, c));
            }
        }
        if cuts.is_empty() {
            continue;
        }
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let [start, end] = curve.range();
        let stops: Vec<(f64, VertexId)> = [(start, ends[0])].into_iter().chain(cuts).chain([(end, ends[1])]).collect();
        let cut: Option<Vec<Edge>> = stops.windows(2).map(|w| curve.cut(w[0].0, w[1].0).map(|curve| Edge { curve, ends: [w[0].1, w[1].1] })).collect();
        if let Some(cut) = cut {
            pieces.insert(id, (0..cut.len()).map(|k| model.edges.len() + k).collect());
            model.edges.extend(cut);
        }
    }
    for used in faces {
        for l in &mut model.faces[used.face].loops {
            let steps = std::mem::take(&mut l.steps);
            for s in steps {
                match pieces.get(&s.edge) {
                    None => l.steps.push(s),
                    Some(cut) if s.back => l.steps.extend(cut.iter().rev().map(|&edge| Step { edge, back: true })),
                    Some(cut) => l.steps.extend(cut.iter().map(|&edge| Step { edge, back: false })),
                }
            }
        }
    }
}

/// For each edge the one that stands for it, and whether that runs the other way.
fn same_edges(model: &mut Model, faces: &[Use], tolerance: f64) -> Vec<(EdgeId, bool)> {
    let mut same: Vec<(EdgeId, bool)> = (0..model.edges.len()).map(|e| (e, false)).collect();
    let mut known: FxHashMap<[VertexId; 2], Vec<EdgeId>> = FxHashMap::default();
    for id in edges_of(model, faces) {
        let edge = &model.edges[id];
        let [a, b] = edge.ends;
        let others = known.entry([a.min(b), a.max(b)]).or_default();
        let found = others.iter().find_map(|&o| lies_on(edge, &model.edges[o], tolerance * 2.0).map(|against| (o, against)));
        match found {
            Some(one) => same[id] = one,
            None => others.push(id),
        }
        // Ends brought together do not close a spline by themselves.
        let edge = &mut model.edges[id];
        if let Curve::Spline(s) = &mut edge.curve
            && a == b
        {
            *s = s.closed_up();
        }
    }
    same
}

/// Whether two edges with the same ends run along each other, and then whether in opposite directions.
fn lies_on(a: &Edge, b: &Edge, slack: f64) -> Option<bool> {
    let trail = Trail::new(&b.curve);
    let [start, end] = a.curve.range();
    let at = |k: f64| trail.nearest(a.curve.point(start + (end - start) * k));
    let along = [0.2, 0.35, 0.5, 0.65, 0.8].map(at);
    if along.iter().any(|&(_, off)| off > slack) {
        return None;
    }
    // Round a closed edge the ends say nothing about the direction, but the order of two points between them does.
    Some(if a.ends[0] == a.ends[1] { along[0].0 > along[4].0 } else { a.ends[0] != b.ends[0] })
}

/// Bodies that touch run along the same edges. Each gets edges of its own: the faces of one body follow each other in a
/// file, so that the faces along an edge belong together two by two in their order.
fn separate(model: &mut Model, faces: &[Use], sides: &mut Vec<Vec<Side>>) {
    let mut own: FxHashMap<(EdgeId, usize), EdgeId> = FxHashMap::default();
    for edge in 0..sides.len() {
        if sides[edge].len() <= 2 {
            continue;
        }
        let all = std::mem::take(&mut sides[edge]);
        for (k, pair) in all.chunks(2).enumerate() {
            let id = if k == 0 { edge } else { model.edges.len() };
            if k > 0 {
                model.edges.push(model.edges[edge].clone());
                sides.push(Vec::new());
            }
            sides[id] = pair.to_vec();
            for s in pair {
                own.entry((edge, s.face)).or_insert(id);
            }
        }
    }
    for (i, used) in faces.iter().enumerate() {
        for s in model.faces[used.face].loops.iter_mut().flat_map(|l| &mut l.steps) {
            if let Some(&id) = own.get(&(s.edge, i)) {
                s.edge = id;
            }
        }
    }
}

/// Follows the faces from edge to edge. Those that close become solids, the others stay loose.
fn collect(model: &mut Model, faces: &[Use], sides: &[Vec<Side>]) {
    let mut next: Vec<Vec<(usize, bool)>> = vec![Vec::new(); faces.len()];
    let mut open = vec![false; faces.len()];
    for pair in sides {
        match pair[..] {
            [a, b] if a.face == b.face => open[a.face] |= a.back == b.back,
            [a, b] => {
                // Neighbours that look the same way walk their common edge in opposite directions.
                next[a.face].push((b.face, a.back == b.back));
                next[b.face].push((a.face, a.back == b.back));
            }
            _ => pair.iter().for_each(|s| open[s.face] = true),
        }
    }
    let mut flip: Vec<Option<bool>> = vec![None; faces.len()];
    let mut loose: Vec<usize> = Vec::new();
    for first in 0..faces.len() {
        if flip[first].is_some() {
            continue;
        }
        flip[first] = Some(faces[first].flipped);
        let mut group = vec![first];
        let mut closed = true;
        let mut at = 0;
        while at < group.len() {
            let f = group[at];
            at += 1;
            closed &= !open[f];
            for &(g, turned) in &next[f] {
                let wanted = flip[f].map(|x| x != turned);
                if flip[g].is_none() {
                    flip[g] = wanted;
                    group.push(g);
                } else {
                    closed &= flip[g] == wanted;
                }
            }
        }
        group.sort_unstable();
        if closed {
            let uses = group.iter().map(|&i| Use { face: faces[i].face, flipped: flip[i].unwrap_or(false) }).collect();
            model.items.push(Item::Solid(vec![uses]));
        } else {
            loose.extend(group);
        }
    }
    if !loose.is_empty() {
        loose.sort_unstable();
        model.items.push(Item::Shell(loose.into_iter().map(|i| faces[i]).collect()));
    }
}

/// Points along a curve, to find the nearest place on it.
struct Trail<'a> {
    curve: &'a Curve,
    at: Vec<(f64, V3)>,
    reach: [V3; 2],
}

impl<'a> Trail<'a> {
    fn new(curve: &'a Curve) -> Self {
        let stops = curve.stops();
        let mut at: Vec<(f64, V3)> = Vec::new();
        for w in stops.windows(2) {
            at.extend((0..8).map(|k| w[0] + (w[1] - w[0]) * f64::from(k) / 8.0).map(|t| (t, curve.point(t))));
        }
        at.extend(stops.last().map(|&t| (t, curve.point(t))));
        // Between two points the curve may bulge out of their box, though never by more than they are apart.
        let step = at.windows(2).map(|w| dist(w[0].1, w[1].1)).fold(0.0, f64::max);
        let mut reach = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for (_, p) in &at {
            for k in 0..3 {
                reach[0][k] = reach[0][k].min(p[k] - step);
                reach[1][k] = reach[1][k].max(p[k] + step);
            }
        }
        Trail { curve, at, reach }
    }

    /// The parameter of the nearest point and how far off it is.
    fn nearest(&self, p: V3) -> (f64, f64) {
        let Some(i) = (0..self.at.len()).min_by(|&i, &j| dist(self.at[i].1, p).total_cmp(&dist(self.at[j].1, p))) else { return (0.0, f64::INFINITY) };
        let (mut a, mut b) = (self.at[i.saturating_sub(1)].0, self.at[(i + 1).min(self.at.len() - 1)].0);
        let off = |t: f64| dist(self.curve.point(t), p);
        for _ in 0..60 {
            let (m, n) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
            if off(m) <= off(n) { b = n } else { a = m }
        }
        let t = (a + b) / 2.0;
        if off(t) <= dist(self.at[i].1, p) { (t, off(t)) } else { (self.at[i].0, dist(self.at[i].1, p)) }
    }
}
