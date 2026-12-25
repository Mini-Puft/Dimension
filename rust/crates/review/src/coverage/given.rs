//! What the drawing states: every size, every place and every datum on all its sheets.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

use dimension_document::{Document, Map};
use dimension_geom::features::Feature;
use dimension_geom::model::Model;
use dimension_geom::vec::{Vec3, dot, unit};
use dimension_place::{Layout, ViewRT};
use dimension_sheet::drawing::item_id;
use dimension_sheet::style::Units;
use dimension_sheet::value::{int, text};
use regex::Regex;
use serde_json::Value;

use crate::values::{frame_rows, group, hole_table_view, is_set, kind, said, tolerance_is, word, words};

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is fixed")
}

// A size may be written .315, as inch drawings write it.
static NUMBER: LazyLock<Regex> = LazyLock::new(|| pattern(r"(\d+(?:[.,]\d+)?|[.,]\d+)"));
static DIAMETER: LazyLock<Regex> = LazyLock::new(|| pattern(r"[⌀Ø] ?(\d+(?:[.,]\d+)?|[.,]\d+)"));
static METRIC: LazyLock<Regex> = LazyLock::new(|| pattern(r"\bM ?(\d+(?:[.,]\d+)?)(?:\s*[xX×]|\b)"));
static RADIUS: LazyLock<Regex> = LazyLock::new(|| pattern(r"\bS?R ?(\d+(?:[.,]\d+)?|[.,]\d+)"));
static FRACTION: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?:(\d+)[ -])?(\d+)/(\d+)$"));

/// A dimension over equal spaces between two holes.
pub struct Spaced {
    pub first: String,
    pub last: String,
    pub spaces: i64,
    pub way: Vec3,
}

/// Lengths in millimetres, angles in degrees.
#[derive(Default)]
pub struct Given {
    pub linear: Vec<f64>,
    /// Diameters and radii that are not only given for information.
    pub round: Vec<f64>,
    pub diameters: Vec<f64>,
    pub radii: Vec<f64>,
    pub angles: Vec<f64>,
    pub ordinates: Vec<f64>,
    pub arc_lengths: Vec<f64>,
    /// Holes and patterns with a callout.
    pub hole_refs: HashSet<String>,
    /// For each hole the directions it is dimensioned in, as the items name them.
    pub located: HashMap<String, HashSet<String>>,
    /// For each hole the model directions its own dimensions fix it in.
    pub fixed: HashMap<String, Vec<Vec3>>,
    pub spaced: Vec<Spaced>,
    /// Each hole called out, with the count its callout states.
    pub counted: Vec<(String, i64)>,
    pub note_numbers: Vec<f64>,
    /// All notes in capitals.
    pub note_text: String,
    pub chamfer_items: bool,
    pub taper_items: bool,
    pub datum_letters: BTreeSet<String>,
    pub used_datums: BTreeSet<String>,
}

impl Given {
    pub fn read(document: &mut Document, model: &Model) -> Given {
        let ids: Vec<String> = document.drawing.sheets.iter().map(|s| s.id.clone()).collect();
        let layouts: Vec<_> = ids.iter().map(|id| document.layout(Some(id)).ok()).collect();
        let units = document.drawing.style.units;
        let mut given = Given::default();
        for (sheet, layout) in document.drawing.sheets.iter().zip(&layouts) {
            let Some(layout) = layout else { continue };
            let reader = Reader { model, layout, units };
            for item in sheet.items.iter().filter(|i| !is_set(i, "lost")) {
                reader.item(item, &mut given);
            }
        }
        given
    }

    fn located_in(&mut self, hole: &str, ways: &[&str]) {
        self.located.entry(hole.into()).or_default().extend(ways.iter().map(|w| (*w).to_owned()));
    }
}

struct Reader<'a> {
    model: &'a Model,
    layout: &'a Layout,
    units: Units,
}

