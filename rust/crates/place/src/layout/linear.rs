//! Linear and ordinate dimensions: which side of the view each goes to, and how they stack there.

use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_geom::num::{self, order, round_nd, sum};
use dimension_geom::project::EntKind;
use dimension_geom::vec::Vec3;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::style::TextMode;
use dimension_sheet::textblock::{Align, TextBlock};
use dimension_sheet::value::float;
use dimension_sheet::{Map, Result};
use indexmap::IndexMap;
use serde_json::json;

use super::anchor::anchor_name;
use super::value_text::Measured;
use super::{Attempt, Layout, PlaceError, resolved, unresolved};
use crate::item::{given, group, kind, list, on, said};
use crate::view::ViewRT;

/// Where a dimension line stands: beside its view, or to one side of a dimension at an angle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Side {
    Bottom,
    Top,
    Left,
    Right,
    /// The side the normal of the dimension's direction points to.
    Plus,
    Minus,
}

impl Side {
    pub const ROUND: [Side; 4] = [Side::Bottom, Side::Top, Side::Left, Side::Right];

    pub fn word(self) -> &'static str {
        match self {
            Side::Bottom => "bottom",
            Side::Top => "top",
            Side::Left => "left",
            Side::Right => "right",
            Side::Plus => "plus",
            Side::Minus => "minus",
        }
    }

    fn from_word(word: &str) -> Option<Side> {
        Self::ROUND.into_iter().chain([Side::Plus, Side::Minus]).find(|s| s.word() == word)
    }

    pub fn opposite(self) -> Side {
        match self {
            Side::Bottom => Side::Top,
            Side::Top => Side::Bottom,
            Side::Left => Side::Right,
            Side::Right => Side::Left,
            Side::Plus => Side::Minus,
            Side::Minus => Side::Plus,
        }
    }

    /// Below or above the view, rather than beside it.
    pub fn level(self) -> bool {
        matches!(self, Side::Bottom | Side::Top)
    }

    /// Away from the view, along x or y.
    pub fn sign(self) -> f64 {
        if matches!(self, Side::Bottom | Side::Left | Side::Minus) { -1.0 } else { 1.0 }
    }

    /// The edge of a box on this side.
    pub fn edge(self, b: Box2) -> f64 {
        match self {
            Side::Bottom => b[1],
            Side::Top => b[3],
            Side::Left => b[0],
            _ => b[2],
        }
    }
}

/// Which way a dimension measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Dir {
    Level,
    Upright,
    /// At an angle, or level or upright in a view that is itself turned on the sheet.
    Slanting,
}

/// A dimension on its way to its place.
#[derive(Debug, Clone)]
pub(super) struct Prep {
    pub item: Map,
    pub view: String,
    pub dir: Dir,
    /// The direction it measures along, on the sheet.
    pub d: Pt,
    /// None until one is chosen.
    side: Option<Side>,
    /// Distance from the outline that the person chose.
    offset: Option<f64>,
    pub group: Option<String>,
    /// The program chose the side.
    pub auto: bool,
    flipped: bool,
    anchors: Vec<Map>,
    /// Where the anchors are, before the side is known.
    pub rough: Vec<Pt>,
    /// Where they are once it is.
    pub pts: Vec<Pt>,
    /// Its extent along `d`.
    lo: f64,
    hi: f64,
    pub value: Option<f64>,
    pub block: Option<TextBlock>,
    /// Where neighbours' extension lines run past, along `d`.
    pub marks: Vec<f64>,
    /// Where neighbours' own dimension lines run.
    pub spans: Vec<(f64, f64)>,
}

impl Prep {
    fn is_ordinate(&self) -> bool {
        kind(&self.item) == "ordinate"
    }

    /// The chain it is a member of: those share one line.
    pub fn chain(&self) -> Option<&str> {
        self.group.as_deref().filter(|_| on(&self.item, "chain"))
    }

    /// The side beside the view, for one that goes there.
    fn beside(&self) -> Option<Side> {
        self.side.filter(|s| Side::ROUND.contains(s))
    }

    fn length(&self) -> f64 {
        self.hi - self.lo
    }

    /// Its ends, where they are none of this other dimension's.
    fn marks_for(&self, other: &Prep) -> impl Iterator<Item = f64> {
        let (lo, hi) = (other.lo, other.hi);
        [self.lo, self.hi].into_iter().filter(move |t| (t - lo).abs() > 0.05 && (t - hi).abs() > 0.05)
    }
}

/// A dimension the program stacked beside a view, and where.
#[derive(Debug, Clone)]
pub(super) struct Stacked {
    pub prep: Prep,
    pub side: Side,
    /// Where its line runs: y below and above a view, x beside it.
    pub coord: f64,
    pub level: usize,
}

