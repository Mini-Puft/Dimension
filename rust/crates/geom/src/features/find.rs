//! Going over a body's faces, one kind of feature after another. What one step has used up the next leaves alone.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::f64::consts::{PI, TAU};

use indexmap::IndexMap;

use super::outside::is_chamfer_cone;
use super::*;
use crate::body::{Edge3, EdgeKind, Face3, axis_foot, canon_dir};
use crate::num::{self, general, key_nd};
use crate::vec::{add, cross, dot, mul, norm, sub, unit};

pub(super) struct Finder<'b> {
    pub body: &'b Body,
    pub found: FeatureSet,
    /// Faces that belong to a feature already.
    pub used: HashSet<String>,
    pub tol: f64,
}

pub(super) type AxisKey = ([i64; 3], [i64; 3]);

/// Equal for faces about one axis, whichever way each points.
pub(super) fn axis_key(point: Vec3, direction: Vec3) -> AxisKey {
    let d = canon_dir(direction);
    (d.map(|c| key_nd(c, 4)), axis_foot(point, d).map(|c| key_nd(c, 3)))
}

/// No minus sign on a zero.
pub(super) fn plus_zero(v: Vec3) -> Vec3 {
    v.map(|c| c + 0.0)
}

pub(super) fn square_to(a: Vec3, b: Vec3) -> bool {
    dot(a, b).abs() < 1e-6
}

fn parallel(a: Vec3, b: Vec3) -> bool {
    (dot(a, b).abs() - 1.0).abs() < 1e-6
}

pub(super) fn recognise(body: &Body) -> FeatureSet {
    let mut finder = Finder { body, found: FeatureSet::default(), used: HashSet::new(), tol: (body.size() * 1e-6).max(1e-4) };
    finder.holes();
    finder.slots();
    finder.outside();
    finder.bends();
    finder.fillets();
    finder.chamfers();
    finder.spheres();
    finder.cutouts();
    finder.inclined();
    finder.turned();
    finder.patterns();
    finder.keyseats();
    finder.found
}

impl<'b> Finder<'b> {
    /// Two sizes measured on different faces are the same within this.
    pub(super) fn near(&self) -> f64 {
        (self.tol * 10.0).max(1e-3)
    }

    fn free(&self, face: &Face3) -> bool {
        dimension_shape::limit::check();
        !self.used.contains(&face.id)
    }

    fn id(&self, letters: &str, index: usize) -> String {
        format!("{}{letters}{}", self.body.prefix, index + 1)
    }

    // ---- slots --------------------------------------------------------------------

    fn slots(&mut self) {
        let body = self.body;
        let halves: Vec<(&Face3, f64, Vec3, Vec3, Vec3)> = body
            .faces
            .values()
            .filter(|f| f.kind == FaceKind::Cylinder && f.internal && self.free(f) && (f.span - PI).abs() < 0.02)
            .filter_map(|f| f.axis_span().map(|s| (f, s.r0, s.axis, s.a0, s.a1)))
            .collect();
        let bucket = |radius: f64, axis: Vec3| (key_nd(radius, 2), canon_dir(axis).map(|c| key_nd(c, 4)));
        let mut buckets: HashMap<_, Vec<usize>> = HashMap::new();
        for (n, half) in halves.iter().enumerate() {
            buckets.entry(bucket(half.1, half.2)).or_default().push(n);
        }
        let mut taken = vec![false; halves.len()];
        let mut slots: Vec<Slot> = Vec::new();
        for (i, &(a, radius, axis, a0, a1)) in halves.iter().enumerate() {
            if taken[i] {
                continue;
            }
            for &j in &buckets[&bucket(radius, axis)] {
                let (b, b_radius, b_axis, b0, b1) = halves[j];
                if j == i || taken[j] || (radius - b_radius).abs() > self.tol * 10.0 || (dot(axis, b_axis).abs() - 1.0).abs() > 1e-6 {
                    continue;
                }
                let between = sub(b0, a0);
                let across = sub(between, mul(axis, dot(between, axis)));
                let gap = norm(across);
                if gap < self.tol {
                    continue;
                }
                let walls = |f: &Face3| -> BTreeSet<&String> { body.neighbours(f).into_iter().filter(|o| o.plane_normal().is_some_and(|n| square_to(n, axis))).map(|o| &o.id).collect() };
                let flats: Vec<String> = walls(a).intersection(&walls(b)).map(|id| id.to_string()).collect();
                let slot = if flats.len() < 2 {
                    self.arc_slot(a, b)
                } else {
                    let middle = |p, q| mul(add(p, q), 0.5);
                    Some(Slot {
                        id: String::new(),
                        width: 2.0 * radius,
                        length: gap + 2.0 * radius,
                        center: middle(middle(a0, a1), middle(b0, b1)),
                        axis: canon_dir(axis),
                        long_dir: unit(across),
                        faces: [a.id.clone(), b.id.clone()].into_iter().chain(flats).collect(),
                        kind: SlotKind::Slot,
                        depth: None,
                        over_shaft: None,
                        radius: None,
                        angle: None,
                        arc_center: None,
                    })
                };
                if let Some(slot) = slot {
                    slots.push(slot);
                    (taken[i], taken[j]) = (true, true);
                    break;
                }
            }
        }
        slots.sort_by_key(|s| (key_nd(s.width, 3), key_nd(s.length, 3), s.center.map(|c| key_nd(c, 3))));
        for (i, slot) in slots.iter_mut().enumerate() {
            slot.id = self.id("S", i);
            // The flat walls of a straight slot stay free: they may also bound something else.
            let own = if slot.kind == SlotKind::ArcSlot { slot.faces.len() } else { 2 };
            self.used.extend(slot.faces[..own].iter().cloned());
        }
        self.found.slots = slots;
    }

