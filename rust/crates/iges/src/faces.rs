//! Trimmed surfaces, shells and solids of an IGES file, down to their edges.

use rustc_hash::{FxHashMap, FxHashSet};

use crate::curve::Curve;
use crate::file::{Entity, File, Id};
use crate::geometry::{DEEPEST, Geometry};
use crate::maths::*;
use crate::model::*;
use crate::surface::{Finder, Surface, turning};

/// Shorter curves are taken for the points they nearly are, in millimetres.
const POINT: f64 = 1e-6;

/// How far off its surface the border of a face may run, as a share of its own size.
const MISFIT: f64 = 0.02;

/// A wider gap in a border is one, in millimetres.
const OPEN: f64 = 1e-7;

/// Things several faces share are made once. A subfigure shown twice makes them twice: the last number tells which.
type Key = (Id, usize, usize);

pub struct Builder<'a> {
    geometry: Geometry<'a>,
    pub model: Model,
    /// What could not be read, in plain words.
    pub notes: Vec<String>,
    /// Points closer than this are one, in millimetres.
    pub near: f64,
    copy: usize,
    copies: usize,
    vertices: FxHashMap<Key, VertexId>,
    /// The pieces of each edge in the direction of its curve.
    edges: FxHashMap<Key, Option<Vec<EdgeId>>>,
    faces: FxHashMap<Key, Option<FaceId>>,
    loose_curves: usize,
}

/// The entities named by the parameters of one, as far as they matter for a shape.
fn parts(e: &Entity) -> Vec<Id> {
    let list = |from: usize, count: Option<usize>| e.ids(from, count.unwrap_or(0)).flatten().collect::<Vec<Id>>();
    let every = |from: usize, step: usize, count: Option<usize>| (0..count.unwrap_or(0)).filter_map(|i| e.id(from + i * step)).collect::<Vec<Id>>();
    match e.kind {
        102 | 402 => list(1, e.count(0, 1)),
        108 => list(4, Some(1)),
        118 | 120 => list(0, Some(2)),
        122 | 130 | 408 => list(0, Some(1)),
        140 => list(4, Some(1)),
        141 => {
            let mut all = list(2, Some(1));
            let mut at = 4;
            for _ in 0..e.count(3, 3).unwrap_or(0) {
                let count = e.count(at + 2, 1).unwrap_or(0);
                all.extend(e.id(at));
                all.extend(e.ids(at + 3, count).flatten());
                at += 3 + count;
            }
            all
        }
        142 => list(1, Some(3)),
        143 => [list(1, Some(1)), list(3, e.count(2, 1))].concat(),
        144 => [list(0, Some(1)), list(3, e.count(2, 1).map(|n| n + 1))].concat(),
        184 => list(1, e.count(0, 2)),
        186 => [list(0, Some(1)), every(3, 2, e.count(2, 2))].concat(),
        190 => list(0, Some(3)),
        192 => [list(0, Some(2)), list(3, Some(1))].concat(),
        194 | 198 => [list(0, Some(2)), list(4, Some(1))].concat(),
        196 => [list(0, Some(1)), list(2, Some(2))].concat(),
        308 => list(3, e.count(2, 1)),
        504 => every(1, 5, e.count(0, 5)),
        508 => {
            let mut all = Vec::new();
            each_edge_use(e, |u| {
                all.push(u.list);
                all.extend(&u.drawn);
            });
            all
        }
        510 => [list(0, Some(1)), list(3, e.count(1, 1))].concat(),
        514 => every(1, 2, e.count(0, 2)),
        _ => Vec::new(),
    }
}

/// One entry of a loop entity.
struct EdgeUse {
    /// A vertex stands in for an edge where the surface is shrunk to a point.
    vertex: bool,
    list: Id,
    index: usize,
    along: bool,
    drawn: Vec<Id>,
}

/// Goes through the entries of a loop entity; `None` when it is damaged.
fn each_edge_use(e: &Entity, mut take: impl FnMut(EdgeUse)) -> Option<()> {
    let mut at = 1;
    for _ in 0..e.count(0, 5)? {
        let curves = e.count(at + 4, 2)?;
        take(EdgeUse {
            vertex: e.whole(at)? == 1,
            list: e.id(at + 1)?,
            index: usize::try_from(e.whole(at + 2)?).ok()?,
            along: e.whole(at + 3)? != 0,
            drawn: (0..curves).filter_map(|k| e.id(at + 6 + 2 * k)).collect(),
        });
        at += 5 + 2 * curves;
    }
    Some(())
}

