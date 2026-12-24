//! Lengths and angles between two places on a view, and sets of them.

use dimension_geom::geom2d as g;
use dimension_geom::num::order;
use dimension_geom::project::{Ent2, EntKind};
use dimension_place::ViewRT;
use serde_json::{Value, json};

use crate::anchors::entity;
use crate::items::{direction, side};
use crate::values::{map, word};
use crate::{Document, Map, Result, Wording, refuse};

/// How a linear dimension lies.
#[derive(Debug, Clone, Default)]
pub struct Run<'a> {
    /// horizontal, vertical, aligned, perpendicular or an angle; when left out, square to two parallel edges and
    /// otherwise horizontal.
    pub direction: Option<&'a str>,
    pub side: Option<&'a str>,
    /// From the outline to the dimension line.
    pub offset: Option<f64>,
    /// Beside the feature instead of outside the view.
    pub near: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetKind {
    /// All from the first feature.
    Baseline,
    /// Each from the one before.
    Chain,
}

impl std::str::FromStr for SetKind {
    type Err = crate::DraftError;
    fn from_str(word: &str) -> Result<Self> {
        match word {
            "baseline" => Ok(SetKind::Baseline),
            "chain" => Ok(SetKind::Chain),
            _ => refuse!("kind must be baseline or chain."),
        }
    }
}

/// The straight edge an anchor stands for as a whole, and not one point of it.
fn whole_line(view: &ViewRT, anchor: &Map) -> Option<Ent2> {
    let at = anchor.get("at").map_or("auto", |at| at.as_str().unwrap_or(""));
    let ent = entity(view, word(anchor, "ref")).filter(|_| ["auto", "mid"].contains(&at))?;
    (ent.kind == EntKind::Line && g::dist(ent.p0, ent.p1) > 1e-9).then_some(ent)
}

impl Document {
    /// The distance between two places on a view.
    pub fn add_linear(&mut self, view_id: &str, a: &Value, b: &Value, run: &Run, wording: &Wording) -> Result<Map> {
        let (sheet, record) = self.drawing.find_view(view_id)?;
        let (sheet, pictorial) = (sheet.id.clone(), record.kind == "isometric");
        let view = self.view(view_id)?;
        let (first, second) = (self.parse_anchor(&view, a)?, self.parse_anchor(&view, b)?);
        if pictorial && (first.contains_key("extent") || second.contains_key("extent")) {
            refuse!("'left', 'right', 'top' and 'bottom' are the edges of the picture, and in a pictorial view the distance between them is not a size of the part. Give overall sizes on a front, top or side view, or pick two points of an edge here.");
        }
        let along = |anchor: &Map| whole_line(&view, anchor).map(|l| g::unit(g::sub(l.p1, l.p0)));
        let parallel = along(&first).zip(along(&second)).filter(|(u, v)| g::cross(*u, *v).abs() < 2e-3).map(|(u, _)| u);
        let direction = direction(run.direction.unwrap_or(match parallel {
            // Two parallel edges: the distance between them is what is wanted, whichever way they lie.
            Some(u) if u[1].abs() < 2e-3 => "vertical",
            Some(u) if u[0].abs() >= 2e-3 => "perpendicular",
            _ => "horizontal",
        }))?;
        if direction == "perp" && parallel.is_none() {
            refuse!("direction='perpendicular' measures the gap between two parallel straight edges. These two are not parallel edges; use 'horizontal', 'vertical' or 'aligned'.");
        }
        let square = direction == "h" || direction == "v";
        let side = side(run.side, &direction)?;
        let mut item = map! {"type": "linear", "view": view_id, "a": first, "b": second, "dir": direction};
        if let Some(side) = &side {
            item.insert("side".into(), json!(side));
        }
        if run.near {
            if square {
                refuse!("near_feature works with direction 'aligned', 'perpendicular' or an angle.");
            }
            item.insert("near".into(), json!(true));
        }
        if let Some(offset) = run.offset {
            if side.is_none() && square {
                refuse!("Give a side together with an offset.");
            }
            item.insert("offset".into(), json!(offset));
        }
        self.word_item(&mut item, wording)?;
        self.add_item(&sheet, "d", item)
    }

