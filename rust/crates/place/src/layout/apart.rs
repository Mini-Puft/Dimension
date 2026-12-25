//! How far apart things have to stand to be told apart at a glance: lettering, dimension lines and leaders of different
//! items. Not touching is not enough; a person drawing by hand leaves the height of a letter between them.

use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::{Placed, Role};

use super::{AnnTag, Layout};
use crate::item::{group, kind, word};

/// Clear space between two things, in letter heights.
const TEXT_TO_TEXT: f64 = 1.5;
/// Between the name of a view or a note and other lettering: they would read as one line.
const NAME_TO_TEXT: f64 = 2.5;
const TEXT_TO_LINE: f64 = 0.8;
/// Lettering to the extension line of another item.
const TEXT_TO_EXT: f64 = 0.6;
const LINE_TO_LINE: f64 = 1.5;
const ARROW_TO_ARROW: f64 = 1.2;
const LINE_TO_ARROW: f64 = 0.8;
/// The same for what stands on a leader. It carries several lines of its own, a letter height or less apart: anything
/// else at that distance reads as one more of them.
const NOTE_TO_TEXT: f64 = 2.0;
const NOTE_TO_NOTE: f64 = 2.5;
const NOTE_TO_LINE: f64 = 1.3;
const LEADER_TO_LINE: f64 = 2.0;
const LEADER_TO_ARROW: f64 = 1.5;
const TIP_TO_ARROW: f64 = 2.0;
const NOTE_TO_PART: f64 = 1.0;
/// The value of a dimension, or a note whose leader ends in a dot on the part, to the outline: it may stand beside it, not
/// against it.
const VALUE_TO_PART: f64 = 0.5;
/// Between the arrow or the bend of a leader and an extension line: on it, the two read as one line.
const LEADER_END_TO_EXT: f64 = 0.5;
/// Between the values of one row of ordinates, and between the triangle of a datum and the lines of dimensions.
const VALUE_TO_VALUE: f64 = 0.8;
const TRIANGLE_TO_LINE: f64 = 0.8;

/// The sine of the least angle between a leader and the line it points at.
const ALONG: f64 = 0.24;

/// Which two things come too near each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pair {
    Texts,
    /// The text of the item and a line of the other.
    TextLine,
    /// A line of the item and the text of the other.
    LineText,
    Lines,
    Arrows,
    /// A line of the item and an arrow of the other.
    LineArrow,
    /// The arrow or the bend of a leader and an extension line of the other.
    EndExt,
    /// The triangle of a datum and a line of the other.
    Triangle,
    /// The text of the item and an outline of the part; `other` is the view.
    TextPart,
}

/// Something of another item that stands too near.
#[derive(Debug, Clone)]
pub struct Near {
    pub pair: Pair,
    pub other: String,
    pub gap: f64,
    pub least: f64,
    pub at: Pt,
}

pub(super) type Outline = [Pt; 4];

fn sides(poly: &Outline) -> impl Iterator<Item = (Pt, Pt)> + '_ {
    (0..4).map(|i| (poly[i], poly[(i + 1) % 4]))
}

fn seg_gap((a, b): (Pt, Pt), poly: &Outline) -> f64 {
    if g::seg_poly_hit(a, b, poly) { 0.0 } else { sides(poly).map(|(c, d)| g::seg_seg_dist(a, b, c, d)).fold(f64::INFINITY, f64::min) }
}

fn poly_gap(a: &Outline, b: &Outline) -> f64 {
    if g::poly_poly_hit(a, b) { 0.0 } else { sides(a).map(|s| seg_gap(s, b)).fold(f64::INFINITY, f64::min) }
}

/// How far two boxes are apart, at most what is between their contents.
fn box_gap(a: Box2, b: Box2) -> f64 {
    let along = |k: usize| (a[k] - b[k + 2]).max(b[k] - a[k + 2]).max(0.0);
    along(0).hypot(along(1))
}

/// Names and notes: lettering that belongs to no feature.
fn is_name(kind: &str) -> bool {
    ["view_label", "note"].contains(&kind)
}