/// Whether a loose entity of this kind is a surface that ends by itself.
fn is_surface(e: &Entity) -> bool {
    matches!(e.kind, 114 | 118 | 120 | 122 | 128 | 140 | 196 | 198) || (e.kind == 108 && e.form == 1)
}

impl<'a> Builder<'a> {
    pub fn new(file: &'a File) -> Self {
        Builder {
            geometry: Geometry::new(file),
            model: Model::default(),
            notes: Vec::new(),
            near: (file.global.resolution * 10.0).clamp(1e-4, 0.02),
            copy: 0,
            copies: 0,
            vertices: FxHashMap::default(),
            edges: FxHashMap::default(),
            faces: FxHashMap::default(),
            loose_curves: 0,
        }
    }

    /// Reads everything that is not a part of something else.
    pub fn read(&mut self) {
        let file = self.geometry.file;
        let mut used: FxHashSet<Id> = FxHashSet::default();
        for (id, e) in file.iter() {
            used.extend(parts(e).into_iter().filter(|&p| p != id));
        }
        let by = Move::scaled(file.global.unit, [0.0; 3]);
        for (id, e) in file.iter() {
            // A subfigure is only shown where it is placed.
            if !used.contains(&id) && e.kind != 308 {
                self.item(id, &by, 0);
            }
        }
        for (kind, count) in std::mem::take(&mut self.geometry.unknown) {
            self.notes.push(format!("{count} of the entities of type {kind} that shape a face cannot be read."));
        }
        if self.loose_curves > 0 {
            self.notes.push(format!("{} curves that belong to no face are left out.", self.loose_curves));
        }
    }

    fn missing(&mut self, what: &str, id: Id) {
        self.notes.push(format!("{what} D{id} could not be read and is missing."));
    }

    fn item(&mut self, id: Id, by: &Move, depth: usize) {
        let Some(e) = self.geometry.entity(id).filter(|_| depth < DEEPEST) else { return };
        match e.kind {
            186 => {
                let made = self.geometry.within(e, by).and_then(|by| self.solid(e, &by));
                match made {
                    Some(shells) => self.model.items.push(Item::Solid(shells)),
                    None => self.missing("Solid", id),
                }
            }
            514 => {
                let shell = self.shell(id, true, by).unwrap_or_default();
                if !shell.is_empty() {
                    self.model.items.push(Item::Shell(shell));
                }
            }
            143 | 144 | 510 => match self.face(id, by) {
                Some(face) => self.loose(face),
                None => self.missing("Face", id),
            },
            402 if matches!(e.form, 1 | 7 | 14 | 15) => {
                let Some(by) = self.geometry.within(e, by) else { return };
                for part in parts(e) {
                    self.item(part, &by, depth + 1);
                }
            }
            184 => {
                // An assembly of solids, each with a matrix of its own.
                let count = e.count(0, 2).unwrap_or(0);
                for i in 0..count {
                    let turn = Entity { matrix: e.id(1 + count + i).unwrap_or(0), ..Default::default() };
                    let by = self.geometry.within(e, by).and_then(|by| self.geometry.within(&turn, &by));
                    if let (Some(part), Some(by)) = (e.id(1 + i), by) {
                        self.as_copy(|b| b.item(part, &by, depth + 1));
                    }
                }
            }
            408 => {
                let placed = e.numbers::<3>(1).zip(self.geometry.within(e, by));
                let figure = e.id(0).and_then(|f| self.geometry.entity(f)).filter(|f| f.kind == 308);
                if let (Some((at, by)), Some(figure)) = (placed, figure) {
                    let scale = e.number(4).filter(|k| *k > 0.0).unwrap_or(1.0);
                    let by = by.after(&Move::scaled(scale, at));
                    if let Some(by) = self.geometry.within(figure, &by) {
                        self.as_copy(|b| parts(figure).into_iter().for_each(|p| b.item(p, &by, depth + 1)));
                    }
                }
            }
            _ if is_surface(e) => match self.bare_face(id, by) {
                Some(face) => self.loose(face),
                None => self.missing("Face", id),
            },
            100 | 102 | 104 | 106 | 110 | 112 | 126 | 130 | 142 if !(e.kind == 106 && e.form >= 20 && e.form != 63) => self.loose_curves += 1,
            _ => {}
        }
    }

