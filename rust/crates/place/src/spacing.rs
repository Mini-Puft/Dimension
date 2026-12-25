//! Even spacing: how much room there is round every view with all that belongs to it, and how far each view has to move
//! for that room to be the same on either side.
//!
//! Views in projection move together: a top view stays above its front view, a section level with the view it is cut
//! from. Each such group is put midway between its neighbours, again and again, until nothing moves any more. Then the
//! distances from border to view, view to view and view to title block in one row or column are equal.

use std::collections::HashMap;

use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_geom::vec::dot;
use dimension_sheet::drawing::Sheet;
use dimension_sheet::placed::Placed;
use dimension_sheet::value::truthy;
use indexmap::IndexMap;

use crate::layout::Layout;
use crate::view::ViewRT;

/// Things that pass each other closer than this count as neighbours.
const PASSING: f64 = 3.0;
/// Clear space that has to stay round everything that belongs to a view.
pub const CLEAR: f64 = 4.0;
/// The same towards the border of the sheet, where a view that nearly touches is seen at once.
pub const TO_BORDER: f64 = 8.0;
/// Boxes of what is drawn are about this high at most.
const PIECE: f64 = 6.0;
/// A letter set by hand this near to a view names one of its corners.
const BESIDE_CORNER: f64 = 10.0;
/// Views this little out of line are in line.
const IN_LINE: f64 = 0.05;
/// Shorter moves are not worth making.
const STILL: f64 = 0.02;

/// What moves as one: everything drawn for one view.
#[derive(Debug, Clone)]
pub struct Body {
    pub boxes: Vec<Box2>,
    /// Bodies with the same number move together sideways.
    pub column: usize,
    /// Bodies with the same number move together up and down.
    pub row: usize,
}

impl Body {
    /// The same body, or a section revolved in place in the view it belongs to.
    fn is_one_with(&self, other: &Body) -> bool {
        self.column == other.column && self.row == other.row
    }
}

/// For two bodies that stand on each other: the axis to part them along, and whether the first is the lower one.
type Tangles = HashMap<(usize, usize), (usize, bool)>;

/// Free room on the two sides of something along one axis: towards the smaller coordinates, then the larger.
pub type Room = [f64; 2];

/// Even places for some bodies between a border and things that stand still.
pub struct Even<'a> {
    pub border: Box2,
    pub fixed: &'a [Box2],
    pub bodies: &'a [Body],
}

fn moved(b: Box2, by: Pt) -> Box2 {
    [b[0] + by[0], b[1] + by[1], b[2] + by[0], b[3] + by[1]]
}