/// What stands at the end of a leader, whatever it says.
fn is_note(kind: &str) -> bool {
    ["leader", "hole_callout", "thread", "leader_note", "gdt", "finish", "diameter", "radius", "chamfer", "envelope", "weld", "balloon", "datum_target", "datum"].contains(&kind)
}

/// The numbers beside the points of an outline table and the holes of a hole table stand close to their points.
fn is_tag(id: &str) -> bool {
    id.starts_with("ot_") || id.starts_with("ht_") || id.ends_with(".circle")
}

/// What a dimension, a callout or a symbol is made of; tables, hatching and the marks of a view are not meant.
fn counts(kind: &str) -> bool {
    !["table", "parts_list", "detail_edge", "centermark", "centerline", "axis_symbol", "bolt_circle", "symmetry", "level", "chain_line"].contains(&kind)
}

/// The strokes of a texture symbol belong to what it says: the box round them.
pub(super) fn outline_of(strokes: &[(Pt, Pt)]) -> Option<Outline> {
    let points: Vec<Pt> = strokes.iter().flat_map(|(a, b)| [*a, *b]).collect();
    let [x0, y0, x1, y1] = (!points.is_empty()).then(|| g::box_of(&points))?;
    Some([[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
}

fn is_line(role: Role) -> bool {
    matches!(role, Role::Dim | Role::Leader)
}

impl Layout {
    /// Does one of the two hang on the other, such as a datum on the frame it belongs to?
    fn belong(&self, a: &str, b: &str) -> bool {
        let hangs = |one: &str, on: &str| self.sheet.item(one).is_some_and(|i| ["on", "under"].into_iter().any(|key| i.get(key).and_then(|v| v.as_str()) == Some(on)));
        // A datum on a cylinder may hang from the callout of its diameter.
        let face = |id: &str| self.sheet.item(id).filter(|i| ["datum", "diameter"].contains(&kind(i))).and_then(|i| Some(word(group(i, "target")?, "ref", "").rsplit_once('.')?.0.to_owned()));
        let one_face = |datum: &str, size: &str| self.sheet.item(datum).is_some_and(|i| kind(i) == "datum") && self.sheet.item(size).is_some_and(|i| kind(i) == "diameter") && face(datum).is_some_and(|f| Some(f) == face(size));
        hangs(a, b) || hangs(b, a) || one_face(a, b) || one_face(b, a)
    }

    /// A texture symbol that stands by itself and the note that goes on from it.
    fn one_line(&self, symbol: &str, note: &str) -> bool {
        let loose = |id: &str, is: &str| self.sheet.item(id).is_some_and(|i| kind(i) == is && !i.contains_key("view"));
        loose(symbol, "finish") && loose(note, "note")
    }

    /// Dimension lines of one row stand end to end: what they have between them is theirs to share.
    fn in_one_row(&self, a: &str, b: &str) -> bool {
        let linear = |id: &str| self.sheet.item(id).is_some_and(|i| kind(i) == "linear" && item_id(i) == id);
        linear(a) && linear(b)
    }

    /// Does the triangle of this datum stand on something: a line of the part, a line or the lettering of another item, or
    /// an extension line of its own?
    pub fn stands_on_something(&self, datum: &Placed) -> bool {
        const TOUCH: f64 = 0.7;
        let Some(triangle) = datum.fills.first().filter(|f| f.len() == 3) else { return true };
        let foot = g::lerp(triangle[0], triangle[1], 0.5);
        let about = g::box_grow([foot[0], foot[1], foot[0], foot[1]], TOUCH);
        let touches = |a: Pt, b: Pt| g::point_seg_dist(foot, a, b) < TOUCH;
        self.part.near_box(about).into_iter().any(|s| touches(s.a, s.b))
            || self.ann.near_box(about).into_iter().any(|s| (*s.tag.item != *datum.id || s.tag.role == Role::Ext) && touches(s.a, s.b))
            || self.placed.iter().filter(|p| p.id != datum.id).flat_map(|p| &p.texts).any(|t| g::poly_dist(foot, &t.lettering()) < TOUCH)
    }

    /// Does a line of the part or of another item run through this circle?
    pub fn lines_through(&self, center: Pt, radius: f64, own: &str) -> bool {
        let about = g::box_grow([center[0], center[1], center[0], center[1]], radius);
        let near = |a: Pt, b: Pt| g::point_seg_dist(center, a, b) < radius;
        self.part.near_box(about).iter().any(|s| near(s.a, s.b)) || self.ann.near_box(about).iter().any(|s| *s.tag.item != *own && near(s.a, s.b))
    }

    /// Does an arrow that ends here stand at the end of a long line, where another one begins?
    pub fn at_a_corner(&self, tip: Pt) -> bool {
        const TOUCH: f64 = 0.35;
        const NEAR: f64 = 2.0;
        /// On shorter lines there is no other place.
        const LONG: f64 = 5.0;
        const BESIDE: f64 = 1.0;
        const ROOMY: f64 = 12.0;
        let about = g::box_grow([tip[0], tip[1], tip[0], tip[1]], TOUCH);
        let on: Vec<_> = self.part.near_box(about).into_iter().filter(|s| !s.tag.hidden && g::point_seg_dist(tip, s.a, s.b) < TOUCH).collect();
        let corner = |s: &&g::Seg<super::PartTag>| {
            let long = g::dist(s.a, s.b);
            long > LONG && [s.a, s.b].into_iter().any(|end| g::dist(end, tip) < NEAR.min(long / 4.0))
        };
        // Or where the wall of a hole meets it, so that the arrow could mean the hole.
        let wall = |s: &&g::Seg<super::PartTag>| {
            let long = g::dist(s.a, s.b);
            let about = g::box_grow([tip[0], tip[1], tip[0], tip[1]], BESIDE);
            let meets = |o: &&g::Seg<super::PartTag>| {
                let run = g::dist(o.a, o.b);
                run > 1.0 && [o.a, o.b].into_iter().any(|end| g::dist(end, tip) < BESIDE) && g::cross(g::mul(g::sub(o.b, o.a), 1.0 / run), g::mul(g::sub(s.b, s.a), 1.0 / long)).abs() > 0.5
            };
            long > ROOMY && self.part.near_box(about).iter().any(meets)
        };
        on.iter().any(|s| corner(s) || wall(s))
    }

    /// Does a leader that ends here run along the line it points at, so that the two read as one?
    pub fn runs_along_its_line(&self, tip: Pt, elbow: Pt) -> bool {
        const TOUCH: f64 = 0.35;
        let way = g::unit(g::sub(elbow, tip));
        let about = g::box_grow([tip[0], tip[1], tip[0], tip[1]], TOUCH);
        self.part.near_box(about).into_iter().any(|s| {
            let long = g::dist(s.a, s.b);
            !s.tag.hidden && long > 3.0 && g::point_seg_dist(tip, s.a, s.b) < TOUCH && g::cross(way, g::mul(g::sub(s.b, s.a), 1.0 / long)).abs() < ALONG
        })
    }

    /// Everything of other items that this one comes too near to, the worst first.
    pub fn too_near(&self, placed: &Placed) -> Vec<Near> {
        let mut texts: Vec<Outline> = placed.texts.iter().map(|t| t.polygon(0.0)).collect();
        if placed.kind == "finish" {
            texts.extend(outline_of(&placed.segments(Some(&[Role::Symbol])).map(|(a, b, _)| (a, b)).collect::<Vec<_>>()));
        }
        let lines: Vec<(Pt, Pt)> = placed.segments(None).filter(|(a, b, role)| is_line(*role) && g::dist(*a, *b) > 1e-6).map(|(a, b, _)| (a, b)).collect();
        let tips: Vec<Pt> = placed.arrows.iter().map(|(tip, _)| *tip).collect();
        let mut near = self.near_parts(&placed.id, &placed.kind, &texts, &lines, &tips);
        let h = self.style().text_h;
        if placed.kind == "ordinate" {
            let of = |a: usize, b: usize| (poly_gap(&texts[a], &texts[b]), g::lerp(texts[a][0], texts[b][0], 0.5));
            let pairs = (0..texts.len()).flat_map(|a| (a + 1..texts.len()).map(move |b| (a, b)));
            let least = h * VALUE_TO_VALUE;
            let tight = pairs.map(|(a, b)| of(a, b)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|(gap, _)| *gap < least - 0.05);
            near.extend(tight.map(|(gap, at)| Near { pair: Pair::Texts, other: placed.id.clone(), gap, least, at }));
        }
        for triangle in placed.fills.iter().filter(|f| placed.kind == "datum" && f.len() == 3) {
            let least = h * TRIANGLE_TO_LINE;
            let theirs = |s: &&g::Seg<AnnTag>| *s.tag.item != *placed.id && matches!(s.tag.role, Role::Dim | Role::Leader | Role::Ext) && !self.belong(&placed.id, &s.tag.item);
            for s in self.ann.near_box(g::box_grow(g::box_of(triangle), least)).into_iter().filter(theirs).filter(|s| !stands_on(triangle, s.a, s.b)) {
                let gap = if g::seg_poly_hit(s.a, s.b, triangle) { 0.0 } else { (0..3).map(|i| g::seg_seg_dist(s.a, s.b, triangle[i], triangle[(i + 1) % 3])).fold(f64::INFINITY, f64::min) };
                if gap < least - 0.05 && !near.iter().any(|n| n.pair == Pair::Triangle && *n.other == *s.tag.item) {
                    near.push(Near { pair: Pair::Triangle, other: s.tag.item.to_string(), gap, least, at: triangle[0] });
                }
            }
        }
        near
    }

    /// The same for something that is still being placed.
    pub(super) fn near_parts(&self, own: &str, kind: &str, texts: &[Outline], lines: &[(Pt, Pt)], tips: &[Pt]) -> Vec<Near> {
        if !counts(kind) {
            return vec![];
        }
        let h = self.style().text_h;
        let mut out: Vec<Near> = vec![];
        let mut say = |pair: Pair, other: &str, gap: f64, least: f64, at: Pt| {
            if gap >= least - 0.05 {
                return;
            }
            match out.iter_mut().find(|n| n.pair == pair && n.other == other) {
                Some(near) if near.gap <= gap => {}
                Some(near) => (near.gap, near.at) = (gap, at),
                None => out.push(Near { pair, other: other.into(), gap, least, at }),
            }
        };
        let texts: Vec<(&Outline, Box2)> = texts.iter().map(|p| (p, g::box_of(p))).collect();
        let carried = |p: &Placed| is_note(&p.kind) || p.info.contains_key("text_on_leader");
        let theirs_note = |id: &str| self.find(id).is_some_and(carried);
        let note = is_note(kind) || theirs_note(own);
        let widest = h * NOTE_TO_LINE.max(TEXT_TO_LINE);
        for zone in self.texts.iter().filter(|t| *t.item != *own) {
            let near = |b: &Box2, room: f64| box_gap(*b, zone.bounds) < room;
            if !texts.iter().any(|(_, b)| near(b, h * NAME_TO_TEXT)) && !lines.iter().any(|(a, b)| near(&g::box_of(&[*a, *b]), widest)) {
                continue;
            }
            if !counts(&zone.kind) || self.belong(own, &zone.item) {
                continue;
            }
            let one_line = self.one_line(own, &zone.item) || self.one_line(&zone.item, own);
            let least = h * match (note, is_note(&zone.kind) || theirs_note(&zone.item)) {
                _ if one_line || is_tag(own) || is_tag(&zone.item) => TEXT_TO_TEXT,
                _ if is_name(kind) || is_name(&zone.kind) => NAME_TO_TEXT,
                (true, true) => NOTE_TO_NOTE,
                (false, false) => TEXT_TO_TEXT,
                _ => NOTE_TO_TEXT,
            };
            let to_line = h * if is_note(&zone.kind) || theirs_note(&zone.item) { NOTE_TO_LINE } else { TEXT_TO_LINE };
            for (mine, bounds) in texts.iter().filter(|(_, b)| near(b, least)) {
                say(Pair::Texts, &zone.item, poly_gap(mine, &zone.bare), least, g::lerp(g::box_center(*bounds), g::box_center(zone.bounds), 0.5));
            }
            for &(a, b) in lines {
                if near(&g::box_of(&[a, b]), to_line) {
                    say(Pair::LineText, &zone.item, seg_gap((a, b), &zone.bare), to_line, g::box_center(zone.bounds));
                }
            }
        }
        for other in self.placed.iter().filter(|p| !tips.is_empty() && p.id != own && counts(&p.kind)) {
            for tip in tips {
                for (theirs, _) in &other.arrows {
                    let gap = g::dist(*tip, *theirs);
                    // (the arrows of a row of dimensions meet on the extension line they share)
                    let least = h * if note || carried(other) { TIP_TO_ARROW } else { ARROW_TO_ARROW };
                    if gap < least && !self.in_one_row(own, &other.id) && !self.belong(own, &other.id) {
                        say(Pair::Arrows, &other.id, gap, least, *tip);
                    }
                }
            }
        }
        // A leader that passes the end of a dimension line looks as if it ended there.
        let passed = self.placed.iter().filter(|p| !lines.is_empty() && kind != "linear" && kind != "angular" && p.id != own && counts(&p.kind));
        for other in passed {
            for (theirs, _) in &other.arrows {
                for &(a, b) in lines {
                    let gap = g::point_seg_dist(*theirs, a, b);
                    // (where the arrow of this one ends, arrows are compared)
                    let least = h * if note { LEADER_TO_ARROW } else { LINE_TO_ARROW };
                    if gap < least && !tips.iter().any(|tip| g::dist(*tip, *theirs) < h * TIP_TO_ARROW) && !self.belong(own, &other.id) {
                        say(Pair::LineArrow, &other.id, gap, least, *theirs);
                    }
                }
            }
        }
        // A line that passes the triangle of a datum.
        for other in self.placed.iter().filter(|p| p.kind == "datum" && p.id != own) {
            for triangle in other.fills.iter().filter(|f| f.len() == 3) {
                let about = g::box_of(triangle);
                for &(a, b) in lines {
                    if box_gap(g::box_of(&[a, b]), about) > h * TRIANGLE_TO_LINE || self.belong(own, &other.id) {
                        continue;
                    }
                    let gap = if g::seg_poly_hit(a, b, triangle) { 0.0 } else { (0..3).map(|i| g::seg_seg_dist(a, b, triangle[i], triangle[(i + 1) % 3])).fold(f64::INFINITY, f64::min) };
                    say(Pair::LineArrow, &other.id, gap, h * TRIANGLE_TO_LINE, triangle[0]);
                }
            }
        }
        let theirs = |tag: &AnnTag| *tag.item != *own && is_line(tag.role) && self.find(&tag.item).is_none_or(|p| counts(&p.kind)) && !self.belong(own, &tag.item);
        for (poly, bounds) in &texts {
            let to_line = h * if note { NOTE_TO_LINE } else { TEXT_TO_LINE };
            // (the short strokes that mark a line of symmetry stand beside the outline, where the first dimension goes)
            let mark = |tag: &AnnTag| *tag.item != *own && tag.role == Role::Symbol && self.find(&tag.item).is_some_and(|p| p.kind == "symmetry");
            for s in self.ann.near_box(g::box_grow(*bounds, to_line)) {
                // (first the distance, which most are ruled out by; whose line it is takes longer to look up)
                let gap = seg_gap((s.a, s.b), poly);
                if gap < to_line - 0.05 && (theirs(&s.tag) || mark(&s.tag)) {
                    say(Pair::TextLine, &s.tag.item, gap, to_line, g::box_center(*bounds));
                }
                if s.tag.role == Role::Ext && gap < h * TEXT_TO_EXT - 0.05 && *s.tag.item != *own && !self.in_one_row(own, &s.tag.item) && !self.belong(own, &s.tag.item) {
                    say(Pair::TextLine, &s.tag.item, gap, h * TEXT_TO_EXT, g::box_center(*bounds));
                }
            }
        }
        // A leader may cross an extension line; it does not end or bend on one.
        if note && !tips.is_empty() {
            let least = h * LEADER_END_TO_EXT;
            let bends = lines.windows(2).filter(|w| g::dist(w[0].1, w[1].0) < 1e-6).map(|w| w[0].1);
            // (the arrow to a chamfer, a round or a hole has no other place than beside the lines that start there)
            let slides = ["gdt", "finish", "leader_note", "weld"].contains(&kind);
            for at in tips.iter().copied().filter(|_| slides).chain(bends) {
                for s in self.ann.near_box(g::box_grow([at[0], at[1], at[0], at[1]], least)) {
                    if s.tag.role == Role::Ext && *s.tag.item != *own && !self.belong(own, &s.tag.item) {
                        say(Pair::EndExt, &s.tag.item, g::point_seg_dist(at, s.a, s.b), least, at);
                    }
                }
            }
        }
        // What an arrow leads to stands clear of the outline. (A dot on a surface may have its text beside it.)
        let kept_near = || self.sheet.item(own).is_some_and(|i| i.get("near").is_some_and(dimension_sheet::value::truthy));
        let least = match kind {
            _ if note && (!tips.is_empty() || kind == "datum") => Some(NOTE_TO_PART),
            "leader_note" => Some(VALUE_TO_PART),
            "linear" | "angular" if !kept_near() => Some(VALUE_TO_PART),
            _ => None,
        };
        if let Some(least) = least.map(|part| h * part) {
            for (poly, bounds) in &texts {
                for s in self.part.near_box(g::box_grow(*bounds, least)).into_iter().filter(|s| !s.tag.hidden) {
                    say(Pair::TextPart, &s.tag.view, seg_gap((s.a, s.b), poly), least, g::box_center(*bounds));
                }
            }
        }
        // Lines side by side: those that cross at a clear angle are told apart anyway.
        let widest = h * LEADER_TO_LINE;
        for &(a, b) in lines {
            let (u, long) = (g::unit(g::sub(b, a)), g::dist(a, b));
            let along = |p: Pt| g::dot(g::sub(p, a), u);
            for s in self.ann.near_box(g::box_grow(g::box_of(&[a, b]), widest)) {
                let shared = along(s.a).max(along(s.b)).min(long) - along(s.a).min(along(s.b)).max(0.0);
                let beside = shared > 1.0 && g::cross(u, g::unit(g::sub(s.b, s.a))).abs() < 0.2;
                let ends = [g::point_seg_dist(a, s.a, s.b), g::point_seg_dist(b, s.a, s.b), g::point_seg_dist(s.a, a, b), g::point_seg_dist(s.b, a, b)].into_iter().fold(f64::INFINITY, f64::min);
                let meets = ends < h * LINE_TO_ARROW - 0.05;
                if !(beside || meets) || !theirs(&s.tag) || self.in_one_row(own, &s.tag.item) {
                    continue;
                }
                // A line that ends just at another one looks joined to it. (An arc is made of short pieces that end everywhere.)
                if meets && kind != "angular" && self.find(&s.tag.item).is_none_or(|p| p.kind != "angular") {
                    say(Pair::Lines, &s.tag.item, ends, h * LINE_TO_ARROW, g::lerp(s.a, s.b, 0.5));
                }
                if beside {
                    let room = h * if note || theirs_note(&s.tag.item) { LEADER_TO_LINE } else { LINE_TO_LINE };
                    say(Pair::Lines, &s.tag.item, g::seg_seg_dist(a, b, s.a, s.b), room, g::lerp(a, b, 0.5));
                }
            }
        }
        out.sort_by(|a, b| (a.gap - a.least).total_cmp(&(b.gap - b.least)));
        out
    }

    /// What is missing to clear space round something that is being placed: a count, more for what is nearer.
    pub(super) fn cramped(&self, near: &[Near]) -> f64 {
        near.iter().map(|n| 0.5 + 0.5 * (n.least - n.gap) / n.least).sum()
    }
}

/// Does the triangle of a datum stand with its base on this line?
pub fn stands_on(triangle: &[Pt], a: Pt, b: Pt) -> bool {
    let [one, two, ..] = *triangle else { return false };
    let (base, run) = (g::sub(two, one), g::sub(b, a));
    let long = g::length(base) * g::length(run);
    long > 1e-9 && g::cross(base, run).abs() / long < 0.02 && g::point_seg_dist(g::lerp(one, two, 0.5), a, b) < 0.15
}
