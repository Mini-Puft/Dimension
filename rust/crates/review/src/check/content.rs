//! What the drawing says, beside how it is drawn: sizes given twice, datums, title block, centre marks.

use std::collections::{HashMap, HashSet};

use dimension_document::Map;
use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::round_nd;
use dimension_geom::vec::dot;
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::Role;
use dimension_sheet::value::text;
use serde_json::Value;

use super::{SheetCheck, plural};
use crate::Finding;
use crate::values::{frame_rows, group, is_set, kind, said, tolerance_is, word, words};

/// Title block fields that a released drawing needs.
const REQUIRED: [&str; 5] = ["title", "drawing_no", "material", "drawn_by", "drawn_date"];

/// The tolerance of an item is of this kind.
/// What an end of a dimension is attached to.
fn end_key(anchor: &Map) -> String {
    let on = ["ref", "extent", "xy"].iter().find_map(|key| anchor.get(*key)).unwrap_or(&Value::Null);
    format!("{}.{}", text(on), said(anchor, "at"))
}

impl SheetCheck<'_> {
    /// Dimensions attached to a feature on the half of a view that is not shown.
    pub(super) fn half_views(&mut self) {
        for item in &self.sheet.items {
            let Some(rt) = self.view(word(item, "view")).filter(|_| kind(item) == "linear" && !is_set(item, "lost")) else { continue };
            let Some(half) = rt.half_plane() else { continue };
            let ends = ["a", "b"].into_iter().filter_map(|key| group(item, key)).map(|anchor| self.layout.anchor(rt, anchor, None));
            let Ok(ends) = ends.collect::<Result<Vec<_>, _>>() else { continue };
            if ends.into_iter().any(|p| rt.from_sheet(p)[half.axis] * half.sign < half.limit - 1e-6) {
                let (id, view) = (item_id(item), &rt.id);
                let message = format!("{id} is dimensioned to a feature on the half of view {view} that is not shown.");
                let fix = format!("delete_item('{id}') or show the whole view: set_view(view='{view}', half='none')");
                self.found.push(Finding::warning("NOT_DRAWN", message).item(id).view(Some(view)).fix(fix));
            }
        }
    }

    /// What an item gives the size or position of; None when it gives none.
    fn size_key(&self, item: &Map) -> Option<String> {
        let target = || text(group(item, "target").and_then(|t| t.get("ref")).unwrap_or(&Value::Null));
        match kind(item) {
            "linear" if !is_set(item, "lost") => {
                let (a, b) = (group(item, "a")?, group(item, "b")?);
                let value = self.by_id.get(item_id(item)).and_then(|p| p.value).map(|v| round_nd(v, 3));
                let (dir, view) = (word(item, "dir"), word(item, "view"));
                let of_extents = [a, b].map(|end| end.contains_key("extent"));
                if of_extents == [true, true]
                    && ["h", "v"].contains(&dir)
                    && let Some(rt) = self.view(view)
                {
                    // An overall size: the same whichever view gives it, so the model direction it runs along is the key.
                    let axis = if dir == "h" { rt.camera.right } else { rt.camera.up };
                    return Some(format!("overall {:?} {value:?}", axis.map(|c| round_nd(c.abs(), 3))));
                }
                let mut ends = [end_key(a), end_key(b)];
                ends.sort();
                let view = if of_extents.contains(&true) { view } else { "" };
                Some(format!("linear {} {ends:?} {value:?} {view}", said(item, "dir")))
            }
            "hole_callout" | "thread" => Some(format!("hole {}", said(item, "ref"))),
            round @ ("diameter" | "radius") => Some(format!("{round} {}", target())),
            _ => None,
        }
    }

    /// The same size or position given twice.
    pub(super) fn duplicates(&mut self) {
        let mut seen: HashMap<String, &str> = HashMap::new();
        for item in &self.sheet.items {
            // A reference dimension is there for information and may repeat a size.
            let Some(key) = self.size_key(item).filter(|_| !tolerance_is(item, "reference")) else { continue };
            let id = item_id(item);
            let Some(first) = seen.get(&key) else {
                seen.insert(key, id);
                continue;
            };
            let message = format!("{id} repeats {first}. A size should appear once on a drawing.");
            let finding = Finding::warning("DUPLICATE_DIMENSION", message).item(id).view(Some(word(item, "view")));
            self.found.push(finding.fix(format!("delete_item('{id}')")).other(first));
        }
    }

    /// The pitch of holes whose places a row of ordinates gives already, and the square angle that needs no dimension.
    pub(super) fn needless(&mut self) {
        const SAME: f64 = 0.02;
        for item in self.sheet.items.iter().filter(|i| !is_set(i, "lost") && !tolerance_is(i, "reference")) {
            let (id, view) = (item_id(item), word(item, "view"));
            if kind(item) == "angular" && !is_set(item, "arc_length") && !group(item, "tolerance").is_some_and(|t| !["", "none"].contains(&word(t, "type"))) {
                // ASME Y14.5 4.1: lines shown square to each other are square, within the general tolerance.
                let square = self.by_id.get(id).and_then(|p| p.value).is_some_and(|v| (v - 90.0).abs() < 1e-4);
                if square {
                    let message = format!("{id} gives an angle of 90°. Lines that are drawn square to each other are square without a dimension.");
                    self.found.push(Finding::warning("ANGLE_NOT_NEEDED", message).item(id).view(Some(view)).fix(format!("delete_item('{id}')")));
                }
                continue;
            }
            let Some(rt) = self.view(view).filter(|_| kind(item) == "linear" && ["h", "v"].contains(&word(item, "dir"))) else { continue };
            let axis = usize::from(word(item, "dir") == "v");
            let at = |anchor: &Map| self.layout.anchor(rt, anchor, None).ok().map(|p| p[axis]);
            let ends = ["a", "b"].map(|key| group(item, key).filter(|a| !a.contains_key("extent")).and_then(at));
            let [Some(a), Some(b)] = ends else { continue };
            let row = |row: &&Map| kind(row) == "ordinate" && word(row, "view") == view && word(row, "dir") == word(item, "dir") && !is_set(row, "lost");
            let gives = |row: &Map| {
                let places: Vec<f64> = row.get("features").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object).filter_map(at).collect();
                [a, b].into_iter().all(|end| places.iter().any(|p| (p - end).abs() < SAME))
            };
            // Holes only: between edges a length may well say something of its own.
            let holes = ["a", "b"].iter().all(|key| group(item, key).is_some_and(|a| rt.features().hole(word(a, "ref")).is_some()));
            if let Some(first) = self.sheet.items.iter().filter(row).find(|r| holes && gives(r)) {
                let message = format!("{id} gives the distance of holes whose places {} gives already.", item_id(first));
                self.found.push(Finding::error("DUPLICATE_DIMENSION", message).item(id).view(Some(view)).other(item_id(first)).fix(format!("delete_item('{id}')")));
            }
        }
    }

    /// What holds for the whole drawing.
    pub(super) fn content(&mut self) {
        let every: Vec<&Map> = self.drawing.sheets.iter().flat_map(|s| &s.items).collect();
        let frames: Vec<&Map> = every.iter().copied().filter(|i| kind(i) == "gdt").collect();
        self.statistical(&every, &frames);
        self.datums(&every, &frames);
        self.true_positions(&every, &frames);
        self.title_fields();
        self.statements();
        self.close_holes();
    }

    fn statistical(&mut self, every: &[&Map], frames: &[&Map]) {
        let used = frames.iter().flat_map(|f| frame_rows(f)).any(|row| words(row, "modifiers").iter().any(|m| m.to_uppercase() == "ST"));
        let explained = every.iter().any(|i| ["note", "leader_note"].contains(&kind(i)) && said(i, "text").to_uppercase().contains("STATISTICAL"));
        if used && !explained {
            let message = "A feature is statistically toleranced (ST), but no note on the drawing says how such features are to be produced (ASME Y14.5, 5.18).";
            let fix = "set_general_notes(lines=[..., 'FEATURES IDENTIFIED AS STATISTICALLY TOLERANCED SHALL BE PRODUCED WITH STATISTICAL PROCESS CONTROLS.'])";
            self.found.push(Finding::warning("ST_NOTE_MISSING", message.into()).fix(fix));
        }
    }

    /// Every datum a frame refers to is marked somewhere, on any sheet.
    fn datums(&mut self, every: &[&Map], frames: &[&Map]) {
        let mut defined: HashSet<String> = HashSet::new();
        for item in every {
            match kind(item) {
                "datum" => drop(defined.insert(said(item, "letter").to_uppercase())),
                "datum_target" => drop(defined.insert(said(item, "label").chars().take(1).collect::<String>().to_uppercase())),
                // A datum letter hung on a frame defines it too.
                "gdt" if is_set(item, "datum") => drop(defined.insert(said(item, "datum").to_uppercase())),
                _ => {}
            }
        }
        for frame in frames {
            let id = item_id(frame);
            let named: Vec<String> = frame_rows(frame).into_iter().flat_map(|row| words(row, "datums")).map(|d| d.to_uppercase().replace('-', " ")).collect();
            for part in named.iter().flat_map(|datums| datums.split_whitespace()) {
                let first: String = part.chars().take(1).collect();
                let letters: String = part.chars().filter(|c| c.is_alphabetic() && !"MLSPFUT".contains(*c)).take(2).collect();
                let letter = if letters.is_empty() { first } else { letters };
                let lead: String = letter.chars().take(1).collect();
                if !letter.is_empty() && !defined.contains(&letter) && !defined.contains(&lead) {
                    let message = format!("The frame {id} refers to datum {letter}, but no datum {letter} is marked on the drawing.");
                    let fix = format!("add_datum(letter='{letter}', view=..., target=<the surface it is>) or correct the frame with edit_item");
                    self.found.push(Finding::warning("DATUM_UNDEFINED", message).item(id).view(Some(word(frame, "view"))).fix(fix));
                }
            }
        }
    }

    fn true_positions(&mut self, every: &[&Map], frames: &[&Map]) {
        let Some(first) = frames.iter().find(|f| word(f, "characteristic") == "position" && is_set(f, "datums")) else { return };
        let exact = every.iter().any(|i| tolerance_is(i, "basic") || group(i, "live").is_some() || item_id(i).starts_with("ht_"));
        if !exact {
            let message = "A position tolerance says how far a feature may be from its true position, but no dimension on the drawing is basic (boxed), so the true position is not stated.";
            let fix = "set_tolerance(item=<each locating dimension>, tolerance={'type': 'basic'}), or locate the holes with add_hole_table";
            self.found.push(Finding::warning("POSITION_NOT_BASIC", message.into()).item(item_id(first)).view(Some(word(first, "view"))).fix(fix));
        }
    }

    fn title_fields(&mut self) {
        let drawing = self.drawing;
        let empty = |values: &Map, field: &str| said(values, field).trim().is_empty();
        for field in REQUIRED {
            if self.is_assembly() && field == "material" || !drawing.template.field_ids().any(|id| id == field) {
                continue;
            }
            // An entry emptied on purpose stays empty; one never made may have a standing value in the title block.
            if !drawing.title.contains_key(field) && empty(&drawing.template.defaults, field) {
                let message = format!("Title block field '{field}' is empty.");
                self.found.push(Finding::warning("TITLE_FIELD_EMPTY", message).fix(format!("set_title_block(fields={{'{field}': '...'}})")));
            }
        }
    }

    /// Every hole a view shows as a circle has its centre marked, by lines through it in two directions.
    pub(super) fn center_marks(&mut self) {
        for (id, rt) in &self.layout.views {
            if self.model.is_none() || !["standard", "auxiliary", "section", "detail"].contains(&rt.rec.kind.as_str()) {
                continue;
            }
            let mut bare: Vec<&str> = vec![];
            let mut seen: Vec<Pt> = vec![];
            for hole in rt.features().holes.iter().filter(|h| (dot(h.direction, rt.camera.eye).abs() - 1.0).abs() < 1e-6) {
                let middle = rt.geom.whole().project(hole.entry);
                let Some(radius) = rt.shown_hole_radius(middle, hole.diameter / 2.0) else { continue };
                let q = rt.to_sheet(middle);
                if radius * rt.scale < 0.8 || seen.iter().any(|p| g::dist(*p, q) < 0.05) {
                    continue;
                }
                seen.push(q);
                let through = self.layout.ann.near_box(g::box_grow([q[0], q[1], q[0], q[1]], 1.0)).into_iter();
                let through = through.filter(|s| matches!(s.tag.role, Role::Center | Role::CenterSolid | Role::Cut) && g::cross(g::unit(g::sub(s.b, s.a)), g::sub(q, s.a)).abs() < 0.1);
                let ways: Vec<Pt> = through.map(|s| g::unit(g::sub(s.b, s.a))).collect();
                if !ways.iter().any(|a| ways.iter().any(|b| g::cross(*a, *b).abs() > 0.3)) {
                    bare.push(&hole.id);
                }
            }
            if !bare.is_empty() {
                let targets = bare.iter().map(|h| format!("'{h}'")).collect::<Vec<_>>().join(", ");
                let message = format!("View {id} shows {} as circle{} without a centre mark.", bare.join(", "), plural(bare.len()));
                self.found.push(Finding::error("CENTER_MARK_MISSING", message).view(Some(id)).fix(format!("add_center_marks(view='{id}', features=[{targets}])")));
            }
        }
    }
}