    /// Runs with tables of its own, so that what is read again at another place becomes a thing of its own.
    fn as_copy(&mut self, run: impl FnOnce(&mut Self)) {
        let before = self.copy;
        self.copies += 1;
        self.copy = self.copies;
        run(self);
        self.copy = before;
    }

    /// Faces that belong to no shell are kept together as long as nothing comes between them.
    fn loose(&mut self, face: FaceId) {
        let one = Use { face, flipped: false };
        match self.model.items.last_mut() {
            Some(Item::Shell(faces)) => faces.push(one),
            _ => self.model.items.push(Item::Shell(vec![one])),
        }
    }

    fn solid(&mut self, e: &Entity, by: &Move) -> Option<Vec<Vec<Use>>> {
        let mut shells = vec![self.shell(e.id(0)?, e.whole(1)? != 0, by).filter(|s| !s.is_empty())?];
        for i in 0..e.count(2, 2).unwrap_or(0) {
            let hollow = e.id(3 + 2 * i).and_then(|s| self.shell(s, e.whole(4 + 2 * i).unwrap_or(1) != 0, by));
            shells.extend(hollow.filter(|s| !s.is_empty()));
        }
        Some(shells)
    }

    fn shell(&mut self, id: Id, along: bool, by: &Move) -> Option<Vec<Use>> {
        let Some(e) = self.geometry.entity(id).filter(|e| e.kind == 514) else {
            self.missing("Shell", id);
            return None;
        };
        let by = self.geometry.within(e, by)?;
        let mut faces = Vec::new();
        for i in 0..e.count(0, 2).unwrap_or(0) {
            let Some(face) = e.id(1 + 2 * i) else { continue };
            match self.face(face, &by) {
                Some(made) => faces.push(Use { face: made, flipped: (e.whole(2 + 2 * i).unwrap_or(1) != 0) != along }),
                None => self.missing("Face", face),
            }
        }
        Some(faces)
    }

    fn face(&mut self, id: Id, by: &Move) -> Option<FaceId> {
        let key = (id, 0, self.copy);
        if let Some(&known) = self.faces.get(&key) {
            return known;
        }
        let made = self.make_face(id, by);
        self.faces.insert(key, made);
        made
    }

    fn make_face(&mut self, id: Id, by: &Move) -> Option<FaceId> {
        let e = self.geometry.entity(id)?;
        let by = self.geometry.within(e, by)?;
        let mut loops = Vec::new();
        match e.kind {
            144 => {
                let base = e.id(0)?;
                let surface = self.geometry.surface(base, &by, 0)?;
                let inner = e.count(2, 1)?;
                match (e.whole(1)?, e.id(3)) {
                    (0, _) | (_, None) => loops.extend(self.natural(&surface)?),
                    (_, Some(outer)) => loops.push(self.trimming(base, outer, &by)?),
                }
                for i in 0..inner {
                    // A hole that cannot be read leaves the face without it.
                    match e.id(4 + i).and_then(|c| self.trimming(base, c, &by)) {
                        Some(l) => loops.push(l),
                        None => self.notes.push(format!("A hole of face D{id} could not be read; it is drawn without it.")),
                    }
                }
                self.fit(&surface, &loops)?;
                orient(&self.model, &surface, &mut loops);
                self.meet_axis(&surface, &loops);
                self.part_seams(&surface, &loops);
                Some(self.model.face(Face { surface, loops }))
            }
            143 => {
                let base = e.id(1)?;
                let surface = self.geometry.surface(base, &by, 0)?;
                for boundary in e.ids(3, e.count(2, 1)?) {
                    loops.push(self.bounding(base, boundary?, &by)?);
                }
                if loops.is_empty() {
                    loops.extend(self.natural(&surface)?);
                }
                self.fit(&surface, &loops)?;
                largest_first(&self.model, &surface, &mut loops);
                orient(&self.model, &surface, &mut loops);
                Some(self.model.face(Face { surface, loops }))
            }
            510 => {
                let base = e.id(0)?;
                let surface = self.geometry.surface(base, &by, 0)?;
                for boundary in e.ids(3, e.count(1, 1)?) {
                    let l = self.edge_loop(base, boundary?, &by)?;
                    if !l.steps.is_empty() {
                        loops.push(l);
                    }
                }
                if loops.is_empty() {
                    loops.extend(self.natural(&surface).unwrap_or_default());
                }
                self.fit(&surface, &loops)?;
                Some(self.model.face(Face { surface, loops }))
            }
            _ => None,
        }
    }

