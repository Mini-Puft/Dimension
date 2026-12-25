//! Second thoughts: callouts and angles that found no clean place are tried again in another order.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::{hypot, order};
use dimension_geom::project::EntKind;
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::Placed;
use dimension_sheet::{Map, Result, Value};

use super::leader::UNCLEAR;
use super::{Layout, goes_on_leader, placed_by_hand, resolved, stands_on_its_own, whole_feature};
use crate::item::{kind, on, word};
use crate::view::ViewRT;

/// How badly a leader is placed: 0 is clean, 60 and more has something wrong with it. None for what has no leader.
pub(super) fn score(placed: &Placed) -> Option<f64> {
    placed.info.get("score")?.as_f64()
}

/// Where its leader points.
pub(super) fn tip(placed: &Placed) -> Option<Pt> {
    let at = |n: usize| placed.info.get("tip")?.get(n).and_then(Value::as_f64);
    Some([at(0)?, at(1)?])
}

/// What the checker calls LEADER_LONG: the leader runs much further than the way out of the part asks.
pub(super) fn leader_is_long(placed: &Placed, rt: &ViewRT, h: f64) -> bool {
    let (Some(tip), Some([a, b, ..])) = (tip(placed), placed.lines.first().map(|(line, _)| &line[..])) else { return false };
    let bx = rt.bbox();
    let out = (tip[0] - bx[0]).min(bx[2] - tip[0]).min(tip[1] - bx[1]).min(bx[3] - tip[1]).max(0.0);
    g::dist(*a, *b) > longest_leader(out, h)
}

/// The longest a leader should be whose feature lies so deep in its view, with lettering of this height.
pub fn longest_leader(out: f64, h: f64) -> f64 {
    (out * 1.2 + 25.0).max(12.5 * h).max(40.0)
}

impl Layout {
    /// A callout the program could only place across other lettering or through the part, because a callout it placed
    /// earlier stands in the only clear way to this feature: the two are placed again with this one first, and that order
    /// is kept when both come out better.
    pub(super) fn make_room(&mut self, item: &Map) -> Result<()> {
        let id = item_id(item);
        let Some(mine) = self.find(id) else { return Ok(()) };
        let (Some(score_mine), Some(own_tip)) = (score(mine).filter(|&s| s >= 60.0), tip(mine)) else { return Ok(()) };
        let mut tips = vec![own_tip];
        if let Some(rt) = self.view_named(mine.view.as_deref())
            && let Some(edge) = whole_feature(item).and_then(|t| rt.entity(&word(t, "ref", ""))).filter(|e| e.kind == EntKind::Line)
        {
            // The arrow may touch its edge anywhere along it.
            tips.extend([0.0, 0.25, 0.5, 0.75, 1.0].map(|f| rt.to_sheet(g::lerp(edge.p0, edge.p1, f))));
        }
        let sheet = self.sheet.clone();
        let mut near: Vec<(f64, &Map, f64)> = Vec::new();
        for other in self.placed.iter().filter(|o| o.id != id && o.view == mine.view) {
            let Some(source) = sheet.items.iter().rfind(|i| item_id(i) == other.id) else { continue };
            // One placed by hand stays.
            let (Some(score), Some(_), false) = (score(other), tip(other), placed_by_hand(source)) else { continue };
            let Some(b) = other.bounds() else { continue };
            let off = |t: &Pt| hypot((b[0] - t[0]).max(0.0).max(t[0] - b[2]), (b[1] - t[1]).max(0.0).max(t[1] - b[3]));
            let gap = tips.iter().map(off).fold(f64::INFINITY, f64::min);
            if gap < 30.0 {
                near.push((gap, source, score));
            }
        }
        near.sort_by(|a, b| order(&a.0, &b.0));
        for (_, source, score_other) in near.into_iter().take(3) {
            let mine = self.unregister(id);
            let other = self.unregister(item_id(source));
            let first = resolved(self.place_attached(item))?;
            let mut second = None;
            let mut score_first = 999.0;
            if let Some(first) = first {
                score_first = score(&first).unwrap_or(999.0);
                self.register(first);
                second = resolved(self.place_attached(source))?;
            }
            if let Some(second) = second {
                let score_second = score(&second).unwrap_or(999.0);
                if score_first.max(score_second) < 60.0 && score_first + score_second < score_mine + score_other - 20.0 {
                    self.register(second);
                    return Ok(());
                }
            }
            self.unregister(id);
            other.into_iter().chain(mine).for_each(|p| self.register(p));
        }
        Ok(())
    }

