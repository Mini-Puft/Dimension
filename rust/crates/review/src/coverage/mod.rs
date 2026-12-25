//! Is the part fully dimensioned? A check of content, beside the placement rules.
//!
//! For every feature the model is known to have, look for its size and its position among the dimensions, callouts and
//! notes on all sheets. Sizes are matched by value, so a diameter given as a ⌀ dimension, a hole callout or a note all
//! count. The result is a list of what is missing, each with the tool call that would add it. It cannot tell whether the
//! dimensions chosen suit how the part works; that stays with the engineer.

mod given;
mod placing;

use dimension_document::{Document, DraftError, Result};
use dimension_geom::features::SlotKind;
use dimension_geom::model::Model;
use dimension_sheet::style::{Style, fmt_length};
use dimension_sheet::value::g;
use serde::{Serialize, Serializer};

use crate::values::said;
pub(crate) use given::Given;

/// One thing the drawing does not say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Gap {
    pub feature: String,
    pub missing: String,
    pub fix: String,
}

/// How many of each kind of feature were looked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Checked {
    pub overall_sizes: usize,
    pub holes: usize,
    pub hole_patterns: usize,
    pub outside_diameters: usize,
    pub radii: usize,
    pub chamfers: usize,
    pub slots: usize,
    pub tapers: usize,
    pub bends: usize,
    pub spheres: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Coverage {
    pub complete: bool,
    pub missing: Vec<Gap>,
    /// None while the drawing has no views: nothing was looked for.
    #[serde(serialize_with = "or_empty")]
    pub checked: Option<Checked>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn or_empty<S: Serializer>(checked: &Option<Checked>, to: S) -> std::result::Result<S::Ok, S::Error> {
    match checked {
        Some(checked) => checked.serialize(to),
        None => to.collect_map::<&str, usize, _>([]),
    }
}

/// Half of a thousandth of an inch.
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= (2e-4 * a.abs().max(b.abs())).max(0.013)
}

fn has(values: &[f64], target: f64) -> bool {
    values.iter().any(|&v| close(v, target))
}

pub fn coverage(document: &mut Document) -> Result<Coverage> {
    let Some(model) = document.model.clone() else { return Err(DraftError::new("No model is loaded.")) };
    if document.drawing.sheets.iter().all(|s| s.views.is_empty()) {
        let gap = Gap { feature: "drawing".into(), missing: "views".into(), fix: "add_standard_views(views=['front', 'top', 'right', 'iso'])".into() };
        return Ok(Coverage { complete: false, missing: vec![gap], checked: None, note: None });
    }
    let given = Given::read(document, &model);
    let drawing = &document.drawing;
    let mut look = Look { model: &model, given: &given, style: &drawing.style, missing: vec![] };
    look.overall();
    if !model.is_assembly() {
        look.holes();
        look.round_features();
        look.keyways();
        look.spheres();
        look.slots();
        look.bent_and_tapered();
    }
    for letter in given.used_datums.difference(&given.datum_letters) {
        let fix = format!("add_datum(letter='{letter}', view=..., target=<the datum edge>)");
        look.need(format!("datum {letter}"), "a feature control frame refers to it but no datum feature is marked", fix);
    }
    let block = &drawing.template;
    let entries = if drawing.title.contains_key("tolerances") { &drawing.title } else { &block.defaults };
    if block.field_ids().any(|id| id == "tolerances") && said(entries, "tolerances").trim().is_empty() {
        look.need("title block", "general tolerances", "set_title_block(fields={'tolerances': '...'})");
    }

    let features = &model.features;
    let checked = Checked {
        overall_sizes: 3,
        holes: features.holes.len(),
        hole_patterns: features.patterns.len(),
        outside_diameters: features.diameters.len(),
        radii: features.fillets.len(),
        chamfers: features.chamfers.len(),
        slots: features.slots.len(),
        tapers: features.tapers.len(),
        bends: features.bends.len(),
        spheres: features.spheres.len(),
    };
    let mut note = String::from("Sizes are matched by value against dimensions, callouts and notes on every sheet. This finds what is missing; it does not judge whether the dimensions suit how the part works.");
    if model.features_skipped {
        note += " Feature recognition was skipped for this model, so only overall sizes were checked.";
    }
    if model.is_assembly() {
        note += " This is an assembly: only overall sizes are expected.";
    }
    Ok(Coverage { complete: look.missing.is_empty(), missing: look.missing, checked: Some(checked), note: Some(note) })
}