    /// A surface that stands for itself, up to its own ends.
    fn bare_face(&mut self, id: Id, by: &Move) -> Option<FaceId> {
        let e = self.geometry.entity(id)?;
        let surface = self.geometry.surface(id, by, 0)?;
        let loops = if e.kind == 108 {
            // The curve lies in the plane but is not moved by it once more: the plane's matrix is its own.
            let by = self.geometry.within(e, by)?;
            let curves = self.geometry.curves(e.id(4)?, &by, 0)?;
            vec![self.walk(curves)?]
        } else {
            self.natural(&surface)?
        };
        let mut loops = loops;
        self.fit(&surface, &loops)?;
        orient(&self.model, &surface, &mut loops);
        Some(self.model.face(Face { surface, loops }))
    }

    /// The border a surface has by its own parameters. A whole ball or ring needs none.
    fn natural(&mut self, surface: &Surface) -> Option<Vec<Loop>> {
        if matches!(surface, Surface::Sphere { .. } | Surface::Torus { .. }) {
            return Some(Vec::new());
        }
        let [[u0, u1], [v0, v1]] = surface.domain()?;
        let mut sides = [(1, v0, false), (0, u1, false), (1, v1, true), (0, u0, true)];
        // Where a curve is moved or turned the count begins with one of its ends, as seen in OpenCascade.
        if matches!(surface, Surface::Swept { .. } | Surface::Turned { .. }) {
            sides.rotate_right(1);
        }
        let mut lines: Vec<Option<(Curve, bool)>> = Vec::new();
        for (axis, at, back) in sides {
            // A side where the surface is shrunk to a point is no edge.
            lines.push(Some((surface.line_at(axis, at)?, back)).filter(|l| !l.0.is_point(POINT)));
        }
        // Where the surface closes on itself both sides are one edge, walked there and back.
        let periods = surface.finder().periods;
        let closed = [periods[0].is_some_and(|p| u1 - u0 > p * (1.0 - 1e-9)), periods[1].is_some_and(|p| v1 - v0 > p * (1.0 - 1e-9))];
        let mut corners: Vec<V3> = Vec::new();
        let mut steps: Vec<Step> = Vec::new();
        let mut known: [Option<EdgeId>; 4] = [None; 4];
        for k in 0..4 {
            let Some((curve, back)) = lines[k].take() else { continue };
            let twin = if k >= 2 && closed[sides[k].0] { known[k - 2] } else { None };
            let edge = twin.unwrap_or_else(|| {
                let ends = curve.ends().map(|p| {
                    let found = corners.iter().position(|&c| dist(c, p) < self.near);
                    let first = self.model.vertices.len() - corners.len();
                    first + found.unwrap_or_else(|| {
                        corners.push(p);
                        self.model.vertices.push(p);
                        corners.len() - 1
                    })
                });
                self.model.edge(curve, ends)
            });
            known[k] = Some(edge);
            steps.push(Step { edge, back });
        }
        (!steps.is_empty()).then(|| vec![Loop { steps, against: false }])
    }

    /// The curves of a curve on a surface: those in space, or, where there are none, those in the parameters.
    fn trimming(&mut self, base: Id, id: Id, by: &Move) -> Option<Loop> {
        let e = self.geometry.entity(id)?;
        let curves = if e.kind == 142 {
            let by = self.geometry.within(e, by)?;
            let in_space = e.id(3).and_then(|c| self.geometry.curves(c, &by, 0));
            match in_space {
                Some(curves) => self.divided(curves, e.id(2)),
                None => self.geometry.drawn_on(base, e.id(2)?, &by)?,
            }
        } else {
            self.geometry.curves(id, by, 0)?
        };
        self.walk(curves)
    }

