//! Outside diameters, tapers, splines.

use std::cmp::Reverse;
use std::f64::consts::TAU;

use indexmap::IndexMap;

use super::find::{Finder, axis_key, square_to};
use super::holes::steps_round;
use super::*;
use crate::body::{AxisSpan, Face3, canon_dir};
use crate::num::{self, key_nd, modulo};
use crate::vec::{cross, dot, mul, norm, sub, unit};

impl<'b> Finder<'b> {
    pub(super) fn outside(&mut self) {
        struct Merged<'f> {
            face: &'f Face3,
            whole: AxisSpan,
            span: f64,
            faces: Vec<String>,
        }
        let mut merged: IndexMap<_, Merged> = IndexMap::new();
        for face in self.body.faces.values() {
            let Some(s) = face.axis_span() else { continue };
            if self.used.contains(&face.id) || face.internal {
                continue;
            }
            let axis = canon_dir(s.axis);
            let (t0, t1) = (dot(s.a0, axis), dot(s.a1, axis));
            let s = if t0 > t1 { AxisSpan { axis, a0: s.a1, a1: s.a0, r0: s.r1, r1: s.r0 } } else { AxisSpan { axis, ..s } };
            let key = (face.kind, axis_key(s.a0, s.axis), [s.r0, s.r1, t0.min(t1), t0.max(t1)].map(|v| key_nd(v, 3)));
            let item = merged.entry(key).or_insert_with(|| Merged { face, whole: s, span: 0.0, faces: Vec::new() });
            item.span += face.span;
            item.faces.push(face.id.clone());
        }
        let (mut full, mut tapers, mut broken) = (Vec::new(), Vec::new(), Vec::new());
        for Merged { face, whole, span, faces } in merged.into_values() {
            let length = norm(sub(whole.a1, whole.a0));
            let (AxisSpan { axis, a0, a1, r0, r1 }, cylinder) = (whole, face.kind == FaceKind::Cylinder);
            let used = faces.clone();
            let mut od = OutsideDiameter { id: String::new(), diameter: 2.0 * r0, a0, a1, length, axis, faces, pieces: None, flats: None, spline: None };
            if span < 0.95 * TAU {
                // Not a full round. More than half of one, or equal arcs equally spaced about the axis (what spanner
                // flats or the teeth of a spline leave), is still a diameter of the part; a lone corner round is not.
                if !cylinder || length <= self.tol || !(span > 0.51 * TAU || self.is_ring(&od.faces, a0, axis)) {
                    continue;
                }
                od.pieces = Some(od.faces.len());
                od.flats = self.flats(&od);
                broken.push(od);
            } else if cylinder {
                full.push(od);
            } else if is_chamfer_cone(length, (r0 - r1).abs(), r0.max(r1)) {
                continue; // short cone: looked at again as a chamfer
            } else {
                tapers.push(Taper { id: String::new(), d0: 2.0 * r0, d1: 2.0 * r1, length, included_angle: (2.0 * face.half_angle.unwrap_or(0.0)).to_degrees(), faces: od.faces });
            }
            self.used.extend(used);
        }
        // Interrupted diameters are numbered after the full ones, so the full ones keep the numbers they always had.
        for list in [&mut full, &mut broken] {
            let key = |o: &OutsideDiameter| (o.axis.map(|c| key_nd(c, 3)), key_nd(dot(o.a0, o.axis), 3), o.diameter);
            list.sort_by(|a, b| num::order(&key(a), &key(b)));
        }
        full.append(&mut broken);
        for (i, od) in full.iter_mut().enumerate() {
            od.id = format!("{}D{}", self.body.prefix, i + 1);
        }
        for (i, taper) in tapers.iter_mut().enumerate() {
            taper.id = format!("{}T{}", self.body.prefix, i + 1);
        }
        self.found.diameters = full;
        self.found.tapers = tapers;
        self.splines();
    }

    /// Are these pieces of one round surface equal arcs, equally spaced about its axis (two or more)?
    pub(super) fn is_ring(&self, ids: &[String], origin: Vec3, d: Vec3) -> bool {
        let faces: Vec<&Face3> = ids.iter().filter_map(|id| self.body.faces.get(id)).collect();
        let n = faces.len();
        if n < 2 {
            return false;
        }
        let (lo, hi) = faces.iter().map(|f| f.span).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), s| (lo.min(s), hi.max(s)));
        if hi - lo > 0.02 * hi {
            return false;
        }
        let radials: Vec<Vec3> = faces.iter().map(|f| sub(f.centroid, origin)).map(|rel| sub(rel, mul(d, dot(rel, d)))).collect();
        if radials.iter().any(|&r| norm(r) < 1e-9) {
            return false;
        }
        let u = unit(radials[0]);
        let v = cross(d, u);
        let mut angles: Vec<f64> = radials.iter().map(|&r| modulo(dot(r, v).atan2(dot(r, u)).to_degrees(), 360.0)).collect();
        angles.sort_by(f64::total_cmp);
        steps_round(&angles).iter().all(|step| (step - 360.0 / n as f64).abs() < 0.5)
    }

    /// Flats cut into a diameter: flat faces along the axis that face outward, nearer the axis than the round.
    fn flats(&self, od: &OutsideDiameter) -> Option<Flats> {
        let mut seen: Vec<(Vec3, f64)> = Vec::new();
        for other in od.faces.iter().filter_map(|id| self.body.faces.get(id)).flat_map(|f| self.body.neighbours(f)) {
            let (Some(normal), Some(origin)) = (other.plane_normal(), other.origin) else { continue };
            let reach = dot(sub(origin, od.a0), normal); // distance of the flat from the axis
            let rel = sub(other.centroid, od.a0);
            let radial = sub(rel, mul(od.axis, dot(rel, od.axis)));
            if dot(normal, od.axis).abs() > 1e-6 || reach <= 1e-6 || reach >= od.diameter / 2.0 - 1e-6 || norm(radial) < 1e-9 || dot(unit(radial), normal) < 0.9 {
                continue; // the side of a tooth or of a keyseat, not a flat
            }
            if seen.iter().all(|s| dot(normal, s.0) < 1.0 - 1e-6) {
                seen.push((normal, reach));
            }
        }
        if seen.is_empty() {
            return None;
        }
        let tidy = |mut list: Vec<f64>| {
            list.sort_by(f64::total_cmp);
            list.dedup();
            list
        };
        let opposite = seen.iter().enumerate().flat_map(|(i, a)| seen[i + 1..].iter().filter(|b| dot(a.0, b.0) < -1.0 + 1e-6).map(|b| round_nd(a.1 + b.1, 4)));
        Some(match tidy(opposite.collect())[..] {
            [across] => Flats { count: seen.len(), across: Some(across), from_axis: Vec::new() },
            _ => Flats { count: seen.len(), across: None, from_axis: tidy(seen.iter().map(|s| round_nd(s.1, 4)).collect()) },
        })
    }

    /// Two interrupted diameters on one axis with the same number of arcs, one inside the other: teeth and the spaces between.
    fn splines(&mut self) {
        let body = self.body;
        let mut splines: Vec<Spline> = Vec::new();
        let broken: Vec<usize> = self.found.diameters.iter().enumerate().filter(|(_, o)| o.pieces.is_some_and(|n| n >= 4)).map(|(n, _)| n).collect();
        let mut largest_first = broken.clone();
        largest_first.sort_by(|&a, &b| num::order(&Reverse(self.found.diameters[a].diameter), &Reverse(self.found.diameters[b].diameter)));
        for tip_at in largest_first {
            let tip = &self.found.diameters[tip_at];
            if tip.spline.is_some() {
                continue;
            }
            let ends = |o: &OutsideDiameter| {
                let (a, b) = (dot(o.a0, o.axis), dot(o.a1, o.axis));
                (a.min(b), a.max(b))
            };
            let (lo, hi) = ends(tip);
            let fits = |root: &OutsideDiameter| {
                let (r_lo, r_hi) = ends(root);
                root.spline.is_none()
                    && root.pieces == tip.pieces
                    && root.diameter < tip.diameter - self.tol
                    && axis_key(root.a0, root.axis) == axis_key(tip.a0, tip.axis)
                    && hi.min(r_hi) - lo.max(r_lo) > self.tol
            };
            let Some(root_at) = broken.iter().copied().find(|&n| n != tip_at && fits(&self.found.diameters[n])) else { continue };
            let root = &self.found.diameters[root_at];
            let (r_lo, r_hi) = ends(root);
            let id = format!("{}SPL{}", body.prefix, splines.len() + 1);
            let teeth = tip.pieces.unwrap_or(0);
            let flanks = |face: &String| -> Vec<&'b Face3> {
                let near = body.faces.get(face).map(|f| body.neighbours(f)).unwrap_or_default();
                near.into_iter().filter(|f| f.plane_normal().is_some_and(|n| square_to(n, tip.axis))).collect()
            };
            // Straight-sided teeth: the two flat flanks of one tooth are parallel, and their distance apart is its width.
            let mut tooth_width = None;
            let of_one_tooth = flanks(&tip.faces[0]);
            for (i, a) in of_one_tooth.iter().enumerate() {
                for b in &of_one_tooth[i + 1..] {
                    if let (Some(na), Some(nb), Some(oa), Some(ob)) = (a.normal, b.normal, a.origin, b.origin)
                        && dot(na, nb) < -1.0 + 1e-6
                    {
                        tooth_width = Some(round_nd(dot(sub(ob, oa), na).abs(), 4));
                    }
                }
            }
            let mut faces: Vec<String> = tip.faces.iter().chain(&root.faces).cloned().collect();
            // The flanks belong to the spline: they are not sloping faces of the part to be dimensioned one by one.
            for flank in tip.faces.iter().flat_map(flanks) {
                if body.neighbours(flank).iter().any(|o| root.faces.contains(&o.id)) {
                    faces.push(flank.id.clone());
                    self.used.insert(flank.id.clone());
                }
            }
            splines.push(Spline {
                id: id.clone(),
                teeth,
                diameter_over_teeth: tip.diameter,
                root_diameter: root.diameter,
                length: hi.max(r_hi) - lo.min(r_lo),
                axis: tip.axis,
                tooth_width,
                diameters: [tip.id.clone(), root.id.clone()],
                faces,
            });
            self.found.diameters[tip_at].spline = Some(format!("over the {teeth} teeth of {id}"));
            self.found.diameters[root_at].spline = Some(format!("root of {id}"));
        }
        self.found.splines = splines;
    }
}

/// A cone is an edge chamfer when it is short one way and not long the other; a long or wide cone is a taper.
pub(super) fn is_chamfer_cone(length: f64, radial: f64, big: f64) -> bool {
    let short = length <= (0.24 * big).max(0.6) || radial <= 0.12 * big;
    short && length.max(radial) <= (0.5 * big).max(5.0)
}