    /// Everything on a leader was placed seeing only what stood there before it. Now that all is there, whatever stands
    /// too near something is placed again, and stays at the new place when that is a clearer one.
    pub(super) fn settle_notes(&mut self) -> Result<()> {
        const ROUNDS: usize = 2;
        let sheet = self.sheet.clone();
        let trouble = |layout: &Layout, p: &Placed| (layout.conflicts(p), layout.cramped(&layout.too_near(p)));
        self.thorough = true;
        for _ in 0..ROUNDS {
            let mut moved = false;
            for item in sheet.items.iter().filter(|i| (goes_on_leader(i) || stands_on_its_own(i)) && !placed_by_hand(i) && !on(i, "lost")) {
                let Some(before) = self.find(item_id(item)).map(|old| trouble(self, old)).filter(|t| t.0 > 0) else { continue };
                let old = self.unregister(item_id(item));
                let better = |new: &Placed| {
                    let now = trouble(self, new);
                    now.0 < before.0 || now.0 == before.0 && now.1 < before.1 - 0.05
                };
                let new = resolved(self.place_attached(item))?.filter(better);
                moved |= new.is_some();
                if let Some(kept) = new.or(old) {
                    self.register(kept);
                }
            }
            if !moved {
                break;
            }
        }
        self.thorough = false;
        let views: Vec<String> = self.views.keys().cloned().collect();
        for view in views {
            self.settle_view(&view)?;
        }
        // A leader that is long now may be short when the dimensions in its way stand further out.
        for item in sheet.items.iter().filter(|i| goes_on_leader(i) && !placed_by_hand(i) && !on(i, "lost")) {
            self.dimension_gives_way(item)?;
        }
        // A datum that hung on a callout goes where the callout is now.
        for item in sheet.items.iter().filter(|i| kind(i) == "datum" && !on(i, "lost")) {
            if self.find(item_id(item)).is_some_and(|datum| !self.stands_on_something(datum)) {
                let old = self.unregister(item_id(item));
                if let Some(placed) = resolved(self.place_attached(item))?.or(old) {
                    self.register(placed);
                }
            }
        }
        Ok(())
    }

    /// Round a crowded view one note cannot move without the others: all that the program placed itself are lifted off, the
    /// one that stood worst goes down first and the others round it. That is kept when the view is the clearer for it.
    fn settle_view(&mut self, view: &str) -> Result<()> {
        const TRIES: usize = 3;
        let sheet = self.sheet.clone();
        let mut order: Vec<&Map> = sheet.items.iter().filter(|i| word(i, "view", "") == view && goes_on_leader(i) && !placed_by_hand(i) && !on(i, "lost") && self.find(item_id(i)).is_some()).collect();
        let cost = |layout: &Layout, item: &Map| {
            layout.find(item_id(item)).map_or(1000.0, |p| {
                let long = p.lines.first().filter(|(line, _)| line.len() > 1).map_or(0.0, |(line, _)| g::dist(line[0], line[1]));
                60.0 * layout.conflicts(p) as f64 + score(p).unwrap_or(0.0).min(200.0) + 2.0 * (long - 40.0).max(0.0)
            })
        };
        let costs = |layout: &Layout, order: &[&Map]| -> Vec<f64> { order.iter().map(|i| cost(layout, i)).collect() };
        let mut now = costs(self, &order);
        let mut tried: Vec<String> = vec![];
        for _ in 0..TRIES {
            let worst = (0..order.len()).filter(|&n| now[n] > UNCLEAR && !tried.iter().any(|t| t == item_id(order[n]))).max_by(|&a, &b| now[a].total_cmp(&now[b]));
            let Some(worst) = worst else { return Ok(()) };
            tried.push(item_id(order[worst]).into());
            let old: Vec<Placed> = order.iter().filter_map(|i| self.unregister(item_id(i))).collect();
            let mut other = order.clone();
            let first = other.remove(worst);
            other.insert(0, first);
            for item in &other {
                if let Some(placed) = resolved(self.place_attached(item))? {
                    self.register(placed);
                }
            }
            let then = costs(self, &other);
            if then.iter().sum::<f64>() < now.iter().sum::<f64>() - 1.0 {
                (order, now) = (other, then);
            } else {
                for item in &order {
                    self.unregister(item_id(item));
                }
                old.into_iter().for_each(|p| self.register(p));
            }
        }
        Ok(())
    }

    /// Angles are placed before the callouts and symbols, which then keep clear of them where they can; a symbol that
    /// stands on its surface cannot. An angle whose arc or extension lines now run through such lettering is placed again,
    /// seeing everything, and the new place is kept when it is the better one.
    pub(super) fn settle_angles(&mut self) -> Result<()> {
        let sheet = self.sheet.clone();
        for item in sheet.items.iter().filter(|i| kind(i) == "angular" && !on(i, "radius") && !on(i, "lost")) {
            let Some(before) = self.find(item_id(item)).map(|old| self.angular_cost(old)).filter(|&cost| cost >= 20.0) else { continue };
            let old = self.unregister(item_id(item));
            let new = resolved(self.place_angular(item))?.filter(|new| self.angular_cost(new) < before);
            if let Some(kept) = new.or(old) {
                self.register(kept);
            }
        }
        Ok(())
    }
}