    /// Curves in pieces, wherever the knots would let them or their twins in the parameters have a corner. A circle
    /// written as a spline is smooth there, but OpenCascade makes an edge of each piece, and edges are known by number.
    fn divided(&mut self, curves: Vec<Curve>, in_parameters: Option<Id>) -> Vec<Curve> {
        let twins = in_parameters.and_then(|c| self.geometry.curves(c, &Move::NONE, 0)).filter(|t| t.len() == curves.len());
        let mut all = Vec::new();
        for (i, curve) in curves.into_iter().enumerate() {
            let mut places = curve.loose_places();
            places.extend(twins.iter().flat_map(|t| t[i].loose_places()));
            places.sort_by(f64::total_cmp);
            places.dedup_by(|b, a| *b - *a < 1e-6);
            all.extend(curve.divided(&places));
        }
        all
    }

    /// A boundary entity: curves in space, each with the sense it is walked in.
    fn bounding(&mut self, base: Id, id: Id, by: &Move) -> Option<Loop> {
        let e = self.geometry.entity(id)?;
        if e.kind != 141 {
            return self.trimming(base, id, by);
        }
        let by = self.geometry.within(e, by)?;
        let mut curves = Vec::new();
        let mut at = 4;
        for _ in 0..e.count(3, 3)? {
            let drawn = e.count(at + 2, 1)?;
            match e.id(at).and_then(|c| self.geometry.curves(c, &by, 0)) {
                Some(found) => curves.extend(found),
                None => {
                    for k in 0..drawn {
                        curves.extend(self.geometry.drawn_on(base, e.id(at + 3 + k)?, &by)?);
                    }
                }
            }
            at += 3 + drawn;
        }
        self.walk(curves)
    }

    /// `None` when the border is not one of this surface at all, as a wrong number in the file makes it. Nothing sound
    /// can be made of such a face, and it leads whoever works with it astray.
    fn fit(&self, surface: &Surface, loops: &[Loop]) -> Option<()> {
        let finder = surface.finder();
        let all: Vec<V3> = loops.iter().flat_map(|l| points(&self.model, l)).collect();
        let [low, high] = [f64::min, f64::max].map(|f| all.iter().copied().reduce(|a, b| std::array::from_fn(|i| f(a[i], b[i]))).unwrap_or_default());
        let allowed = (dist(low, high) * MISFIT).max(self.near);
        if all.iter().any(|&p| finder.off(p) > allowed) {
            return None;
        }
        // A border that runs there and back in one place holds a whole ball, or a skin like it; elsewhere it holds nothing.
        if loops.first().is_some_and(|l| finder.is_seam(&points(&self.model, l))) && !surface.is_closed() {
            return None;
        }
        // A single rim holds a cap; a tube needs another one.
        if finder.periods[0].is_some() && finder.periods[1].is_none() && !matches!(surface, Surface::Cone { .. }) {
            let mut rims = loops.iter().filter(|l| finder.turn(&points(&self.model, l)).1[0] != 0);
            if rims.next().is_some() && rims.next().is_none() && cap_above(surface, &finder, 0).is_none() {
                return None;
            }
        }
        Some(())
    }

    /// Circles from tip to tip of a ball miss the axis by the last digit of the file. So close to a tip that is every
    /// angle there is, so they are put on the axis.
    fn meet_axis(&mut self, surface: &Surface, loops: &[Loop]) {
        let Surface::Turned { frame, .. } = surface else { return };
        let axis = frame.z();
        for s in loops.iter().flat_map(|l| &l.steps) {
            let Curve::Round { frame: round, .. } = &mut self.model.edges[s.edge].curve else { continue };
            let [x, y, z] = frame.local(round.o);
            let normal = round.z();
            if x.hypot(y) < POINT
                && dot(normal, axis).abs() < POINT
                && let Some(square) = Frame::new(frame.point([0.0, 0.0, z]), along(normal, axis, -dot(normal, axis)), Some(round.x))
            {
                *round = square;
            }
        }
    }

    /// A whole ball turned from half a circle is bounded by that half circle there and back, as two edges at one place.
    /// Nothing tells that the face lies between them all the way round rather than in no room at all, so the second one
    /// is turned a hair towards the face, far less than the digits of a file can say.
    fn part_seams(&mut self, surface: &Surface, loops: &[Loop]) {
        const HAIR: f64 = 1e-8;
        let (Surface::Turned { curve, frame, .. }, Some([there, back])) = (surface, loops.first().map(|l| &l.steps[..]).and_then(|s| <[Step; 2]>::try_from(s).ok())) else { return };
        let middle_of = |s: Step| {
            let c = &self.model.edges[s.edge].curve;
            let [a, b] = c.range();
            c.point((a + b) / 2.0)
        };
        if there.edge == back.edge || dist(middle_of(there), middle_of(back)) > POINT * 10.0 {
            return;
        }
        // Going up along the curve the face lies to the left, towards smaller angles; it is come back to from there.
        let [_, end] = self.model.edges[there.edge].curve.ends();
        let end = if there.back { self.model.edges[there.edge].curve.ends()[0] } else { end };
        let up = dist(end, curve.ends()[1]) < dist(end, curve.ends()[0]);
        let turn = turning(frame, if up { HAIR } else { -HAIR });
        let edge = &mut self.model.edges[back.edge];
        if let Some(turned) = edge.curve.moved(&turn) {
            edge.curve = turned;
        }
    }