impl Even<'_> {
    fn group(&self, body: usize, axis: usize) -> usize {
        let body = &self.bodies[body];
        if axis == 0 { body.column } else { body.row }
    }

    /// Bodies that stand on each other: along which axis they get apart the soonest, and which of them is the lower one there.
    /// Box by box that cannot be told, for some boxes of the one lie on this side of the other and some on that.
    fn tangled(&self) -> Tangles {
        let whole: Vec<Box2> = self.bodies.iter().map(|b| b.boxes.iter().copied().reduce(g::box_union).unwrap_or_default()).collect();
        let mut found = Tangles::new();
        for (a, one) in self.bodies.iter().enumerate() {
            for (b, two) in self.bodies.iter().enumerate().skip(a + 1).filter(|(_, two)| !two.is_one_with(one)) {
                if nearest(&one.boxes, &two.boxes, [0.0, 0.0]) > 0.0 {
                    continue;
                }
                let middle = |k: usize| (whole[b][k] + whole[b][k + 2] - whole[a][k] - whole[a][k + 2]) / 2.0;
                let deep = |k: usize| (whole[a][k + 2] - whole[a][k] + whole[b][k + 2] - whole[b][k]) / 2.0 - middle(k).abs();
                let axis = match (one.column == two.column, one.row == two.row) {
                    (true, _) => 1,
                    (_, true) => 0,
                    _ => usize::from(deep(1) < deep(0)),
                };
                let first_is_lower = middle(axis) > 0.0;
                found.insert((a, b), (axis, first_is_lower));
                found.insert((b, a), (axis, !first_is_lower));
            }
        }
        found
    }

    /// The room beside a body along an axis, with the bodies moved by `by`. What moves along with it does not count.
    pub fn room(&self, body: usize, axis: usize, by: &[Pt]) -> Room {
        self.room_apart(body, axis, by, &Tangles::new())
    }

    fn room_apart(&self, body: usize, axis: usize, by: &[Pt], tangles: &Tangles) -> Room {
        let other = 1 - axis;
        let mut room = [f64::INFINITY; 2];
        for own in self.bodies[body].boxes.iter().map(|b| moved(*b, by[body])) {
            let mut meet = |b: Box2, above: Option<bool>| {
                if own[other] - PASSING >= b[other + 2] || b[other] - PASSING >= own[other + 2] {
                    return; // they pass each other
                }
                if !above.unwrap_or(b[axis] + b[axis + 2] >= own[axis] + own[axis + 2]) {
                    room[0] = room[0].min(own[axis] - b[axis + 2]);
                } else {
                    room[1] = room[1].min(b[axis] - own[axis + 2]);
                }
            };
            self.fixed.iter().for_each(|b| meet(*b, None));
            for (n, theirs) in self.bodies.iter().enumerate().filter(|(n, _)| self.group(*n, axis) != self.group(body, axis)) {
                let above = match tangles.get(&(body, n)) {
                    Some((way, _)) if *way != axis => continue,
                    found => found.map(|(_, lower)| *lower),
                };
                theirs.boxes.iter().for_each(|b| meet(moved(*b, by[n]), above));
            }
            room = [room[0].min(own[axis] - self.border[axis]), room[1].min(self.border[axis + 2] - own[axis + 2])];
        }
        room
    }

    /// The room beside all that moves along with a body.
    fn group_room(&self, group: usize, axis: usize, by: &[Pt], tangles: &Tangles) -> Room {
        let members = (0..self.bodies.len()).filter(|n| self.group(*n, axis) == group);
        members.map(|n| self.room_apart(n, axis, by, tangles)).fold([f64::INFINITY; 2], |a, b| [a[0].min(b[0]), a[1].min(b[1])])
    }

    fn groups(&self, axis: usize) -> Vec<usize> {
        let mut all: Vec<usize> = (0..self.bodies.len()).map(|n| self.group(n, axis)).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// What is missing anywhere to the clear space there has to be, and how uneven the rooms are all together.
    fn judge(&self, by: &[Pt]) -> (f64, f64) {
        let (mut missing, mut uneven) = (0.0, 0.0);
        let mut need = |clear: f64| missing += (CLEAR - clear).max(0.0);
        for (n, body) in self.bodies.iter().enumerate() {
            let own: Vec<Box2> = body.boxes.iter().map(|b| moved(*b, by[n])).collect();
            need(own.iter().map(|b| inside(*b, self.border)).fold(f64::INFINITY, f64::min) - (TO_BORDER - CLEAR));
            self.fixed.iter().for_each(|b| need(nearest(&own, &[*b], [0.0, 0.0])));
            for (k, other) in self.bodies.iter().enumerate().skip(n + 1).filter(|(_, o)| !o.is_one_with(body)) {
                need(nearest(&own, &other.boxes, by[k]));
            }
        }
        for axis in [0, 1] {
            for group in self.groups(axis) {
                let [lo, hi] = self.group_room(group, axis, by, &Tangles::new());
                if lo.is_finite() && hi.is_finite() {
                    uneven += (lo - hi).abs();
                }
            }
        }
        (missing, uneven)
    }

    /// Moves along some of the axes until every group stands midway between its neighbours.
    fn settle(&self, axes: &[usize]) -> Vec<Pt> {
        let mut by = vec![[0.0, 0.0]; self.bodies.len()];
        let tangles = self.tangled();
        for _ in 0..400 {
            let mut far = 0.0f64;
            for &axis in axes {
                for group in self.groups(axis) {
                    let [lo, hi] = self.group_room(group, axis, &by, &tangles);
                    if !(lo.is_finite() && hi.is_finite()) {
                        continue;
                    }
                    let members = || (0..self.bodies.len()).filter(|n| self.group(*n, axis) == group);
                    // Never out over the border, however little room the neighbours leave.
                    let boxes = || members().flat_map(|n| self.bodies[n].boxes.iter().map(move |b| (n, b)));
                    let down = boxes().map(|(n, b)| b[axis] + by[n][axis] - self.border[axis]).fold(f64::INFINITY, f64::min);
                    let up = boxes().map(|(n, b)| self.border[axis + 2] - b[axis + 2] - by[n][axis]).fold(f64::INFINITY, f64::min);
                    let mut step = if down + up > 0.0 { ((hi - lo) / 2.0).clamp(-down, up) } else { 0.0 };
                    // In a narrow place half the room is too little beside the border: there it takes a little more than half.
                    let spare = lo + hi - TO_BORDER - CLEAR;
                    if spare >= 0.0 && down <= lo + STILL && up > hi + STILL {
                        step = step.max(TO_BORDER - lo);
                    } else if spare >= 0.0 && up <= hi + STILL && down > lo + STILL {
                        step = step.min(hi - TO_BORDER);
                    }
                    far = far.max(step.abs());
                    members().collect::<Vec<_>>().into_iter().for_each(|n| by[n][axis] += step);
                }
            }
            if far < STILL {
                break;
            }
        }
        by
    }

    /// How far each body has to move for even room on all sides; no move at all when that would only make things worse.
    pub fn moves(&self) -> Vec<Pt> {
        let mut best = vec![[0.0, 0.0]; self.bodies.len()];
        let mut mark = self.judge(&best);
        for axes in [&[0, 1][..], &[1, 0], &[0], &[1]] {
            let by = self.settle(axes);
            let new = self.judge(&by);
            if new.0 < mark.0 - 0.1 || new.0 < mark.0 + 0.1 && new.1 < mark.1 - 0.1 {
                (best, mark) = (by, new);
            }
        }
        best
    }
}

