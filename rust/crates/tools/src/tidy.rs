//! Puts right by itself what the check finds, as far as no decision about the part is needed: centre lines, the notes that
//! name unit and standard, even spacing, and items that stand badly, each of which gets another place.
//!
//! Every new place is tried on the drawing and checked again with all the rules. It is kept when the sheet has fewer
//! findings afterwards; otherwise the item stays where it was.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use dimension_document::{Document, Map, Move, Result, ViewChange};
use dimension_place::{Way, free_places, revision_box};
use dimension_geom::features::Hole;
use dimension_geom::project::EntKind;
use dimension_review::{Finding, Load, Severity, check, check_finished, half_of, led_up_to, loads, note_for};
use dimension_sheet::drawing::Drawing;
use regex::Regex;
use serde_json::Value;

use crate::looks::Looks;
use crate::tool::{TOOLS, map};

static CALL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\w+)\((.*?)\)").expect("the pattern is fixed"));
static NAMED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\w+)=(\[[^\]]*\]|'[^']*')").expect("the pattern is fixed"));

/// The call at the start of a fix with its arguments, when nothing in it has to be filled in.
pub fn ready(fix: &str) -> Option<(String, Map)> {
    let call = CALL.captures(fix).filter(|c| !c[2].contains(['<', '.']))?;
    let value = |text: &str| serde_json::from_str::<Value>(&text.replace('\'', "\"")).ok();
    let mut arguments: Map = NAMED.captures_iter(&call[2]).filter_map(|a| Some((a[1].to_owned(), value(&a[2])?))).collect();
    if arguments.is_empty() && !call[2].is_empty() {
        let first = TOOLS.iter().find(|t| t.name == &call[1])?.required.first()?.to_string();
        arguments.insert(first, call[2].trim_matches('\'').into());
    }
    Some((call[1].to_owned(), arguments))
}

/// Rounds of putting right, spacing and checking again.
const ROUNDS: usize = 4;
/// So many handfuls of places are tried for one sheet, and so many more at a smaller scale. (A count and not a time, so
/// that a slow computer comes to the same drawing.)
const HANDFULS: usize = 70;
const AGAIN: usize = 60;
/// And so many with two items moved together, for what is left then.
const PAIRS: usize = 60;

/// A sheet whose views all have this much space round them is not too full.
const ROOMY: f64 = 15.0;
/// More room than this missing on a sheet in mm is not found by moving things about: its views are too large.
const CRAMPED: f64 = 5.0;

/// How many places are tried at the same time.
const TOGETHER: usize = 7;

/// Findings that another place for the item can mend.
pub(crate) const PLACES: [&str; 35] = [
    "DATUM_ON_ARROW",
    "ARROW_ON_OPENING",
    "DIM_FAR", "EXT_LONG", "LEADER_ALONG_LINE", "ARROW_AT_CORNER",
    "TABLES_UNEVEN", "SYMBOL_ON_NOTHING",
    "TEXT_ON_LINE", "TEXT_ON_PART", "TEXT_INSIDE_OUTLINE", "TEXT_OVERLAP", "TEXT_ON_BORDER", "TITLE_OVERLAP", "OFF_SHEET", "VIEW_OVERLAP", "DIM_INSIDE_OUTLINE", "DIMLINE_CROSSES_PART",
    "DIMLINES_CROSS", "EXT_CROSSES_PART", "EXT_CROSSES_DIMLINE", "LEADER_CROSSES_DIM", "LEADER_CROSSES_TEXT", "LEADER_FLAT", "LEADER_ACUTE", "LEADER_CROSSES_PART", "LEADER_THROUGH_PART",
    "SYMBOL_ON_LINE", "LEADER_SHORT", "TOO_CLOSE", "LEADER_LONG", "SPACING_FIRST", "SPACING_STACK", "LINES_COINCIDE", "EXT_NO_GAP",
];

/// Errors, then warnings: the fewer the better.
fn score(found: &[Finding]) -> (usize, usize) {
    let errors = found.iter().filter(|f| f.severity == Severity::Error).count();
    (errors, found.len() - errors)
}

/// The same without what spacing the views afterwards puts right.
fn placed_score(found: &[Finding]) -> (usize, usize) {
    let errors = found.iter().filter(|f| f.severity == Severity::Error && f.code != "LAYOUT_UNEVEN").count();
    (errors, found.iter().filter(|f| f.severity != Severity::Error && f.code != "LAYOUT_UNEVEN").count())
}

/// Other places for an item, those first that the program would choose.
fn places(kind: &str, side: Option<&str>) -> Vec<Move<'static>> {
    let mut out = vec![Move { auto: true, ..Move::default() }];
    if kind == "linear" {
        let level = side.is_none_or(|s| ["top", "bottom"].contains(&s));
        let sides = if level { ["top", "bottom"] } else { ["left", "right"] };
        out.extend(sides.map(|side| Move { side: Some(side), ..Move::default() }));
        for shift in [6.0, -6.0, 10.0, -10.0] {
            out.push(Move { text_shift: Some(shift), ..Move::default() });
        }
        for offset in [14.0, 18.0, 22.0, 26.0, 34.0, 42.0, 50.0] {
            out.extend(sides.map(|side| Move { side: Some(side), offset: Some(offset), ..Move::default() }));
        }
    }
    out
}

/// Something to try with an item that stands badly.
enum Try {
    Move(Move<'static>),
    /// The same size on another one of the equal features it stands for.
    Other([Map; 2]),
    /// Pointed at the other outline line of its cylinder or cone.
    Flank(Map),
    /// The program chooses the place again: these settings of the item go.
    Without(&'static [&'static str]),
    /// Another way for the leader.
    Leader(Way),
    /// The arc of an angle, at this distance from its corner.
    Arc(f64),
    /// Side by side with its tops level: where the table stands then.
    Beside(f64, f64),
    /// Moved by this much, and with it the one that belongs to it.
    Both(String, [f64; 2]),
}

/// Where an item was put earlier; the place may no longer suit what stands round it now.
const PLACE: &[&str] = &["angle", "length", "variant", "along"];
const OUTSIDE: &[&str] = &["near", "side", "offset", "text_shift"];

/// How a drawing scores after a change, the drawing, and what is still found.
type Outcome = ((usize, usize), Drawing, Vec<Finding>);
/// The same with one item in the way moved as well: first how much is wrong with that one.
type Traded = ((usize, usize, usize), Drawing, Vec<Finding>);

struct Tidy<'a> {
    doc: &'a mut Document,
    done: Vec<String>,
    tried: HashMap<(String, String), usize>,
    /// What is left of the handfuls.
    left: usize,
    pairs: usize,
}