    /// A slot that curves about a centre: two half-round ends joined by two round walls on one axis, a slot width apart.
    fn arc_slot(&self, a: &Face3, b: &Face3) -> Option<Slot> {
        let body = self.body;
        let (end_a, end_b) = (a.axis_span()?, b.axis_span()?);
        let beside_b = body.neighbours(b);
        let walls: Vec<_> = body
            .neighbours(a)
            .into_iter()
            .filter(|f| f.kind == FaceKind::Cylinder && f.id != b.id && beside_b.iter().any(|o| o.id == f.id))
            .filter_map(|f| f.axis_span().map(|s| (f, s)))
            .filter(|(_, s)| parallel(s.axis, end_a.axis))
            .collect();
        let middle = |p, q| mul(add(p, q), 0.5);
        let axis = canon_dir(end_a.axis);
        for (inner, si) in &walls {
            for (outer, so) in &walls {
                if inner.internal || !outer.internal || axis_key(si.a0, si.axis) != axis_key(so.a0, so.axis) || (so.r0 - si.r0 - 2.0 * end_a.r0).abs() > self.near() {
                    continue;
                }
                let radius = (si.r0 + so.r0) / 2.0;
                let from_axis = |p: Vec3| {
                    let rel = sub(p, so.a0);
                    sub(rel, mul(axis, dot(rel, axis)))
                };
                let (mid_a, mid_b) = (middle(end_a.a0, end_a.a1), middle(end_b.a0, end_b.a1));
                if [mid_a, mid_b].into_iter().any(|m| (norm(from_axis(m)) - radius).abs() > self.near()) {
                    continue;
                }
                let toward = from_axis(outer.centroid); // the middle of the outer wall lies at the middle of the slot
                if norm(toward) < 1e-9 {
                    continue;
                }
                let on_axis = add(so.a0, mul(axis, dot(sub(middle(mid_a, mid_b), so.a0), axis)));
                return Some(Slot {
                    id: String::new(),
                    width: 2.0 * end_a.r0,
                    length: radius * outer.span,
                    center: add(on_axis, mul(unit(toward), radius)),
                    axis,
                    long_dir: unit(cross(axis, unit(toward))),
                    faces: [a, b, inner, outer].map(|f| f.id.clone()).to_vec(),
                    kind: SlotKind::ArcSlot,
                    depth: None,
                    over_shaft: None,
                    radius: Some(radius),
                    angle: Some(round_nd(outer.span.to_degrees(), 4)),
                    arc_center: Some(on_axis),
                });
            }
        }
        None
    }