/// The space between two boxes; none when they overlap.
fn between(a: Box2, b: Box2) -> f64 {
    let apart = |k: usize| (a[k] - b[k + 2]).max(b[k] - a[k + 2]).max(0.0);
    apart(0).hypot(apart(1))
}

/// How far a box stays inside a border; less than nothing when it does not.
fn inside(b: Box2, border: Box2) -> f64 {
    [b[0] - border[0], b[1] - border[1], border[2] - b[2], border[3] - b[3]].into_iter().fold(f64::INFINITY, f64::min)
}

/// The shortest way from one set of boxes to another that is moved by `by`.
fn nearest(own: &[Box2], other: &[Box2], by: Pt) -> f64 {
    other.iter().map(|b| moved(*b, by)).flat_map(|b| own.iter().map(move |o| between(*o, b))).fold(f64::INFINITY, f64::min)
}

/// Which views move together sideways, and which up and down: the smallest index of each group.
fn ties(layout: &Layout, sheet: &Sheet) -> [Vec<usize>; 2] {
    let ids: Vec<&String> = layout.views.keys().collect();
    let index = |id: &str| ids.iter().position(|i| *i == id);
    let mut groups = [(0..ids.len()).collect::<Vec<_>>(), (0..ids.len()).collect::<Vec<_>>()];
    let mut tie = |axis: usize, a: usize, b: usize| {
        let (from, to) = (groups[axis][a].max(groups[axis][b]), groups[axis][a].min(groups[axis][b]));
        groups[axis].iter_mut().filter(|g| **g == from).for_each(|g| *g = to);
    };
    let front = sheet.views.iter().find(|v| v.kind == "standard" && v.direction == "front" && v.repeats.is_none()).and_then(|v| index(&v.id));
    // A repeated view stays in line with the first one when it stands under it or beside it.
    for (n, rt) in layout.views.values().enumerate() {
        let Some(of) = rt.rec.repeated().and_then(|(of, _)| index(of)) else { continue };
        let first = &layout.views[of].rec;
        (0..2).filter(|k| (first.center[*k] - rt.rec.center[*k]).abs() < IN_LINE).for_each(|k| tie(k, n, of));
    }
    for (n, rt) in layout.views.values().enumerate().filter(|(_, rt)| rt.rec.repeats.is_none()) {
        if let ("standard", Some(front)) = (rt.rec.kind.as_str(), front) {
            match rt.rec.direction.as_str() {
                "top" | "bottom" => tie(0, n, front),
                "left" | "right" | "back" => tie(1, n, front),
                _ => {}
            }
        }
        let Some(parent) = rt.rec.parent.as_deref().and_then(index) else { continue };
        let revolved = rt.rec.cut.as_ref().and_then(|c| c.get("revolved")).is_some_and(truthy);
        if revolved {
            tie(0, n, parent);
            tie(1, n, parent);
        } else if ["section", "auxiliary"].contains(&rt.rec.kind.as_str()) && !rt.is_slice() {
            let from = &layout.views[parent].camera;
            let (across, up) = (dot(rt.camera.eye, from.right).abs(), dot(rt.camera.eye, from.up).abs());
            // Seen square from the side: level with its parent. From above: in line with it. At an angle: both.
            if up > 0.02 {
                tie(0, n, parent);
            }
            if across > 0.02 {
                tie(1, n, parent);
            }
        }
    }
    groups
}

