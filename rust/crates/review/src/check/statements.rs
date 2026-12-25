//! What a drawing has to say in words: its unit, its standard, the tolerance of what has none of its own; and the place of
//! holes made to a close size.

use std::sync::LazyLock;

use dimension_document::Map;
use dimension_geom::features::Hole;
use dimension_place::title_values;
use dimension_sheet::drawing::{Drawing, item_id};
use dimension_sheet::style::{Standard, Units};
use dimension_sheet::value::float;
use regex::Regex;

use super::SheetCheck;
use crate::Finding;
use crate::values::{frame_rows, group, is_set, kind, said, word};

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is fixed")
}

static UNIT: LazyLock<Regex> = LazyLock::new(|| pattern(r"MILLIMET|\bMM\b|\bINCH(ES)?\b|\bIN INCH"));
// Those that say how to dimension; an ISO number in a material or a screw is another thing.
static STANDARD: LazyLock<Regex> = LazyLock::new(|| pattern(r"\bY\s*14\.5|\bISO\s*(128|129|1101|2768|5459|8015|14405|22081)\b|\bBS\s*8888|\bDIN\s*406\b|\bJIS\s*B|\bAS\s*1100|\bCSA\s*B78|\bGB/T\s*(1182|4458)"));
static GENERAL: LazyLock<Regex> = LazyLock::new(|| pattern(r"±|\+/-|\+-|\bISO\s*(2768|22081|8062)|GENERAL TOL"));
static FINISH: LazyLock<Regex> = LazyLock::new(|| pattern(r"\bRA\b|\bRA\s*\d|\bRZ\b|\bRMS\b|FINISH: *[A-Z0-9]|SURFACE (FINISH|TEXTURE|ROUGHNESS)|FINISH ALL|MILL FINISH"));
static ANGLE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(±|\+/-)\s*\d+(?:[.,]\d+)?\s*(°|DEG)|\bISO\s*(2768|22081|8062)|ANG[A-Z.]*[^0-9]*(±|\+/-)|PROFILE"));

/// A size tolerance this narrow in mm belongs to a fit: the place of the hole matters as much.
const CLOSE: f64 = 0.06;

fn unit_note(drawing: &Drawing) -> &'static str {
    if drawing.style.units == Units::Inch { "DIMENSIONS IN INCHES" } else { "DIMENSIONS IN MILLIMETERS" }
}

fn standard_note(drawing: &Drawing) -> &'static str {
    if drawing.style.standard == Standard::Iso { "DIMENSIONING ISO 129-1, TOLERANCING ISO 8015" } else { "DIMENSIONING AND TOLERANCING PER ASME Y14.5-2018" }
}

/// The general note that mends a finding by itself, for what the program knows without being told.
pub fn note_for(code: &str, drawing: &Drawing) -> Option<&'static str> {
    match code {
        "UNITS_NOT_STATED" => Some(unit_note(drawing)),
        "STANDARD_NOT_STATED" => Some(standard_note(drawing)),
        _ => None,
    }
}