    /// A slot cut into the outside of a turned part is a keyseat: note its depth and the size over the shaft.
    fn keyseats(&mut self) {
        let body = self.body;
        let Some(axis) = self.found.main_axis else { return };
        for slot in &mut self.found.slots {
            if dot(slot.axis, axis).abs() > 1e-6 {
                continue; // cut along the axis: not a keyseat
            }
            let around = slot.faces.iter().filter_map(|f| body.faces.get(f)).flat_map(|f| &f.edges).filter_map(|e| body.edges.get(e)).flat_map(|e| &e.faces);
            let mut around = around.filter_map(|f| body.faces.get(f));
            let Some(floor) = around.find(|f| f.plane_normal().is_some_and(|n| parallel(n, slot.axis))) else { continue };
            let along = dot(slot.center, axis);
            let hosts = self.found.diameters.iter().filter(|d| {
                let (a, b) = (dot(d.a0, axis), dot(d.a1, axis));
                parallel(d.axis, axis) && a.min(b) - 1e-6 <= along && along <= a.max(b) + 1e-6
            });
            let Some(od) = num::max_by(hosts, |d| d.diameter) else { continue };
            let offset = sub(floor.centroid, od.a0);
            let from_axis = dot(sub(offset, mul(axis, dot(offset, axis))), slot.axis).abs();
            if from_axis >= od.diameter / 2.0 - 1e-6 {
                continue;
            }
            slot.kind = SlotKind::Keyseat;
            slot.depth = Some(round_nd(od.diameter / 2.0 - from_axis, 4));
            slot.over_shaft = Some(round_nd(od.diameter / 2.0 + from_axis, 4));
        }
    }

    // ---- fillets, bends -----------------------------------------------------------

    fn bends(&mut self) {
        let mut groups: IndexMap<AxisKey, Vec<&Face3>> = IndexMap::new();
        for face in self.body.faces.values().filter(|f| f.kind == FaceKind::Cylinder && f.span < 0.95 * TAU && self.free(f)) {
            if let Some(s) = face.axis_span() {
                groups.entry(axis_key(s.a0, s.axis)).or_default().push(face);
            }
        }
        let mut bends: Vec<Bend> = Vec::new();
        for faces in groups.values() {
            let sized = |internal: bool| faces.iter().filter(move |f| f.internal == internal).filter_map(|f| f.axis_span().map(|s| (f, s.r0, norm(sub(s.a1, s.a0)))));
            for (a, inside, length) in sized(true) {
                let fits = sized(false).find(|&(b, outside, other_length)| {
                    let thickness = outside - inside;
                    outside > inside + self.tol
                        && (a.span - b.span).abs() <= 0.02
                        && (length - other_length).abs() <= self.near()
                        && thickness <= 0.25 * self.body.size()
                        && length >= 2.0 * thickness
                });
                if let Some((b, outside, _)) = fits {
                    self.used.extend([a.id.clone(), b.id.clone()]);
                    bends.push(Bend { id: String::new(), inside_radius: inside, thickness: outside - inside, angle: a.span.to_degrees(), faces: vec![a.id.clone(), b.id.clone()] });
                }
            }
        }
        bends.sort_by_cached_key(|b| (key_nd(b.inside_radius, 3), b.faces.clone()));
        for (i, bend) in bends.iter_mut().enumerate() {
            bend.id = self.id("B", i);
        }
        if !bends.is_empty() {
            let mut thick: Vec<f64> = bends.iter().map(|b| b.thickness).collect();
            thick.sort_by(f64::total_cmp);
            self.found.sheet_thickness = Some(round_nd(thick[thick.len() / 2], 4));
        }
        self.found.bends = bends;
    }

    fn fillets(&mut self) {
        let mut groups: IndexMap<(i64, bool), Vec<&Face3>> = IndexMap::new();
        for face in self.body.faces.values().filter(|f| self.free(f)) {
            let rounds = face.kind == FaceKind::Torus || (face.kind == FaceKind::Cylinder && face.span < 0.95 * TAU);
            if let (true, Some(radius)) = (rounds, face.radius) {
                groups.entry((key_nd(radius, 3), face.internal)).or_default().push(face);
            }
        }
        groups.sort_unstable_keys();
        let mut fillets = Vec::new();
        for ((_, concave), faces) in groups {
            let ids: Vec<String> = faces.iter().map(|f| f.id.clone()).collect();
            self.used.extend(ids.iter().cloned());
            fillets.push(Fillet { id: self.id("R", fillets.len()), radius: round_nd(faces[0].radius.unwrap_or(0.0), 3), concave, count: faces.len(), faces: ids, kind: "fillet" });
        }
        self.found.fillets = fillets;
    }

    // ---- chamfers -----------------------------------------------------------------