impl Tidy<'_> {
    /// The notes that say in which unit and to which standard the drawing is made, before those that are there.
    fn notes(&mut self, found: &[Finding]) -> Result<()> {
        let mut lines: Vec<String> = vec![];
        for finding in found {
            lines.extend(note_for(finding.code, &self.doc.drawing).map(String::from));
        }
        let Some(first) = self.doc.drawing.sheets.first().map(|s| s.id.clone()).filter(|_| !lines.is_empty()) else { return Ok(()) };
        let old = self.doc.drawing.sheets[0].items.iter().find(|i| i.get("id").is_some_and(|id| id == "notes"));
        let count = lines.len();
        lines.extend(entries(old.and_then(|i| i.get("text")).and_then(Value::as_str).unwrap_or("")));
        self.doc.set_general_notes(Some(&first), &lines, None, None)?;
        self.done.extend(lines[..count].iter().map(|line| format!("general note added: {line}")));
        Ok(())
    }

    /// Centre lines on nothing go, missing ones come; views nobody can place get a name.
    fn center_lines(&mut self, found: &[Finding]) -> Result<()> {
        for finding in found {
            match (finding.code, &finding.item, finding.fix.as_deref().and_then(ready)) {
                ("CENTER_LINE_ON_NOTHING", Some(item), _) => {
                    self.doc.delete_item(item, Some(&finding.sheet))?;
                    self.done.push(format!("{item} deleted: a centre line on nothing"));
                }
                ("CENTER_LINE_MISSING" | "CENTER_MARK_MISSING", _, Some((tool, with))) if tool == "add_center_marks" => {
                    let view = with.get("view").and_then(Value::as_str).unwrap_or("");
                    let features: Vec<String> = with.get("features").and_then(Value::as_array).into_iter().flatten().filter_map(|f| f.as_str().map(String::from)).collect();
                    // One at a time: a hole the view cannot mark must not keep the others from being marked.
                    let added: Vec<String> = features.into_iter().filter(|f| self.doc.add_center_marks(view, std::slice::from_ref(f)).is_ok_and(|ids| !ids.is_empty())).collect();
                    if !added.is_empty() {
                        self.done.push(format!("centre lines added in {view}: {}", added.join(", ")));
                    }
                }
                ("VIEW_NAME_ALONE", _, _) if finding.view.is_some() => {
                    let view = finding.view.as_deref().unwrap_or("");
                    self.doc.set_view(view, &ViewChange { label: Some(""), ..ViewChange::default() })?;
                    self.done.push(format!("the name of {view} left out: where it stands says the same"));
                }
                ("VIEW_NOT_NAMED", _, Some((_, with))) => {
                    let said = |key: &str| with.get(key).and_then(Value::as_str).unwrap_or("");
                    self.doc.set_view(said("view"), &ViewChange { label: Some(said("label")), ..ViewChange::default() })?;
                    self.done.push(format!("{} named {}", said("view"), said("label")));
                }
                ("GENERAL_TOLERANCE_TWICE", _, _) if finding.fix.as_deref().is_some_and(|f| f.starts_with("set_title_block")) => {
                    self.doc.set_title(&map! {"tolerances": "SEE NOTES"})?;
                    self.done.push("the standing tolerances in the title block gave way to those in the notes".into());
                }
                ("DUPLICATE_DIMENSION" | "CLOSED_CHAIN", Some(item), _) => self.for_information(finding, item)?,
                ("ONLY_FOR_INFORMATION", Some(item), _) => {
                    self.doc.edit_item(item, &map! {"tolerance": Value::Null}, Some(&finding.sheet))?;
                    self.done.push(format!("{item} without its parentheses: nothing else gives this size"));
                }
                ("ANGLE_NOT_NEEDED", Some(item), _) => {
                    self.doc.delete_item(item, Some(&finding.sheet))?;
                    self.done.push(format!("{item} deleted: a square angle needs no dimension"));
                }
                ("NAME_FAR", Some(note), _) => self.symbol_after_note(finding, note)?,
                ("EDGE_NOT_SHOWN", Some(item), _) => self.unseen(finding, item)?,
                ("TOO_CLOSE", _, _) => self.note_beside_symbol(finding)?,
                ("DIM_INSIDE_OUTLINE", Some(item), _) => self.width_over_radius(finding, item)?,
                ("MATING_PART_HIDDEN", _, _) => self.mating_parts(finding),
                ("JOG_NOT_NEEDED", Some(item), _) => {
                    self.doc.edit_item(item, &map! {"foreshortened": false}, Some(&finding.sheet))?;
                    self.done.push(format!("{item} without the jog in its leader"));
                }
                ("DETAIL_SAYS_NOTHING", _, _) => self.as_detail(finding)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// A size that is given elsewhere already goes in parentheses.
    fn for_information(&mut self, finding: &Finding, id: &str) -> Result<()> {
        let sheet = Some(finding.sheet.as_str());
        let Some(item) = self.doc.drawing.sheet(sheet)?.item(id) else { return Ok(()) };
        if finding.severity == Severity::Error && finding.fix.as_deref().is_some_and(|f| f.starts_with("delete_item")) {
            self.doc.delete_item(id, sheet)?;
            self.done.push(format!("{id} deleted: {} gives the same size", finding.other_item.as_deref().unwrap_or("another one")));
            return Ok(());
        }
        let changes = match item.get("type").and_then(Value::as_str) {
            Some("leader_note") => {
                let text = item.get("text").and_then(Value::as_str).unwrap_or("");
                let (first, rest) = text.split_once('\n').map_or((text, String::new()), |(first, rest)| (first, format!("\n{rest}")));
                map! {"text": format!("({first}){rest}")}
            }
            Some("hole_callout" | "thread" | "diameter" | "linear" | "envelope") => map! {"tolerance": {"type": "reference"}},
            _ => return Ok(()),
        };
        self.doc.edit_item(id, &changes, sheet)?;
        let why = finding.other_item.as_ref().map_or("the others give it when they are added up".into(), |other| format!("{other} gives the same size"));
        self.done.push(format!("{id} put in parentheses: {why}"));
        Ok(())
    }

    /// A size taken to an edge that is not drawn: it goes when the drawing says it elsewhere, a note included; otherwise the
    /// view shows its hidden lines.
    fn unseen(&mut self, finding: &Finding, id: &str) -> Result<()> {
        let gaps = |doc: &mut Document| -> Result<usize> { Ok(check_finished(doc, None)?.iter().filter(|f| ["NOT_FULLY_DIMENSIONED", "ONLY_FOR_INFORMATION"].contains(&f.code)).count()) };
        let before = gaps(self.doc)?;
        let was = self.doc.drawing.clone();
        self.doc.delete_item(id, Some(&finding.sheet))?;
        if gaps(self.doc)? <= before {
            self.done.push(format!("{id} deleted: it was taken to an edge that is not drawn, and the size is given elsewhere"));
            return Ok(());
        }
        self.doc.drawing = was;
        self.doc.changed();
        let Some(view) = finding.view.as_deref() else { return Ok(()) };
        self.doc.set_view(view, &ViewChange { show_hidden: Some(true), ..ViewChange::default() })?;
        self.done.push(format!("{view} shows its hidden lines: {id} is taken to one of them"));
        Ok(())
    }

    /// The symbol a note leads up to comes up to the end of the note.
    fn symbol_after_note(&mut self, finding: &Finding, note: &str) -> Result<()> {
        let sheet = finding.sheet.clone();
        let layout = self.doc.layout(Some(&sheet))?;
        let Some(symbol) = finding.other_item.as_deref() else { return Ok(()) };
        let (Some(own), Some(b)) = (layout.find(note).and_then(|p| p.bounds()), layout.find(symbol).and_then(|p| p.bounds())) else { return Ok(()) };
        let by = own[2] + 1.6 * self.doc.drawing.style.text_h - b[0];
        let up = if b[1] < own[3] && own[1] < b[3] { 0.0 } else { (own[1] + own[3] - b[1] - b[3]) / 2.0 };
        if let Some(item) = self.doc.drawing.sheet_mut(Some(&sheet))?.items.iter_mut().find(|i| i.get("id").is_some_and(|v| v == symbol)) {
            let at = item.get("x").and_then(Value::as_f64).unwrap_or(0.0);
            let y = item.get("y").and_then(Value::as_f64).unwrap_or(0.0);
            item.insert("x".into(), (at + by).into());
            item.insert("y".into(), (y + up).into());
        }
        self.doc.changed();
        self.done.push(format!("{symbol} moved up to its note {note}"));
        Ok(())
    }

    /// A general texture symbol and the note that goes on from it read as one line, above the general notes.
    fn note_beside_symbol(&mut self, finding: &Finding) -> Result<()> {
        let sheet = finding.sheet.clone();
        let layout = self.doc.layout(Some(&sheet))?;
        let (Some(a), Some(b)) = (finding.item.as_deref(), finding.other_item.as_deref()) else { return Ok(()) };
        let items = &self.doc.drawing.sheet(Some(&sheet))?.items;
        let is = |id: &str, kind: &str| items.iter().any(|i| i.get("id").is_some_and(|v| *v == id) && i.get("type").is_some_and(|t| t == kind) && !i.contains_key("view") && i.contains_key("x"));
        if is(a, "note") && is(b, "note") {
            return self.notes_apart(&sheet, a, b);
        }
        let (symbol, note) = if is(a, "finish") && is(b, "note") { (a, b) } else if is(b, "finish") && is(a, "note") { (b, a) } else { return Ok(()) };
        let (Some(first), Some(second)) = (layout.find(symbol), layout.find(note)) else { return Ok(()) };
        let (Some(around), Some(text), Some(own)) = (first.bounds(), first.texts.first(), second.texts.first()) else { return Ok(()) };
        let h = self.doc.drawing.style.text_h;
        let mut by = [around[2] + 1.6 * h - own.bounds(0.0)[0], text.center()[1] - own.center()[1]];
        // Both stand where the general notes begin, a little above them.
        let mut lead = [0.0, 0.0];
        if let Some(notes) = layout.find("notes").and_then(|n| n.bounds()).filter(|n| around[1] > n[3] && around[1] - n[3] < 60.0) {
            lead = [notes[0] - around[0], notes[3] + 3.0 * h - around[1]];
        }
        by = [by[0] + lead[0], by[1] + lead[1]];
        for (id, by) in [(symbol.to_owned(), lead), (note.to_owned(), by)] {
            if let Some(item) = self.doc.drawing.sheet_mut(Some(&sheet))?.items.iter_mut().find(|i| i.get("id").is_some_and(|v| *v == id)) {
                for (key, by) in ["x", "y"].into_iter().zip(by) {
                    let at = item.get(key).and_then(Value::as_f64).unwrap_or(0.0);
                    item.insert(key.into(), (at + by).into());
                }
            }
        }
        self.doc.changed();
        self.done.push(format!("{note} lined up with the texture symbol {symbol}"));
        Ok(())
    }

    /// Two loose notes that stand too close: the one further right or further down moves on, just far enough.
    fn notes_apart(&mut self, sheet: &str, a: &str, b: &str) -> Result<()> {
        let layout = self.doc.layout(Some(sheet))?;
        let around = |id: &str| layout.find(id).filter(|p| p.id != "notes").and_then(|p| p.bounds());
        let (Some(one), Some(two)) = (around(a), around(b)) else { return Ok(()) };
        let room = 2.6 * self.doc.drawing.style.text_h;
        let (across, down) = ((two[0] - one[2]).max(one[0] - two[2]), (two[1] - one[3]).max(one[1] - two[3]));
        // Side by side it goes to the right, one over the other down.
        let (id, key, by) = if across > down { (if one[0] < two[0] { b } else { a }, "x", room - across) } else { (if one[1] > two[1] { b } else { a }, "y", down - room) };
        if let Some(item) = self.doc.drawing.sheet_mut(Some(sheet))?.items.iter_mut().find(|i| i.get("id").is_some_and(|v| *v == id)) {
            let at = item.get(key).and_then(Value::as_f64).unwrap_or(0.0);
            item.insert(key.into(), (((at + by) * 10.0).round() / 10.0).into());
        }
        self.doc.changed();
        self.done.push(format!("{id} moved clear of the note beside it"));
        Ok(())
    }

    /// Mating parts in phantom line.
    fn mating_parts(&mut self, finding: &Finding) {
        let Some(id) = finding.view.clone() else { return };
        let views = self.doc.drawing.sheets.iter_mut().filter(|s| s.id == finding.sheet).flat_map(|s| &mut s.views);
        for spec in views.filter(|v| v.id == id).filter_map(|v| v.overlays.as_mut()?.as_array_mut()).flatten() {
            if spec.get("line").and_then(Value::as_str) == Some("hidden") {
                spec["line"] = "phantom".into();
            }
        }
        self.doc.changed();
        self.done.push(format!("the mating part in {id} drawn in phantom line"));
    }

    /// The width of slots, lettered on the part because it is kept at one of them, goes over the full radius note of their
    /// ends: one leader then says both.
    fn width_over_radius(&mut self, finding: &Finding, id: &str) -> Result<()> {
        let sheet = finding.sheet.clone();
        let layout = self.doc.layout(Some(&sheet))?;
        let items = &self.doc.drawing.sheet(Some(&sheet))?.items;
        let said = |i: &Map, key: &str| i.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
        let size = |i: &Map| layout.find(&said(i, "id")).and_then(|p| p.value);
        let Some(width) = items.iter().find(|i| said(i, "id") == id) else { return Ok(()) };
        let only = width.get("near").is_some_and(|n| n == true) && !width.contains_key("tolerance") && !width.contains_key("text") && !items.iter().any(|i| i.get("on").is_some_and(|on| on == id));
        let prefix = said(width, "prefix");
        let slots = if prefix.is_empty() { Some(1) } else { prefix.trim_end().trim_end_matches(['X', 'x']).parse::<u32>().ok() };
        let (Some(value), Some(slots), true) = (size(width), slots, only) else { return Ok(()) };
        let ends = |i: &&Map| said(i, "type") == "radius" && i.get("full_radius").is_some_and(|f| f == true) && !i.contains_key("slots") && said(i, "view") == said(width, "view") && size(i).is_some_and(|r| (2.0 * r - value).abs() < 1e-3) && i.get("count").and_then(Value::as_u64).unwrap_or(1) == u64::from(2 * slots);
        let Some(note) = items.iter().find(ends).map(|i| said(i, "id")) else { return Ok(()) };
        let decimals = width.get("decimals").cloned();
        if let Some(item) = self.doc.drawing.sheet_mut(Some(&sheet))?.items.iter_mut().find(|i| i.get("id").is_some_and(|v| *v == note)) {
            item.insert("slots".into(), slots.into());
            if let Some(decimals) = decimals {
                item.insert("decimals".into(), decimals);
            }
            PLACE.iter().for_each(|key| drop(item.shift_remove(*key)));
        }
        self.doc.changed();
        self.doc.delete_item(id, Some(&sheet))?;
        self.done.push(format!("{id}, the width of the slots, goes with the radius note {note}"));
        Ok(())
    }

    /// Where a table can stand level with the others beside it: to the right or the left of one of them.
    fn beside(&mut self, sheet: &str, id: &str) -> Result<Vec<Try>> {
        let room = 2.5 * self.doc.drawing.style.text_h + 0.5;
        let layout = self.doc.layout(Some(sheet))?;
        let items = &self.doc.drawing.sheet(Some(sheet))?.items;
        let at = |id: &str| items.iter().find(|i| i.get("id").is_some_and(|v| *v == id)).and_then(|i| Some((i.get("x")?.as_f64()?, i.get("y")?.as_f64()?)));
        let (Some(own), Some((x, _))) = (layout.find(id).and_then(|p| p.bounds()), at(id)) else { return Ok(vec![]) };
        let mut out = vec![];
        for other in layout.placed.iter().filter(|p| p.kind == "table" && p.id != id && p.id != "parts_list") {
            let (Some(b), Some((other_x, y))) = (other.bounds(), at(&other.id)) else { continue };
            out.push(Try::Beside(x, y));
            out.push(Try::Beside(x + b[2] + room - own[0], y));
            out.push(Try::Beside(x + b[0] - room - own[2], y));
            // Under it, and over it, their left edges in line.
            let own_y = at(id).map_or(0.0, |(_, y)| y);
            out.push(Try::Beside(other_x, own_y + b[1] - room - own[3]));
            out.push(Try::Beside(other_x, own_y + b[3] + room - own[1]));
        }
        Ok(out)
    }

    /// Free places on the sheet for something loose, the nearest first.
    fn elsewhere(&mut self, sheet: &str, id: &str) -> Result<Vec<Try>> {
        let layout = self.doc.layout(Some(sheet))?;
        let of_sheet = self.doc.drawing.sheet(Some(sheet))?;
        let revisions = revision_box(&self.doc.drawing, of_sheet)?;
        let at = |key: &str| of_sheet.item(id).and_then(|i| i.get(key)).and_then(Value::as_f64);
        let (Some(x), Some(y)) = (at("x"), at("y")) else { return Ok(vec![]) };
        let round = |v: f64| (v * 10.0).round() / 10.0;
        // A note that leads up to a symbol, and that symbol, move together.
        let notes = of_sheet.items.iter().filter_map(|i| i.get("id")?.as_str());
        let other = notes.filter_map(|note| Some((note, led_up_to(&layout, note)?.0.id.as_str()))).find_map(|(note, symbol)| if note == id { Some(symbol) } else if symbol == id { Some(note) } else { None });
        let ids: Vec<&str> = std::iter::once(id).chain(other).collect();
        let places = free_places(&layout, revisions, &ids, 2.6 * self.doc.drawing.style.text_h);
        if let Some(other) = other {
            return Ok(places.into_iter().map(|by| Try::Both(other.to_owned(), by)).collect());
        }
        Ok(places.into_iter().map(|by| Try::Beside(round(x + by[0]), round(y + by[1]))).collect())
    }

    /// All arc lengths written the way of the drawing's standard.
    fn one_way(&mut self, found: &[Finding]) -> Result<()> {
        for id in found.iter().filter(|f| f.code == "ARC_SYMBOL_MIXED").filter_map(|f| f.item.as_ref()) {
            self.doc.edit_item(id, &map! {"symbol_over": Value::Null}, None)?;
            self.done.push(format!("{id}: the arc symbol where the other arc lengths have it"));
        }
        Ok(())
    }

    /// A view that cannot be drawn clear with all it carries is drawn once more, and one group of its sizes goes there: the
    /// diameters, or what lies one way. On the same sheet where there is room, or else on another one.
    fn split(&mut self, sheet: &str) -> Result<()> {
        let found = check(self.doc, Some(sheet))?;
        let of_sheet = self.doc.drawing.sheet(Some(sheet))?;
        let text = |i: &Map, key: &str| i.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
        let mut views: Vec<String> = found.iter().filter(|f| PLACES.contains(&f.code)).filter_map(|f| f.item.as_ref()).filter_map(|id| of_sheet.item(id)).map(|i| text(i, "view")).collect();
        views.sort();
        views.dedup();
        for view in views {
            let Some((group, what)) = half_of(&self.doc.drawing, &view) else { continue };
            let (kept, said) = (self.doc.drawing.clone(), self.done.len());
            // (names and even places are put right afterwards)
            let all = |doc: &mut Document| -> Result<usize> { Ok(check(doc, None)?.iter().filter(|f| PLACES.contains(&f.code)).count()) };
            let before = all(self.doc)?;
            // Another sheet is for a view that carries too much. One with room enough that has a stubborn item is no reason.
            let heavy = loads(&*self.doc.layout(Some(sheet))?).iter().any(|l| l.view == view && (l.crossed() || l.dense()));
            let on = self.hand_over(sheet, &view, &group, what)?;
            if on != sheet && !heavy {
                self.doc.put_back(kept);
                self.done.truncate(said);
                continue;
            }
            let left = self.left;
            for sheet in if on == sheet { vec![on.clone()] } else { vec![sheet.to_owned(), on.clone()] } {
                self.left = left;
                self.tried.retain(|(s, _), _| *s != sheet);
                self.doc.space_views(Some(&sheet))?;
                self.items(&sheet)?;
                let found = check(self.doc, Some(&sheet))?;
                self.space(&sheet, &found)?;
            }
            if all(self.doc)? >= before {
                self.doc.put_back(kept);
                self.done.truncate(said);
                continue;
            }
        }
        Ok(())
    }

    /// Draws the view once more and gives this group of its sizes to that one. Says on which sheet: the same one when there
    /// is room.
    fn hand_over(&mut self, sheet: &str, view: &str, group: &[String], what: &str) -> Result<String> {
        let mut on = sheet.to_owned();
        let mut copy = self.doc.scratch();
        copy.repeat_view(view, Some(what), Some(group), Some(sheet))?;
        copy.space_once(sheet)?;
        if copy.crowding(sheet)?.0 > CRAMPED {
            on = beside(self.doc, sheet, view, Some(what), Some(group))?;
        }
        let new = self.doc.repeat_view(view, Some(what), Some(group), Some(&on))?;
        self.done.push(format!("{view} carried too much: its {} stand in the repeated view {new} on {on} now", what.to_lowercase()));
        Ok(on)
    }

    /// Sizes given for information only that stand badly wherever they go say nothing the drawing needs: they go.
    fn without_repeats(&mut self, sheet: &str) -> Result<()> {
        let found = check(self.doc, Some(sheet))?;
        for id in found.iter().filter(|f| PLACES.contains(&f.code)).flat_map(|f| [&f.item, &f.other_item]).flatten() {
            let for_information = |i: &Map| i.get("tolerance").and_then(|t| t.get("type")).is_some_and(|t| t == "reference");
            if !self.doc.drawing.sheet(Some(sheet))?.item(id).is_some_and(for_information) {
                continue;
            }
            let (kept, before) = (self.doc.drawing.clone(), score(&check_finished(self.doc, None)?));
            // A chain with a link missing reads badly: what else it gives for information goes with it.
            let of_sheet = self.doc.drawing.sheet(Some(sheet))?;
            let chain = of_sheet.item(id).filter(|i| i.get("chain").and_then(Value::as_bool) == Some(true)).and_then(|i| i.get("group")).cloned();
            let links = of_ids(of_sheet.items.iter().filter(|i| i.get("id").is_some_and(|v| *v == *id) || chain.is_some() && i.get("group") == chain.as_ref() && for_information(i)));
            for link in &links {
                self.doc.delete_item(link, Some(sheet))?;
            }
            self.doc.space_views(Some(sheet))?;
            if score(&check_finished(self.doc, None)?) < before {
                self.done.extend(links.iter().map(|id| format!("{id} deleted: it was for information only and had no clear place")));
            } else {
                self.doc.put_back(kept);
            }
        }
        Ok(())
    }

    /// Small sizes of the parent view that lie wholly in the circle of a detail move into the detail: that is what it is for.
    fn as_detail(&mut self, finding: &Finding) -> Result<()> {
        /// Longer than this on the sheet a dimension reads well where it is.
        const SMALL: f64 = 12.0;
        let (Some(detail), sheet) = (finding.view.clone(), finding.sheet.clone()) else { return Ok(()) };
        let of_sheet = self.doc.drawing.sheet(Some(&sheet))?;
        let Some((parent, scale)) = of_sheet.view(&detail).and_then(|d| d.parent.clone()).and_then(|p| Some((p.clone(), of_sheet.view(&p)?.scale))) else { return Ok(()) };
        let before = self.doc.layout(Some(&sheet))?;
        let small = |i: &&Map| i.get("type").is_some_and(|t| t == "linear") && i.get("view").is_some_and(|v| *v == parent);
        let ids: Vec<String> = of_ids(self.doc.drawing.sheet(Some(&sheet))?.items.iter().filter(small));
        for id in ids {
            let Some(value) = before.find(&id).and_then(|p| p.value).filter(|v| v * scale < SMALL) else { continue };
            // (the views are spaced afterwards)
            let settled = |found: Vec<Finding>| score(&found.into_iter().filter(|f| !["CROWDED", "LAYOUT_UNEVEN"].contains(&f.code)).collect::<Vec<_>>());
            let was = settled(check(self.doc, Some(&sheet))?);
            let kept = self.doc.drawing.clone();
            if let Some(item) = self.doc.drawing.sheet_mut(Some(&sheet))?.items.iter_mut().find(|i| i.get("id").is_some_and(|v| *v == id)) {
                item.insert("view".into(), detail.clone().into());
                for key in ["side", "offset", "text_shift"] {
                    item.shift_remove(key);
                }
            }
            self.doc.changed();
            let now = self.doc.layout(Some(&sheet))?;
            let same = now.find(&id).and_then(|p| p.value).is_some_and(|v| (v - value).abs() < 1e-6);
            let inside = now.views.get(&detail).zip(self.doc.drawing.sheet(Some(&sheet))?.item(&id)).is_some_and(|(rt, item)| {
                let ends = ["a", "b"].map(|end| item.get(end).and_then(Value::as_object).and_then(|a| now.anchor(rt, a, None).ok()));
                ends.into_iter().all(|p| p.is_some_and(|p| rt.in_view(rt.from_sheet(p))))
            });
            if same && inside && settled(check(self.doc, Some(&sheet))?) <= was {
                self.done.push(format!("{id} moved into detail {detail}"));
            } else {
                self.doc.put_back(kept);
            }
        }
        Ok(())
    }

    fn space(&mut self, sheet: &str, found: &[Finding]) -> Result<()> {
        let of_views = |f: &&Finding| ["CROWDED", "LAYOUT_UNEVEN", "VIEW_OVERLAP", "OFF_SHEET"].contains(&f.code) || f.code == "TITLE_OVERLAP" && f.item.is_none();
        if !found.iter().filter(|f| f.sheet == sheet).any(|f| of_views(&f)) {
            return Ok(());
        }
        let before = score(&check(self.doc, Some(sheet))?);
        let kept = self.doc.drawing.clone();
        let moved = self.doc.space_views(Some(sheet))?;
        if score(&check(self.doc, Some(sheet))?) > before {
            self.doc.put_back(kept);
            return Ok(());
        }
        self.done.push(format!("views of {sheet} spaced evenly"));
        for view in moved.iter().filter(|m| m.contains_key("scale") || m.contains_key("detail_radius")) {
            let what = if view.contains_key("scale") { "scale" } else { "detail_radius" };
            self.done.push(format!("{} made smaller to make room: {} {}", view["view"].as_str().unwrap_or(""), what.replace('_', " "), view[what]));
        }
        Ok(())
    }

    /// Are the views still large enough to be read: the largest one, and every hole that is seen as a circle?
    fn legible(&mut self, sheet: &str) -> Result<bool> {
        const VIEW: f64 = 35.0;
        const HOLE: f64 = 1.5;
        let layout = self.doc.layout(Some(sheet))?;
        let main: Vec<_> = layout.views.values().filter(|rt| ["standard", "section"].contains(&rt.rec.kind.as_str())).collect();
        let size = |b: [f64; 4]| (b[2] - b[0]).max(b[3] - b[1]);
        Ok(main.iter().map(|rt| size(rt.bbox())).fold(0.0, f64::max) >= VIEW && main.iter().all(|rt| {
            let round = |h: &Hole| rt.camera.eye.iter().zip(h.direction).map(|(a, b)| a * b).sum::<f64>().abs() > 0.99;
            rt.features().holes.iter().filter(|h| round(h)).all(|h| h.diameter * rt.scale >= HOLE)
        }))
    }

    /// A value that was moved along its line goes back to the middle when nothing is in the way there any more.
    fn in_the_middle(&mut self, sheet: &str) -> Result<()> {
        let shifted = |i: &&Map| i.get("text_shift").and_then(Value::as_f64).is_some_and(|s| s.abs() > 0.5);
        let ids = of_ids(self.doc.drawing.sheet(Some(sheet))?.items.iter().filter(shifted));
        for id in ids {
            let before = score(&check(self.doc, Some(sheet))?);
            let kept = self.doc.drawing.clone();
            if let Some(item) = self.doc.drawing.sheet_mut(Some(sheet))?.items.iter_mut().find(|i| i.get("id").is_some_and(|v| *v == id)) {
                item.shift_remove("text_shift");
            }
            self.doc.changed();
            if score(&check(self.doc, Some(sheet))?) > before {
                self.doc.put_back(kept);
            } else {
                self.done.push(format!("the value of {id} stands in the middle of its line again"));
            }
        }
        Ok(())
    }

    /// The general notes go to the corner where the sheet looks fullest: beside a large empty area everything else seems to
    /// have slid to one side.
    fn balance(&mut self, sheet: &str) -> Result<()> {
        /// So much less of the sheet empty in one piece is seen.
        const SEEN: f64 = 0.04;
        let before = score(&check(self.doc, Some(sheet))?);
        let now = Looks::of(self.doc, sheet)?;
        let mut best: Option<(f64, Drawing)> = None;
        for drawing in self.doc.notes_elsewhere(sheet)? {
            let mut copy = self.doc.scratch();
            copy.put_back(drawing);
            let looks = Looks::of(&mut copy, sheet)?;
            let gains = looks.empty < now.empty - SEEN && looks.cost() < now.cost();
            if gains && best.as_ref().is_none_or(|(least, _)| looks.cost() < *least) && score(&check(&mut copy, Some(sheet))?) <= before {
                best = Some((looks.cost(), copy.drawing));
            }
        }
        if let Some((_, drawing)) = best {
            self.doc.put_back(drawing);
            self.done.push(format!("the general notes of {sheet} moved to where they balance the sheet"));
        }
        Ok(())
    }

    fn names(&self) -> Vec<String> {
        self.doc.drawing.sheets.iter().map(|s| s.id.clone()).collect()
    }

    /// What there is to say about these sheets, all together.
    fn scores(&mut self, sheets: &[String]) -> Result<(usize, usize)> {
        let mut all = (0, 0);
        for sheet in sheets {
            let of = score(&check(self.doc, Some(sheet))?);
            all = (all.0 + of.0, all.1 + of.1);
        }
        Ok(all)
    }

    /// Views too large for everything round them are drawn at a smaller scale, when that leaves less to find fault with. The
    /// size of the sheet is the person's choice: it is never changed here.
    fn smaller(&mut self, sheet: &str) -> Result<()> {
        let full = |f: &&Finding| PLACES.contains(&f.code) || ["CROWDED", "LAYOUT_UNEVEN", "NAME_FAR"].contains(&f.code);
        for _ in 0..2 {
            let now = check(self.doc, Some(sheet))?;
            self.space(sheet, &now)?;
            let found = check(self.doc, Some(sheet))?;
            if found.iter().filter(full).count() == 0 {
                return Ok(());
            }
            // Where every view has room round it, a smaller scale changes nothing.
            if self.doc.standings(Some(sheet))?.values().all(|s| s.clear > ROOMY) {
                return Ok(());
            }
            let (kept, said) = (self.doc.drawing.clone(), self.done.len());
            // (a sheet that shares a view with this one is scaled along with it)
            let mut linked = self.doc.linked(sheet)?;
            let all = self.names();
            let before = self.scores(&all)?;
            let Some(scale) = self.doc.smaller_scale(sheet)? else { return Ok(()) };
            for sheet in &linked {
                if !self.legible(sheet)? {
                    self.doc.put_back(kept);
                    return Ok(());
                }
            }
            // Too much on one view for the size it has now: that needs no search.
            for sheet in linked.clone() {
                for load in loads(&*self.doc.layout(Some(&sheet))?).into_iter().filter(Load::dense) {
                    if let Some((group, what)) = half_of(&self.doc.drawing, &load.view) {
                        let on = self.hand_over(&sheet, &load.view, &group, what)?;
                        if !linked.contains(&on) {
                            linked.push(on);
                        }
                    }
                }
            }
            for sheet in &linked {
                self.afresh(sheet)?;
            }
            let all = self.names();
            if self.scores(&all)? >= before {
                self.doc.put_back(kept);
                self.done.truncate(said);
                return Ok(());
            }
            let scale = if scale < 1.0 { format!("1:{:.0}", 1.0 / scale) } else { format!("{scale:.0}:1") };
            self.done.push(format!("{sheet} was too full: its views are drawn at {scale} now"));
        }
        Ok(())
    }

    /// The places that were good at the larger scale need not be so now: they stay, or are left to the program without the
    /// distances, or altogether. Each is worked out to the end, all at once, and the one with the least left to mend is kept.
    fn afresh(&mut self, sheet: &str) -> Result<()> {
        const DISTANCES: &[&str] = &["offset", "text_shift", "radius"];
        let left = self.left.max(AGAIN);
        let work_out = |which: usize| -> Result<((usize, usize), Drawing, Vec<String>)> {
            let mut copy = self.doc.scratch();
            for item in &mut copy.drawing.sheet_mut(Some(sheet))?.items {
                let measured = item.get("type").and_then(Value::as_str).is_some_and(|t| ["linear", "ordinate", "angular"].contains(&t));
                let own: &[&[&str]] = match (which, measured) {
                    (0, _) => &[],
                    (1, true) => &[DISTANCES],
                    (2, true) => &[DISTANCES, &["side"]],
                    (_, false) if item.contains_key("angle") && item.contains_key("length") => &[&["angle", "length", "variant"]],
                    _ => &[],
                };
                own.iter().copied().flatten().for_each(|key| drop(item.shift_remove(*key)));
            }
            copy.changed();
            let mut tidy = Tidy { doc: &mut copy, done: vec![], tried: HashMap::new(), left, pairs: PAIRS };
            for round in 0..ROUNDS {
                let before = tidy.done.len();
                let now = check(tidy.doc, Some(sheet))?;
                tidy.space(sheet, &now)?;
                tidy.items(sheet)?;
                if tidy.done.len() == before && round > 0 {
                    break;
                }
            }
            let done = tidy.done;
            Ok((score(&check(&mut copy, Some(sheet))?), copy.drawing, done))
        };
        let ways = std::thread::scope(|threads| {
            let running: Vec<_> = (0..3).map(|which| threads.spawn({ let work_out = &work_out; move || work_out(which) })).collect();
            running.into_iter().filter_map(|t| t.join().ok()?.ok()).collect::<Vec<_>>()
        });
        if let Some((_, drawing, done)) = ways.into_iter().min_by_key(|w| w.0) {
            self.doc.put_back(drawing);
            self.done.extend(done);
        }
        Ok(())
    }

    /// The other places that an item may stand in, or None when it stays where it is.
    fn tries_for(&mut self, sheet: &str, id: &str, again: bool) -> Result<Option<Vec<Try>>> {
        let Some(item) = self.doc.drawing.sheet(Some(sheet))?.item(id).cloned() else { return Ok(None) };
        let kind = item.get("type").and_then(Value::as_str).unwrap_or("").to_owned();
        if kind == "centermark" || id.starts_with("ht_") && kind != "table" {
            return Ok(None); // these stand at their holes
        }
        let set = |key: &str| item.get(key).and_then(Value::as_bool) == Some(true);
        if kind == "linear" && set("chain") && item.get("tolerance").and_then(|t| t.get("type")).is_some_and(|t| t == "reference") {
            return Ok(None); // it stays in line with its chain, or goes (`without_repeats`)
        }
        if kind == "table" {
            let level = self.beside(sheet, id)?;
            return Ok(Some(level.into_iter().chain(self.elsewhere(sheet, id)?).collect()));
        }
        let bound = ["view", "target", "on"].iter().any(|key| item.get(*key).is_some_and(|v| !v.is_null()));
        if !bound && !set("leader") && item.contains_key("x") && item.contains_key("y") {
            return self.elsewhere(sheet, id).map(Some);
        }
        let layout = self.doc.layout(Some(sheet))?;
        let ways = layout.leader_ways(&item);
        let info = |key: &str| layout.find(id).and_then(|p| p.info.get(key).cloned());
        let (side, now) = (info("side"), info("radius").and_then(|r| r.as_f64()));
        let mut tries: Vec<Try> = places(&kind, side.as_ref().and_then(Value::as_str)).into_iter().map(Try::Move).collect();
        if !ways.is_empty() || again && set("leader") {
            // After the ways that are clear as things stand now, plain ones: what is in their way may move.
            let plain = [20.0, 30.0].into_iter().flat_map(|length| [45.0, 135.0, 225.0, 315.0, 60.0, 120.0, 240.0, 300.0].map(|angle| Way { angle, length, along: None }));
            // The second time, every way to other places on its edge as well.
            let edge = again && info("center").is_none();
            let further = [22.0, 32.0].into_iter().filter(|_| edge).flat_map(|length| [0.4, 0.6, 0.25, 0.75].into_iter().flat_map(move |along| [60.0, 120.0, 240.0, 300.0, 45.0, 135.0, 225.0, 315.0].map(|angle| Way { angle, length, along: Some(along) })));
            // And short ones, for a feature with little room beside it.
            let short = [0.2, 0.5, 0.8].into_iter().filter(|_| edge).flat_map(|along| [330.0, 210.0, 30.0, 150.0, 315.0, 225.0, 45.0, 135.0].map(|angle| Way { angle, length: 11.0, along: Some(along) }));
            // And long ones, for a feature in the middle of a large view.
            let long = [45.0, 60.0, 75.0].into_iter().filter(|_| again).flat_map(|length| [45.0, 135.0, 225.0, 315.0, 60.0, 120.0, 240.0, 300.0, 75.0, 105.0, 255.0, 285.0].map(|angle| Way { angle, length, along: None }));
            // To a slanting edge at good angles to it.
            let slant = || {
                let rt = layout.views.get(item.get("view")?.as_str()?)?;
                let edge = rt.entity(item.get("target")?.get("ref")?.as_str()?).filter(|e| e.kind == EntKind::Line)?;
                let (a, b) = (rt.to_sheet(edge.p0), rt.to_sheet(edge.p1));
                let runs = (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees();
                (runs.rem_euclid(90.0) > 5.0 && runs.rem_euclid(90.0) < 85.0).then_some(runs)
            };
            let slanting = slant().filter(|_| edge).into_iter().flat_map(|runs| {
                let angles = [90.0, 270.0].into_iter().flat_map(move |side| [0.0, 25.0, -25.0, 45.0, -45.0].map(|by| ((runs + side + by) / 5.0).round().rem_euclid(72.0) * 5.0));
                angles.flat_map(|angle| [(12.0, None), (20.0, None), (12.0, Some(0.2)), (12.0, Some(0.8))].map(|(length, along)| Way { angle, length, along }))
            });
            let slanting: Vec<Way> = slanting.collect();
            tries.extend(ways.into_iter().chain(slanting).chain(plain).chain(further).chain(short).chain(long).map(Try::Leader));
        }
        tries.extend(self.doc.equal_places(id, Some(sheet))?.into_iter().map(Try::Other));
        if kind != "linear" && kind != "angular" && kind != "datum" {
            // (before the long ways, after the plain ones)
            let at = tries.len().min(2 * TOGETHER);
            tries.splice(at..at, self.doc.other_flank(id, Some(sheet))?.map(Try::Flank));
        }
        if set("near") {
            tries.insert(0, Try::Without(OUTSIDE));
        }
        if kind != "linear" && kind != "angular" && PLACE.iter().any(|key| item.contains_key(*key)) {
            tries.insert(0, Try::Without(PLACE));
        }
        if kind == "angular" {
            tries.push(Try::Without(&["radius"]));
            // Further out or further in than now, then at round distances from the corner.
            tries.extend(now.into_iter().flat_map(|now| [8.0, 14.0, 20.0, -7.0, 28.0, -12.0].map(|by| now + by)).filter(|r| *r > 8.0).map(Try::Arc));
            tries.extend([30.0, 24.0, 18.0, 38.0, 46.0, 10.0].map(Try::Arc));
        }
        Ok(Some(tries))
    }

    /// Another place for each item that stands badly.
    fn items(&mut self, sheet: &str) -> Result<()> {
        let mut found = check(self.doc, Some(sheet))?;
        let names = |f: &Finding| [f.item.clone(), f.other_item.clone()].into_iter().flatten().collect::<Vec<_>>();
        // The errors first: a warning that cannot be helped would use up what may be tried.
        let mut badly: Vec<&Finding> = found.iter().filter(|f| PLACES.contains(&f.code)).collect();
        badly.sort_by_key(|f| f.severity != Severity::Error);
        let wanted: Vec<String> = badly.into_iter().flat_map(names).collect();
        for id in wanted {
            let own = troubles(&found, &id);
            if own == 0 || self.left == 0 {
                continue;
            }
            // Three times at most: what stands round it may have moved since.
            let times = self.tried.entry((sheet.to_owned(), id.clone())).or_default();
            *times += 1;
            let again = *times > 1;
            if *times > 3 {
                continue;
            }
            let Some(tries) = self.tries_for(sheet, &id, again)? else { continue };
            // Tried several at once, each on a copy; the first clean one is taken, or else the best.
            let mut best: Option<Outcome> = None;
            // Places that would be clean if only one or two other items gave way.
            let mut in_the_way: Vec<InTheWay> = vec![];
            'all: for some in tries.chunks(TOGETHER) {
                if self.left == 0 {
                    break;
                }
                self.left -= 1;
                for (drawing, new) in trials(self.doc, sheet, &id, some) {
                    let (mark, clean) = (placed_score(&new), troubles(&new, &id) == 0);
                    let least = best.as_ref().map_or(placed_score(&found), |b| b.0);
                    let better = mark < least || clean && mark == least && best.is_none();
                    if again && !better {
                        let fresh: Vec<&Finding> = new.iter().filter(|f| PLACES.contains(&f.code) && !found.iter().any(|old| old.code == f.code && old.item == f.item && old.other_item == f.other_item)).collect();
                        let mut others: Vec<String> = fresh.iter().flat_map(|f| names(f)).filter(|n| *n != id).collect();
                        others.sort();
                        others.dedup();
                        if (1..=2).contains(&others.len()) || !others.is_empty() && fresh.len() <= 3 {
                            in_the_way.push((fresh.len(), new.len(), others, drawing));
                        }
                        continue;
                    }
                    // As many findings as before, but none for this item: another one may be easier to move.
                    if better {
                        best = Some((mark, drawing, new));
                        // It stands well and nothing else suffers for it: no need to look further.
                        let all = |(errors, warnings): (usize, usize)| errors + warnings;
                        if clean && all(mark) + own <= all(placed_score(&found)) {
                            break 'all;
                        }
                    }
                }
            }
            if again && best.as_ref().is_none_or(|b| b.0 >= placed_score(&found)) {
                // (the shorter leader first)
                let length = |drawing: &Drawing| drawing.sheet(Some(sheet)).ok().and_then(|s| s.item(&id)?.get("length")?.as_f64()).unwrap_or(0.0) as usize;
                in_the_way.sort_by_key(|w| (w.1, w.0, length(&w.3)));
                // (no more than two of the places that the same ones are in the way of)
                let mut seen: HashMap<Vec<String>, usize> = HashMap::new();
                in_the_way.retain(|w| {
                    let times = seen.entry(w.2.clone()).or_default();
                    *times += 1;
                    *times <= 2
                });
                if let Some(both) = self.together(sheet, &id, &found, in_the_way)? {
                    best = Some(both);
                }
            }
            if let Some((_, drawing, new)) = best {
                self.doc.put_back(drawing);
                found = new;
                self.done.push(format!("{id} put in a better place"));
            }
        }
        Ok(())
    }

    /// An item in a place where one or two others are in its way: these give way, one after the other, and so do those that
    /// are in their way then.
    fn together(&mut self, sheet: &str, id: &str, found: &[Finding], in_the_way: Vec<InTheWay>) -> Result<Option<Outcome>> {
        /// So many of the places are looked at, and so many items give way for one.
        const FEW: usize = 8;
        const CHAIN: usize = 4;
        let kept = self.doc.drawing.clone();
        let before = placed_score(found);
        let mut best = None;
        'all: for (_, _, others, drawing) in in_the_way.into_iter().take(FEW) {
            self.doc.put_back(drawing);
            let mut settled = vec![id.to_owned()];
            let mut next = others.into_iter().next();
            while let Some(other) = next.take().filter(|_| settled.len() <= CHAIN) {
                let Some(tries) = self.tries_for(sheet, &other, true)? else { break };
                settled.push(other.clone());
                // What stands well already is not to be disturbed again.
                let disturbed = |new: &[Finding]| settled.iter().map(|s| troubles(new, s)).sum::<usize>();
                let mut least: Option<Traded> = None;
                for some in tries.chunks(TOGETHER) {
                    if self.pairs == 0 {
                        break 'all;
                    }
                    self.pairs -= 1;
                    let now = trials(self.doc, sheet, &other, some).into_iter().map(|(drawing, new)| {
                        let (errors, warnings) = placed_score(&new);
                        ((disturbed(&new), errors, warnings), drawing, new)
                    });
                    least = least.into_iter().chain(now).min_by_key(|t| t.0);
                    if let Some((_, drawing, new)) = least.take_if(|t| (t.0.1, t.0.2) < before) {
                        best = Some((placed_score(&new), drawing, new));
                        break 'all;
                    }
                    if least.as_ref().is_some_and(|t| t.0.0 == 0) {
                        break;
                    }
                }
                let Some((_, drawing, mut new)) = least else { break };
                self.doc.put_back(drawing);
                let badly = |new: &[Finding]| new.iter().filter(|f| PLACES.contains(&f.code)).count();
                if badly(&new) < badly(found) {
                    // Only the views have to make room for it now.
                    self.doc.space_once(sheet)?;
                    new = check(self.doc, Some(sheet))?;
                    if placed_score(&new) < before {
                        best = Some((placed_score(&new), self.doc.drawing.clone(), new));
                        break 'all;
                    }
                }
                next = new
                    .iter()
                    .filter(|f| PLACES.contains(&f.code) && !found.iter().any(|old| old.code == f.code && old.item == f.item && old.other_item == f.other_item))
                    .flat_map(|f| [f.item.clone(), f.other_item.clone()])
                    .flatten()
                    .find(|n| !settled.contains(n));
            }
        }
        self.doc.put_back(kept);
        Ok(best)
    }
}

/// A place that others are in the way of: how many they are, how much is wrong then, their ids, and the sheet like that.
type InTheWay = (usize, usize, Vec<String>, Drawing);

/// What there is to say about where one item stands.
fn troubles(found: &[Finding], id: &str) -> usize {
    found.iter().filter(|f| PLACES.contains(&f.code) && [&f.item, &f.other_item].into_iter().any(|i| i.as_deref() == Some(id))).count()
}

/// The sheet with an item in each of these places, and what is wrong with it then.
fn trials(doc: &Document, sheet: &str, id: &str, some: &[Try]) -> Vec<(Drawing, Vec<Finding>)> {
    let trial = |to: &Try| {
        let mut copy = doc.scratch();
        match to {
            Try::Move(to) => copy.move_item(id, to, Some(sheet)).map(drop).ok()?,
            Try::Without(_) | Try::Leader(_) | Try::Arc(_) | Try::Beside(..) => {
                let item = copy.drawing.sheet_mut(Some(sheet)).ok()?.items.iter_mut().find(|i| i.get("id").is_some_and(|v| *v == *id))?;
                match to {
                    Try::Without(keys) => keys.iter().for_each(|key| drop(item.shift_remove(*key))),
                    Try::Leader(way) => {
                        PLACE.iter().for_each(|key| drop(item.shift_remove(*key)));
                        item.insert("angle".into(), way.angle.into());
                        item.insert("length".into(), way.length.into());
                        if item.get("type").is_some_and(|t| t == "finish") {
                            item.insert("leader".into(), true.into());
                        }
                        if let Some(along) = way.along {
                            item.insert("along".into(), along.into());
                        }
                    }
                    Try::Arc(radius) => drop(item.insert("radius".into(), (*radius).into())),
                    Try::Beside(x, y) => {
                        item.insert("x".into(), (*x).into());
                        item.insert("y".into(), (*y).into());
                    }
                    _ => {}
                }
                copy.changed();
            }
            Try::Both(other, by) => {
                for item in copy.drawing.sheet_mut(Some(sheet)).ok()?.items.iter_mut().filter(|i| i.get("id").is_some_and(|v| v == id || v == other.as_str())) {
                    for (key, by) in ["x", "y"].into_iter().zip(by) {
                        let at = item.get(key).and_then(Value::as_f64)?;
                        item.insert(key.into(), (at + by).into());
                    }
                }
                copy.changed();
            }
            Try::Flank(target) => copy.point_at(id, Some(sheet), target.clone()).ok()?,
            Try::Other(ends) => copy.measure_between(id, Some(sheet), ends.clone()).ok()?,
        }
        let new = check(&mut copy, Some(sheet)).ok()?;
        if matches!(to, Try::Beside(..)) && !new.is_empty() {
            // Where a table goes, the views make room for it.
            let kept = copy.drawing.clone();
            copy.space_views(Some(sheet)).ok()?;
            let spaced = check(&mut copy, Some(sheet)).ok()?;
            return Some(if score(&spaced) < score(&new) { (copy.drawing, spaced) } else { (kept, new) });
        }
        Some((copy.drawing, new))
    };
    std::thread::scope(|threads| {
        let running: Vec<_> = some.iter().map(|to| threads.spawn({ let trial = &trial; move || trial(to) })).collect();
        running.into_iter().filter_map(|t| t.join().ok().flatten()).collect()
    })
}

fn of_ids<'a>(items: impl Iterator<Item = &'a Map>) -> Vec<String> {
    items.filter_map(|i| i.get("id")?.as_str().map(String::from)).collect()
}

