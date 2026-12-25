//! A trial: where everything on a sheet goes is decided for all items together, before any distance is fixed.
//!
//! `tidy` starts from items placed one after another and moves those that stand badly. Here every item first says which
//! places it could have, each judged on its own by the rules of the check. Then one place is chosen for each, so that as
//! little as possible crosses or crowds: first which side everything goes to (the topology), then the distances around that
//! choice. The check has the last word: what it still finds makes that pair of places dearer, and the choice is made again.

use std::collections::{BTreeSet, HashMap, HashSet};

use dimension_document::{Document, Map, Result};
use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_place::Layout;
use dimension_review::{Finding, Severity, check};
use dimension_sheet::drawing::{Drawing, Sheet};
use dimension_sheet::placed::{Placed, Role};
use serde_json::Value;

use crate::looks::lines_met;
use crate::tidy::PLACES;
use crate::tool::map;

/// The settings that say where an item stands.
const LINEAR: &[&str] = &["side", "offset", "text_shift", "near"];
const LEADER: &[&str] = &["angle", "length", "variant", "along"];
const ANGULAR: &[&str] = &["radius"];
const ON_LEADER: [&str; 10] = ["envelope", "diameter", "radius", "hole_callout", "leader_note", "chamfer", "thread", "datum_target", "weld", "balloon"];

/// What depends on the other items or on where the views stand, and is not said about one item alone.
const OF_ALL: [&str; 6] = ["DIM_FAR", "OFF_SHEET", "VIEW_OVERLAP", "CROWDED", "LAYOUT_UNEVEN", "TEXT_ON_BORDER"];

const CROSSING: f64 = 100.0;
const CLOSE: f64 = 70.0;
/// What a pair of places costs more each time the check finds fault with it.
const LEARNED: f64 = 120.0;
const ROUNDS: usize = 30;

/// What came of it.
#[derive(Debug, Default)]
pub struct Planned {
    /// Items that were given a place.
    pub items: usize,
    /// Places looked at.
    pub places: usize,
    /// How often the check was asked about the whole sheet.
    pub rounds: usize,
}

/// Where the items of one group stand, all together.
#[derive(Clone)]
struct Place {
    settings: Vec<(String, Map)>,
    shape: Shape,
    /// What is wrong with it whatever the others do.
    own: f64,
    /// How far it reaches out from its view, in mm.
    out: f64,
}

struct Group {
    ids: Vec<String>,
    view: String,
    /// Dimensions of one baseline belong on one side.
    family: Option<String>,
    places: Vec<Place>,
}

#[derive(Clone, Default)]
struct Shape {
    lines: Vec<(Pt, Pt, Role)>,
    texts: Vec<[Pt; 4]>,
    tips: Vec<Pt>,
    /// Where leaders end and bend.
    ends: Vec<Pt>,
    /// The triangles of datums.
    triangles: Vec<Vec<Pt>>,
    bounds: Option<Box2>,
    note: bool,
    /// The name of a view.
    name: bool,
    linear: bool,
    /// Side of the view and the distance from it.
    side: Option<(String, f64)>,
}

impl Shape {
    fn shift(&mut self, by: Pt) {
        let to = |p: &mut Pt| *p = g::add(*p, by);
        self.lines.iter_mut().for_each(|(a, b, _)| {
            to(a);
            to(b);
        });
        self.texts.iter_mut().flatten().chain(&mut self.tips).chain(&mut self.ends).chain(self.triangles.iter_mut().flatten()).for_each(to);
        if let Some(b) = &mut self.bounds {
            *b = [b[0] + by[0], b[1] + by[1], b[2] + by[0], b[3] + by[1]];
        }
    }

    fn of<'a>(placed: impl Iterator<Item = &'a Placed>) -> Shape {
        let mut shape = Shape::default();
        for (n, p) in placed.enumerate() {
            shape.lines.extend(p.segments(None).filter(|(a, b, role)| matches!(role, Role::Dim | Role::Leader | Role::Ext | Role::Symbol | Role::Frame) && g::dist(*a, *b) > 1e-6));
            shape.texts.extend(p.texts.iter().map(|t| t.polygon(0.0)));
            shape.tips.extend(p.arrows.iter().map(|(tip, _)| *tip));
            if p.arrows.len() == 1 || p.kind == "datum" {
                shape.ends.extend(p.lines.iter().filter(|l| l.1 == Role::Leader).flat_map(|l| l.0.iter().take(l.0.len() - 1)));
            }
            if p.kind == "datum" {
                shape.triangles.extend(p.fills.iter().filter(|f| f.len() == 3).cloned());
            }
            shape.bounds = match (shape.bounds, p.bounds()) {
                (Some(a), Some(b)) => Some(g::box_union(a, b)),
                (a, b) => a.or(b),
            };
            shape.name |= p.kind == "view_label";
            if n == 0 {
                shape.linear = ["linear", "ordinate"].contains(&p.kind.as_str());
                shape.side = p.info.get("side").and_then(Value::as_str).map(str::to_owned).zip(p.info.get("offset").and_then(Value::as_f64));
            }
            shape.note |= !["linear", "ordinate", "angular", "view_label", "note"].contains(&p.kind.as_str());
        }
        shape
    }
}

fn kind(item: &Map) -> &str {
    item.get("type").and_then(Value::as_str).unwrap_or("")
}

fn word<'a>(item: &'a Map, key: &str) -> Option<&'a str> {
    item.get(key).and_then(Value::as_str)
}

fn on_leader(item: &Map) -> bool {
    let of = kind(item);
    let leader = item.get("leader").map_or(of == "gdt", |v| v.as_bool() == Some(true));
    ON_LEADER.contains(&of) || ["gdt", "finish", "datum"].contains(&of) && item.get("target").is_some_and(|t| !t.is_null()) && leader
}

fn settings_of(item: &Map) -> &'static [&'static str] {
    match kind(item) {
        "linear" | "ordinate" => LINEAR,
        "angular" => ANGULAR,
        // (a symbol that stands on its surface may go on a leader instead)
        "finish" | "datum" if item.get("target").is_some_and(|t| !t.is_null()) => LEADER,
        _ if on_leader(item) => LEADER,
        _ => &[],
    }
}

/// Every place that an item was given, by a person or by the program, is given up. (For comparing from one start.)
pub fn forget_places(doc: &mut Document) {
    for item in doc.drawing.sheets.iter_mut().flat_map(|s| &mut s.items) {
        settings_of(item).iter().for_each(|key| drop(item.shift_remove(*key)));
    }
    doc.changed();
}

fn poly_sides(p: &[Pt; 4]) -> impl Iterator<Item = (Pt, Pt)> + '_ {
    (0..4).map(|i| (p[i], p[(i + 1) % 4]))
}

fn line_gap(a: Pt, b: Pt, poly: &[Pt; 4]) -> f64 {
    if g::seg_poly_hit(a, b, poly) { 0.0 } else { poly_sides(poly).map(|(c, d)| g::seg_seg_dist(a, b, c, d)).fold(f64::INFINITY, f64::min) }
}