    fn chamfers(&mut self) {
        let body = self.body;
        // A turned chamfer cut into pieces (across the teeth of a spline, or by flats) is one chamfer: its pieces are
        // put together first, and count when they make a full round or equal arcs equally spaced.
        let mut rings: IndexMap<_, Vec<&Face3>> = IndexMap::new();
        for face in body.faces.values().filter(|f| f.kind == FaceKind::Cone && self.free(f)) {
            let Some(s) = face.axis_span() else { continue };
            let d = canon_dir(s.axis);
            let (mut t0, mut t1, mut r0, mut r1) = (dot(s.a0, d), dot(s.a1, d), s.r0, s.r1);
            if t0 > t1 {
                (t0, t1, r0, r1) = (t1, t0, r1, r0);
            }
            rings.entry((axis_key(s.a0, s.axis), [t0, t1, r0, r1].map(|v| key_nd(v, 3)))).or_default().push(face);
        }
        // By the first face of each ring, all its faces.
        let mut ring_of: HashMap<&str, Vec<String>> = HashMap::new();
        for faces in rings.values() {
            let ids: Vec<String> = faces.iter().map(|f| f.id.clone()).collect();
            let Some(s) = faces[0].axis_span() else { continue };
            if num::sum(faces.iter().map(|f| f.span)) >= 0.95 * TAU || self.is_ring(&ids, s.a0, canon_dir(s.axis)) {
                ring_of.insert(&faces[0].id, ids);
            }
        }
        let mut items: IndexMap<(ChamferKind, i64, i64), Chamfer> = IndexMap::new();
        for face in body.faces.values() {
            if !self.free(face) {
                continue;
            }
            let chamfer = match face.kind {
                FaceKind::Plane => self.flat_chamfer(face),
                FaceKind::Cone => ring_of.get(face.id.as_str()).and_then(|ring| turned_chamfer(face, ring)),
                _ => None,
            };
            let Some(chamfer) = chamfer else { continue };
            self.used.extend(chamfer.faces.iter().cloned());
            let key = (chamfer.kind, key_nd(chamfer.size, 3), key_nd(chamfer.size2, 3));
            if let Some(same) = items.get_mut(&key) {
                same.count += 1;
                same.faces.extend(chamfer.faces);
            } else {
                items.insert(key, chamfer);
            }
        }
        items.sort_unstable_keys();
        self.found.chamfers = items.into_values().enumerate().map(|(i, c)| Chamfer { id: self.id("C", i), ..c }).collect();
    }

    fn flat_chamfer(&self, face: &Face3) -> Option<Chamfer> {
        let body = self.body;
        let every: Vec<&Edge3> = face.edges.iter().filter_map(|e| body.edges.get(e)).collect();
        let mut lines: Vec<&Edge3> = every.iter().copied().filter(|e| e.kind == EdgeKind::Line).collect();
        // Two long straight sides; the ends may be straight, or curved where the chamfer runs into a rounded corner.
        if every.len() != 4 || lines.len() < 2 {
            return None;
        }
        lines.sort_by(|a, b| num::order(&b.length, &a.length));
        let (e1, e2) = (lines[0], lines[1]);
        let d1 = unit(sub(e1.p1, e1.p0));
        let d2 = unit(sub(e2.p1, e2.p0));
        if (dot(d1, d2).abs() - 1.0).abs() > 1e-6 {
            return None;
        }
        if lines.len() == 4 && (e1.length - e2.length).abs() > (self.tol * 10.0).max(1e-3 * e1.length) {
            return None; // with square ends the two sides are equal; rounded ends shorten one more than the other
        }
        let between = sub(e2.mid, e1.mid);
        let width = norm(sub(between, mul(d1, dot(between, d1))));
        if width < self.tol || width > 0.5 * e1.length || width > 0.12 * body.size() {
            return None;
        }
        let beside = |edge: &Edge3| edge.faces.iter().filter(|f| **f != face.id).find_map(|f| body.faces.get(f)).and_then(Face3::plane_normal);
        let (own, na, nb) = (face.normal?, beside(e1)?, beside(e2)?);
        let (ca, cb) = (dot(own, na), dot(own, nb));
        if ca < 0.05 || cb < 0.05 || dot(na, nb).abs() > 0.95 {
            return None;
        }
        let (size, size2, angle) = if dot(na, nb).abs() > 0.02 {
            // Not a right-angle corner: give the face width and its angle to the first side.
            (width, width, ca.clamp(-1.0, 1.0).acos())
        } else {
            let (leg_a, leg_b) = (width * ca, width * cb);
            let (lo, hi) = (leg_a.min(leg_b), leg_a.max(leg_b));
            (lo, hi, hi.atan2(lo))
        };
        Some(Chamfer { id: String::new(), size: round_nd(size, 4), size2: round_nd(size2, 4), angle: round_nd(angle.to_degrees(), 2), kind: ChamferKind::Flat, faces: vec![face.id.clone()], count: 1 })
    }

