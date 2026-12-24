//! Which holes the drawing gives a size, and which a place.

use std::collections::{HashMap, HashSet};

use dimension_geom::features::{Hole, Pattern};
use dimension_geom::vec::{Vec3, cross, dot, mul, sub, unit};

use super::{Look, close, has};

/// The part of a direction that is square to a hole's axis (None when it runs along the axis).
fn square_to(way: Vec3, axis: Vec3) -> Option<Vec3> {
    let out = sub(way, mul(axis, dot(way, axis)));
    (dot(out, out) > 1e-6).then(|| unit(out))
}

/// Do these directions fix a point in the plane square to the hole, that is, are two of them not parallel?
fn two_ways(ways: &[Vec3]) -> bool {
    let apart = |a: Vec3, b: Vec3| dot(cross(a, b), cross(a, b)) > 1e-6;
    ways.iter().enumerate().any(|(i, &a)| ways[i + 1..].iter().any(|&b| apart(a, b)))
}

fn parallel(a: Vec3, b: Vec3) -> bool {
    (dot(a, b).abs() - 1.0).abs() < 1e-6
}

/// How far a point may lie off a line and count as on it, squared.
fn off_line(from: Vec3, to: Vec3, axis: Vec3) -> f64 {
    let off = cross(sub(to, from), axis);
    dot(off, off)
}

fn same_axis(a: &Hole, b: &Hole) -> bool {
    off_line(a.entry, b.entry, a.direction) < 1e-8 && parallel(a.direction, b.direction)
}

impl<'a> Look<'a> {
    /// Holes: a size and a position.
    pub(super) fn holes(&mut self) {
        let (features, given) = (&self.model.features, self.given);
        let spoken = self.spoken_for();
        let mut in_place = self.in_place();
        let mut groups: Vec<(&Pattern, Vec<&Hole>)> = vec![];
        for pattern in &features.patterns {
            let holes: Vec<&Hole> = pattern.holes.iter().filter_map(|id| features.hole(id)).collect();
            if holes.is_empty() {
                continue;
            }
            // The callout names the bolt circle, or its diameter is given.
            if pattern.bolt_circle.is_some_and(|d| d != 0.0 && (self.is_called(pattern, &holes) || has(&given.diameters, d))) {
                in_place.extend(holes.iter().map(|h| h.id.as_str()));
            }
            groups.push((pattern, holes));
        }
        // The far wall of a cross hole through a tube, or the like holes of the far flange, are the same drilling as the
        // near ones: located once.
        for hole in &features.holes {
            if !in_place.contains(hole.id.as_str()) && features.holes.iter().any(|o| o.id != hole.id && in_place.contains(o.id.as_str()) && same_axis(hole, o)) {
                in_place.insert(&hole.id);
            }
        }
        for (pattern, holes) in groups {
            let first = holes[0];
            let size = self.len(first.diameter);
            let label = if pattern.count > 1 { format!("hole pattern {} ({}X ⌀{size})", pattern.id, pattern.count) } else { format!("hole {} (⌀{size})", first.id) };
            let sized = holes.iter().any(|h| spoken.contains(h.id.as_str())) || given.hole_refs.contains(&pattern.id) || has(&given.diameters, first.diameter);
            if !sized {
                self.need(&label, "size", format!("add_hole_callout(view=<view showing it as a circle>, hole='{}')", first.id));
            }
            let unplaced: Vec<&str> = holes.iter().map(|h| h.id.as_str()).filter(|id| !in_place.contains(id)).collect();
            if let Some(one) = unplaced.first() {
                let more = if unplaced.len() > 6 { " ..." } else { "" };
                let missing = format!("position of {}{more} (needs a dimension in two directions from a datum)", unplaced[..unplaced.len().min(6)].join(", "));
                let fix = format!("add_baseline_dimensions(view=<view showing them as circles>, features=['left', '{one}', ...], direction='horizontal') and again with direction='vertical'");
                self.need(&label, missing, fix);
            }
        }
    }

    fn is_called(&self, pattern: &Pattern, holes: &[&Hole]) -> bool {
        let refs = &self.given.hole_refs;
        refs.contains(&pattern.id) || holes.iter().any(|h| refs.contains(&h.id))
    }