/// The separate notes of a numbered list; lines that go on from the one above belong to it.
fn entries(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && *l != "NOTES:") {
        let numbered = line.split_once(". ").filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        match (numbered, out.last_mut()) {
            (Some((_, rest)), _) => out.push(rest.trim().to_owned()),
            (None, Some(last)) => *last = format!("{last} {line}"),
            (None, None) => out.push(line.to_owned()),
        }
    }
    out
}

/// Where the second half of a view goes that carries too much.
#[derive(Clone, Copy, PartialEq)]
enum Beside {
    SameSheet,
    OtherSheet,
}

/// Another sheet with room for a view of this one that is drawn once more, or else a new one.
fn beside(doc: &mut Document, sheet: &str, view: &str, what: Option<&str>, items: Option<&[String]>) -> Result<String> {
    let others: Vec<String> = doc.drawing.sheets.iter().map(|s| s.id.clone()).filter(|id| *id != sheet).collect();
    for other in others {
        let mut copy = doc.scratch();
        copy.repeat_view(view, what, items, Some(&other))?;
        copy.space_views(Some(&other))?;
        if copy.crowding(&other)?.0 < 0.05 {
            return Ok(other);
        }
    }
    doc.add_sheet_like(sheet)
}

/// A view on which the lines of angles and lengths run across each other is drawn twice: one carries the lengths, the other
/// the angles. Says which sheets that was done on.
fn apart(doc: &mut Document, to: Beside, done: &mut Vec<String>) -> Result<Vec<String>> {
    let mut sheets = vec![];
    for sheet in doc.drawing.sheets.iter().map(|s| s.id.clone()).collect::<Vec<_>>() {
        for load in loads(&*doc.layout(Some(&sheet))?).into_iter().filter(Load::crossed) {
            let mut on = sheet.clone();
            if to == Beside::OtherSheet {
                // A sheet with room for it, or else a new one.
                on = beside(doc, &sheet, &load.view, None, None)?;
            }
            let new = doc.repeat_view(&load.view, None, None, Some(&on))?;
            done.push(format!("{} carried too much: its angles stand in the repeated view {new} on {on} now", load.view));
            sheets.extend([sheet.clone(), on]);
        }
    }
    Ok(sheets)
}