    // ---- overall character -----------------------------------------------------------

    /// Call the part turned when most of its surface is revolved about one axis.
    fn turned(&mut self) {
        let faces = || self.body.faces.values();
        let revolved = |f: &&Face3| matches!(f.kind, FaceKind::Cylinder | FaceKind::Cone | FaceKind::Torus) && f.span >= 0.95 * TAU;
        let key_of = |f: &Face3| f.a0.or(f.origin).zip(f.axis).map(|(at, axis)| (axis_key(at, axis), axis));
        let mut score: IndexMap<AxisKey, (Vec3, f64)> = IndexMap::new();
        let mut total = 0.0;
        for face in faces() {
            total += face.area;
            if let (true, Some((key, axis))) = (revolved(&face), key_of(face)) {
                score.entry(key).or_insert_with(|| (round4(canon_dir(axis)), 0.0)).1 += face.area;
            }
        }
        let Some((key, (axis, area))) = num::max_by(score, |(_, (_, area))| *area) else { return };
        if total <= 0.0 {
            return;
        }
        if area / total > 0.15 {
            self.found.main_axis = Some(axis);
        }
        let flat = num::sum(faces().filter(|f| f.plane_normal().is_some_and(|n| parallel(n, axis))).map(|f| f.area));
        // Turned means the outside is round about the axis. A flat plate with a hole in it has round faces about the
        // hole's axis and flat faces square to it as well, but nothing round on its outside.
        let outside = faces().filter(revolved).any(|f| !f.internal && key_of(f).is_some_and(|(k, _)| k == key));
        if (area + flat) / total > 0.8 && outside {
            self.found.turned_axis = Some(axis);
        }
    }

    // ---- spheres, cutouts, sloping faces ---------------------------------------------------------

    fn spheres(&mut self) {
        let mut groups: IndexMap<_, Vec<(&Face3, Vec3, f64)>> = IndexMap::new();
        for face in self.body.faces.values().filter(|f| f.kind == FaceKind::Sphere) {
            if let (Some(origin), Some(radius)) = (face.origin, face.radius.filter(|&r| r != 0.0)) {
                groups.entry((origin.map(|c| key_nd(c, 3)), key_nd(radius, 3), face.internal)).or_default().push((face, origin, radius));
            }
        }
        let mut spheres = Vec::new();
        for ((_, _, concave), faces) in groups {
            let (_, center, radius) = faces[0];
            let share = num::sum(faces.iter().map(|f| f.0.area)) / (2.0 * TAU * radius * radius);
            // Most of a ball is given by its diameter, a cap of one by its radius (Y14.5 S⌀ and SR).
            let callout = if share >= 0.5 { format!("S⌀{}", general(round_nd(2.0 * radius, 4))) } else { format!("SR{}", general(round_nd(radius, 4))) };
            let ids: Vec<String> = faces.iter().map(|f| f.0.id.clone()).collect();
            self.used.extend(ids.iter().cloned());
            spheres.push(Sphere { id: String::new(), diameter: 2.0 * radius, radius, center, concave, callout, faces: ids });
        }
        spheres.sort_by_key(|s| (key_nd(s.diameter, 3), s.concave, s.center.map(|c| key_nd(c, 3))));
        for (i, sphere) in spheres.iter_mut().enumerate() {
            sphere.id = self.id("SP", i);
        }
        self.found.spheres = spheres;
    }