impl Reader<'_> {
    fn item(&self, item: &Map, given: &mut Given) {
        let placed = self.layout.find(item_id(item));
        let value = placed.and_then(|p| p.value);
        if ["diameter", "radius", "hole_callout", "envelope"].contains(&kind(item)) && !tolerance_is(item, "reference") && placed.is_some_and(|p| p.text().contains(|c: char| c.is_ascii_digit())) {
            given.round.extend(value);
        }
        match kind(item) {
            "linear" => self.linear(item, value, given),
            "ordinate" => {
                let anchors: Vec<&Map> = group(item, "origin").into_iter().chain(item.get("features").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object)).collect();
                self.ends(item, &anchors, given);
                // Each value is a distance from the origin: the one at the far edge, counted from the near edge, is the
                // overall size.
                given.ordinates.extend(placed.into_iter().flat_map(|p| &p.texts).filter_map(|t| self.length_of(&t.block.text())));
            }
            "arc_length" => given.arc_lengths.extend(value),
            "diameter" | "envelope" => given.diameters.extend(value),
            "radius" => given.radii.extend(value),
            "angular" => {
                given.angles.extend(value);
                if value.is_some() && is_set(item, "vertex") {
                    for hole in ["a", "b"].into_iter().filter_map(|end| self.hole_at(item, group(item, end)?)) {
                        given.located_in(hole, &["h", "v"]);
                    }
                }
            }
            "hole_callout" | "thread" => {
                let named = text(item.get("ref").unwrap_or(&Value::Null));
                let hole = self.view(item).and_then(|rt| self.uncut(rt, &named)).map_or(named, Into::into);
                given.hole_refs.insert(hole.clone());
                if let Ok(count) = item.get("count").filter(|_| is_set(item, "count")).map_or(Ok(1), int) {
                    given.counted.push((hole, count));
                }
                given.diameters.extend(value);
            }
            "chamfer" => given.chamfer_items = true,
            "note" | "leader_note" | "table" => self.lettering(item, given),
            "datum" => drop(given.datum_letters.insert(text(item.get("letter").unwrap_or(&Value::Null)))),
            "datum_target" => drop(given.datum_letters.insert(said(item, "label").chars().take(1).collect())),
            "gdt" => {
                if is_set(item, "datum") {
                    // A datum letter hung on the frame marks the datum feature too.
                    given.datum_letters.insert(said(item, "datum").to_uppercase());
                }
                for datum in frame_rows(item).into_iter().flat_map(|row| words(row, "datums")) {
                    // 'A-B' is a common datum made of A and B.
                    let letters = datum.split('(').next().unwrap_or("").split('-').map(str::trim);
                    given.used_datums.extend(letters.filter(|l| !l.is_empty()).map(String::from));
                }
            }
            _ => {}
        }
    }

    fn linear(&self, item: &Map, value: Option<f64>, given: &mut Given) {
        let across = said(item, "prefix").contains('⌀');
        if across { &mut given.diameters } else { &mut given.linear }.extend(value);
        let ends = [group(item, "a"), group(item, "b")];
        let holes = self.ends(item, &ends.into_iter().flatten().collect::<Vec<_>>(), given);
        let spaces = item.get("spaces").and_then(|s| int(s).ok()).unwrap_or(0);
        if let ([Some(first), Some(last)], Some(way), true) = (&holes[..], self.way(item), spaces >= 2) {
            given.spaced.push(Spaced { first: first.clone(), last: last.clone(), spaces, way });
        }
    }

    /// The holes these ends are attached to; each is located in the direction of the item.
    fn ends(&self, item: &Map, anchors: &[&Map], given: &mut Given) -> Vec<Option<String>> {
        let way = self.way(item);
        let dir = item.get("dir").map_or("h".into(), text);
        let mut holes = vec![];
        for anchor in anchors {
            let hole = self.hole_at(item, anchor);
            if let Some(hole) = hole {
                given.located_in(hole, &[&dir]);
                if let Some(way) = way {
                    given.fixed.entry(hole.into()).or_default().push(way);
                }
            }
            holes.push(hole.map(String::from));
        }
        holes
    }

    fn lettering(&self, item: &Map, given: &mut Given) {
        // A hole table gives every hole it lists a size and a position.
        if let Some(rt) = hole_table_view(item).and_then(|view| self.layout.views.get(view)) {
            for hole in rt.features().holes.iter().filter(|h| (dot(h.direction, rt.camera.eye).abs() - 1.0).abs() < 1e-6) {
                given.hole_refs.insert(hole.id.clone());
                given.located_in(&hole.id, &["h", "v"]);
            }
        }
        let rows = item.get("rows").and_then(Value::as_array).into_iter().flatten();
        let cells: Vec<String> = rows.map(|row| row.as_array().into_iter().flatten().map(text).collect::<Vec<_>>().join(" ")).collect();
        let written = format!("{} {}", said(item, "text"), cells.join(" "));
        // Notes state sizes in the drawing's unit; features are in mm.
        let sizes = |pattern: &Regex| -> Vec<f64> {
            let numbers = pattern.captures_iter(&written).filter_map(|c| c[1].replace(',', ".").parse::<f64>().ok());
            numbers.map(|n| n * self.mm_per_unit()).collect()
        };
        if kind(item) == "leader_note" {
            // A size written on a leader: '⌀18' is a diameter, 'R3' a radius.
            given.diameters.extend(sizes(&DIAMETER));
            given.radii.extend(sizes(&RADIUS));
            // A thread gives the outside diameter it is cut on: M20x1.5.
            given.diameters.extend(sizes(&METRIC));
        }
        given.note_numbers.extend(sizes(&NUMBER));
        let capitals = written.to_uppercase();
        given.taper_items |= written.contains(['⌲', '⌳']) || capitals.contains("TAPER");
        given.note_text += " ";
        given.note_text += &capitals;
    }

    fn mm_per_unit(&self) -> f64 {
        if self.units == Units::Inch { 25.4 } else { 1.0 }
    }

    /// A lettered length back in millimetres: '8.000', '12,5', '.500', '1 1/2'.
    fn length_of(&self, written: &str) -> Option<f64> {
        let written = written.trim();
        let size = if let Some(parts) = FRACTION.captures(written) {
            let part = |n: usize| parts.get(n).map_or(Some(0.0), |m| m.as_str().parse::<f64>().ok());
            part(1)? + part(2)? / part(3).filter(|d| *d != 0.0)?
        } else {
            written.replace(',', ".").parse().ok()?
        };
        Some(size * self.mm_per_unit())
    }

    fn view(&self, item: &Map) -> Option<&ViewRT> {
        self.layout.views.get(word(item, "view"))
    }

    /// The direction in the model that a horizontal or vertical dimension of this view measures along.
    fn way(&self, item: &Map) -> Option<Vec3> {
        let axis = match item.get("dir").map_or("h", |d| d.as_str().unwrap_or("")) {
            "h" => 0,
            "v" => 1,
            _ => return None,
        };
        let rt = self.view(item)?;
        let base = rt.model_to_sheet([0.0; 3])[axis];
        let row = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|step| rt.model_to_sheet(step)[axis] - base);
        (dot(row, row) > 1e-12).then(|| unit(row))
    }

    /// The hole of the model for a hole or a pattern of the cut body that a section shows, where it has a name of its own.
    fn uncut(&self, rt: &ViewRT, id: &str) -> Option<&str> {
        let cut = rt.features();
        let hole = cut.hole(id).or_else(|| cut.hole(cut.pattern(id)?.holes.first()?)).filter(|_| self.model.features.find(id).is_none())?;
        self.at_entry(hole.entry)
    }

    fn at_entry(&self, entry: Vec3) -> Option<&str> {
        let near = |p: Vec3| (0..3).all(|k| (p[k] - entry[k]).abs() < 1e-3);
        self.model.features.holes.iter().find(|h| near(h.entry)).map(|h| h.id.as_str())
    }

    /// The hole an end is attached to: the hole itself, or one of its edges.
    fn hole_at(&self, item: &Map, anchor: &Map) -> Option<&str> {
        let id = word(anchor, "ref");
        if id.is_empty() {
            return None;
        }
        // A view that is cut names the features of the cut body.
        if let Some(rt) = self.view(item).filter(|rt| rt.cut.is_some()) {
            let (body, features) = (&rt.geom.whole().body, rt.features());
            let faces: Vec<&str> = body.edges.get(id).map(|e| e.faces.iter().map(String::as_str).collect()).unwrap_or_default();
            let hole = features.hole(id).or_else(|| features.holes.iter().find(|h| h.faces.iter().any(|f| faces.contains(&f.as_str()))));
            if let Some(found) = hole.and_then(|h| self.at_entry(h.entry)) {
                return Some(found);
            }
        }
        let (features, body) = (&self.model.features, &self.model.body);
        if let Some(Feature::Hole(hole)) = features.find(id) {
            return Some(&hole.id);
        }
        let face = id.split('.').next().unwrap_or("");
        let faces: Vec<&str> = match body.edges.get(id) {
            Some(edge) => edge.faces.iter().map(String::as_str).collect(),
            None => body.faces.contains_key(face).then_some(face).into_iter().collect(),
        };
        features.holes.iter().find(|h| h.faces.iter().any(|f| faces.contains(&f.as_str()))).map(|h| h.id.as_str())
    }
}