/// The view something is drawn for. The letters a hole table or an outline table puts beside the features of a view
/// (`ht_V5_A1`, `ot_V3_E38`) are notes, but belong to that view all the same.
fn owner<'a>(layout: &'a Layout, placed: &'a Placed) -> Option<&'a str> {
    let named = || placed.id.strip_prefix("ht_").or(placed.id.strip_prefix("ot_"))?.split_once('_').map(|(view, _)| view);
    // (the table itself, `ot_V3_E38`, stands by itself)
    placed.view.as_deref().or_else(|| named().filter(|_| placed.kind == "note")).filter(|v| layout.views.contains_key(*v)).or_else(|| note_on(layout, placed))
}

/// The view whose outline a loose note stands on: a letter set beside a corner by hand goes with the part.
pub fn note_on<'a>(layout: &'a Layout, placed: &Placed) -> Option<&'a str> {
    let bounds = placed.bounds().filter(|_| placed.kind == "note" && placed.id != "notes" && placed.view.is_none() && !placed.id.starts_with("ht_") && !placed.id.starts_with("ot_"))?;
    // One that leads up to a texture symbol standing by itself goes with that, whatever view was put there.
    let line = |p: &Placed| p.kind == "finish" && p.view.is_none() && p.bounds().is_some_and(|b| b[1] < bounds[3] && bounds[1] < b[3]);
    if placed.text().trim().ends_with(':') && layout.placed.iter().any(line) {
        return None;
    }
    // A letter or a number stands beside the corner it names; a longer text has to touch the view to belong to it.
    let reach = if placed.text().trim().chars().count() <= 3 { BESIDE_CORNER } else { 2.0 };
    let far = |rt: &ViewRT| outline_boxes(rt).iter().map(|b| between(*b, bounds)).fold(f64::INFINITY, f64::min);
    let (view, far) = layout.views.iter().map(|(id, rt)| (id.as_str(), far(rt))).min_by(|a, b| a.1.total_cmp(&b.1))?;
    (far < reach).then_some(view)
}

/// The drawn lines of a view as boxes of level strips, so that an empty corner of an L-shaped part counts as empty.
fn outline_boxes(rt: &ViewRT) -> Vec<Box2> {
    let [x0, y0, x1, y1] = rt.extent();
    let count = ((y1 - y0) / PIECE).ceil().max(1.0);
    let high = (y1 - y0) / count;
    let mut strips: Vec<Option<Box2>> = vec![None; count as usize];
    let strip = |y: f64| (((y - y0) / high.max(1e-9)) as usize).min(count as usize - 1);
    let drawn = rt.lines();
    let over = rt.overlay_lines().iter().flat_map(|o| &o.lines);
    for w in drawn.visible.iter().chain(&drawn.hidden).chain(over).flat_map(|line| line.windows(2)) {
        let (low, top) = if w[0][1] <= w[1][1] { (w[0], w[1]) } else { (w[1], w[0]) };
        for (n, own) in strips.iter_mut().enumerate().take(strip(top[1]) + 1).skip(strip(low[1])) {
            let (from, to) = ((y0 + n as f64 * high).max(low[1]), (y0 + (n + 1) as f64 * high).min(top[1]));
            let rise = top[1] - low[1];
            let at = |y: f64| if rise < 1e-9 { low } else { g::lerp(low, top, ((y - low[1]) / rise).clamp(0.0, 1.0)) };
            let mut piece = g::box_of(&[at(from), at(to)]);
            if rise < 1e-9 {
                piece = g::box_of(w);
            }
            *own = Some(own.map_or(piece, |b| g::box_union(b, piece)));
        }
    }
    let found: Vec<Box2> = strips.into_iter().flatten().collect();
    if found.is_empty() { vec![[x0, y0, x1, y1]] } else { found }
}