const EPS: f64 = 0.05;

impl Layout {
    pub(super) fn place_linear_all<'i>(&mut self, items: impl Iterator<Item = &'i Map>) -> Result<()> {
        let mut per_view: IndexMap<String, Vec<&Map>> = IndexMap::new();
        for item in items {
            per_view.entry(said(item, "view").unwrap_or_default()).or_default().push(item);
        }
        for (view, items) in per_view {
            let mut preps = Vec::new();
            for item in items {
                if !self.views.contains_key(&view) || on(item, "lost") {
                    self.safely(item, |l, i| l.view_of(i).map(|_| None))?;
                    continue;
                }
                match self.prep_linear(&self.views[&view], item) {
                    Ok(prep) => preps.push(prep),
                    Err(PlaceError::Unresolved(why)) => self.not_drawn(item, &why),
                    Err(PlaceError::Other(e)) => return Err(e),
                }
            }
            if !preps.is_empty() {
                self.choose_sides(&self.views[&view], &mut preps)?;
                self.place_view_linears(&view, &mut preps)?;
            }
        }
        Ok(())
    }

    /// Places the dimensions of one view, their sides chosen.
    fn place_view_linears(&mut self, view: &str, preps: &mut [Prep]) -> Result<()> {
        let stacked_on = |preps: &[Prep], side: Side| (0..preps.len()).filter(|&n| preps[n].side == Some(side) && preps[n].offset.is_none()).collect::<Vec<_>>();
        // Dry runs first: a stack that runs out of room moves its group to the opposite side.
        for _ in 0..3 {
            let mut moved = false;
            for side in Side::ROUND {
                let members = stacked_on(preps, side);
                let failed = self.stack_side(view, side, preps, &members, false)?;
                let movable: Vec<usize> = failed.into_iter().filter(|&n| preps[n].auto && !preps[n].flipped).collect();
                for n in members {
                    let follows = movable.iter().any(|&m| m == n || (preps[m].group.is_some() && preps[m].group == preps[n].group));
                    if follows && preps[n].auto {
                        preps[n].side = Some(side.opposite());
                        preps[n].flipped = true;
                        moved = true;
                    }
                }
            }
            if !moved {
                break;
            }
        }
        for side in Side::ROUND {
            let members = stacked_on(preps, side);
            self.stack_side(view, side, preps, &members, true)?;
        }
        self.place_at_offsets(view, preps)?;
        for prep in preps.iter_mut().filter(|p| p.beside().is_none()) {
            self.place_free_linear(prep)?;
        }
        Ok(())
    }

    /// Dimensions put at a distance of the person's choosing beside a view (move_item(offset=...)).
    ///
    /// Those that share one line (a chain moved out as a whole) are built in turn like a level the program stacks itself:
    /// each keeps its text off its neighbours' dimension lines, extension lines and texts.
    fn place_at_offsets(&mut self, view: &str, preps: &mut [Prep]) -> Result<()> {
        let mut ready: Vec<(usize, Side, f64)> = Vec::new();
        for (n, prep) in preps.iter_mut().enumerate() {
            let (Some(side), Some(offset)) = (prep.beside(), prep.offset) else { continue };
            if self.resolve_or_tell(prep, true)? {
                ready.push((n, side, offset));
            }
        }
        let mut built: Vec<(usize, Placed)> = Vec::new();
        for &(n, side, offset) in &ready {
            let beside = || ready.iter().filter(|&&(m, s, _)| m != n && s == side);
            let shares = |o: f64| (o - offset).abs() < 0.05;
            let own = preps[n].length();
            let same_line: Vec<usize> = beside().filter(|q| shares(q.2)).map(|q| q.0).collect();
            let spans = same_line.iter().map(|&m| (preps[m].lo, preps[m].hi)).collect();
            let past = beside().filter(|&&(m, _, o)| shares(o) || (o > offset && preps[m].length() > own + 0.05));
            let marks = past.flat_map(|&(m, ..)| preps[m].marks_for(&preps[n])).collect();
            preps[n].spans = spans;
            preps[n].marks = marks;
            let avoid: Vec<&Placed> = built.iter().filter(|(m, _)| same_line.contains(m)).map(|(_, p)| p).collect();
            let coord = side.edge(self.views[view].bbox()) + side.sign() * offset;
            let mut placed = self.build_on_side(&preps[n], side, coord, &avoid)?;
            placed.info.insert("side".into(), json!(side.word()));
            placed.info.insert("offset".into(), json!(round_nd(offset, 2)));
            placed.info.insert("fixed".into(), json!(true));
            built.push((n, placed.clone()));
            self.register(placed);
        }
        Ok(())
    }

    fn prep_linear(&self, rt: &ViewRT, item: &Map) -> Attempt<Prep> {
        let ordinate = kind(item) == "ordinate";
        let anchor = |key: &str| group(item, key).cloned().ok_or(PlaceError::Unresolved("an anchor is missing".into()));
        let anchors = if ordinate { std::iter::once(anchor("origin")?).chain(list(item, "features").iter().filter_map(|f| f.as_object().cloned())).collect() } else { vec![anchor("a")?, anchor("b")?] };
        let rough = anchors.iter().map(|a| self.anchor(rt, a, None)).collect::<Attempt<Vec<Pt>>>()?;
        let mut side = said(item, "side").and_then(|w| Side::from_word(&w));
        let between = || g::sub(rough[1], rough[0]);
        let direction = item.get("dir");
        let (mut dir, mut d) = match direction.map_or(Some("h"), |d| d.as_str()) {
            Some("h") => (Dir::Level, [1.0, 0.0]),
            Some("v") => (Dir::Upright, [0.0, 1.0]),
            Some("aligned") => {
                if g::dist(rough[0], rough[1]) < 1e-9 {
                    return unresolved("its two points coincide");
                }
                (Dir::Slanting, g::unit(between()))
            }
            Some("perp") => {
                let Some(edge) = rt.entity(anchors[0].get("ref").and_then(|r| r.as_str()).unwrap_or("")).filter(|e| e.kind == EntKind::Line) else {
                    return unresolved("a perpendicular dimension starts from a straight edge");
                };
                let across = g::perp(g::unit(g::sub(rt.to_sheet(edge.p1), rt.to_sheet(edge.p0))));
                (Dir::Slanting, if g::dot(between(), across) < 0.0 { g::mul(across, -1.0) } else { across })
            }
            _ => {
                let angle = direction.map_or(Ok(0.0), float)?.to_radians();
                (Dir::Slanting, rt.sheet_dir([angle.cos(), angle.sin()]))
            }
        };
        if dir != Dir::Slanting && !ordinate && (2.0 * rt.rotation).to_radians().sin().abs() > 1e-9 {
            // A view turned on the sheet (an auxiliary view): horizontal and vertical are the view's own axes, so the
            // dimension reads the true size. It is placed like a dimension at an angle, on the side of its line asked for.
            dir = Dir::Slanting;
            d = rt.sheet_dir(d);
            side = side.map(|s| match s {
                Side::Top | Side::Left => Side::Plus,
                Side::Bottom | Side::Right => Side::Minus,
                other => other,
            });
        }
        Ok(Prep {
            item: item.clone(),
            view: rt.id.clone(),
            dir,
            d,
            side,
            offset: given(item, "offset").map(float).transpose()?,
            group: said(item, "group"),
            auto: false,
            flipped: false,
            anchors,
            rough,
            pts: Vec::new(),
            lo: 0.0,
            hi: 0.0,
            value: None,
            block: None,
            marks: Vec::new(),
            spans: Vec::new(),
        })
    }

    fn choose_sides(&self, rt: &ViewRT, preps: &mut [Prep]) -> Result<()> {
        // What each side would cost, for the dimensions that may go to either.
        let mut costs: IndexMap<usize, [(Side, f64); 2]> = IndexMap::new();
        for (n, prep) in preps.iter_mut().enumerate() {
            if prep.dir == Dir::Slanting {
                if !matches!(prep.side, Some(Side::Plus | Side::Minus)) {
                    let mid = g::lerp(prep.rough[0], prep.rough[prep.rough.len() - 1], 0.5);
                    let ahead = g::dot(g::sub(mid, g::box_center(rt.bbox())), g::perp(prep.d)) >= 0.0;
                    prep.side = Some(if ahead { Side::Plus } else { Side::Minus });
                }
                continue;
            }
            let options = if prep.dir == Dir::Level { [Side::Bottom, Side::Top] } else { [Side::Left, Side::Right] };
            if !prep.side.is_some_and(|s| options.contains(&s)) {
                let cost = |side| Ok::<_, PlaceError>((side, self.side_cost(rt, prep, side)?));
                costs.insert(n, [cost(options[0])?, cost(options[1])?]);
            }
        }
        // Dimensions of one baseline or chain group go on one side.
        let mut groups: IndexMap<(String, Side), Vec<usize>> = IndexMap::new();
        for (&n, options) in &costs {
            groups.entry((preps[n].group.clone().unwrap_or_else(|| format!("_{n}")), options[0].0)).or_default().push(n);
        }
        for members in groups.values() {
            let total = |k: usize| num::sum(members.iter().map(|m| costs[m][k].1));
            let k = usize::from(total(1) < total(0));
            for &m in members {
                preps[m].side = Some(costs[&m][k].0);
                preps[m].auto = true;
            }
        }
        // Two spans that overlap without one containing the other cannot stack on one side without a crossing: move a single
        // dimension to the opposite side if it is free.
        for members in groups.values() {
            let [n] = members[..] else { continue };
            let Some(here) = preps[n].side else { continue };
            let [first, second] = costs[&n];
            let (there, cost) = if first.0 == here { second } else { first };
            if clash(preps, n, here) && cost < 300.0 && !clash(preps, n, there) {
                preps[n].side = Some(there);
            }
        }
        Ok(())
    }

    /// How badly a dimension suits a side: how far its extension lines run over the part and what they cross there, and
    /// whether there is room outside the outline.
    fn side_cost(&self, rt: &ViewRT, prep: &Prep, side: Side) -> Attempt<f64> {
        let style = self.style();
        let axis = usize::from(side.level());
        let across = 1 - axis;
        let edge = side.edge(rt.bbox());
        let sign = side.sign();
        let mut cost = 0.0;
        for (anchor, rough) in prep.anchors.iter().zip(&prep.rough) {
            let mut far = [0.0; 2];
            far[axis] = edge + sign * 1e4;
            far[across] = rough[across];
            let p = self.anchor(rt, anchor, Some(far))?;
            let mut foot = p;
            foot[axis] = edge;
            let inner = (p[axis] - edge).abs();
            cost += inner;
            if inner > 0.5 {
                let own = |c: &g::Crossing<'_, super::PartTag>| *c.seg.tag.view == *rt.id && !c.seg.tag.hidden;
                cost += 5.0 * self.part.crossings(p, foot, 0.4).iter().filter(|c| own(c)).count() as f64;
            }
        }
        // Room outside the outline on this side.
        let (lo, hi) = extent(prep.rough.iter().map(|p| p[across]));
        let mut room = if sign < 0.0 { edge - self.border[axis] } else { self.border[axis + 2] - edge };
        let others = self.views.values().filter(|v| v.id != rt.id).map(ViewRT::bbox);
        for other in std::iter::once(self.title).chain(others) {
            if other[across + 2] < lo - 3.0 || other[across] > hi + 3.0 {
                continue;
            }
            let gap = if sign < 0.0 { edge - other[axis + 2] } else { other[axis] - edge };
            if gap >= -1e-6 {
                room = room.min(gap);
            }
        }
        let need = style.first_offset + style.stack_gap + style.text_h + 2.0;
        if room < need {
            cost += 400.0 + (need - room) * 10.0;
        } else if room < need + 2.0 * style.stack_gap {
            cost += 6.0;
        }
        if matches!(side, Side::Top | Side::Left) {
            cost += 0.01;
        }
        Ok(cost)
    }

    /// `resolve_for_side`, with what cannot be found named among the problems when `tell` is set.
    fn resolve_or_tell(&mut self, prep: &mut Prep, tell: bool) -> Result<bool> {
        match self.resolve_for_side(prep) {
            Ok(()) => Ok(true),
            Err(PlaceError::Unresolved(why)) => {
                if tell {
                    self.not_drawn(&prep.item, &why);
                }
                Ok(false)
            }
            Err(PlaceError::Other(e)) => Err(e),
        }
    }

    /// The end points as seen from the chosen side, the value, and its lettering.
    fn resolve_for_side(&self, prep: &mut Prep) -> Attempt<()> {
        const FAR: f64 = 1e4;
        let rt = &self.views[&prep.view];
        let b = rt.bbox();
        let d = prep.d;
        let hint = |rough: Pt| match prep.side {
            Some(Side::Bottom) => [rough[0], b[1] - FAR],
            Some(Side::Top) => [rough[0], b[3] + FAR],
            Some(Side::Left) => [b[0] - FAR, rough[1]],
            Some(Side::Right) => [b[2] + FAR, rough[1]],
            side => g::add(rough, g::mul(g::perp(d), side.map_or(-1.0, Side::sign) * FAR)),
        };
        prep.pts = prep.anchors.iter().zip(&prep.rough).map(|(a, &rough)| self.anchor(rt, a, Some(hint(rough)))).collect::<Attempt<_>>()?;
        (prep.lo, prep.hi) = extent(prep.pts.iter().map(|&p| g::dot(p, d)));
        if prep.is_ordinate() {
            return Ok(());
        }
        let (a, b) = (prep.pts[0], prep.pts[1]);
        let mut value = rt.true_distance(a, b, d);
        if rt.rec.kind == "isometric"
            && prep.dir == Dir::Slanting
            && let (Some(a3), Some(b3)) = (self.anchor3d(rt, &prep.anchors[0], a)?, self.anchor3d(rt, &prep.anchors[1], b)?)
        {
            // A pictorial view foreshortens everything: read the true distance from the model.
            value = distance3(a3, b3);
        }
        if value < 1e-7 {
            let name = |key: &str| anchor_name(group(&prep.item, key));
            return unresolved(format!(
                "{} and {} are at the same position in this direction, so the dimension would read 0; leave one of them out, pick other features or use the other direction",
                name("a"),
                name("b")
            ));
        }
        prep.value = Some(value);
        prep.block = Some(self.dim_block(&prep.item, Measured::Length(value), "")?.set(&self.pen, Align::Center));
        Ok(())
    }

    /// How much room the lettering takes across the dimension line.
    fn thickness(&self, prep: &Prep, side: Side) -> Result<f64> {
        let style = self.style();
        let Some(block) = &prep.block else {
            let widths = self.ordinate_texts(prep)?.into_iter().map(|t| self.pen.line(t, style.text_h).width);
            return Ok(widths.fold(f64::NEG_INFINITY, f64::max) + 2.0);
        };
        Ok(match (style.text_mode, side.level()) {
            (TextMode::Above, _) => block.height + style.text_gap,
            (_, true) => block.height,
            (_, false) => block.width,
        })
    }

    /// Stacks dimensions on one side of a view. Returns those that found no clear position. Without `commit` it only tries.
    fn stack_side(&mut self, view: &str, side: Side, preps: &mut [Prep], members: &[usize], commit: bool) -> Result<Vec<usize>> {
        let mut ready = Vec::new();
        for &n in members {
            if self.resolve_or_tell(&mut preps[n], commit)? {
                ready.push(n);
            }
        }
        // Extension lines of the longer dimensions on this side run out past the shorter ones: a shorter one must not put
        // its text where those lines will be drawn.
        for &n in &ready {
            let prep = &preps[n];
            let own = prep.length();
            // Of the same chain: on the same level, no line runs past.
            let chained = |q: &Prep| q.chain().is_some() && q.chain() == prep.chain();
            let others = || ready.iter().filter(|&&m| m != n).map(|&m| &preps[m]);
            let spans = others().filter(|q| chained(q)).map(|q| (q.lo, q.hi)).collect();
            let marks = others().filter(|q| chained(q) || q.length() > own + 0.05).flat_map(|q| q.marks_for(prep)).collect();
            preps[n].spans = spans;
            preps[n].marks = marks;
        }
        let preps = &*preps;
        let levels = self.levels(preps, &ready);
        let style = self.style().clone();
        let above = style.text_mode == TextMode::Above;
        let edge = side.edge(self.views[view].bbox());
        let inward_text = above && matches!(side, Side::Bottom | Side::Right);
        let mut failed = Vec::new();
        let (mut offset, mut previous) = (0.0, 0.0);
        for (index, level) in levels.iter().enumerate() {
            let mut thick = f64::NEG_INFINITY;
            for &n in level {
                thick = thick.max(self.thickness(&preps[n], side)?);
            }
            let ordinate = level.iter().any(|&n| preps[n].is_ordinate());
            if index > 0 {
                offset += style.stack_gap.max(if above { thick + 1.0 * style.text_h } else { (previous + thick) / 2.0 + (2.0 * style.text_gap + 0.5).max(1.5 * style.text_h) });
            } else {
                offset = match (ordinate, above) {
                    (true, _) => style.first_offset,
                    (_, true) if inward_text => style.first_offset.max(thick + 3.0),
                    (_, true) => style.first_offset,
                    (_, false) => style.first_offset.max(thick / 2.0 + 5.0),
                };
            }
            // Slide outward until the level is clear of other views and annotations.
            let mut tries = 0;
            // A value that fits between its arrows stands there: a little further out if something is in the way just here.
            let inside = |t: &Placed| {
                let ([(a, _), (b, _)], [text]) = (&t.arrows[..], &t.texts[..]) else { return true };
                let (long, across) = (g::dist(*a, *b), if side.level() { text.block.width } else { text.block.height });
                long < across + 4.0 * style.arrow_len || g::dist(text.center(), g::lerp(*a, *b, 0.5)) < long / 2.0
            };
            for k in 0..8 {
                let trial = self.build_level(preps, level, side, edge + side.sign() * (offset + 2.0 * f64::from(k)))?;
                if trial.iter().all(|t| self.conflicts(t) == 0 && inside(t)) {
                    offset += 2.0 * f64::from(k);
                    break;
                }
            }
            let trial = loop {
                let trial = self.build_level(preps, level, side, edge + side.sign() * offset)?;
                if tries == 8 || trial.iter().all(|t| self.conflicts(t) == 0) {
                    break trial;
                }
                offset += 2.0;
                tries += 1;
                if tries == 8 {
                    offset -= 16.0;
                    failed.extend(level);
                }
            };
            if commit {
                for (mut placed, &n) in trial.into_iter().zip(level) {
                    placed.info.insert("side".into(), json!(side.word()));
                    placed.info.insert("offset".into(), json!(round_nd(offset, 2)));
                    placed.info.insert("level".into(), json!(index));
                    let stacked = Stacked { prep: preps[n].clone(), side, coord: edge + side.sign() * offset, level: index };
                    self.stacked.insert(placed.id.clone(), stacked);
                    self.register(placed);
                }
            }
            previous = thick;
            if ordinate {
                offset += thick;
            }
        }
        Ok(failed)
    }

    /// The dimensions sorted into levels, innermost first, so that no line crosses another's extension lines.
    fn levels(&self, preps: &[Prep], ready: &[usize]) -> Vec<Vec<usize>> {
        // A chain shares one level; everything else is its own unit.
        let mut units: IndexMap<(Option<&str>, usize), Vec<usize>> = IndexMap::new();
        for (k, &n) in ready.iter().enumerate() {
            let chain = preps[n].chain();
            units.entry((chain, if chain.is_some() { 0 } else { k })).or_default().push(n);
        }
        let size = |unit: &Vec<usize>| {
            let (lo, hi) = (extent(unit.iter().map(|&n| preps[n].lo)).0, extent(unit.iter().map(|&n| preps[n].hi)).1);
            (hi - lo, lo)
        };
        let mut units: Vec<Vec<usize>> = units.into_values().collect();
        units.sort_by(|a, b| order(&size(a), &size(b)));
        let mut levels: Vec<Vec<usize>> = Vec::new();
        for unit in units {
            // Spans that overlap cannot be nested; they take a new outer level.
            let index = (0..levels.len()).find(|&k| !blocked(preps, &levels, &unit, k)).unwrap_or(levels.len());
            if index == levels.len() {
                levels.push(Vec::new());
            }
            levels[index].extend(unit);
        }
        levels
    }

    /// Builds the members of one level in turn, each keeping its text clear of those already built.
    fn build_level(&self, preps: &[Prep], level: &[usize], side: Side, coord: f64) -> Result<Vec<Placed>> {
        let mut trial: Vec<Placed> = Vec::new();
        for &n in level {
            let avoid: Vec<&Placed> = trial.iter().collect();
            let placed = self.build_on_side(&preps[n], side, coord, &avoid)?;
            trial.push(placed);
        }
        Ok(trial)
    }

    pub(super) fn build_on_side(&self, prep: &Prep, side: Side, coord: f64, avoid: &[&Placed]) -> Result<Placed> {
        let through = if side.level() { [0.0, coord] } else { [coord, 0.0] };
        if prep.is_ordinate() { self.build_ordinate(prep, through) } else { self.build_linear(prep, through, avoid) }
    }

    /// A dimension at an angle: on one side of the view, or near its feature.
    fn place_free_linear(&mut self, prep: &mut Prep) -> Result<()> {
        if !self.resolve_or_tell(prep, true)? {
            return Ok(());
        }
        let side = prep.side.unwrap_or(Side::Minus);
        let rt = &self.views[&prep.view];
        let near = on(&prep.item, "near");
        let normal = g::perp(prep.d);
        let from = prep.pts[0];
        let farthest = |points: &[Pt], sign: f64| points.iter().map(|&p| g::dot(g::sub(p, from), normal) * sign).fold(f64::NEG_INFINITY, f64::max);
        let sign = side.sign();
        // Measured from the feature itself for a width inside the part outline; otherwise outside the view as it lies on
        // the sheet: a turned view is boxed along its own axes, not upright.
        let base = if near { farthest(&prep.pts, sign) } else { farthest(&rt.corners(), sign) };
        let start = prep.offset.unwrap_or(if near { 4.0 } else { self.style().first_offset });
        let step = |k: usize| start + 2.0 * k as f64;
        let tries: Vec<(f64, f64, f64)> = if prep.offset.is_some() {
            vec![(sign, base, start)]
        } else if near && given(&prep.item, "side").is_none() {
            let other = farthest(&prep.pts, -sign);
            (0..12).flat_map(|k| [(sign, base, step(k)), (-sign, other, step(k))]).collect()
        } else {
            (0..20).map(|k| (sign, base, step(k))).collect()
        };
        // A little further out the value may stand in its line and not beyond an arrow.
        const FURTHER: f64 = 14.0;
        let mut best: Option<((usize, bool), f64, Placed)> = None;
        for (sign, base, offset) in tries {
            let placed = self.build_linear(prep, g::add(from, g::mul(normal, sign * (base + offset))), &[])?;
            let beyond = placed.info.get("text_inside").is_some_and(|inside| inside == false);
            let n = (self.conflicts(&placed), beyond);
            if best.as_ref().is_none_or(|(least, ..)| n < *least) {
                best = Some((n, offset, placed));
            }
            if n == (0, false) || best.as_ref().is_some_and(|b| b.0.0 == 0) && (near || offset - start >= FURTHER) {
                break;
            }
        }
        if let Some((_, offset, mut placed)) = best {
            placed.info.insert("side".into(), json!(side.word()));
            placed.info.insert("offset".into(), json!(round_nd(offset, 2)));
            if near {
                placed.info.insert("near".into(), json!(true));
            }
            self.register(placed);
        }
        Ok(())
    }

    /// A callout the program could only place far from its feature (a long leader), because the dimensions it stacked
    /// beside the view stand where the callout belongs: the stack on the nearest side is asked to move one level out, or, a
    /// single dimension, to the opposite side when nothing is stacked there. Both are placed again, and that is kept only
    /// when the leader is no longer long, the callout reads no worse and the dimensions moved are as clear as they were;
    /// otherwise everything goes back.
    pub(super) fn dimension_gives_way(&mut self, item: &Map) -> Result<()> {
        let id = dimension_sheet::drawing::item_id(item);
        let Some(mine) = self.find(id) else { return Ok(()) };
        let Some(rt) = self.view_named(mine.view.as_deref()) else { return Ok(()) };
        let (Some(score), Some(tip)) = (super::give_way::score(mine), super::give_way::tip(mine)) else { return Ok(()) };
        if !super::give_way::leader_is_long(mine, rt, self.style().text_h) {
            return Ok(());
        }
        let (view, b) = (rt.id.clone(), rt.bbox());
        // What has to find room: the lettering, not the leader.
        let corners: Vec<Pt> = mine.texts.iter().flat_map(|t| t.polygon(0.0)).collect();
        let lettering = if corners.is_empty() { [0.0; 4] } else { g::box_of(&corners) };
        let mut gaps = [(tip[1] - b[1], Side::Bottom), (b[3] - tip[1], Side::Top), (tip[0] - b[0], Side::Left), (b[2] - tip[0], Side::Right)];
        gaps.sort_by(|p, q| order(&p.0, &q.0));
        let placed: Vec<String> = self.placed.iter().map(|p| p.id.clone()).collect();
        for (_, side) in gaps.into_iter().take(2) {
            let stack_on = |side: Side| {
                let mut stack: Vec<(&String, &Stacked)> = self.stacked.iter().filter(|(id, s)| s.prep.view == view && s.side == side && placed.contains(id)).collect();
                stack.sort_by_key(|(_, s)| s.level);
                stack
            };
            let stack = stack_on(side);
            if stack.is_empty() {
                continue; // no dimension stands at a distance of the program's own choosing on that side
            }
            let extent = if side.level() { lettering[3] - lettering[1] } else { lettering[2] - lettering[0] };
            let step = self.style().stack_gap.max(extent + (2.0 * self.style().text_gap + 2.0).max(1.5 * self.style().text_h));
            let mut moves: Vec<Vec<(String, Side, f64)>> = vec![stack.iter().map(|(id, s)| (id.to_string(), side, s.coord + side.sign() * step)).collect()];
            if let [(id, only)] = stack[..]
                && only.prep.auto
                && only.prep.group.is_none()
                && stack_on(side.opposite()).is_empty()
            {
                // (a side the person chose is kept)
                let there = side.opposite();
                moves.push(vec![(id.clone(), there, there.edge(b) - side.sign() * self.style().first_offset)]);
            }
            for way in moves {
                if self.moves_out_of_the_way(item, id, score, &way)? {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// Tries one such move. True when it was kept.
    fn moves_out_of_the_way(&mut self, item: &Map, id: &str, score: f64, way: &[(String, Side, f64)]) -> Result<bool> {
        let before: usize = way.iter().filter_map(|(id, ..)| self.find(id)).map(|p| self.conflicts(p)).sum();
        let mine = self.unregister(id);
        let old: Vec<Placed> = way.iter().filter_map(|(id, ..)| self.unregister(id)).collect();
        for ((id, side, coord), was) in way.iter().zip(&old) {
            let prep = self.stacked[id].prep.clone();
            let mut made = self.build_on_side(&prep, *side, *coord, &[])?;
            let edge = side.edge(self.views[&prep.view].bbox());
            made.info.insert("side".into(), json!(side.word()));
            made.info.insert("offset".into(), json!(round_nd((coord - edge).abs(), 2)));
            made.info.insert("level".into(), was.info.get("level").cloned().unwrap_or(json!(0)));
            made.info.insert("gave_way_to".into(), json!(item["id"]));
            self.register(made);
        }
        let now: usize = way.iter().filter_map(|(id, ..)| self.find(id)).map(|p| self.conflicts(p)).sum();
        let again = if now <= before { resolved(self.place_attached(item))? } else { None };
        let better = again.filter(|p| self.view_named(p.view.as_deref()).is_none_or(|rt| !super::give_way::leader_is_long(p, rt, self.style().text_h)) && super::give_way::score(p).unwrap_or(999.0) <= score);
        if let Some(better) = better {
            self.register(better);
            for (id, side, coord) in way {
                let stacked = &mut self.stacked[id];
                (stacked.side, stacked.coord) = (*side, *coord);
            }
            return Ok(true);
        }
        for (id, ..) in way {
            self.unregister(id);
        }
        old.into_iter().chain(mine).for_each(|p| self.register(p));
        Ok(false)
    }
}

/// Would this unit, put on level `index`, cross another dimension or be crossed by one?
fn blocked(preps: &[Prep], levels: &[Vec<usize>], unit: &[usize], index: usize) -> bool {
    let within = |t: f64, of: &Prep| of.lo + EPS < t && t < of.hi - EPS;
    unit.iter().map(|&n| &preps[n]).any(|prep| {
        let ends_in = |a: &Prep, b: &Prep| within(a.lo, b) || within(a.hi, b);
        let members = |levels: &[Vec<usize>], hit: &dyn Fn(&Prep) -> bool| levels.iter().flatten().any(|&m| hit(&preps[m]));
        let meets = |other: &Prep| prep.is_ordinate() || other.is_ordinate() || (prep.lo < other.hi - EPS && other.lo < prep.hi - EPS);
        members(&levels[..index], &|lower| lower.is_ordinate() || ends_in(prep, lower)) || members(&levels[index..index + 1], &meets) || members(&levels[index + 1..], &|upper| ends_in(upper, prep))
    })
}

/// Does another dimension on that side overlap this one without either holding the other?
fn clash(preps: &[Prep], n: usize, side: Side) -> bool {
    let axis = if preps[n].dir == Dir::Level { 0 } else { 1 };
    let span = |p: &Prep| extent(p.rough.iter().map(|q| q[axis]));
    let (lo, hi) = span(&preps[n]);
    preps.iter().enumerate().any(|(m, other)| {
        if m == n || other.side != Some(side) || other.dir != preps[n].dir {
            return false;
        }
        let (olo, ohi) = span(other);
        let overlap = lo < ohi - EPS && olo < hi - EPS;
        let nested = (lo <= olo + EPS && hi >= ohi - EPS) || (olo <= lo + EPS && ohi >= hi - EPS);
        overlap && !nested
    })
}

/// The least and the greatest.
pub(super) fn extent(values: impl IntoIterator<Item = f64>) -> (f64, f64) {
    values.into_iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)))
}