    /// Holes a callout speaks for. One that states more holes than its own pattern has (3X on one hole of a row, 4X for
    /// the two holes of each of two flanges) speaks for like holes beside it too.
    fn spoken_for(&self) -> HashSet<&'a str> {
        let (features, given) = (&self.model.features, self.given);
        let mut spoken: HashSet<&'a str> = given.hole_refs.iter().map(String::as_str).collect();
        for (id, count) in &given.counted {
            let of_hole = || features.hole(id).and_then(|h| h.pattern.as_deref()).and_then(|p| features.pattern(p));
            let Some(pattern) = features.pattern(id).or_else(of_hole) else { continue };
            let Some(first) = features.hole(pattern.holes.first().unwrap_or(id)) else { continue };
            if *count > pattern.count as i64 {
                let like = features.holes.iter().filter(|h| close(h.diameter, first.diameter) && parallel(h.direction, first.direction));
                spoken.extend(like.map(|h| h.id.as_str()));
            }
        }
        spoken
    }

    /// Holes with a place, before what their patterns say.
    ///
    /// A hole needs two directions its axis is fixed in, square to that axis. They come from
    ///  - its own dimensions;
    ///  - the centre lines of the part: a hole whose axis meets the axis of an outside diameter (a cross hole in a
    ///    shaft, a port on the axis of a branch) cannot sit off that axis, so the direction square to both is settled
    ///    without a dimension; one that lies along such an axis, or passes through the centre of a spherical body, is
    ///    located altogether;
    ///  - another hole on the same centre line: a dimension to one hole of a row fixes the line for all of them (and for
    ///    a hole drilled across it at the same station), and a dimension over equal spaces fixes the holes in between.
    fn in_place(&self) -> HashSet<&'a str> {
        let (features, given) = (&self.model.features, self.given);
        let own = self.own_directions();
        let mut placed = HashSet::new();
        for hole in &features.holes {
            let mut ways = own.get(hole.id.as_str()).cloned().unwrap_or_default();
            for od in &features.diameters {
                let normal = cross(hole.direction, od.axis);
                let square = dot(normal, normal);
                if square >= 1e-12 && dot(sub(od.a0, hole.entry), normal).abs() / square.sqrt() < self.eps() {
                    ways.push(unit(normal));
                }
            }
            for other in features.holes.iter().filter(|o| o.id != hole.id) {
                for &way in own.get(other.id.as_str()).into_iter().flatten() {
                    // Square to this hole too (a like hole beside it, or one drilled across it at the same station).
                    if dot(way, hole.direction).abs() < 1e-6 && dot(sub(other.entry, hole.entry), way).abs() < 1e-4 {
                        ways.push(way);
                    }
                }
            }
            // One aligned or angled dimension plus another direction also fixes a point.
            let by_name = given.located.get(&hole.id).is_some_and(|dirs| dirs.len() >= 2);
            if self.on_center_line(hole) || by_name || two_ways(&ways) {
                placed.insert(hole.id.as_str());
            }
        }
        placed
    }

    fn eps(&self) -> f64 {
        1e-6 * self.model.body.size().max(1.0)
    }

    /// The hole lies on the part's own centre lines, or points at the centre of a ball.
    fn on_center_line(&self, hole: &Hole) -> bool {
        let (body, features) = (&self.model.body, &self.model.features);
        let near = self.eps() * self.eps();
        let (center, d) = (body.center(), hole.direction);
        // Through the middle of the part, along a main direction.
        let square = d.iter().fold(0f64, |m, c| m.max(c.abs())) > 0.999;
        square && off_line(center, hole.entry, d) < near
            || features.main_axis.is_some_and(|axis| dot(cross(d, axis), cross(d, axis)) < 1e-9 && off_line(center, hole.entry, axis) < near)
            // Along the centre line of an outside diameter.
            || features.diameters.iter().any(|od| dot(cross(d, od.axis), cross(d, od.axis)) < 1e-12 && off_line(hole.entry, od.a0, od.axis) < near)
            // Radial to a ball or a spherical chamber.
            || features.spheres.iter().any(|ball| off_line(hole.entry, ball.center, d) < near)
    }

    /// For each hole the directions square to its axis that its own dimensions fix.
    fn own_directions(&self) -> HashMap<&'a str, Vec<Vec3>> {
        let (features, given) = (&self.model.features, self.given);
        let mut own: HashMap<&str, Vec<Vec3>> = HashMap::new();
        for hole in &features.holes {
            if let Some(ways) = given.fixed.get(&hole.id) {
                own.insert(&hole.id, ways.iter().filter_map(|&way| square_to(way, hole.direction)).collect());
            }
        }
        for row in &given.spaced {
            let (Some(a), Some(b)) = (features.hole(&row.first), features.hole(&row.last)) else { continue };
            let span = sub(b.entry, a.entry);
            for hole in features.holes.iter().filter(|h| h.id != a.id && h.id != b.id && parallel(h.direction, a.direction)) {
                let rel = sub(hole.entry, a.entry);
                let share = dot(rel, span) / dot(span, span).max(1e-12);
                let off = sub(rel, mul(span, share));
                let off = sub(off, mul(hole.direction, dot(off, hole.direction))); // a different depth along the axis is still in line
                let at_a_space = (1..row.spaces).any(|k| (share - k as f64 / row.spaces as f64).abs() < 1e-4);
                if dot(off, off) < 1e-6 && at_a_space {
                    own.entry(&hole.id).or_default().extend(square_to(row.way, hole.direction));
                }
            }
        }
        own
    }
}