/// What two groups in these places cost each other. `h` is the height of the lettering.
fn between(a: &Shape, b: &Shape, h: f64) -> f64 {
    let (Some(ba), Some(bb)) = (a.bounds, b.bounds) else { return 0.0 };
    if !g::box_overlap(ba, bb, 2.5 * h) {
        return 0.0;
    }
    let close = |gap: f64, least: f64| if gap < least - 0.05 { CLOSE * (0.6 + 0.4 * (least - gap) / least) } else { 0.0 };
    let mut cost = 0.0;
    let text = h * match (a.note, b.note) {
        _ if a.name || b.name => 2.5,
        (true, true) => 2.5,
        (false, false) => 1.5,
        _ => 2.0,
    };
    for p in &a.texts {
        for q in &b.texts {
            if g::box_overlap(g::box_of(p), g::box_of(q), text) {
                let gap = if g::poly_poly_hit(p, q) { 0.0 } else { poly_sides(p).map(|(c, d)| line_gap(c, d, q)).fold(f64::INFINITY, f64::min) };
                cost += close(gap, text);
            }
        }
    }
    for (one, other) in [(a, b), (b, a)] {
        for p in &one.texts {
            let bounds = g::box_of(p);
            let mut worst: f64 = 0.0;
            for &(c, d, role) in &other.lines {
                let least = h * match role {
                    Role::Dim | Role::Leader if one.note => 1.3,
                    Role::Dim | Role::Leader => 0.8,
                    _ => 0.6,
                };
                if g::box_overlap(g::box_of(&[c, d]), bounds, least) {
                    let gap = line_gap(c, d, p);
                    worst = worst.max(if gap == 0.0 { CROSSING } else { close(gap, least) });
                }
            }
            cost += worst;
        }
    }
    let line = |role: Role| matches!(role, Role::Dim | Role::Leader);
    for (one, other) in [(a, b), (b, a)] {
        // No leader ends or bends on the extension line of another, and no line touches the triangle of a datum.
        for p in &one.ends {
            cost += other.lines.iter().filter(|l| l.2 == Role::Ext).map(|l| close(g::point_seg_dist(*p, l.0, l.1), 0.5 * h)).fold(0.0, f64::max);
        }
        for t in &one.triangles {
            let about = g::box_of(t);
            let near = other.lines.iter().filter(|l| (line(l.2) || l.2 == Role::Ext) && g::box_overlap(g::box_of(&[l.0, l.1]), about, 0.8 * h));
            cost += near.map(|l| close((0..3).map(|i| g::seg_seg_dist(l.0, l.1, t[i], t[(i + 1) % 3])).fold(f64::INFINITY, f64::min), 0.8 * h)).fold(0.0, f64::max);
        }
    }
    for &(a0, a1, ra) in &a.lines {
        let ua = g::unit(g::sub(a1, a0));
        for &(b0, b1, rb) in &b.lines {
            if !g::box_overlap(g::box_of(&[a0, a1]), g::box_of(&[b0, b1]), 2.0 * h) {
                continue;
            }
            let gap = g::seg_seg_dist(a0, a1, b0, b1);
            let ends = [a0, a1].into_iter().map(|p| g::point_seg_dist(p, b0, b1)).chain([b0, b1].into_iter().map(|p| g::point_seg_dist(p, a0, a1))).fold(f64::INFINITY, f64::min);
            if gap < 1e-6 && ends > 0.3 {
                cost += match (ra, rb) {
                    (Role::Ext, Role::Ext) => 2.0,
                    (Role::Leader, Role::Ext) | (Role::Ext, Role::Leader) => 8.0,
                    _ => CROSSING,
                };
                continue;
            }
            if !(line(ra) && line(rb)) || a.linear && b.linear {
                continue;
            }
            let along = |p: Pt| g::dot(g::sub(p, a0), ua);
            let shared = along(b0).max(along(b1)).min(g::dist(a0, a1)) - along(b0).min(along(b1)).max(0.0);
            if shared > 1.0 && g::cross(ua, g::unit(g::sub(b1, b0))).abs() < 0.2 {
                cost += close(gap, h * if a.note || b.note { 2.0 } else { 1.5 });
            } else {
                cost += close(ends, 0.8 * h);
            }
        }
    }
    if !(a.linear && b.linear) {
        let least = h * if a.note || b.note { 2.0 } else { 1.2 };
        for p in &a.tips {
            cost += b.tips.iter().map(|q| close(g::dist(*p, *q), least)).sum::<f64>();
        }
        for (one, other) in [(a, b), (b, a)] {
            for p in one.tips.iter().filter(|_| other.note) {
                let near = |q: &Pt| g::dist(*p, *q) < 2.0 * h;
                cost += other.lines.iter().filter(|l| l.2 == Role::Leader && !other.tips.iter().any(near)).map(|l| close(g::point_seg_dist(*p, l.0, l.1), 1.5 * h)).fold(0.0, f64::max);
            }
        }
    }
    cost
}

/// Two dimensions on one side of a view: far enough apart to be read, and the shorter one inside.
fn stacked(a: &Shape, b: &Shape, gap: f64) -> f64 {
    let (Some((sa, oa)), Some((sb, ob))) = (&a.side, &b.side) else { return 0.0 };
    let (Some(ba), Some(bb)) = (a.bounds, b.bounds) else { return 0.0 };
    if sa != sb || !["top", "bottom", "left", "right"].contains(&sa.as_str()) {
        return 0.0;
    }
    let k = usize::from(["left", "right"].contains(&sa.as_str()));
    let shared = ba[k + 2].min(bb[k + 2]) - ba[k].max(bb[k]);
    if shared < 1.0 || (oa - ob).abs() >= gap - 0.05 { 0.0 } else { CLOSE * (1.0 + (gap - (oa - ob).abs()) / gap) }
}

/// The settings that put an item where it is drawn now.
fn written_down(item: &Map, placed: &Placed) -> Map {
    let keys: &[&str] = match placed.kind.as_str() {
        "linear" | "ordinate" => &["side", "offset"],
        "angular" => &["radius"],
        // (one that may point at any of several holes or arcs has to go on choosing)
        _ if item.get("count").and_then(Value::as_f64).unwrap_or(1.0) > 1.0 => &[],
        _ if on_leader(item) => &["angle", "length", "variant"],
        _ => &[],
    };
    keys.iter().filter_map(|key| Some(((*key).to_owned(), placed.info.get(*key).filter(|v| !v.is_null())?.clone()))).collect()
}

/// For measuring only.
fn knob(name: &str, usual: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(usual)
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get().saturating_sub(4).clamp(2, 24))
}

/// Which way round a place is, without the distances: the side of a dimension, or the direction and the target of a leader.
fn way_round(place: &Place) -> String {
    let set = &place.settings[0].1;
    let number = |key: &str| set.get(key).and_then(Value::as_f64);
    let where_at = ["target", "a"].iter().find_map(|key| word(set.get(*key)?.as_object()?, "ref")).unwrap_or("");
    let way = match (word(set, "side"), number("angle")) {
        (Some(side), _) => format!("{side} {} {:?}", set.contains_key("near"), number("offset").map(|o| (o / 6.0) as i32)),
        (_, Some(angle)) => format!("{} {:?} {} {:?}", (angle.rem_euclid(360.0) / 45.0) as i32, number("along").map(|a| (a * 3.0) as i32), set.contains_key("variant"), number("length").map(|l| (l / 14.0) as i32)),
        _ => number("radius").map_or_else(String::new, |r| format!("{}", (r / 8.0) as i32)),
    };
    way + where_at
}