    /// Joins curves end to end into a closed loop. Which way each is walked follows from where its neighbours are.
    fn walk(&mut self, curves: Vec<Curve>) -> Option<Loop> {
        let mut rest: Vec<Curve> = curves.into_iter().filter(|c| !c.is_point(POINT)).flat_map(Curve::smooth_pieces).collect();
        if rest.is_empty() {
            return None;
        }
        // Some files are drawn in metres and say millimetres; there the usual measure would swallow whole edges.
        let near = self.near.min(rest.iter().map(Curve::width).fold(0.0, f64::max) * 1e-3);
        let mut order: Vec<(Curve, bool)> = Vec::with_capacity(rest.len());
        let first = rest.remove(0);
        // The first one fixes the way round, unless only its start meets the next.
        let back = rest.first().is_some_and(|next| {
            let gap = |p: V3| next.ends().iter().map(|&q| dist(p, q)).fold(f64::INFINITY, f64::min);
            let [a, b] = first.ends();
            gap(b) > near && gap(a) <= near
        });
        let mut at = first.ends()[usize::from(!back)];
        order.push((first, back));
        while !rest.is_empty() {
            let gap = |c: &Curve| {
                let [p, q] = c.ends();
                let [a, b] = [dist(p, at), dist(q, at)];
                // On a curve that all but closes both ends are the same; it runs as the file has it.
                (a.min(b), b < a && dist(p, q) > c.width() * 0.01)
            };
            // Mostly the next in the list, even if it misses by a little; files that mix the order up get the nearest.
            let mut next = 0;
            if gap(&rest[0]).0 > near.max(rest[0].width() * 0.01)
                && let Some(i) = (0..rest.len()).min_by(|&i, &j| gap(&rest[i]).0.total_cmp(&gap(&rest[j]).0)).filter(|&i| gap(&rest[i]).0 <= near)
            {
                next = i;
            }
            let c = rest.remove(next);
            let back = gap(&c).1;
            at = c.ends()[usize::from(!back)];
            order.push((c, back));
        }
        // A border that does not quite close begins after its widest gap, as it was seen to do in OpenCascade.
        let n = order.len();
        let end = |(c, back): &(Curve, bool), last: bool| c.ends()[usize::from(last != *back)];
        let gap = |k: usize| dist(end(&order[(k + n - 1) % n], true), end(&order[k], false));
        let widest = (0..n).rev().max_by(|&i, &j| gap(i).total_cmp(&gap(j)).then(j.cmp(&i))).unwrap_or(0);
        if n > 1 && gap(widest) > OPEN && gap(0) < gap(widest) {
            order.rotate_left(widest);
        }
        Some(self.steps(order, near))
    }

