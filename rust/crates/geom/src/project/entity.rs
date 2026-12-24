//! One dimensionable feature as it appears in a view.

use std::collections::{BTreeSet, HashMap};
use std::f64::consts::TAU;

use indexmap::IndexMap;
use rustc_hash::FxBuildHasher;
use serde::Serialize;

use crate::body::ById;
use crate::geom2d::{self as g, Pt};
use crate::num::{key_nd, modulo};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EntKind {
    Line,
    Circle,
    Arc,
    Curve,
}

impl EntKind {
    pub fn name(self) -> &'static str {
        match self {
            EntKind::Line => "line",
            EntKind::Circle => "circle",
            EntKind::Arc => "arc",
            EntKind::Curve => "curve",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Seen {
    Hidden,
    Visible,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Edge,
    /// The outline of a round face; there is no edge of the part there.
    Silhouette,
}

/// How a line lies in the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    Horizontal,
    Vertical,
    Angled,
}

impl Orientation {
    pub fn name(self) -> &'static str {
        match self {
            Orientation::Horizontal => "horizontal",
            Orientation::Vertical => "vertical",
            Orientation::Angled => "angled",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Ent2 {
    pub id: String,
    pub kind: EntKind,
    pub p0: Pt,
    pub p1: Pt,
    pub visible: Seen,
    pub center: Option<Pt>,
    pub radius: Option<f64>,
    /// Arc sweep, degrees counter-clockwise from a0 to a1.
    pub a0: f64,
    pub a1: f64,
    pub depth: f64,
    pub source: Source,
    /// Ids of other edges drawn at the same place.
    pub same: Vec<String>,
    /// Points of a curve.
    pub pts: Vec<Pt>,
    /// A circle or arc seen edge-on, as a line: its radius.
    pub true_radius: Option<f64>,
}

impl Ent2 {
    pub(super) fn new(id: String, kind: EntKind, p0: Pt, p1: Pt) -> Ent2 {
        Ent2 {
            id,
            kind,
            p0,
            p1,
            visible: Seen::Visible,
            center: None,
            radius: None,
            a0: 0.0,
            a1: 360.0,
            depth: 0.0,
            source: Source::Edge,
            same: Vec::new(),
            pts: Vec::new(),
            true_radius: None,
        }
    }

    pub(super) fn round(self, center: Pt, radius: f64, a0: f64, a1: f64) -> Ent2 {
        Ent2 { center: Some(center), radius: Some(radius), a0, a1, ..self }
    }

    pub(super) fn at_depth(self, depth: f64) -> Ent2 {
        Ent2 { depth, ..self }
    }

    pub(super) fn silhouette(self) -> Ent2 {
        Ent2 { source: Source::Silhouette, ..self }
    }

    /// An arc from its start, a point on it and its end, whichever way round it was given.
    pub(super) fn arc(id: String, center: Pt, radius: f64, [start, on, end]: [Pt; 3]) -> Ent2 {
        let [s, m, e] = [start, on, end].map(|p| g::angle_deg(g::sub(p, center)));
        if modulo(m - s, 360.0) <= modulo(e - s, 360.0) {
            Ent2::new(id, EntKind::Arc, start, end).round(center, radius, s, e)
        } else {
            Ent2::new(id, EntKind::Arc, end, start).round(center, radius, e, s)
        }
    }

    fn sweep(&self) -> f64 {
        let sweep = modulo(self.a1 - self.a0, 360.0);
        if sweep == 0.0 { 360.0 } else { sweep }
    }

    pub fn mid(&self) -> Pt {
        match (self.kind, self.center) {
            (EntKind::Arc, Some(c)) => g::polar(c, self.radius.unwrap_or(0.0), self.a0 + self.sweep() / 2.0),
            (EntKind::Circle, Some(c)) => c,
            _ => g::lerp(self.p0, self.p1, 0.5),
        }
    }

    pub fn length(&self) -> f64 {
        let radius = self.radius.unwrap_or(0.0);
        match self.kind {
            EntKind::Circle => TAU * radius,
            EntKind::Arc => self.sweep().to_radians() * radius,
            EntKind::Curve => g::polyline_length(&self.pts),
            EntKind::Line => g::dist(self.p0, self.p1),
        }
    }

    /// Of a line; None for everything else.
    pub fn orientation(&self) -> Option<Orientation> {
        if self.kind != EntKind::Line {
            return None;
        }
        let [dx, dy] = g::sub(self.p1, self.p0).map(f64::abs);
        Some(if dy <= 1e-6 * dx.max(1.0) {
            Orientation::Horizontal
        } else if dx <= 1e-6 * dy.max(1.0) {
            Orientation::Vertical
        } else {
            Orientation::Angled
        })
    }

    pub fn polyline(&self) -> Vec<Pt> {
        match (self.kind, self.center) {
            (EntKind::Circle | EntKind::Arc, Some(c)) => g::arc_points(c, self.radius.unwrap_or(0.0), self.a0, self.a1, 3.0),
            (EntKind::Curve, _) => self.pts.clone(),
            _ => vec![self.p0, self.p1],
        }
    }

    /// Equal for features drawn at the same place.
    pub(super) fn key(&self) -> (EntKind, Vec<i64>) {
        let r = |p: Pt| [key_nd(p[0], 3), key_nd(p[1], 3)];
        let mut key = Vec::with_capacity(6);
        match (self.kind, self.center) {
            (EntKind::Circle | EntKind::Arc, Some(c)) => {
                key.extend(r(c));
                key.push(key_nd(self.radius.unwrap_or(0.0), 3));
                if self.kind == EntKind::Arc {
                    key.extend([key_nd(self.a0, 1), key_nd(self.a1, 1)]);
                }
            }
            _ => {
                let (a, b) = (r(self.p0), r(self.p1));
                key.extend(a.min(b));
                key.extend(a.max(b));
                if self.kind == EntKind::Curve {
                    key.extend(self.pts.get(self.pts.len() / 2).map(|&m| r(m)).into_iter().flatten());
                }
            }
        }
        (self.kind, key)
    }
}

/// The features a view offers, in the order of the body's edges and faces.
#[derive(Debug, Clone, Default)]
pub struct Entities {
    pub by_id: ById<Ent2>,
    /// From the id of an edge drawn at the same place as another to the id that stands for both.
    pub alias: HashMap<String, String>,
}

impl Entities {
    pub fn get(&self, id: &str) -> Option<&Ent2> {
        self.by_id.get(self.alias.get(id).map_or(id, String::as_str))
    }

    pub(super) fn insert(&mut self, ent: Ent2) {
        for other in &ent.same {
            self.alias.insert(other.clone(), ent.id.clone());
        }
        self.by_id.insert(ent.id.clone(), ent);
    }

    /// Of features drawn at the same place one stands for all: a visible one first, then an edge before a silhouette,
    /// then the nearest. Each comes with how it is seen, None when it is not drawn.
    pub(super) fn choose(found: impl IntoIterator<Item = (Ent2, Option<Seen>)>) -> Entities {
        type Kept = (Ent2, Option<Seen>);
        let mut kept: IndexMap<(EntKind, Vec<i64>), Kept, FxBuildHasher> = IndexMap::default();
        let rank = |(ent, seen): &Kept| (*seen, ent.source == Source::Edge, ent.depth);
        for new in found {
            let key = new.0.key();
            let Some(old) = kept.get_mut(&key) else {
                kept.insert(key, new);
                continue;
            };
            let loser = if rank(&new) > rank(old) { std::mem::replace(old, new).0 } else { new.0 };
            let winner = &mut old.0;
            let same: BTreeSet<String> = winner.same.drain(..).chain(loser.same).chain([loser.id]).collect();
            winner.same = same.into_iter().collect();
        }
        let mut out = Entities::default();
        for (ent, _) in kept.into_values() {
            out.insert(ent);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arc_keeps_its_way_round() {
        let ends = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]];
        let arc = Ent2::arc("E1".into(), [0.0; 2], 1.0, ends);
        assert_eq!((arc.a0, arc.a1), (0.0, 180.0));
        let back = Ent2::arc("E1".into(), [0.0; 2], 1.0, [ends[2], ends[1], ends[0]]);
        assert_eq!((back.a0, back.a1, back.p0), (0.0, 180.0, [1.0, 0.0]));
        assert!(g::dist(arc.mid(), [0.0, 1.0]) < 1e-12);
        assert!((arc.length() - std::f64::consts::PI).abs() < 1e-12);
    }

    #[test]
    fn the_seen_edge_stands_for_the_hidden_one() {
        let line = |id: &str, depth| Ent2::new(id.into(), EntKind::Line, [0.0, 0.0], [5.0, 0.0]).at_depth(depth);
        let all = Entities::choose([(line("E9", 3.0), Some(Seen::Hidden)), (line("E2", 1.0), Some(Seen::Visible)), (line("E3", 9.0), None)]);
        assert_eq!(all.by_id.len(), 1);
        assert_eq!(all.by_id["E2"].same, ["E3", "E9"]);
        assert_eq!(all.get("E9").unwrap().id, "E2");
        assert_eq!(all.by_id["E2"].orientation(), Some(Orientation::Horizontal));
    }
}