/// The places much like this one, and how much: what is found about one is likely to hold for them.
fn alike(group: &Group, of: usize) -> Vec<(usize, f64)> {
    const NEAR: f64 = 5.0;
    let this = &group.places[of];
    let off = |p: &Place| match (&this.shape.side, &p.shape.side, this.shape.bounds, p.shape.bounds) {
        (Some((a, x)), Some((b, y)), ..) if this.shape.linear => if a == b { (x - y).abs() } else { NEAR },
        (_, _, Some(a), Some(b)) => (0..4).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max),
        _ => NEAR,
    };
    let all = group.places.iter().enumerate().map(|(n, p)| (n, if n == of { 1.0 } else { 0.8 * (1.0 - off(p) / NEAR) }));
    all.filter(|a| a.1 > 0.0).collect()
}

struct Planner<'a> {
    doc: &'a mut Document,
    sheet: String,
    h: f64,
    /// What has no other place: marks, notes, tables and what the program stands on a surface by itself.
    base: Vec<Map>,
    /// What hangs on another item, by the item it hangs on.
    hanging: HashMap<String, Vec<Map>>,
    items: HashMap<String, Map>,
    groups: Vec<Group>,
    fixed: Vec<(String, Shape)>,
    /// What two places cost each other, by their groups; and how many places of each group are in there.
    pairs: HashMap<(usize, usize), Vec<f32>>,
    known: Vec<usize>,
    looked_at: usize,
    refined: HashSet<(usize, usize)>,
    seen_elsewhere: HashMap<(usize, usize), usize>,
    /// Where else an item may point, or be measured, and say the same.
    instead: HashMap<String, Vec<Map>>,
    /// Whether the views have been given room.
    spaced: bool,
    spent: [f64; 4],
    last: Vec<String>,
    /// The groups that the last findings were about.
    blamed: BTreeSet<usize>,
    /// What a millimetre costs that an item reaches out from its view: more when the sheet is full.
    room: f64,
}