    /// Edges for curves in walking order. Neighbours meet in one vertex, half way where they miss each other.
    fn steps(&mut self, order: Vec<(Curve, bool)>, near: f64) -> Loop {
        let n = order.len();
        let walked = |k: usize| {
            let [a, b] = order[k % n].0.ends();
            if order[k % n].1 { [b, a] } else { [a, b] }
        };
        let gaps: Vec<[V3; 2]> = (0..n).map(|k| [walked(k + n - 1)[1], walked(k)[0]]).collect();
        // A free-form curve that nearly closes keeps its two ends, or it would not lead from one to the other.
        if let [(Curve::Spline(s), back)] = &order[..]
            && (1e-9..near).contains(&dist(gaps[0][0], gaps[0][1]))
        {
            let closed = s.closed_up();
            let v = self.model.vertex(closed.point(closed.knots.domain()[0]));
            let edge = self.model.edge(Curve::Spline(closed), [v, v]);
            return Loop { steps: vec![Step { edge, back: *back }], against: false };
        }
        let round = |k: usize| {
            let [a, b] = walked(k);
            dist(a, b) < near
        };
        let corners: Vec<[VertexId; 2]> = gaps
            .iter()
            .enumerate()
            .map(|(k, &[a, b])| {
                // A curve that closes has to be left where it was entered, so there the vertex is its own end.
                let (a, b) = match (n > 1 && round(k + n - 1), round(k)) {
                    (true, false) => (a, a),
                    (false, true) if n > 1 => (b, b),
                    _ => (a, b),
                };
                // Only what cannot be meant to meet stays apart.
                if n == 1 && dist(a, b) > near { [self.model.vertex(a), self.model.vertex(b)] } else { [self.model.vertex(middle(a, b)); 2] }
            })
            .collect();
        let mut steps = Vec::with_capacity(n);
        for (k, (curve, back)) in order.into_iter().enumerate() {
            let (from, to) = (corners[k][1], corners[(k + 1) % n][0]);
            let edge = self.model.edge(curve, if back { [to, from] } else { [from, to] });
            steps.push(Step { edge, back });
        }
        Loop { steps, against: false }
    }

    /// The loop of a solid's face: uses of edges that lie in lists of their own.
    fn edge_loop(&mut self, base: Id, id: Id, by: &Move) -> Option<Loop> {
        let e = self.geometry.entity(id).filter(|e| e.kind == 508)?;
        let by = self.geometry.within(e, by)?;
        let mut uses = Vec::new();
        each_edge_use(e, |u| uses.push(u))?;
        let mut steps = Vec::new();
        for u in uses.iter().filter(|u| !u.vertex) {
            let mut pieces = self.edge(u.list, u.index, &by);
            if pieces.is_none() && !u.drawn.is_empty() {
                pieces = self.drawn_edge(base, u, &by);
            }
            let pieces = pieces?;
            let walk = pieces.iter().map(|&edge| Step { edge, back: !u.along });
            if u.along { steps.extend(walk) } else { steps.extend(walk.rev()) }
        }
        Some(Loop { steps, against: false })
    }

    fn edge(&mut self, list: Id, index: usize, by: &Move) -> Option<Vec<EdgeId>> {
        let key = (list, index, self.copy);
        if let Some(known) = self.edges.get(&key) {
            return known.clone();
        }
        let made = self.make_edge(list, index, by);
        self.edges.insert(key, made.clone());
        made
    }

    fn edge_ends(&mut self, list: Id, index: usize, by: &Move) -> Option<(Option<Id>, [VertexId; 2], Move)> {
        let e = self.geometry.entity(list).filter(|e| e.kind == 504)?;
        let by = self.geometry.within(e, by)?;
        let at = 1 + 5 * index.checked_sub(1).filter(|&i| i < e.count(0, 5).unwrap_or(0))?;
        let mut corner = |k: usize| self.corner(e.id(at + k)?, usize::try_from(e.whole(at + k + 1)?).ok()?, &by);
        let ends = [corner(1)?, corner(3)?];
        Some((e.id(at), ends, by))
    }

    fn make_edge(&mut self, list: Id, index: usize, by: &Move) -> Option<Vec<EdgeId>> {
        let (curve, ends, by) = self.edge_ends(list, index, by)?;
        let curves = self.geometry.curves(curve?, &by, 0)?;
        self.between(curves, ends)
    }

    /// An edge whose curve is only drawn in the parameters of the face at hand.
    fn drawn_edge(&mut self, base: Id, u: &EdgeUse, by: &Move) -> Option<Vec<EdgeId>> {
        let (_, mut ends, _) = self.edge_ends(u.list, u.index, by)?;
        let mut curves = Vec::new();
        for &c in &u.drawn {
            curves.extend(self.geometry.drawn_on(base, c, by)?);
        }
        if !u.along {
            ends.reverse();
        }
        let mut made = self.between(curves, ends)?;
        if !u.along {
            // Kept as an edge that runs the way its list says; here it is walked back.
            for &id in &made {
                let edge = &mut self.model.edges[id];
                edge.ends.reverse();
                edge.curve = Curve::Spline(edge.curve.as_spline()?.reversed());
            }
            made.reverse();
        }
        self.edges.insert((u.list, u.index, self.copy), Some(made.clone()));
        Some(made)
    }