/// The search for what is missing.
struct Look<'a> {
    model: &'a Model,
    given: &'a Given,
    style: &'a Style,
    missing: Vec<Gap>,
}

impl Look<'_> {
    fn need(&mut self, feature: impl Into<String>, missing: impl Into<String>, fix: impl Into<String>) {
        self.missing.push(Gap { feature: feature.into(), missing: missing.into(), fix: fix.into() });
    }

    /// A length as this drawing writes it (millimetres or inches).
    fn len(&self, value: f64) -> String {
        fmt_length(value, self.style, None, None)
    }

    fn overall(&mut self) {
        let given = self.given;
        let b = self.model.bbox();
        // A meshed assembly's box and its projected outline differ by the mesh sag.
        let slack = if self.model.fast { 0.15 } else { 0.0 };
        for (n, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
            let size = b[n + 3] - b[n];
            // A round part's box comes from its facets and falls a hair short of the true diameter: a diameter within a
            // quarter of a percent above the box is that overall size.
            let round = given.diameters.iter().any(|v| (0.0..=0.0025 * size).contains(&(v - size)));
            let mut straight = given.linear.iter().chain(&given.diameters).chain(&given.ordinates);
            if size > 1e-6 && !round && !straight.any(|&v| (v - size).abs() <= slack || close(v, size)) {
                let missing = format!("{} is not dimensioned", self.len(size));
                self.need(format!("overall size along {axis}"), missing, "add_linear_dimension(view=<view showing this direction>, from='left', to='right') or from='bottom', to='top'");
            }
        }
    }

    /// Outside diameters, radii and chamfers.
    fn round_features(&mut self) {
        let (features, given) = (&self.model.features, self.given);
        for od in features.diameters.iter().filter(|od| !has(&given.diameters, od.diameter)) {
            let fix = format!("add_diameter_dimension(view=<view showing it from the side>, feature='{}')", od.id);
            self.need(format!("outside diameter {} (⌀{})", od.id, self.len(od.diameter)), "size", fix);
        }
        for fillet in features.fillets.iter().filter(|f| f.kind == "fillet") {
            let (id, r, count) = (&fillet.id, fillet.radius, fillet.count);
            if !(has(&given.radii, r) || has(&given.diameters, 2.0 * r) || has(&given.note_numbers, r)) {
                let shown = self.len(r);
                let fix = format!("add_radius_dimension(view=<view showing it as an arc>, feature='{id}', count={count}) or a general note such as 'ALL UNSPECIFIED RADII R{shown}'");
                self.need(format!("radius {id} (R{shown}, {count} places)"), "size", fix);
            }
        }
        let broken = ["CHAMFER", "X 45", "BREAK"].iter().any(|word| given.note_text.contains(word));
        for chamfer in &features.chamfers {
            if !(given.chamfer_items || broken && has(&given.note_numbers, chamfer.size)) {
                let feature = format!("chamfer {} ({} X {}°)", chamfer.id, self.len(chamfer.size), g(chamfer.angle));
                self.need(feature, "size", "add_chamfer_callout(view=<view showing its sloping edge>, edge=<that edge>) or a general note");
            }
        }
    }

    fn keyways(&mut self) {
        let linear = &self.given.linear;
        for hole in &self.model.features.holes {
            let Some(key) = &hole.keyway else { continue };
            let feature = format!("keyway of hole {}", hole.id);
            if !has(linear, key.width) {
                self.need(&feature, format!("width {}", self.len(key.width)), "add_linear_dimension across its two sides (direction='perpendicular')");
            }
            if !(has(linear, key.bore_plus_keyway) || has(linear, key.depth)) {
                let missing = format!("depth: {} from its floor to the far side of the bore (or {} deep)", self.len(key.bore_plus_keyway), self.len(key.depth));
                self.need(&feature, missing, "add_linear_dimension in a view looking along the bore, from the keyway floor to the opposite side of the bore");
            }
        }
    }

    fn spheres(&mut self) {
        let given = self.given;
        for sphere in &self.model.features.spheres {
            let (d, r) = (sphere.diameter, sphere.radius);
            if !(has(&given.diameters, d) || has(&given.radii, r) || has(&given.note_numbers, d) || has(&given.note_numbers, r)) {
                let fix = "add_diameter_dimension or add_radius_dimension on its outline with spherical=True (S⌀, SR)";
                self.need(format!("spherical surface {} ({})", sphere.id, sphere.callout), "size", fix);
            }
        }
    }

    fn slots(&mut self) {
        let given = self.given;
        for slot in &self.model.features.slots {
            let (feature, width, length) = (format!("slot {}", slot.id), slot.width, slot.length);
            if !(has(&given.linear, width) || has(&given.radii, width / 2.0)) {
                let fix = "add_linear_dimension across the two long sides (direction='perpendicular'), or add_radius_dimension on an end with a note 'FULL R'";
                self.need(&feature, format!("width {}", self.len(width)), fix);
            }
            if slot.kind == SlotKind::ArcSlot {
                self.curved_slot(&feature, width, length, slot.radius.unwrap_or(0.0), slot.angle.unwrap_or(0.0));
                continue;
            }
            if !(has(&given.linear, length) || has(&given.linear, length - width)) {
                let missing = format!("length {} (or {} between end centres)", self.len(length), self.len(length - width));
                self.need(&feature, missing, "add_linear_dimension between the two end arcs");
            }
            let over_shaft = slot.over_shaft.filter(|o| slot.kind == SlotKind::Keyseat && *o != 0.0);
            if let Some(over) = over_shaft.filter(|&o| !(has(&given.linear, o) || slot.depth.is_some_and(|d| has(&given.linear, d)))) {
                let deep = slot.depth.map_or("?".into(), |d| self.len(d));
                let missing = format!("depth: {} from its floor to the far side of the shaft (or {deep} deep)", self.len(over));
                self.need(format!("keyseat {}", slot.id), missing, "add_linear_dimension in a view looking along the shaft, from the keyseat floor to the opposite side");
            }
        }
    }

    /// A slot curved about a centre: the radius of its centre line (or of both walls), and how far round it runs.
    fn curved_slot(&mut self, feature: &str, width: f64, length: f64, radius: f64, angle: f64) {
        let given = self.given;
        let (inner, outer) = (radius - width / 2.0, radius + width / 2.0);
        if !(has(&given.radii, radius) || has(&given.diameters, 2.0 * radius) || has(&given.radii, inner) || has(&given.radii, outer)) {
            let missing = format!("radius R{} of its centre line (or R{} and R{} of its walls)", self.len(radius), self.len(inner), self.len(outer));
            self.need(feature, missing, "add_radius_dimension on a wall of the slot");
        }
        if !(has(&given.angles, angle) || [inner, radius, outer].iter().any(|r| has(&given.arc_lengths, angle.to_radians() * r))) {
            let missing = format!("extent: {}° between its end centres (or the arc length {} on its centre line)", g(angle), self.len(length));
            self.need(feature, missing, "add_angular_dimension between the two end centres, or add_arc_length_dimension on a wall");
        }
    }

    fn bent_and_tapered(&mut self) {
        let (features, given) = (&self.model.features, self.given);
        for taper in &features.tapers {
            let angle = taper.included_angle;
            if !(given.taper_items || has(&given.angles, angle) || has(&given.angles, angle / 2.0)) {
                let fix = format!("add_taper_callout(view=<view showing it from the side>, target='{}')", taper.id);
                self.need(format!("taper {}", taper.id), "ratio or angle", fix);
            }
        }
        for bend in &features.bends {
            let r = bend.inside_radius;
            if !(has(&given.radii, r) || has(&given.diameters, 2.0 * r) || has(&given.note_numbers, r)) {
                let shown = self.len(r);
                let fix = format!("add_radius_dimension on the bend, or a note such as 'ALL BENDS R{shown}'");
                self.need(format!("bend {}", bend.id), format!("inside radius R{shown}"), fix);
            }
        }
        if let Some(t) = features.sheet_thickness.filter(|t| *t != 0.0)
            && !(has(&given.linear, t) || has(&given.note_numbers, t))
        {
            self.need("sheet", format!("thickness {}", self.len(t)), "add_linear_dimension across the thickness in an edge view, or state it in the notes");
        }
    }
}