/// Distance of two model points.
///
/// The square root is corrected by what the squares left over, as Python's `math.dist` does: rounding twice, by way of a
/// distance in the plane, can end one last digit away from it.
fn distance3(a: Vec3, b: Vec3) -> f64 {
    let parts = [0, 1, 2].map(|k| a[k] - b[k]);
    let plain = parts.iter().map(|v| v * v).sum::<f64>().sqrt();
    if plain == 0.0 || !plain.is_finite() {
        return plain;
    }
    // Exact products: each with what its rounding lost.
    let square = |v: f64, sign: f64| [sign * (v * v), sign * v.mul_add(v, -(v * v))];
    let left = sum(parts.iter().flat_map(|&v| square(v, 1.0)).chain(square(plain, -1.0)));
    plain + left / (2.0 * plain)
}

/// Is this line one that a text may not lie on when it belongs to a neighbour on the same level?
pub(super) fn is_dim_line(role: Role) -> bool {
    matches!(role, Role::Dim | Role::Leader)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where rounding twice would end one last digit away; the wanted values are Python's.
    #[test]
    fn distances_agree_with_python_to_the_last_digit() {
        for (a, b, want) in [
            ([-20.93586607979282, 2.2, 3.36209103414036], [-53.0, -3.402, 12.6], 33.835337298665884),
            ([39.5, -0.895, 39.088], [-20.9, 8.0, 4.4], 70.2177923962296),
            ([55.42987202058066, -71.81164124492761, 74.3], [84.46113750067579, 61.54755453783429, 33.6], 142.42183637069417),
        ] {
            assert_eq!(distance3(a, b), want);
        }
        assert_eq!(distance3([1.0, 2.0, 3.0], [1.0, 2.0, 3.0]), 0.0);
    }
}