    /// Rectangular openings and pockets: four flat walls in a ring, each pair facing the other across the gap.
    ///
    /// The corners may be sharp or rounded with one radius. A ring closed at one end is a pocket, one open at both is cut through.
    fn cutouts(&mut self) {
        let body = self.body;
        let walls: IndexMap<&str, Wall> = body
            .faces
            .values()
            .filter(|f| self.free(f))
            .filter_map(|face| Some((face.id.as_str(), Wall { face, normal: face.plane_normal()?, origin: face.origin? })))
            .collect();
        // For each wall the walls next to it, with the radius of the corner between them (0 when sharp).
        let mut joined: IndexMap<&str, IndexMap<&str, f64>> = IndexMap::new();
        for (&id, wall) in &walls {
            let next: &mut IndexMap<&str, f64> = joined.entry(id).or_default();
            for other in body.neighbours(wall.face) {
                if walls.get(other.id.as_str()).is_some_and(|o| square_to(o.normal, wall.normal)) {
                    next.insert(&other.id, 0.0);
                } else if let (FaceKind::Cylinder, true, Some(axis), Some(radius)) = (other.kind, other.internal, other.axis, other.radius)
                    && other.span < 0.3 * TAU
                    && square_to(axis, wall.normal)
                {
                    // A rounded inside corner leads on to the next wall.
                    for far in body.neighbours(other) {
                        if far.id != id && walls.get(far.id.as_str()).is_some_and(|o| square_to(o.normal, wall.normal) && square_to(o.normal, axis)) {
                            next.entry(&far.id).or_insert(radius);
                        }
                    }
                }
            }
        }
        let mut seen: HashSet<[&str; 4]> = HashSet::new();
        let mut cutouts: Vec<Cutout> = Vec::new();
        for (&a_id, a) in &walls {
            for (&c_id, &r1) in &joined[a_id] {
                for (&b_id, &r2) in &joined[c_id] {
                    if b_id == a_id {
                        continue;
                    }
                    let (b, c) = (&walls[b_id], &walls[c_id]);
                    let Some(gap_ab) = self.faces_across(a, b) else { continue };
                    for (&d_id, &r3) in &joined[b_id] {
                        if d_id == a_id || d_id == c_id {
                            continue;
                        }
                        let Some(&r4) = joined[d_id].get(a_id) else { continue };
                        let d = &walls[d_id];
                        let Some(gap_cd) = self.faces_across(c, d) else { continue };
                        let mut ring = [a_id, b_id, c_id, d_id];
                        ring.sort_unstable();
                        if seen.insert(ring) {
                            cutouts.extend(self.cutout([a, b, c, d], [gap_ab, gap_cd], &[r1, r2, r3, r4], ring));
                        }
                    }
                }
            }
        }
        cutouts.sort_by(|a, b| num::order(&(a.size, a.center.map(|x| key_nd(x, 3))), &(b.size, b.center.map(|x| key_nd(x, 3)))));
        for (i, item) in cutouts.iter_mut().enumerate() {
            item.id = self.id("K", i);
        }
        self.found.cutouts = cutouts;
    }

    /// The gap between two walls that face each other, None when they do not.
    fn faces_across(&self, a: &Wall, b: &Wall) -> Option<f64> {
        let gap = dot(sub(b.origin, a.origin), a.normal);
        (dot(a.normal, b.normal) <= -1.0 + 1e-6 && gap > self.tol).then_some(gap)
    }