impl Planner<'_> {
    fn new<'a>(doc: &'a mut Document, sheet: &str) -> Result<Planner<'a>> {
        let all = doc.drawing.sheet(Some(sheet))?.items.clone();
        let id = |i: &Map| word(i, "id").unwrap_or("").to_owned();
        let host = |i: &Map| ["on", "under"].iter().find_map(|key| word(i, key)).map(str::to_owned);
        let mut hanging: HashMap<String, Vec<Map>> = HashMap::new();
        let (mut base, mut items, mut groups) = (vec![], HashMap::new(), Vec::<Group>::new());
        let known: HashSet<String> = all.iter().map(id).collect();
        for item in &all {
            if let Some(on) = host(item).filter(|on| known.contains(on)) {
                hanging.entry(on).or_default().push(item.clone());
                continue;
            }
            if settings_of(item).is_empty() || id(item).starts_with("ht_") {
                base.push(item.clone());
                continue;
            }
            let view = word(item, "view").unwrap_or("").to_owned();
            let family = word(item, "group").map(str::to_owned);
            items.insert(id(item), item.clone());
            let chain = item.get("chain").is_some_and(|c| c.as_bool() == Some(true)) && family.is_some();
            if let Some(group) = groups.iter_mut().find(|g| chain && g.family == family && g.view == view) {
                group.ids.push(id(item));
            } else {
                groups.push(Group { ids: vec![id(item)], view, family, places: vec![] });
            }
        }
        let h = doc.drawing.style.text_h;
        let mut planner = Planner { doc, sheet: sheet.to_owned(), h, base, hanging, items, groups, fixed: vec![], pairs: HashMap::new(), known: vec![], looked_at: 0, refined: HashSet::new(), seen_elsewhere: HashMap::new(), instead: HashMap::new(), spaced: false, spent: [0.0; 4], last: vec![], blamed: BTreeSet::new(), room: 0.2 };
        let mut bare = planner.with(planner.base.clone())?;
        let layout = bare.layout(Some(sheet))?;
        planner.fixed = planner.standing(&layout);
        Ok(planner)
    }

    /// The name of every view, under it or over it. The program writes it last, where it finds room; here it is seen to that
    /// there is some.
    fn names(&mut self, bare: &Layout) {
        // (as far as the program itself looks: beside and over the view when near, then straight down)
        const NEAR: i32 = 24;
        const FURTHEST: i32 = 70;
        for (view, rt) in &bare.views {
            let id = format!("{view}.label");
            let Some(name) = bare.find(&id) else { continue };
            let start = Shape::of(std::iter::once(name));
            let Some(b) = start.bounds else { continue };
            let (own, all) = (rt.bbox(), rt.extent());
            let aside = (own[2] - own[0]) / 2.0;
            let mut places = vec![];
            for off in (0..=NEAR).step_by(2).chain((NEAR + 2..=FURTHEST).step_by(4)).map(f64::from) {
                for part in [0.0, -0.33, 0.33, -0.66, 0.66, -1.0, 1.0] {
                    for over in [false, true] {
                        if off > f64::from(NEAR) && (over || part != 0.0) {
                            continue;
                        }
                        let to = [(own[0] + own[2]) / 2.0 + part * aside, if over { all[3] + 6.0 + off } else { all[1] - 6.0 - off }];
                        let mut shape = start.clone();
                        shape.shift(g::sub(to, [(b[0] + b[2]) / 2.0, if over { b[1] } else { b[3] }]));
                        let strange = shape.bounds.is_some_and(|b| bare.nearer_view(view, b).is_some());
                        let cost = 0.3 * (off + 6.0 * f64::abs(part)) + if over { 3.0 } else { 0.0 } + if strange { 3.0 * CROSSING } else { 0.0 };
                        places.push(Place { settings: vec![(id.clone(), Map::new())], shape, own: cost, out: 0.0 });
                    }
                }
            }
            self.groups.push(Group { ids: vec![id], view: view.clone(), family: None, places });
        }
    }

    /// What never moves on the sheet. The name of a view is not among it: it is written last, where there is room.
    fn standing(&self, layout: &Layout) -> Vec<(String, Shape)> {
        layout.placed.iter().filter(|p| !["centermark", "centerline", "bolt_circle", "chain_line", "level", "detail_edge", "view_label"].contains(&p.kind.as_str())).map(|p| (p.id.clone(), Shape::of(std::iter::once(p)))).collect()
    }

    /// The views stand elsewhere now, and all round them moves along. Whether every place is still the same one.
    fn respace(&mut self, spaced: &Sheet) -> Result<bool> {
        let views = &spaced.views;
        let sheet = self.doc.drawing.sheet_mut(Some(&self.sheet))?;
        let was = std::mem::replace(&mut sheet.views, views.clone());
        // What is not planned went with the views, such as a letter beside a corner, and the general notes.
        let unplanned: HashSet<String> = self.base.iter().filter_map(|i| Some(word(i, "id")?.to_owned())).collect();
        for item in self.base.iter_mut().chain(&mut sheet.items) {
            let Some(id) = word(item, "id").filter(|id| unplanned.contains(*id)) else { continue };
            if let Some(now) = spaced.item(id) {
                *item = now.clone();
            }
        }
        self.doc.changed();
        let mut bare = self.with(self.base.clone())?;
        let layout = bare.layout(Some(&self.sheet))?;
        self.fixed = self.standing(&layout);
        // (always the same number of places for the names, and always last)
        self.groups.retain(|g| !g.ids[0].ends_with(".label"));
        self.names(&layout);
        let moved = |id: &str| {
            let (a, b) = (was.iter().find(|v| v.id == id)?, views.iter().find(|v| v.id == id)?);
            ((a.scale - b.scale).abs() < 1e-9 && a.detail == b.detail).then(|| g::sub(b.center, a.center))
        };
        let mut again = vec![];
        for (n, group) in self.groups.iter_mut().enumerate() {
            if group.ids[0].ends_with(".label") {
                continue;
            }
            match moved(&group.view) {
                Some(by) => group.places.iter_mut().for_each(|p| p.shape.shift(by)),
                None => again.extend(group.places.iter().map(|p| (n, p.settings.clone()))),
            }
        }
        let same = again.is_empty();
        if !same {
            let mut old = HashMap::new();
            for (n, _) in &again {
                old.entry(*n).or_insert_with(|| std::mem::take(&mut self.groups[*n].places));
            }
            self.add(again);
            for (n, places) in old.into_iter().filter(|(n, _)| self.groups[*n].places.is_empty()).collect::<Vec<_>>() {
                self.groups[n].places = places;
            }
            self.refined.clear();
            self.seen_elsewhere.clear();
        }
        self.pairs.clear();
        self.known.clear();
        self.compare();
        Ok(same)
    }

    /// A place turned out to look like this.
    fn stands_so(&mut self, n: usize, p: usize, shape: Shape) {
        let was = std::mem::replace(&mut self.groups[n].places[p].shape, shape);
        let now = &self.groups[n].places[p].shape;
        for (m, other) in self.groups.iter().enumerate().filter(|(m, _)| *m != n) {
            let Some(costs) = self.pairs.get_mut(&(n.min(m), n.max(m))) else { continue };
            for (q, there) in other.places.iter().enumerate() {
                let at = if n < m { p * other.places.len() + q } else { q * self.groups[n].places.len() + p };
                costs[at] += (between(now, &there.shape, self.h) - between(&was, &there.shape, self.h)) as f32;
            }
        }
    }

    /// The document with only these items on the sheet.
    fn with(&self, items: Vec<Map>) -> Result<Document> {
        let mut copy = self.doc.scratch();
        copy.drawing.sheet_mut(Some(&self.sheet))?.items = items;
        copy.changed();
        Ok(copy)
    }

    fn with_hanging(&self, id: &str, out: &mut Vec<String>, items: &mut Vec<Map>) {
        for item in self.hanging.get(id).into_iter().flatten() {
            let own = word(item, "id").unwrap_or("").to_owned();
            items.push(item.clone());
            out.push(own.clone());
            self.with_hanging(&own, out, items);
        }
    }

    /// A group in one place, judged on its own by the rules.
    fn judge(&self, group: &Group, settings: Vec<(String, Map)>) -> Option<Place> {
        let (mut ids, mut items) = (vec![], vec![]);
        for (id, set) in &settings {
            let mut item = self.items.get(id)?.clone();
            settings_of(&item).iter().for_each(|key| drop(item.shift_remove(*key)));
            item.extend(set.clone());
            items.push(item);
            ids.push(id.clone());
            self.with_hanging(id, &mut ids, &mut items);
        }
        // On the sheet with it is what never moves: centre marks, centre lines and notes.
        let mut copy = self.with(self.base.iter().cloned().chain(items).collect()).ok()?;
        // (only its own view, and the one that is cut or enlarged there; what stands round the others is in `fixed`)
        let on_sheet = copy.drawing.sheet_mut(Some(&self.sheet)).ok()?;
        let views = &mut on_sheet.views;
        let mut needed = vec![group.view.clone()];
        while let Some(parent) = needed.last().and_then(|id| views.iter().find(|v| v.id == *id)?.parent.clone()).filter(|p| !needed.contains(p)) {
            needed.push(parent);
        }
        views.retain(|v| needed.contains(&v.id));
        on_sheet.items.retain(|i| word(i, "view").is_none_or(|v| needed.iter().any(|n| n == v)));
        let layout = copy.layout(Some(&self.sheet)).ok()?;
        // (a frame that hangs under a size is drawn as a part of it)
        if settings.iter().any(|(id, _)| layout.find(id).is_none()) {
            if std::env::var_os("PLAN_TRACE").is_some() && settings[0].1.is_empty() {
                eprintln!("      CANNOT {ids:?}: {:?}", layout.problems);
            }
            return None;
        }
        // (the program's own choice depends on what stands round it: it is written down as it is now)
        let mut settings = settings;
        if let [(id, set)] = &mut settings[..]
            && let Some(p) = layout.find(id)
            && set.is_empty()
            // (an angle with its arc given has no choice left where its text goes)
            && p.kind != "angular"
        {
            set.extend(self.items.get(id).map(|item| written_down(item, p)).unwrap_or_default());
        }
        let found = check(&mut copy, Some(&self.sheet)).ok()?;
        let own = |f: &&Finding| !OF_ALL.contains(&f.code) && [&f.item, &f.other_item].into_iter().flatten().any(|i| ids.contains(i));
        let faults: f64 = found.iter().filter(own).map(|f| if f.severity == Severity::Error { 100.0 } else { 45.0 }).sum();
        let shape = Shape::of(ids.iter().filter_map(|id| layout.find(id)));
        // (what a person or the program chose to measure stays so when it does as well)
        let elsewhere = settings.iter().any(|(_, set)| set.contains_key("target") || set.contains_key("a"));
        let own = faults + if elsewhere { 12.0 } else { 0.0 } + self.taste(&layout, group, &shape) + self.fixed.iter().filter(|(id, _)| layout.find(id).is_none()).map(|(_, other)| between(&shape, other, self.h)).sum::<f64>();
        let out = layout.views.get(&group.view).zip(shape.bounds).map_or(0.0, |(rt, b)| {
            let view = rt.bbox();
            (view[0] - b[0]).max(0.0) + (view[1] - b[1]).max(0.0) + (b[2] - view[2]).max(0.0) + (b[3] - view[3]).max(0.0)
        });
        Some(Place { settings, shape, own, out })
    }

    /// What a person would rather have, all else being equal: short leaders at usual angles, and little room taken.
    fn taste(&self, layout: &Layout, group: &Group, shape: &Shape) -> f64 {
        let Some(rt) = layout.views.get(&group.view) else { return 0.0 };
        let view = rt.bbox();
        let mut cost = 0.0;
        for &(a, b, role) in &shape.lines {
            let long = g::dist(a, b);
            match role {
                Role::Leader if (a[1] - b[1]).abs() > 0.01 => {
                    let angle = g::angle_deg(g::sub(b, a)).rem_euclid(90.0);
                    let odd = [30.0, 45.0, 60.0].iter().map(|u| (angle - u).abs()).fold(90.0, f64::min);
                    cost += 0.5 * (long - 8.0).max(0.0) + 0.15 * odd;
                    cost += 0.4 * rt.length_over(a, b);
                    // Lines of the part that it crosses on its way: once is sometimes needed, each one is a line less to read.
                    cost += 6.0 * lines_met(layout, a, b) as f64;
                }
                Role::Ext => {
                    let [x0, y0, x1, y1] = g::box_of(&[a, b]);
                    let inside = ((x1.min(view[2]) - x0.max(view[0])).max(0.0)).max((y1.min(view[3]) - y0.max(view[1])).max(0.0));
                    if x0 < view[2] && x1 > view[0] && y0 < view[3] && y1 > view[1] {
                        // (an extension line comes from the near side of the part, not through it)
                        cost += 1.2 * inside;
                    }
                }
                _ => {}
            }
        }
        // The arc of an angle does not graze the part.
        let arc = group.ids.first().and_then(|id| layout.find(id)).filter(|p| p.kind == "angular");
        if let Some(arc) = arc {
            const CLEAR: f64 = 4.0;
            let beside = |p: Pt| !rt.on_material(p) && (0..12).any(|n| rt.on_material(g::polar(p, CLEAR, 30.0 * f64::from(n))));
            let grazing: f64 = arc.segments(Some(&[Role::Dim])).filter(|(a, b, _)| beside(g::lerp(*a, *b, 0.5))).map(|(a, b, _)| g::dist(a, b)).sum();
            if grazing > 1.0 {
                cost += 30.0 + grazing;
            }
        }
        if let Some((_, offset)) = shape.side.as_ref().filter(|_| shape.linear) {
            cost += 0.35 * offset;
        }
        let shifted = |id: &String| layout.sheet.item(id).and_then(|i| i.get("text_shift")?.as_f64()).is_some_and(|s| s.abs() > 0.5);
        // The value stands in the middle where it can.
        cost += 6.0 * group.ids.iter().filter(|id| shifted(id)).count() as f64;
        cost
    }

    /// The places a group may have: one for each way round, at a few distances.
    fn first_places(&self, group: &Group, layout: &Layout, bare: &Layout) -> Vec<Vec<(String, Map)>> {
        let Some(item) = self.items.get(&group.ids[0]) else { return vec![] };
        let style = &self.doc.drawing.style;
        let each = |set: Map| group.ids.iter().map(|id| (id.clone(), set.clone())).collect::<Vec<_>>();
        let mut out = vec![each(Map::new())];
        // As it stands now, and as the program places it with everything else there.
        let now = |id: &String| {
            let item = self.items.get(id)?;
            Some((id.clone(), item.iter().filter(|(key, _)| settings_of(item).contains(&key.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect::<Map>()))
        };
        let all_now: Vec<(String, Map)> = group.ids.iter().filter_map(now).collect();
        if all_now.iter().any(|(_, set)| !set.is_empty()) {
            out.push(all_now);
        }
        if let ([id], Some(p)) = (&group.ids[..], layout.find(&group.ids[0])) {
            out.push(vec![(id.clone(), written_down(item, p))]);
        }
        match kind(item) {
            "linear" | "ordinate" => {
                let sides = |set: &[&'static str]| set.to_vec();
                let slanting = layout.find(&group.ids[0]).and_then(|p| p.info.get("side")?.as_str().map(|s| ["plus", "minus"].contains(&s))).unwrap_or(false);
                let level = word(item, "dir").is_none_or(|d| d == "h");
                let sides = if slanting { sides(&["plus", "minus"]) } else if level { sides(&["bottom", "top"]) } else { sides(&["left", "right"]) };
                for side in sides {
                    out.push(each(map! {"side": side}));
                    for n in 0..7 {
                        let offset = style.first_offset + f64::from(n) * style.stack_gap;
                        out.push(each(map! {"side": side, "offset": offset}));
                        out.extend([-8.0, 8.0].map(|shift| each(map! {"side": side, "offset": offset, "text_shift": shift})));
                        if slanting && n < 4 {
                            out.push(each(map! {"side": side, "offset": offset, "near": true}));
                        }
                    }
                }
            }
            "angular" => {
                let near: Vec<f64> = [layout, bare].into_iter().filter_map(|l| l.find(&group.ids[0])?.info.get("radius")?.as_f64()).collect();
                let about = near.into_iter().flat_map(|r| [-24.0, -16.0, -8.0, 0.0, 8.0, 16.0, 24.0, 32.0, 44.0].map(|by| r + by));
                out.extend((0..12).map(|n| 12.0 + 5.0 * f64::from(n)).chain(about).filter(|r| *r > 8.0).map(|r| each(map! {"radius": r})));
            }
            // The triangle of a datum stands on its surface wherever the program finds room.
            "datum" if !on_leader(item) => {}
            _ => {
                let named = item.get("target").and_then(Value::as_object).is_some_and(|t| t.contains_key("ref"));
                let edge = named && layout.find(&group.ids[0]).is_some_and(|p| !p.info.contains_key("center"));
                let along: &[Option<f64>] = if edge { &[None, Some(0.15), Some(0.3), Some(0.7), Some(0.85)] } else { &[None] };
                // What the program itself finds clear, with nothing but the views there.
                for way in bare.leader_ways(item) {
                    let mut set = map! {"angle": way.angle, "length": way.length};
                    if kind(item) == "finish" {
                        set.insert("leader".into(), true.into());
                    }
                    set.extend(way.along.map(|along| ("along".to_owned(), along.into())));
                    out.push(each(set));
                }
                for quarter in 0..4 {
                    for angle in [30.0, 45.0, 60.0, 75.0] {
                        // (the same steepness in every quarter)
                        let angle = if quarter % 2 == 0 { angle } else { 90.0 - angle } + 90.0 * f64::from(quarter);
                        for length in [10.0, 16.0, 24.0, 34.0, 48.0, 64.0] {
                            for along in along {
                                let mut set = map! {"angle": angle, "length": length};
                                if kind(item) == "finish" {
                                    set.insert("leader".into(), true.into());
                                }
                                if let Some(along) = along {
                                    set.insert("along".into(), (*along).into());
                                }
                                if kind(item) == "radius" {
                                    let mut through = set.clone();
                                    through.insert("variant".into(), "through".into());
                                    out.push(each(through));
                                }
                                out.push(each(set));
                            }
                        }
                    }
                }
            }
        }
        // The same places at the other outline of a round face, or at another of several equal lengths.
        if let [id] = &group.ids[..] {
            let plain = out.clone();
            for instead in self.instead.get(id).into_iter().flatten() {
                out.extend(plain.iter().filter(|s| !s[0].1.is_empty()).map(|s| each(s[0].1.iter().chain(instead).map(|(k, v)| (k.clone(), v.clone())).collect())));
            }
        }
        out
    }

    /// The same way round, at finer steps.
    fn finer(&self, place: &Place) -> Vec<Vec<(String, Map)>> {
        let set = &place.settings[0].1;
        let number = |key: &str| set.get(key).and_then(Value::as_f64);
        let each = |set: Map| place.settings.iter().map(|(id, _)| (id.clone(), set.clone())).collect::<Vec<_>>();
        let change = |by: &[(&str, f64)]| {
            let mut set = set.clone();
            by.iter().for_each(|(key, to)| drop(set.insert((*key).into(), (*to).into())));
            each(set)
        };
        let mut out = vec![];
        if let (Some(angle), Some(length)) = (number("angle"), number("length")) {
            for turn in [-15.0, -8.0, 0.0, 8.0, 15.0] {
                for longer in [-6.0, -3.0, 0.0, 3.0, 6.0, 10.0] {
                    if length + longer < 7.0 {
                        continue;
                    }
                    out.push(change(&[("angle", (angle + turn).rem_euclid(360.0)), ("length", length + longer)]));
                    if let Some(along) = number("along") {
                        out.extend([-0.12, 0.12].map(|by| change(&[("angle", (angle + turn).rem_euclid(360.0)), ("length", length + longer), ("along", along + by)])));
                    }
                }
            }
        } else if let Some(offset) = number("offset") {
            for by in [-20.0, -14.0, -8.0, -4.0, -2.0, 2.0, 4.0].into_iter().filter(|by| offset + by > 1.0) {
                out.push(change(&[("offset", offset + by)]));
            }
            for shift in [-10.0, -6.0, 6.0, 10.0] {
                out.extend([-2.0, 0.0, 2.0].map(|by| change(&[("offset", offset + by), ("text_shift", shift)])));
            }
            if number("text_shift").is_some() {
                let mut plain = set.clone();
                plain.shift_remove("text_shift");
                out.push(each(plain));
            }
        } else if let Some(radius) = number("radius") {
            out.extend([-3.0, -1.5, 1.5, 3.0].map(|by| change(&[("radius", radius + by)])));
        }
        out
    }

    /// Adds places near the chosen ones of some groups, once for each.
    fn refine(&mut self, choice: &[usize], groups: impl Iterator<Item = usize>) {
        let mut wanted = vec![];
        for n in groups {
            if self.items.contains_key(&self.groups[n].ids[0]) && self.refined.insert((n, choice[n])) {
                wanted.extend(self.finer(&self.groups[n].places[choice[n]]).into_iter().filter(|s| !self.groups[n].places.iter().any(|p| p.settings[0].1 == s[0].1)).map(|s| (n, s)));
            }
        }
        let t = std::time::Instant::now();
        self.add(wanted);
        self.spent[0] += t.elapsed().as_secs_f64();
        let t = std::time::Instant::now();
        self.compare();
        self.spent[1] += t.elapsed().as_secs_f64();
    }

    /// Judges places of all groups at once and adds them.
    fn add(&mut self, wanted: Vec<(usize, Vec<(String, Map)>)>) {
        let next = std::sync::atomic::AtomicUsize::new(0);
        let this = &*self;
        let mut made: Vec<(usize, usize, Option<Place>)> = std::thread::scope(|scope| {
            let running: Vec<_> = (0..threads())
                .map(|_| {
                    scope.spawn(|| {
                        let mut mine = vec![];
                        loop {
                            let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some((group, settings)) = wanted.get(n) else { return mine };
                            mine.push((n, *group, this.judge(&this.groups[*group], settings.clone())));
                        }
                    })
                })
                .collect();
            running.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
        });
        self.looked_at += made.len();
        // (in the order they were asked for, whichever was done first)
        made.sort_by_key(|m| m.0);
        for (_, group, place) in made {
            self.groups[group].places.extend(place);
        }
    }

    /// Of many places only the best few of every way round.
    fn thin_out(&mut self) {
        for group in self.groups.iter_mut().filter(|g| self.items.contains_key(&g.ids[0])) {
            group.places.sort_by(|a, b| a.own.total_cmp(&b.own));
            let least = group.places.first().map_or(0.0, |p| p.own);
            let mut seen: HashMap<String, usize> = HashMap::new();
            let mut n = 0;
            group.places.retain(|p| {
                n += 1;
                let times = seen.entry(way_round(p)).or_default();
                *times += 1;
                n <= 12 || *times <= knob("WAYS", 5) && p.own < least + 90.0 || *times <= 2 && p.shape.linear
            });
        }
    }

    /// Works out what the places cost each other that were added since the last time.
    fn compare(&mut self) {
        let gap = self.doc.drawing.style.stack_gap;
        let n = self.groups.len();
        self.known.resize(n, 0);
        let this = &*self;
        let pair = |i: usize, j: usize| -> Vec<f32> {
            let (a, b) = (&this.groups[i], &this.groups[j]);
            let (rows, columns) = (this.known[i], this.known[j]);
            let old = this.pairs.get(&(i, j));
            let mut out = Vec::with_capacity(a.places.len() * b.places.len());
            for (p, one) in a.places.iter().enumerate() {
                for (q, other) in b.places.iter().enumerate() {
                    if let Some(old) = old.filter(|_| p < rows && q < columns) {
                        out.push(old[p * columns + q]);
                        continue;
                    }
                    let mut cost = between(&one.shape, &other.shape, this.h);
                    if a.view == b.view {
                        cost += stacked(&one.shape, &other.shape, gap);
                        if a.family.is_some() && a.family == b.family && one.shape.side.as_ref().map(|s| &s.0) != other.shape.side.as_ref().map(|s| &s.0) {
                            cost += 15.0;
                        }
                    }
                    out.push(cost as f32);
                }
            }
            out
        };
        let changed = |i: usize| this.known[i] < this.groups[i].places.len();
        let wanted: Vec<(usize, usize)> = (0..n).flat_map(|i| (i + 1..n).map(move |j| (i, j))).filter(|&(i, j)| changed(i) || changed(j)).collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let made: Vec<((usize, usize), Vec<f32>)> = std::thread::scope(|scope| {
            let work = || {
                let mut mine = vec![];
                while let Some(&(i, j)) = wanted.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    mine.push(((i, j), pair(i, j)));
                }
                mine
            };
            let running: Vec<_> = (0..threads()).map(|_| scope.spawn(work)).collect();
            running.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
        });
        self.pairs.extend(made);
        self.known = self.groups.iter().map(|g| g.places.len()).collect();
    }

    /// One place for every group, so that all together cost least. The same start always gives the same answer.
    fn choose(&self, start: Option<Vec<usize>>) -> (Vec<usize>, f64) {
        let n = self.groups.len();
        let empty = vec![];
        let table: Vec<&Vec<f32>> = (0..n).flat_map(|i| (i + 1..n).map(move |j| (i, j))).map(|pair| self.pairs.get(&pair).unwrap_or(&empty)).collect();
        let sizes: Vec<usize> = self.groups.iter().map(|g| g.places.len()).collect();
        let at = |i: usize, j: usize| i * n - i * (i + 1) / 2 + j - i - 1;
        let cost = |i: usize, p: usize, j: usize, q: usize| if i < j { table[at(i, j)][p * sizes[j] + q] } else { table[at(j, i)][q * sizes[i] + p] };
        let own = |i: usize, p: usize| self.groups[i].places[p].own + self.room * self.groups[i].places[p].out;
        let total = |now: &[usize]| -> f64 { (0..n).map(|i| own(i, now[i]) + (i + 1..n).map(|j| f64::from(cost(i, now[i], j, now[j]))).sum::<f64>()).sum() };
        let mut now = start.unwrap_or_else(|| vec![0; n]);
        let mut best = (now.clone(), total(&now));
        let mut dice = 0x2545_F491_4F6C_DD1D_u64;
        for attempt in 0..6 {
            if attempt > 0 {
                now.clone_from(&best.0);
                for _ in 0..(n / 4).max(1) {
                    dice ^= dice << 13;
                    dice ^= dice >> 7;
                    dice ^= dice << 17;
                    let i = (dice % n as u64) as usize;
                    now[i] = (dice >> 20) as usize % self.groups[i].places.len().min(20);
                }
            }
            // What each place costs with the others as they stand.
            let mut costs: Vec<Vec<f64>> = (0..n).map(|i| (0..self.groups[i].places.len()).map(|p| own(i, p) + (0..n).filter(|&j| j != i).map(|j| f64::from(cost(i, p, j, now[j]))).sum::<f64>()).collect()).collect();
            let mut sum = total(&now);
            let mut barred: HashMap<(usize, usize), usize> = HashMap::new();
            let mut since = 0;
            for step in 0..4000 {
                let mut to: Option<(f64, usize, usize)> = None;
                for i in 0..n {
                    let here = costs[i][now[i]];
                    for (p, there) in costs[i].iter().enumerate().filter(|&(p, _)| p != now[i]) {
                        let gain = there - here;
                        let allowed = barred.get(&(i, p)).is_none_or(|until| *until < step) || sum + gain < best.1 - 1e-6;
                        if allowed && to.is_none_or(|t| gain < t.0) {
                            to = Some((gain, i, p));
                        }
                    }
                }
                let Some((gain, i, p)) = to else { break };
                let was = std::mem::replace(&mut now[i], p);
                barred.insert((i, was), step + 8 + n / 3);
                for j in (0..n).filter(|&j| j != i) {
                    for q in 0..costs[j].len() {
                        costs[j][q] += f64::from(cost(j, q, i, p)) - f64::from(cost(j, q, i, was));
                    }
                }
                sum += gain;
                since += 1;
                if sum < best.1 - 1e-6 {
                    best = (now.clone(), sum);
                    since = 0;
                }
                if since > 250 {
                    break;
                }
            }
        }
        best
    }

    fn explain(&self, choice: &[usize]) {
        for &i in &self.blamed {
            let cost = |p: usize| -> (f64, Vec<String>) {
                let own = self.groups[i].places[p].own;
                let mut with = vec![];
                let mut all = own + self.room * self.groups[i].places[p].out;
                for j in (0..self.groups.len()).filter(|&j| j != i) {
                    let (a, b) = (i.min(j), i.max(j));
                    let Some(costs) = self.pairs.get(&(a, b)) else { continue };
                    let c = if i < j { costs[p * self.groups[j].places.len() + choice[j]] } else { costs[choice[j] * self.groups[i].places.len() + p] };
                    all += f64::from(c);
                    if c > 5.0 {
                        with.push(format!("{} {c:.0}", self.groups[j].ids[0]));
                    }
                }
                (all, with)
            };
            let mut order: Vec<usize> = (0..self.groups[i].places.len()).collect();
            order.sort_by(|a, b| cost(*a).0.total_cmp(&cost(*b).0));
            eprintln!("      WHY {:?} of {} places: {:?}", self.groups[i].ids, order.len(), self.last);
            // (the best few, and the best of every way round)
            let mut seen = HashSet::new();
            let ways: Vec<usize> = order.iter().copied().filter(|&p| seen.insert(way_round(&self.groups[i].places[p]).chars().take(4).collect::<String>())).take(6).collect();
            for p in std::iter::once(choice[i]).chain(order.into_iter().take(3)).chain(ways) {
                let (all, with) = cost(p);
                eprintln!("          {all:.0} own {:.0} out {:.0} {} {with:?}", self.groups[i].places[p].own, self.groups[i].places[p].out, serde_json::to_string(&self.groups[i].places[p].settings[0].1).unwrap_or_default());
            }
        }
    }

    /// The whole sheet with this choice.
    fn drawn(&self, choice: &[usize]) -> Result<Document> {
        let mut copy = self.doc.scratch();
        let set: HashMap<&str, &Map> = self.groups.iter().zip(choice).flat_map(|(g, &p)| g.places[p].settings.iter().map(|(id, set)| (id.as_str(), set))).collect();
        for item in &mut copy.drawing.sheet_mut(Some(&self.sheet))?.items {
            let Some(set) = word(item, "id").and_then(|id| set.get(id)) else { continue };
            settings_of(item).iter().for_each(|key| drop(item.shift_remove(*key)));
            item.extend((*set).clone());
        }
        copy.changed();
        Ok(copy)
    }

    /// Which group an item belongs to, by itself or by what it hangs on.
    fn group_of(&self, id: &str) -> Option<usize> {
        let mut id = id.to_owned();
        for _ in 0..5 {
            if let Some(n) = self.groups.iter().position(|g| g.ids.contains(&id)) {
                return Some(n);
            }
            id = self.hanging.iter().find(|(_, items)| items.iter().any(|i| word(i, "id") == Some(&id)))?.0.clone();
        }
        None
    }

    /// The check looks at the choice; what it finds is remembered against the places that caused it.
    fn ask(&mut self, choice: &[usize]) -> Result<((usize, usize), Drawing)> {
        let mut copy = self.drawn(choice)?;
        let found = check(&mut copy, Some(&self.sheet))?;
        // What is drawn elsewhere than it was on its own (its text gave way to a neighbour) is remembered as it is drawn.
        let layout = copy.layout(Some(&self.sheet))?;
        for (n, &p) in choice.iter().enumerate() {
            if !self.items.contains_key(&self.groups[n].ids[0]) {
                if std::env::var_os("PLAN_TRACE").is_some() && self.spaced {
                    let real = layout.find(&self.groups[n].ids[0]).and_then(|p| p.bounds());
                    let round = |b: Option<Box2>| b.map(|b| b.map(|v| v.round()));
                    if round(real) != round(self.groups[n].places[p].shape.bounds) {
                        eprintln!("        NAME {:?} planned {:?} own {:.0}, drawn {:?}", self.groups[n].ids, round(self.groups[n].places[p].shape.bounds), self.groups[n].places[p].own, round(real));
                    }
                }
                continue;
            }
            let mut ids = self.groups[n].ids.clone();
            self.groups[n].ids.iter().for_each(|id| self.with_hanging(id, &mut ids, &mut vec![]));
            let shape = Shape::of(ids.iter().filter_map(|id| layout.find(id)));
            let (Some(a), Some(b)) = (shape.bounds, self.groups[n].places[p].shape.bounds) else { continue };
            let times = self.seen_elsewhere.entry((n, p)).or_default();
            if (0..4).any(|k| (a[k] - b[k]).abs() > 0.7) && *times < 4 {
                *times += 1;
                self.stands_so(n, p, shape);
            }
        }
        let mut score = (0, 0);
        self.last.clear();
        self.blamed.clear();
        let written_last = |id: &Option<String>| id.as_ref().is_some_and(|id| id.ends_with(".label"));
        for f in found.iter().filter(|f| self.spaced || !written_last(&f.item) && !written_last(&f.other_item)).filter(|f| PLACES.contains(&f.code) || f.code.starts_with("LEADER_") || f.code.starts_with("ARROW_")) {
            self.last.push(format!("{} {} {}", f.code, f.item.as_deref().unwrap_or(""), f.other_item.as_deref().unwrap_or("")));
            let much = if f.severity == Severity::Error {
                score.0 += 1;
                LEARNED
            } else {
                score.1 += 1;
                0.5 * LEARNED
            };
            let of = |id: &Option<String>| id.as_deref().and_then(|id| self.group_of(id));
            match (of(&f.item), of(&f.other_item)) {
                (Some(i), Some(j)) if i != j => {
                    let (i, j) = (i.min(j), i.max(j));
                    let of_other = self.groups[j].places.len();
                    let (like_i, like_j) = (alike(&self.groups[i], choice[i]), alike(&self.groups[j], choice[j]));
                    if let Some(costs) = self.pairs.get_mut(&(i, j)) {
                        for &(p, a) in &like_i {
                            for &(q, b) in &like_j {
                                costs[p * of_other + q] += (much * a * b) as f32;
                            }
                        }
                    }
                    self.blamed.extend([i, j]);
                }
                (Some(i), _) | (_, Some(i)) => {
                    for (p, a) in alike(&self.groups[i], choice[i]) {
                        self.groups[i].places[p].own += much * a;
                    }
                    self.blamed.insert(i);
                }
                _ => {}
            }
        }
        Ok((score, copy.drawing))
    }
}

/// Findings about items (errors, warnings) and about the room round the views, what it costs, and the drawing.
type Best = (((usize, usize), usize), f64, Drawing);

/// Finds a place for everything on a sheet at once.
pub fn plan(doc: &mut Document, sheet: &str) -> Result<Planned> {
    let ids: Vec<(String, bool)> = doc.drawing.sheet(Some(sheet))?.items.iter().filter_map(|i| Some((word(i, "id")?.to_owned(), on_leader(i) && kind(i) != "datum"))).collect();
    let mut instead: HashMap<String, Vec<Map>> = HashMap::new();
    for (id, leader) in ids {
        let mut ways: Vec<Map> = doc.equal_places(&id, Some(sheet))?.into_iter().take(2).map(|[a, b]| map! {"a": a, "b": b}).collect();
        if leader {
            ways.extend(doc.other_flank(&id, Some(sheet))?.map(|target| map! {"target": target}));
        }
        if !ways.is_empty() {
            instead.insert(id, ways);
        }
    }
    let mut planner = Planner::new(doc, sheet)?;
    planner.instead = instead;
    let layout = planner.doc.layout(Some(sheet))?;
    let bare = planner.with(planner.base.clone())?.layout(Some(sheet))?;
    let wanted = (0..planner.groups.len()).flat_map(|n| planner.first_places(&planner.groups[n], &layout, &bare).into_iter().map(move |s| (n, s))).collect();
    planner.add(wanted);
    planner.names(&bare);
    if std::env::var_os("PLAN_TRACE").is_some() {
        planner.groups.iter().filter(|g| g.places.is_empty()).for_each(|g| eprintln!("      NO PLACE for {:?}, with {:?}", g.ids, planner.hanging.get(&g.ids[0]).map(|h| h.iter().map(|i| (word(i, "id"), kind(i))).collect::<Vec<_>>())));
    }
    planner.groups.retain(|g| !g.places.is_empty());
    if planner.groups.is_empty() {
        return Ok(Planned::default());
    }
    planner.thin_out();
    planner.compare();
    // Which way round.
    let (choice, _) = planner.choose(None);
    // How far, around that choice.
    planner.refine(&choice, 0..planner.groups.len());
    let mut choice = Some(choice);
    // The best so far: findings about items, findings about the room round the views, what it costs, and the drawing.
    let mut best: Option<Best> = None;
    let mut rounds = 0;
    for (stage, room) in [0.2, 0.2, 0.7, 2.0].into_iter().enumerate() {
        planner.room = room;
        planner.spaced = stage > 0;
        let mut settled: Option<((usize, usize), f64, Drawing)> = None;
        let mut since = 0;
        for _ in 0..if stage == 0 { 3 } else { ROUNDS } {
            let t = std::time::Instant::now();
            let (now, cost) = planner.choose(choice.take());
            planner.spent[2] += t.elapsed().as_secs_f64();
            let t = std::time::Instant::now();
            let (score, drawing) = planner.ask(&now)?;
            planner.spent[3] += t.elapsed().as_secs_f64();
            rounds += 1;
            if std::env::var_os("PLAN_TRACE").is_some() {
                eprintln!("      room {room} cost {cost:.0} score {score:?} {:?}", planner.last);
            }
            if settled.as_ref().is_none_or(|b| (score, cost) < (b.0, b.1)) {
                settled = Some((score, cost, drawing));
                since = 0;
            }
            since += 1;
            if score == (0, 0) || since > knob("PATIENCE", 10) {
                choice = Some(now);
                break;
            }
            if std::env::var_os("PLAN_TRACE").is_some() && since == 10 {
                planner.explain(&now);
            }
            // More places near the ones that do not fit yet.
            let blamed = std::mem::take(&mut planner.blamed);
            planner.refine(&now, blamed.into_iter());
            choice = Some(now);
        }
        let Some((_, cost, drawing)) = settled else { break };
        // The views make room for what stands round them now.
        let mut copy = planner.doc.scratch();
        copy.put_back(drawing);
        copy.space_views(Some(sheet))?;
        let found = check(&mut copy, Some(sheet))?;
        let of_views = |f: &&Finding| ["CROWDED", "LAYOUT_UNEVEN", "VIEW_OVERLAP", "NAME_FAR"].contains(&f.code);
        let of_items = |s: Severity| found.iter().filter(|f| !of_views(f) && f.severity == s).count();
        let score = ((of_items(Severity::Error), of_items(Severity::Warning)), found.iter().filter(of_views).count());
        let all = |s: &((usize, usize), usize)| (s.0.0 + s.1, s.0.1);
        if best.as_ref().is_none_or(|b| all(&score) < all(&b.0)) {
            best = Some((score, cost, copy.drawing.clone()));
        }
        if score.1 == 0 && (stage > 0 || score.0 == (0, 0)) {
            break;
        }
        if !planner.respace(copy.drawing.sheet(Some(sheet))?)? {
            choice = None;
        }
    }
    if std::env::var_os("PLAN_TRACE").is_some() {
        eprintln!("      seconds: judging {:.1}, comparing {:.1}, choosing {:.1}, asking {:.1}", planner.spent[0], planner.spent[1], planner.spent[2], planner.spent[3]);
    }
    let out = Planned { items: planner.groups.iter().map(|g| g.ids.len()).sum(), places: planner.looked_at, rounds };
    if let Some((_, _, drawing)) = best {
        doc.put_back(drawing);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use dimension_document::Kit;
    use dimension_sheet::DataFolder;

    use super::*;

    /// Between two rounds the views move, and the loose notes with them: the next round starts from both.
    #[test]
    fn loose_notes_go_along_from_round_to_round() {
        let mut s = crate::Session::new(Kit::load(DataFolder::find().unwrap(), None).unwrap(), &[] as &[&Path]);
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../review/tests/data/pedestal_faults.dsd");
        s.call("open_drawing", map! {"path": file.to_str().unwrap()}).unwrap();
        s.call("add_note", map! {"text": "E", "x": 100.0, "y": 100.0}).unwrap();
        let mut spaced = s.doc.drawing.sheets[0].clone();
        let id = spaced.items.last().and_then(|i| word(i, "id")).unwrap().to_owned();
        spaced.views.iter_mut().for_each(|v| v.center[0] += 30.0);
        spaced.items.last_mut().unwrap().insert("x".into(), 130.0.into());
        let sheet = spaced.id.clone();
        let mut planner = Planner::new(&mut s.doc, &sheet).unwrap();
        planner.respace(&spaced).unwrap();
        let x = |items: &[Map]| items.iter().find(|i| word(i, "id") == Some(&id)).unwrap()["x"].as_f64();
        assert_eq!((x(&planner.base), x(&planner.drawn(&[]).unwrap().drawing.sheets[0].items)), (Some(130.0), Some(130.0)));
    }
}