/// Everything a view draws, in boxes: itself, and each line and text that belongs to it.
fn boxes_of(layout: &Layout, view: &str) -> Vec<Box2> {
    let rt = &layout.views[view];
    let mut boxes = outline_boxes(rt);
    for placed in layout.placed.iter().filter(|p| owner(layout, p) == Some(view)) {
        // The box of a slanted line is mostly empty: piece by piece it is not.
        for w in placed.lines.iter().flat_map(|(line, _)| line.windows(2)) {
            let [dx, dy] = g::sub(w[1], w[0]);
            let pieces = (dx.abs().min(dy.abs()) / PIECE).ceil().max(1.0);
            boxes.extend((0..pieces as usize).map(|n| g::box_of(&[g::lerp(w[0], w[1], n as f64 / pieces), g::lerp(w[0], w[1], (n + 1) as f64 / pieces)])));
        }
        boxes.extend(placed.texts.iter().map(|t| g::box_of(&t.polygon(0.0))));
    }
    // One inside another never comes nearest to anything.
    let all = boxes.clone();
    let mut n = 0;
    boxes.retain(|b| {
        n += 1;
        !all.iter().enumerate().any(|(k, o)| k != n - 1 && g::box_inside(*b, *o, 0.0) && (o != b || k < n - 1))
    });
    boxes
}

/// What stands still on the sheet, with its name: title block, revision table, notes and tables.
fn fixed_of(layout: &Layout, revisions: Option<Box2>) -> Vec<(String, Box2)> {
    let loose = layout.placed.iter().filter(|p| owner(layout, p).is_none());
    let mut fixed = vec![("the title block".to_owned(), layout.title)];
    fixed.extend(revisions.map(|b| ("the revision table".to_owned(), b)));
    fixed.extend(loose.filter_map(|p| Some((format!("{} {}", p.kind, p.id), p.bounds()?))));
    fixed
}

/// The room round a view with all that belongs to it, and how far it has to move for the room to be even.
#[derive(Debug, Clone, PartialEq)]
pub struct Standing {
    /// To the left and the right, in mm.
    pub sideways: Room,
    /// Below and above.
    pub upright: Room,
    pub shift: Pt,
    /// The shortest way to anything else on the sheet, and what that is.
    pub clear: f64,
    pub beside: String,
    /// What it should be at least.
    pub wanted: f64,
}

impl Standing {
    /// What is missing to the clear space there should be, in mm.
    pub fn missing(&self) -> f64 {
        (self.wanted - self.clear).max(0.0)
    }
}

/// Where a loose note, table or symbol, or some that belong together, have clear space round them: how far they have to
/// move there, the nearest first.
pub fn free_places(layout: &Layout, revisions: Option<Box2>, ids: &[&str], room: f64) -> Vec<Pt> {
    const STEP: f64 = 5.0;
    const APART: f64 = 15.0;
    const ENOUGH: usize = 16;
    let own_boxes: Vec<Box2> = ids.iter().filter_map(|id| layout.find(id)?.bounds()).collect();
    let Some(own) = own_boxes.iter().copied().reduce(g::box_union) else { return vec![] };
    let others: Vec<Box2> = layout.views.keys().flat_map(|view| boxes_of(layout, view)).chain(fixed_of(layout, revisions).into_iter().map(|(_, b)| b).filter(|b| !own_boxes.contains(b))).collect();
    let steps = |low: f64, high: f64| (0..).map(move |n| low + STEP * f64::from(n)).take_while(move |v| *v <= high);
    let border = layout.border;
    let across = steps(border[0] + TO_BORDER - own[0], border[2] - TO_BORDER - own[2]);
    let mut free: Vec<Pt> = across.flat_map(|x| steps(border[1] + TO_BORDER - own[1], border[3] - TO_BORDER - own[3]).map(move |y| [x, y])).filter(|by| nearest(&others, &[own], *by) >= room).collect();
    free.sort_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])));
    let mut out: Vec<Pt> = vec![];
    for by in free {
        if out.len() < ENOUGH && out.iter().all(|p| (p[0] - by[0]).hypot(p[1] - by[1]) >= APART) {
            out.push(by);
        }
    }
    out
}