    /// The opening between two pairs of facing walls (a with b, c with d), None when it is closed all round.
    fn cutout(&self, walls: [&Wall; 4], gaps: [f64; 2], corners: &[f64], ring: [&str; 4]) -> Option<Cutout> {
        let body = self.body;
        let [a, b, c, d] = walls;
        let axis = canon_dir(cross(a.normal, c.normal));
        let mut sides = [(canon_dir(a.normal), gaps[0]), (canon_dir(c.normal), gaps[1])];
        sides.sort_by_key(|side| side.0.map(|x| -key_nd(x, 6)));
        let mut center: Vec3 = std::array::from_fn(|i| num::sum(walls.iter().map(|w| w.face.centroid[i])) / 4.0);
        for (way, _) in sides {
            // Midway between each pair of walls, wherever their centroids are.
            let pair = if parallel(way, a.normal) { (a, b) } else { (c, d) };
            center = add(center, mul(way, (dot(pair.0.origin, way) + dot(pair.1.origin, way)) / 2.0 - dot(center, way)));
        }
        let ends = walls.iter().flat_map(|w| &w.face.edges).filter_map(|e| body.edges.get(e)).flat_map(|e| [e.p0, e.p1]);
        let (lo, hi) = ends.map(|p| dot(p, axis)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), t| (lo.min(t), hi.max(t)));
        if lo > hi {
            return None;
        }
        // Open at both ends of its walls: cut through. Closed at one: a pocket, as deep as its walls.
        // Tried at the middle and towards the four corners: a floor may have a hole in its middle.
        let eps = (body.size() * 1e-4).max(1e-3);
        let closed = |t: f64| {
            [(0.0, 0.0), (1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)].into_iter().any(|(i, j)| {
                let spot = add(center, add(mul(sides[0].0, i * 0.4 * sides[0].1), mul(sides[1].0, j * 0.4 * sides[1].1)));
                body.is_inside(add(spot, mul(axis, t - dot(spot, axis))), Some(&a.face.id))
            })
        };
        let (closed_lo, closed_hi) = (closed(lo - eps), closed(hi + eps));
        if closed_lo && closed_hi {
            return None; // a cavity, not something to dimension from outside
        }
        let through = !closed_lo && !closed_hi;
        let mut radii: Vec<f64> = corners.iter().filter(|&&r| r != 0.0).map(|&r| round_nd(r, 4)).collect();
        radii.sort_by(f64::total_cmp);
        radii.dedup();
        Some(Cutout {
            id: String::new(),
            size: sides.map(|s| round_nd(s.1, 4)),
            directions: sides.map(|s| plus_zero(round4(s.0))),
            center,
            axis,
            through,
            depth: (!through).then(|| round_nd(hi - lo, 4)),
            corner_radius: if let [radius] = radii[..] { Some(radius) } else { None },
            faces: ring.map(String::from).to_vec(),
        })
    }

    /// Flat faces that are not square to the main directions: what needs an angle, a slope or an auxiliary view.
    fn inclined(&mut self) {
        let body = self.body;
        let mut groups: IndexMap<[i64; 3], Vec<(&Face3, Vec3)>> = IndexMap::new();
        for face in body.faces.values().filter(|f| self.free(f)) {
            let Some(normal) = face.plane_normal() else { continue };
            // Square to a main direction when all but one component vanish.
            if normal.iter().filter(|c| c.abs() < 1e-4).count() < 2 {
                groups.entry(canon_dir(normal).map(|c| key_nd(c, 5))).or_default().push((face, normal));
            }
        }
        let in_holes: HashSet<&String> = self.found.holes.iter().flat_map(|h| &h.faces).collect();
        let mut out: Vec<InclinedFace> = Vec::new();
        for mut faces in groups.into_values() {
            // The floor of a counterbore or the shoulder inside a hole drilled at an angle belongs to the hole.
            faces.retain(|(f, _)| {
                let mut edges = f.edges.iter().filter_map(|e| body.edges.get(e));
                f.edges.is_empty() || !edges.all(|e| e.faces.iter().any(|o| *o != f.id && in_holes.contains(o)))
            });
            let Some(&(_, normal)) = faces.first() else { continue };
            let n = canon_dir(normal);
            let views: Vec<(EdgeView, f64)> = (0..3).filter_map(|k| edge_view(n, k)).collect();
            let gentlest = num::min_by(views.iter().filter(|(v, _)| v.slope.is_some()), |(_, small)| *small).and_then(|(v, _)| v.slope.clone());
            let square = |h: &&Hole| parallel(h.direction, n) && faces.iter().any(|(f, _)| f.origin.is_some_and(|o| dot(sub(h.entry, o), n).abs() < 1e-4));
            out.push(InclinedFace {
                id: String::new(),
                normal: n,
                count: faces.len(),
                area: round_nd(num::sum(faces.iter().map(|(f, _)| f.area)), 3),
                angles: views.into_iter().map(|(v, _)| v).collect(),
                slope: gentlest,
                holes: self.found.holes.iter().filter(square).map(|h| h.id.clone()).collect(),
                faces: faces.iter().map(|(f, _)| f.id.clone()).collect(),
            });
        }
        out.sort_by(|a, b| num::order(&(-a.area, a.normal), &(-b.area, b.normal)));
        for (i, item) in out.iter_mut().enumerate() {
            item.id = self.id("IF", i);
        }
        self.found.inclined = out;
    }
}

/// A flat face that may be a side of a rectangular opening.
struct Wall<'b> {
    face: &'b Face3,
    normal: Vec3,
    origin: Vec3,
}