    /// The angle at one place between two others.
    pub fn add_angular_points(&mut self, view_id: &str, vertex: &Value, a: &Value, b: &Value, radius: Option<f64>, wording: &Wording) -> Result<Map> {
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let mut item = map! {"type": "angular", "view": view_id, "vertex": self.parse_anchor(&view, vertex)?, "a": self.parse_anchor(&view, a)?, "b": self.parse_anchor(&view, b)?};
        if let Some(radius) = radius.filter(|r| *r != 0.0) {
            item.insert("radius".into(), json!(radius));
        }
        self.word_item(&mut item, wording)?;
        self.add_item(&sheet, "d", item)
    }

    /// The angle between two straight edges. Each can be turned round, to measure one of the other angles they make.
    pub fn add_angular(&mut self, view_id: &str, [line_a, line_b]: [&Value; 2], [flip_a, flip_b]: [bool; 2], radius: Option<f64>, wording: &Wording) -> Result<Map> {
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let mut item = map! {"type": "angular", "view": view_id, "a": self.parse_anchor(&view, line_a)?, "b": self.parse_anchor(&view, line_b)?};
        for (key, flip) in [("flip_a", flip_a), ("flip_b", flip_b)] {
            if flip {
                item.insert(key.into(), json!(true));
            }
        }
        if let Some(radius) = radius.filter(|r| *r != 0.0) {
            item.insert("radius".into(), json!(radius));
        }
        self.word_item(&mut item, wording)?;
        self.add_item(&sheet, "d", item)
    }

    /// Dimensions from one feature to several others, or from each to the next, as one undo step.
    pub fn add_dimension_set(&mut self, view_id: &str, kind: SetKind, features: &[Value], run: &str, given_side: Option<&str>, wording: &Wording) -> Result<Vec<Map>> {
        if features.len() < 2 {
            refuse!("Give at least two features: the datum and one more.");
        }
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let run = direction(run)?;
        if run != "h" && run != "v" {
            refuse!("Baseline and chain dimensions are horizontal or vertical.");
        }
        let side = side(given_side, &run)?;
        let mut anchors = features.iter().map(|f| self.parse_anchor(&view, f)).collect::<Result<Vec<_>>>()?;
        let axis = usize::from(run != "h");
        let mut previous = anchors.remove(0);
        let mut rest = anchors.into_iter().map(|a| Ok((view.layout().anchor(&view, &a, None)?[axis], a))).collect::<Result<Vec<_>>>()?;
        rest.sort_by(|a, b| order(&a.0, &b.0));
        self.snapshot();
        let set = self.drawing.next_id("grp");
        let mut ids = vec![];
        for (_, anchor) in rest {
            let mut item = map! {"type": "linear", "view": view_id, "a": previous, "b": anchor, "dir": run, "group": set};
            if kind == SetKind::Chain {
                item.insert("chain".into(), json!(true));
                previous = anchor;
            }
            if let Some(side) = &side {
                item.insert("side".into(), json!(side));
            }
            self.word_item(&mut item, wording)?;
            ids.push(self.put(&sheet, "d", item)?);
        }
        self.changed();
        self.confirm(&sheet, &ids)
    }

    /// Positions counted from an origin, each on an extension line of its own.
    pub fn add_ordinate(&mut self, view_id: &str, origin: &Value, features: &[Value], run: &str, given_side: Option<&str>, decimals: Option<i64>) -> Result<Map> {
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let run = direction(run)?;
        if run != "h" && run != "v" {
            refuse!("Ordinate dimensions are horizontal or vertical.");
        }
        if features.is_empty() {
            refuse!("Give the features to locate from the origin.");
        }
        let origin = self.parse_anchor(&view, origin)?;
        let features = features.iter().map(|f| self.parse_anchor(&view, f)).collect::<Result<Vec<_>>>()?;
        let side = side(given_side, &run)?;
        let mut item = map! {"type": "ordinate", "view": view_id, "origin": origin, "features": features, "dir": run};
        if let Some(side) = side {
            item.insert("side".into(), json!(side));
        }
        if let Some(decimals) = decimals {
            item.insert("decimals".into(), json!(decimals));
        }
        self.add_item(&sheet, "o", item)
    }
}