/// How every view of a sheet stands.
pub fn standings(layout: &Layout, sheet: &Sheet, revisions: Option<Box2>) -> IndexMap<String, Standing> {
    let [columns, rows] = ties(layout, sheet);
    let body = |(n, id): (usize, &String)| Body { boxes: boxes_of(layout, id), column: columns[n], row: rows[n] };
    let bodies: Vec<Body> = layout.views.keys().enumerate().map(body).collect();
    let named = fixed_of(layout, revisions);
    let fixed: Vec<Box2> = named.iter().map(|(_, b)| *b).collect();
    let even = Even { border: layout.border, fixed: &fixed, bodies: &bodies };
    let still = vec![[0.0, 0.0]; bodies.len()];
    let moves = even.moves();
    let closest = |n: usize| {
        let own = &bodies[n];
        let mut least = (own.boxes.iter().map(|b| inside(*b, even.border)).fold(f64::INFINITY, f64::min), "the border".to_owned(), TO_BORDER);
        let views = layout.views.keys().zip(&bodies).filter(|(_, other)| !other.is_one_with(own)).map(|(id, other)| (format!("view {id}"), &other.boxes[..]));
        for (name, boxes) in named.iter().map(|(name, b)| (name.clone(), std::slice::from_ref(b))).chain(views) {
            let far = nearest(&own.boxes, boxes, [0.0, 0.0]);
            if far - CLEAR < least.0 - least.2 {
                least = (far, name, CLEAR);
            }
        }
        least
    };
    let of = |(n, id): (usize, &String)| {
        let (clear, beside, wanted) = closest(n);
        (id.clone(), Standing { sideways: even.room(n, 0, &still), upright: even.room(n, 1, &still), shift: moves[n], clear, beside, wanted })
    };
    layout.views.keys().enumerate().map(of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(b: Box2, column: usize, row: usize) -> Body {
        Body { boxes: vec![b], column, row }
    }

    #[test]
    fn two_views_side_by_side_get_three_equal_gaps() {
        let bodies = [body([12.0, 20.0, 52.0, 60.0], 0, 0), body([60.0, 22.0, 80.0, 58.0], 1, 0)];
        let even = Even { border: [0.0, 0.0, 120.0, 100.0], fixed: &[], bodies: &bodies };
        let by = even.moves();
        // 120 less 40 and 20 leaves 60: 20 at each gap. Both are as tall as the row lets them be: 30 below and above.
        for (got, want) in by.iter().zip([[8.0, 10.0], [20.0, 10.0]]) {
            assert!((got[0] - want[0]).abs() < 0.1 && (got[1] - want[1]).abs() < 0.1, "{by:?}");
        }
    }

    #[test]
    fn a_view_over_the_title_block_is_centred_above_it() {
        let bodies = [body([70.0, 32.0, 90.0, 62.0], 0, 0)];
        let even = Even { border: [0.0, 0.0, 100.0, 100.0], fixed: &[[60.0, 0.0, 100.0, 30.0]], bodies: &bodies };
        let by = even.moves();
        assert!((by[0][1] - 18.0).abs() < 0.1, "20 mm to the title block and to the border: {by:?}");
    }

    #[test]
    fn views_on_each_other_get_apart() {
        // An L whose foot reaches under the dimension of the other: some boxes lie above, some below.
        let low = Body { boxes: vec![[20.0, 20.0, 60.0, 40.0], [20.0, 20.0, 30.0, 62.0]], column: 0, row: 0 };
        let high = Body { boxes: vec![[20.0, 50.0, 60.0, 80.0], [35.0, 36.0, 45.0, 50.0]], column: 0, row: 1 };
        let bodies = [low, high];
        let by = Even { border: [0.0, 0.0, 100.0, 160.0], fixed: &[], bodies: &bodies }.moves();
        let clear = nearest(&bodies[0].boxes.iter().map(|b| moved(*b, by[0])).collect::<Vec<_>>(), &bodies[1].boxes, by[1]);
        assert!(clear > 10.0, "{clear} {by:?}");
    }

    #[test]
    fn what_stands_evenly_stays() {
        let bodies = [body([30.0, 30.0, 70.0, 70.0], 0, 0)];
        assert_eq!(Even { border: [0.0, 0.0, 100.0, 100.0], fixed: &[], bodies: &bodies }.moves(), [[0.0, 0.0]]);
    }
}