fn turned_chamfer(face: &Face3, ring: &[String]) -> Option<Chamfer> {
    let s = face.axis_span()?;
    let (length, radial) = (norm(sub(s.a1, s.a0)), (s.r0 - s.r1).abs());
    is_chamfer_cone(length, radial, s.r0.max(s.r1)).then(|| Chamfer {
        id: String::new(),
        size: round_nd(length, 4),
        size2: round_nd(radial, 4),
        angle: round_nd(radial.atan2(length).to_degrees(), 2),
        kind: ChamferKind::Turned,
        faces: ring.to_vec(),
        count: 1,
    })
}

/// Seen along main direction `k` the trace of a face with normal `n` is a line in the plane of the other two
/// directions: its slope there, and the smaller of its two angles. None when it is square to one of them.
fn edge_view(n: Vec3, k: usize) -> Option<(EdgeView, f64)> {
    const NAMES: [&str; 3] = ["X", "Y", "Z"];
    let (i, j) = ((k + 1) % 3, (k + 2) % 3);
    let (a, b) = (n[i].abs(), n[j].abs());
    if a < 1e-4 || b < 1e-4 {
        return None;
    }
    let to_i = a.atan2(b).to_degrees(); // angle between the trace and main direction i
    let small = to_i.min(90.0 - to_i);
    let mut to = [None; 3];
    to[i] = Some(round_nd(to_i, 3));
    to[j] = Some(round_nd(90.0 - to_i, 3));
    let slope = (small < 6.0).then(|| format!("1:{}", general(round_nd(1.0 / small.to_radians().tan(), 2))));
    Some((EdgeView { seen_along: NAMES[k], edge_view: n[k].abs() < 1e-4, to_x: to[0], to_y: to[1], to_z: to[2], slope }, small))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimension_shape::Shape;

    const Z: Vec3 = [0.0, 0.0, 1.0];
    const X: Vec3 = [1.0, 0.0, 0.0];

    fn block(origin: Vec3, size: Vec3) -> Shape {
        Shape::block(origin, Z, X, size).unwrap()
    }

    #[test]
    fn a_window_and_a_pocket() {
        let part = block([0.0; 3], [100.0, 60.0, 10.0]).cut(&block([10.0, 10.0, -1.0], [20.0, 30.0, 12.0])).unwrap().cut(&block([50.0, 10.0, 6.0], [30.0, 20.0, 5.0])).unwrap();
        let found = recognise(&Body::new(part, "").unwrap());
        assert_eq!(found.cutouts.len(), 2);
        let (window, pocket) = (&found.cutouts[0], &found.cutouts[1]);
        assert_eq!((window.size, window.through, window.depth), ([20.0, 30.0], true, None));
        assert_eq!((pocket.size, pocket.through, pocket.depth, pocket.id.as_str()), ([30.0, 20.0], false, Some(4.0), "K2"));
        assert_eq!(found.turned_axis, None);
        let summary = found.summary();
        assert_eq!(summary["cutouts"][1]["through"], false);
        assert!(summary["cutouts"][0].get("faces").is_none() && summary["cutouts"][0].get("depth").is_none());
    }

    #[test]
    fn a_sloping_block_tells_its_angles() {
        let tilt = 3f64.to_radians();
        let part = Shape::block([0.0; 3], [tilt.sin(), 0.0, tilt.cos()], [tilt.cos(), 0.0, -tilt.sin()], [50.0, 20.0, 10.0]).unwrap();
        let found = recognise(&Body::new(part, "").unwrap());
        assert_eq!(found.inclined.len(), 2);
        let top = &found.inclined[0];
        assert_eq!((top.count, top.slope.as_deref(), top.angles.len()), (2, Some("1:19.08"), 1));
        assert_eq!((top.angles[0].seen_along, top.angles[0].to_x, top.angles[0].to_z), ("Y", Some(3.0), Some(87.0)));
    }

    #[test]
    fn a_cut_corner_is_a_chamfer() {
        let h = 0.5f64.sqrt();
        let part = block([0.0; 3], [40.0, 30.0, 20.0]);
        let tool = Shape::half_space([38.0, 0.0, 20.0], [h, 0.0, h], 500.0, true).unwrap();
        let found = recognise(&Body::new(part.cut(&tool).unwrap(), "").unwrap());
        assert_eq!(found.chamfers.len(), 1);
        let c = &found.chamfers[0];
        assert_eq!((c.size, c.size2, c.angle, c.kind), (2.0, 2.0, 45.0, ChamferKind::Flat));
        assert!(matches!(found.find("C1"), Some(Feature::Chamfer(_))) && found.find("X9").is_none());
    }
}