impl SheetCheck<'_> {
    /// Everything lettered in the title block and in notes, in capitals.
    fn stated(&self) -> (Vec<String>, bool) {
        let values = title_values(self.drawing, self.sheet);
        let template = &self.drawing.template;
        let mut all: Vec<String> = template.fields.iter().map(|f| format!("{}: {}", f.label, said(&values, &f.id)).to_uppercase()).collect();
        let notes = self.drawing.sheets.iter().flat_map(|s| &s.items).filter(|i| kind(i) == "note");
        all.extend(notes.flat_map(|item| said(item, "text").to_uppercase().lines().map(String::from).collect::<Vec<_>>()));
        (all, template.field_ids().any(|id| id == "units"))
    }

    /// Unit, standard, general tolerances.
    pub(super) fn statements(&mut self) {
        let every = || self.drawing.sheets.iter().flat_map(|s| &s.items);
        if !every().any(|i| super::is_dimension(kind(i)) || ["hole_callout", "thread"].contains(&kind(i))) {
            return; // nothing is dimensioned yet
        }
        let (stated, unit_field) = self.stated();
        let says = |what: &Regex| stated.iter().any(|line| what.is_match(line));
        let kept = "<the notes that are there already>";
        let mut missing: Vec<(&'static str, &str, String)> = vec![];
        if !unit_field && !says(&UNIT) {
            missing.push(("UNITS_NOT_STATED", "The drawing does not say which unit its dimensions are in.", format!("tidy_drawing(), or set_general_notes(lines=['{}', {kept}])", unit_note(self.drawing))));
        }
        if !says(&STANDARD) {
            missing.push(("STANDARD_NOT_STATED", "The drawing does not name the standard it is dimensioned to.", format!("tidy_drawing(), or set_general_notes(lines=['{}', {kept}])", standard_note(self.drawing))));
        }
        if !self.is_assembly() {
            if !says(&GENERAL) {
                missing.push(("GENERAL_TOLERANCE_MISSING", "The drawing gives no general tolerance for the dimensions that have none of their own.", format!("set_general_notes(lines=['UNLESS OTHERWISE SPECIFIED: LINEAR ±<mm>, ANGLES ±<degrees>°', {kept}]) with the values the part needs")));
            } else if !says(&ANGLE) {
                missing.push(("GENERAL_TOLERANCE_MISSING", "The general tolerance covers lengths but not angles, the unmarked right angles among them.", format!("set_general_notes(lines=[<the tolerance note with ', ANGLES ±<degrees>°' added>, {kept}])")));
            }
        }
        static NOTED: LazyLock<Regex> = LazyLock::new(|| pattern(r"UNLESS[^±]*(±|\+/-)|TOLERANCES?:?\s*(±|\+/-)|\bISO\s*(2768|22081)"));
        let in_title = said(&title_values(self.drawing, self.sheet), "tolerances").to_uppercase();
        let notes = || every().filter(|i| kind(i) == "note").map(|i| said(i, "text").to_uppercase().split_whitespace().collect::<Vec<_>>().join(" "));
        if GENERAL.is_match(&in_title) && notes().any(|text| NOTED.is_match(&text)) {
            // What stands in the title block by itself gives way to what somebody wrote for this part.
            let own = is_set(&self.drawing.title, "tolerances");
            let fix = if own { "keep one of them: set_general_notes(lines=[<the notes without the tolerances>]) or set_title_block(fields={'tolerances': 'SEE NOTES'})" } else { "set_title_block(fields={'tolerances': 'SEE NOTES'})" };
            missing.push(("GENERAL_TOLERANCE_TWICE", "The notes and the title block both give general tolerances, and a reader cannot tell which of them count.", fix.into()));
        }
        let finished = every().any(|i| kind(i) == "finish") || says(&FINISH);
        self.found.extend(missing.into_iter().map(|(code, message, fix)| Finding::error(code, message.into()).fix(fix)));
        if !finished && !self.is_assembly() {
            let message = "The drawing gives no surface finish, neither on a surface nor in the notes.";
            self.found.push(Finding::warning("FINISH_NOT_STATED", message.into()).fix(format!("set_general_notes(lines=['SURFACE FINISH Ra <value> UNLESS OTHERWISE SPECIFIED', {kept}]), and add_surface_finish on the surfaces that need another")));
        }
    }

    /// Width of the size tolerance of an item in mm; None when it has none of its own.
    fn width(&self, item: &Map) -> Option<f64> {
        let tolerance = group(item, "tolerance")?;
        let number = |key: &str| tolerance.get(key).and_then(|v| float(v).ok());
        match word(tolerance, "type") {
            "fit" => {
                let class = said(tolerance, "fit");
                let grade: String = class.chars().filter(char::is_ascii_digit).collect();
                Some(if grade.parse::<u32>().is_ok_and(|n| n <= 8) { 0.0 } else { 1.0 })
            }
            "symmetric" => Some(2.0 * number("value")?.abs()),
            "deviation" => Some((number("upper")? - number("lower")?).abs()),
            "limits" => Some((number("high")? - number("low")?).abs()),
            _ => None,
        }
    }

    /// Holes made to a fit need a toleranced place: a dowel hole of the right size in the wrong place is scrap.
    pub(super) fn close_holes(&mut self) {
        let Some(model) = self.model.filter(|m| !m.is_assembly()) else { return };
        let holes = &model.features;
        // The holes of the model an item stands for, whatever the view calls them.
        let meant = |item: &Map, id: &str| -> Vec<&str> {
            let find = |id: &str| -> Vec<&Hole> {
                let of = |set: &'_ dimension_geom::features::FeatureSet| -> Vec<[f64; 3]> {
                    let pattern = set.pattern(id).or_else(|| set.hole(id).and_then(|h| set.pattern(h.pattern.as_deref()?)));
                    match pattern {
                        Some(p) => p.holes.iter().filter_map(|h| set.hole(h)).map(|h| h.entry).collect(),
                        None => set.hole(id).map(|h| h.entry).into_iter().collect(),
                    }
                };
                let mut entries = of(holes);
                if entries.is_empty() && let Some(rt) = self.view(word(item, "view")) {
                    entries = of(rt.features());
                }
                let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-3);
                holes.holes.iter().filter(|h| entries.iter().any(|e| near(*e, h.entry))).collect()
            };
            find(id).into_iter().map(|h| h.id.as_str()).collect()
        };
        let every: Vec<&Map> = self.drawing.sheets.iter().flat_map(|s| &s.items).filter(|i| !is_set(i, "lost")).collect();
        let on = |item: &Map| said(group(item, "target").unwrap_or(item), "ref");
        // An edge of a hole stands for the hole.
        let of_end = |item: &Map, id: &str| -> Vec<&str> {
            let direct = meant(item, id);
            if !direct.is_empty() {
                return direct;
            }
            let (own, set) = match self.view(word(item, "view")).filter(|rt| rt.cut.is_some()) {
                Some(rt) => (&rt.geom.whole().body, rt.features()),
                None => (&model.body, holes),
            };
            let faces = own.edges.get(id).map(|e| e.faces.clone()).unwrap_or_default();
            set.holes.iter().filter(|h| h.faces.iter().any(|f| faces.contains(f))).flat_map(|h| meant(item, &h.id)).collect()
        };
        let mut placed: Vec<&str> = vec![];
        for item in &every {
            match kind(item) {
                "gdt" => {
                    let locates = frame_rows(item).iter().any(|row| ["position", "profile_surface", "profile_line", "concentricity", "symmetry", "circular_runout", "total_runout"].contains(&word(row, "characteristic")));
                    if !locates {
                        continue;
                    }
                    placed.extend(of_end(item, &on(item)));
                    // A frame may hang under the callout of the hole.
                    if let Some(host) = every.iter().find(|h| item_id(h) == said(item, "on")) {
                        placed.extend(of_end(host, &on(host)));
                    }
                }
                "linear"
                    if self.width(item).is_some() => {
                        for end in ["a", "b"].iter().filter_map(|key| group(item, key)) {
                            placed.extend(of_end(item, word(end, "ref")));
                        }
                    }
                _ => {}
            }
        }
        // What is measured from needs no place of its own: the datum holes.
        for item in every.iter().filter(|i| kind(i) == "datum" || kind(i) == "gdt" && is_set(i, "datum")) {
            placed.extend(of_end(item, &on(item)));
            if let Some(host) = every.iter().find(|h| [said(item, "on"), said(item, "under")].iter().any(|id| !id.is_empty() && item_id(h) == id)) {
                placed.extend(of_end(host, &on(host)));
            }
        }
        let mut said_for: Vec<&str> = vec![];
        let mut found = vec![];
        for item in &every {
            if !["hole_callout", "diameter"].contains(&kind(item)) || self.width(item).is_none_or(|w| w > CLOSE) {
                continue;
            }
            let mine = of_end(item, &on(item));
            let loose: Vec<&str> = mine.iter().copied().filter(|h| !placed.contains(h) && !said_for.contains(h)).collect();
            if loose.is_empty() || self.on_main_axis(model, &loose) {
                continue;
            }
            let id = item_id(item);
            let message = format!("{id} gives {} a close size, but nothing says how exactly {} placed.", loose.join(", "), if loose.len() == 1 { "it has to be" } else { "they have to be" });
            let fix = format!("add_gdt_frame(on='{id}', characteristic='position', tolerance=<mm>, diameter_zone=True, datums=[...]) with basic dimensions to the holes, or a tolerance on the dimensions that locate them");
            said_for.extend(loose);
            found.push(Finding::error("LOCATION_NOT_TOLERANCED", message).item(id).view(Some(word(item, "view"))).fix(fix));
        }
        self.found.extend(found);
    }

    /// The bore of a turned part is its axis: it is not placed from anything.
    fn on_main_axis(&self, model: &dimension_geom::model::Model, ids: &[&str]) -> bool {
        let features = &model.features;
        let Some(axis) = features.turned_axis else { return false };
        let center = model.body.center();
        ids.iter().filter_map(|id| features.hole(id)).all(|h| {
            let off = dimension_geom::vec::cross(dimension_geom::vec::sub(h.entry, center), axis);
            dimension_geom::vec::dot(off, off) < 1e-4 && dimension_geom::vec::dot(h.direction, axis).abs() > 0.999
        })
    }
}