/// Puts the whole drawing right as far as the program can. Says what it did and what is left to do.
pub fn tidy(doc: &mut Document) -> Result<Map> {
    let mut other = doc.scratch();
    let mut said = vec![];
    let mut split = vec![];
    let result = doc.as_one_step(|doc| {
        split = apart(doc, Beside::SameSheet, &mut said)?;
        put_right(doc, std::mem::take(&mut said))
    })?;
    // No room on the sheet for the view that was repeated: it goes on another one.
    let sheets: HashSet<String> = split.into_iter().collect();
    let mut left = (0, 0);
    for sheet in &sheets {
        let of = score(&check(doc, Some(sheet))?);
        left = (left.0 + of.0, left.1 + of.1);
    }
    if left == (0, 0) {
        return Ok(result);
    }
    apart(&mut other, Beside::OtherSheet, &mut said)?;
    let elsewhere = put_right(&mut other, said)?;
    let count = |r: &Map| ["errors", "warnings"].map(|key| r.get(key).and_then(Value::as_u64).unwrap_or(0));
    if count(&elsewhere) >= count(&result) {
        return Ok(result);
    }
    // (part of the same step, which one undo takes back)
    doc.put_back(other.drawing);
    Ok(elsewhere)
}

fn put_right(doc: &mut Document, mut done: Vec<String>) -> Result<Map> {
    doc.as_one_step(|doc| {
        let mut tidy = Tidy { doc, done: vec![], tried: HashMap::new(), left: HANDFULS, pairs: PAIRS };
        let names = |doc: &Document| -> Vec<String> { doc.drawing.sheets.iter().map(|s| s.id.clone()).collect() };
        let mut budgets = HashMap::new();
        for round in 0..ROUNDS {
            let before = tidy.done.len();
            let found = check(tidy.doc, None)?;
            tidy.notes(&found)?;
            tidy.center_lines(&found)?;
            tidy.one_way(&found)?;
            for sheet in &names(tidy.doc) {
                let found = check(tidy.doc, Some(sheet))?;
                tidy.space(sheet, &found)?;
                (tidy.left, tidy.pairs) = *budgets.entry(sheet.clone()).or_insert((HANDFULS, PAIRS));
                if round == 0 && tidy.doc.crowding(sheet)?.0 > CRAMPED {
                    tidy.smaller(sheet)?;
                }
                tidy.items(sheet)?;
                let left = (tidy.left, tidy.pairs);
                if round == 0 {
                    tidy.split(sheet)?;
                }
                budgets.insert(sheet.clone(), left);
            }
            // (what is left after the first round is looked at once more, two items at a time)
            if tidy.done.len() == before && round > 0 {
                break;
            }
        }
        for sheet in &names(tidy.doc) {
            tidy.smaller(sheet)?;
            tidy.without_repeats(sheet)?;
            let found = check(tidy.doc, Some(sheet))?;
            tidy.space(sheet, &found)?;
            tidy.in_the_middle(sheet)?;
            tidy.balance(sheet)?;
        }
        done.append(&mut tidy.done);
        Ok(())
    })?;
    let mut said = HashSet::new();
    done.retain(|line| said.insert(line.clone()));
    let mut result = left_after(doc)?;
    result.insert("done".into(), done.into());
    Ok(result)
}

/// What there still is to say about a drawing.
pub(crate) fn left_after(doc: &mut Document) -> Result<Map> {
    let left = check_finished(doc, None)?;
    let (errors, warnings) = score(&left);
    let left: Vec<Value> = left.iter().filter_map(|f| serde_json::to_value(f).ok()).collect();
    Ok(map! {"done": [], "errors": errors, "warnings": warnings, "left": left})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_finding_named_here_is_a_rule() {
        for code in PLACES {
            assert!(dimension_review::RULES.iter().any(|(rule, _)| *rule == code), "{code}");
        }
    }

    #[test]
    fn notes_come_apart_again() {
        assert_eq!(entries("NOTES:\n1. FIRST\n    GOES ON\n2. SECOND"), ["FIRST GOES ON", "SECOND"]);
        assert_eq!(entries(""), Vec::<String>::new());
    }

    #[test]
    fn a_fix_with_something_to_fill_in_is_not_ready() {
        assert!(ready("move_item('d1', side=<other side>)").is_none());
        let (tool, with) = ready("add_center_marks(view='V3', features=['H1', 'H2'])").unwrap();
        assert_eq!((tool.as_str(), with["features"].as_array().unwrap().len()), ("add_center_marks", 2));
    }
}