    /// Edges along curves that follow each other from one vertex to another.
    fn between(&mut self, curves: Vec<Curve>, ends: [VertexId; 2]) -> Option<Vec<EdgeId>> {
        let pieces: Vec<Curve> = curves.into_iter().flat_map(Curve::smooth_pieces).collect();
        let mut from = ends[0];
        let mut made = Vec::with_capacity(pieces.len());
        let last = pieces.len().checked_sub(1)?;
        for (i, curve) in pieces.into_iter().enumerate() {
            let to = if i == last { ends[1] } else { self.model.vertex(curve.ends()[1]) };
            let curve = match curve {
                Curve::Spline(s) if from == to => Curve::Spline(s.closed_up()),
                other => other,
            };
            made.push(self.model.edge(curve, [from, to]));
            from = to;
        }
        Some(made)
    }

    fn corner(&mut self, list: Id, index: usize, by: &Move) -> Option<VertexId> {
        let key = (list, index, self.copy);
        if let Some(&known) = self.vertices.get(&key) {
            return Some(known);
        }
        let e = self.geometry.entity(list).filter(|e| e.kind == 502)?;
        let i = index.checked_sub(1).filter(|&i| i < e.count(0, 3).unwrap_or(0))?;
        let at = self.geometry.within(e, by)?.point(e.numbers::<3>(1 + 3 * i)?);
        let made = self.model.vertex(at);
        self.vertices.insert(key, made);
        Some(made)
    }
}

/// Points along a loop in the order of the file.
fn points(model: &Model, l: &Loop) -> Vec<V3> {
    let mut all = Vec::new();
    for s in &l.steps {
        let mut some = model.edges[s.edge].curve.samples(3);
        if s.back {
            some.reverse();
        }
        all.extend(some);
    }
    all
}

fn largest_first(model: &Model, surface: &Surface, loops: &mut [Loop]) {
    let finder = surface.finder();
    let size = |l: &Loop| finder.turn(&points(model, l)).0.abs();
    if let Some(i) = (0..loops.len()).max_by(|&i, &j| size(&loops[i]).total_cmp(&size(&loops[j]))) {
        loops[..=i].rotate_right(1);
    }
}

/// Turns the loops round that do not have the material on their left, and marks the rims of a tube that do not.
/// The first loop is the outer border.
fn orient(model: &Model, surface: &Surface, loops: &mut [Loop]) {
    let finder = surface.finder();
    let turns: Vec<(f64, [i64; 2])> = loops.iter().map(|l| finder.turn(&points(model, l))).collect();
    for axis in 0..2 {
        let rims: Vec<usize> = (0..loops.len()).filter(|&i| turns[i].1[axis] != 0).collect();
        // Going up in u, higher v lie on the left; going up in v, lower u do.
        let low_goes_up = axis == 0;
        for &i in &rims {
            let height = |i: usize| finder.height(model.edges[loops[i].steps[0].edge].curve.ends()[0], 1 - axis);
            let is_low = match rims[..] {
                [a, b] => height(i) < height(if i == a { b } else { a }),
                _ => match cap_above(surface, &finder, axis) {
                    Some(above) => above,
                    None => continue,
                },
            };
            if (turns[i].1[axis] > 0) != (is_low == low_goes_up) {
                loops[i].against = true;
            }
        }
    }
    for (i, l) in loops.iter_mut().enumerate() {
        let (area, rounds) = turns[i];
        // A border that runs there and back in one place has no area; it is taken as the file has it.
        if rounds == [0, 0] && area.abs() > 1e-7 {
            // Such a border is counted from its other end, as seen in OpenCascade.
            if (area > 0.0) != (i == 0) {
                l.steps.reverse();
                l.steps.iter_mut().for_each(|s| s.back = !s.back);
            }
        }
    }
}

/// For a face with a single rim: whether the surface closes to a point above it, rather than below.
fn cap_above(surface: &Surface, finder: &Finder, axis: usize) -> Option<bool> {
    if axis == 1 || finder.periods[0].is_none() {
        return None;
    }
    let [_, [v0, v1]] = surface.domain()?;
    let shrunk = |v: f64| surface.line_at(1, v).is_some_and(|c| c.is_point(1e-4));
    match (shrunk(v0), shrunk(v1)) {
        (false, true) => Some(true),
        (true, false) => Some(false),
        _ => None,
    }
}
