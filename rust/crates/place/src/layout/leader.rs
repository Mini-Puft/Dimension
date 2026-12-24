//! Finds the way from a feature to clear space for a leader and its text.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::{modulo, round_nd};
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::textblock::{BlockAnchor, PlacedText, TextBlock};
use dimension_sheet::value::float;
use dimension_sheet::{Map, Result};
use serde_json::json;

use super::conflicts::{SegCheck, USUAL, on_part};
use super::surface::{cut_side, sweep_of};
use super::Layout;
use crate::item::given;
use crate::view::ViewRT;

const PREFERRED_ANGLES: [f64; 16] = [45.0, 135.0, 315.0, 225.0, 60.0, 120.0, 300.0, 240.0, 30.0, 150.0, 330.0, 210.0, 75.0, 105.0, 285.0, 255.0];
const LENGTHS: [f64; 17] = [6.0, 8.0, 10.0, 13.0, 16.0, 20.0, 25.0, 30.0, 36.0, 43.0, 50.0, 60.0, 72.0, 85.0, 100.0, 120.0, 145.0];

/// A circle or arc on the sheet that a leader may touch anywhere.
#[derive(Debug, Clone, Copy)]
pub(super) struct Round {
    pub center: Pt,
    pub r: f64,
    /// Where an arc starts and ends, in degrees on the sheet.
    pub a0: f64,
    pub a1: f64,
    pub full: bool,
    /// The text may stand inside, the arrow pointing outward to the arc.
    pub inside: bool,
    /// The surface faces inward, to a bore wide enough for the leader to come from inside.
    pub open_inside: bool,
}

/// What a leader points at.
#[derive(Debug, Clone, Copy)]
pub(super) enum Target {
    Round(Round),
    /// `dot`: the leader ends in a dot on a surface, not in an arrow on an edge.
    Point { p: Pt, dot: bool },
}

impl Target {
    pub fn edge(p: Pt) -> Target {
        Target::Point { p, dot: false }
    }
}

/// How a leader reaches its target: "out" from outside, "in" from inside a circle, "through" its centre from the far side.
/// Kept as the word the drawing file holds; any other word is taken as "in".
type Variant<'a> = &'a str;

/// One way to draw the leader.
#[derive(Debug, Clone, Copy)]
struct Way<'a> {
    tip: Pt,
    elbow: Pt,
    /// End of the shoulder.
    end: Pt,
    /// Where the text goes.
    origin: Pt,
    /// Direction of the arrow.
    aim: Pt,
    theta: f64,
    length: f64,
    variant: Variant<'a>,
}

struct Search<'a> {
    layout: &'a Layout,
    rt: &'a ViewRT,
    own: &'a str,
    target: Target,
    /// The side asked for where the leader stands upright: 1 right, -1 left.
    upright_side: Option<f64>,
    /// Offsets of the text from the end of a shoulder that runs right, and left.
    offsets: [Pt; 2],
    /// Only ways that stay off the part, but for the first few mm at an edge.
    outside: bool,
}

/// The score of a leader for which no usable way was found.
pub(super) const NO_WAY: f64 = 999.0;

/// How many mm of a leader that stays off the part may lie over it: a thin plate or gasket beside the edge.
const BESIDE_EDGE: f64 = 4.0;

/// Angle to the horizontal, 0 to 90.
fn inclination(theta: f64) -> f64 {
    let incl = modulo(theta, 180.0);
    incl.min(180.0 - incl)
}

impl<'a> Search<'a> {
    fn build(&self, theta: f64, length: f64, variant: Variant<'a>) -> Way<'a> {
        let u = [theta.to_radians().cos(), theta.to_radians().sin()];
        let back = g::mul(u, -1.0);
        let (tip, elbow, aim) = match self.target {
            Target::Round(Round { center, r, .. }) => {
                let tip = g::add(center, g::mul(u, r));
                match variant {
                    "out" => (tip, g::add(tip, g::mul(u, length)), back),
                    // A small radius: the leader comes from the far side of the centre, through it, to the arc.
                    "through" => (tip, g::add(tip, g::mul(u, -(r + length))), u),
                    _ => (tip, g::add(tip, g::mul(u, -length.min((r * 0.9).max(6.0)))), u),
                }
            }
            Target::Point { p, .. } => (p, g::add(p, g::mul(u, length)), back),
        };
        let mut sx = if elbow[0] >= tip[0] { 1.0 } else { -1.0 };
        if (elbow[0] - tip[0]).abs() < 0.5 {
            sx = self.upright_side.unwrap_or(sx);
        }
        let style = self.layout.style();
        let end = [elbow[0] + sx * style.shoulder, elbow[1]];
        let origin = if sx > 0.0 { g::sub([end[0] + style.text_gap, end[1]], self.offsets[0]) } else { g::sub([end[0] - style.text_gap, end[1]], self.offsets[1]) };
        Way { tip, elbow, end, origin, aim, theta, length, variant }
    }

    /// The way with its score, less being better; None when it cannot be used at all. `strict` refuses whatever has
    /// something wrong with it. `text` is moved to where this way puts it.
    fn evaluate(&self, theta: f64, length: f64, variant: Variant<'a>, strict: bool, text: &mut PlacedText) -> Option<(f64, Way<'a>)> {
        let Search { layout, rt, own, target, .. } = *self;
        let way = self.build(theta, length, variant);
        let Way { tip, elbow, end, aim, .. } = way;
        text.origin = way.origin;
        if !(layout.in_sheet(elbow, 1.0) && layout.in_sheet(end, 1.0)) {
            return None;
        }
        if let Some(half) = rt.half_plane()
            && rt.from_sheet(tip)[half.axis] * half.sign < 0.0
        {
            return None; // that feature is on the half of the part this view leaves out
        }
        if self.outside && rt.length_over(tip, elbow) > BESIDE_EDGE {
            return None;
        }
        let mut hard = 100 * layout.text_conflicts(text, own, Some(&rt.id)).len();
        let mut enclosed = false;
        if rt.clip.is_some() {
            if !rt.in_view(rt.from_sheet(tip)) {
                return None;
            }
            if on_part(rt, text, 0.3) {
                if strict {
                    return None;
                }
                hard += 80;
            }
        } else if g::box_overlap(text.bounds(0.0), rt.bbox(), 0.5) {
            if on_part(rt, text, 0.6) {
                if strict {
                    return None;
                }
                hard += if rt.on_material(text.center()) { 80 } else { 30 };
            } else {
                // Inside the view's box but perhaps not inside the part: an open bay of an L or U shape, or the space
                // between the legs of a frame, is outside the outline. It counts as such when open air runs from the text
                // straight out of the box one way at least. Open space closed in on every side is the window of a frame, a
                // large opening: the lettering touches no material there and the checker has nothing against it; it costs as
                // much as some 35 mm of leader, so a place outside the view wins while one is near, and a callout is not
                // carried 100 mm across the part when none is.
                enclosed = !open_to_outside(rt, text.center());
            }
        }
        hard += 100 * layout.seg_conflicts(tip, elbow, own, SegCheck { shared: Some(tip), ..SegCheck::annotations(USUAL, 0.05) });
        hard += 100 * layout.seg_conflicts(elbow, end, own, SegCheck::annotations(USUAL, 0.05));
        if strict && hard > 0 {
            return None;
        }
        let mut score = hard as f64 + if enclosed { 12.0 } else { 0.0 };
        let through = match target {
            // To the wall of a bore through the material round it.
            Target::Round(round) => round.open_inside && variant == "out",
            Target::Point { dot: true, .. } => false,
            // In a section the lined side is the material.
            Target::Point { .. } => match cut_side(rt, tip, aim) {
                Some(ahead) => !ahead,
                None => rt.on_material(g::add(tip, g::mul(aim, -0.8))) && !rt.on_material(g::add(tip, g::mul(aim, 0.8))),
            },
        };
        if through {
            if strict {
                return None;
            }
            score += 60.0; // the arrow would reach its edge from inside the part
        }
        for c in layout.part.crossings(tip, elbow, 0.35) {
            score += if c.seg.tag.hidden { 4.0 } else { 10.0 };
        }
        let on_shoulder = layout.part.crossings(elbow, end, 0.0).len();
        if on_shoulder > 0 && strict {
            return None; // a shoulder never lies across a part line
        }
        score += 60.0 * on_shoulder as f64;
        for c in layout.ann.crossings(tip, elbow, 0.3).iter().filter(|c| *c.seg.tag.item != *own) {
            match c.seg.tag.role {
                Role::Ext => score += 5.0,
                Role::Center | Role::CenterSolid => score += 1.5,
                _ => {}
            }
        }
        let incl = inclination(theta);
        score += (incl - 45.0).abs() * 0.12;
        if !(25.0..=70.0).contains(&incl) {
            score += 10.0;
        }
        score += length * 0.35 + (length - 40.0).max(0.0) * 0.35; // past 40 mm a leader reads as long: each mm costs double
        if variant == "in" {
            score += 2.0;
        }
        Some((score, way))
    }

    fn variants(&self) -> &'static [&'static str] {
        match self.target {
            Target::Round(Round { open_inside: true, .. }) => &["in", "out"],
            // The text cannot sit inside so small an arc.
            Target::Round(Round { inside: true, full: false, r, .. }) if r < 12.0 => &["through", "out", "in"],
            // (through the centre from the open side: the only clean way into some inside corners)
            Target::Round(Round { inside: true, full: false, .. }) => &["in", "out", "through"],
            _ => &["out"],
        }
    }

    fn angles(&self) -> Vec<f64> {
        let Target::Round(Round { a0, a1, full: false, .. }) = self.target else { return PREFERRED_ANGLES.to_vec() };
        let sweep = sweep_of(a0, a1);
        let margin = (sweep * 0.15).min(10.0);
        let along = [0.5, 0.3, 0.7, 0.18, 0.82, 0.4, 0.6, 0.1, 0.9, 0.24, 0.76, 0.05, 0.95].map(|f| modulo(a0 + sweep * f, 360.0));
        PREFERRED_ANGLES.into_iter().filter(|&a| g::angle_in_sweep(a, a0, a1, margin)).chain(along).collect()
    }

    /// The best way there is, and its score: first among those with nothing wrong, then among all. (A way that is only wanted
    /// because it stays off the part must have nothing wrong.)
    fn best(&self, text: &mut PlacedText) -> (f64, Way<'a>) {
        let (variants, angles) = (self.variants(), self.angles());
        let passes: &[bool] = if self.outside { &[true] } else { &[true, false] };
        for &strict in passes {
            let mut best: Option<(f64, Way)> = None;
            for &variant in variants {
                for &theta in &angles {
                    if strict && !(15.0..=80.0).contains(&inclination(theta)) {
                        continue;
                    }
                    for length in LENGTHS {
                        let Some(got) = self.evaluate(theta, length, variant, strict, text) else { continue };
                        if best.is_none_or(|b| got.0 < b.0) {
                            best = Some(got);
                        }
                        if got.0 < 12.0 && strict {
                            break;
                        }
                    }
                }
            }
            if let Some(best) = best {
                return best;
            }
        }
        (NO_WAY, self.build(angles[0], 12.0, variants[0]))
    }
}

/// Does open air run from this point straight out of the view's box, one way at least?
fn open_to_outside(rt: &ViewRT, [cx, cy]: Pt) -> bool {
    let b = rt.bbox();
    let ways = [(1.0, 0.0, b[2] - cx), (-1.0, 0.0, cx - b[0]), (0.0, 1.0, b[3] - cy), (0.0, -1.0, cy - b[1])];
    ways.into_iter().any(|(dx, dy, run): (f64, f64, f64)| {
        let steps = ((run / 2.0) as i64).max(1);
        (1..=steps).all(|k| {
            let (k, n) = (k as f64, steps as f64);
            !rt.on_material([cx + dx * run * k / n, cy + dy * run * k / n])
        })
    })
}

impl Layout {
    pub(super) fn leader(&self, item: &Map, rt: &ViewRT, target: Target, block: &TextBlock) -> Result<Placed> {
        self.leader_kept(item, rt, target, block, false)
    }

    /// The best leader; with `outside` the best of those that stay off the part and have nothing wrong (score NO_WAY when there is none).
    pub(super) fn leader_kept(&self, item: &Map, rt: &ViewRT, target: Target, block: &TextBlock, outside: bool) -> Result<Placed> {
        let own = item_id(item);
        let offset = |anchor| g::rotate(block.anchor(anchor), 0.0, [0.0, 0.0]);
        let upright_side = match item.get("text_side").and_then(|v| v.as_str()) {
            Some("right") => Some(1.0),
            Some("left") => Some(-1.0),
            _ => None,
        };
        let search = Search { layout: self, rt, own, target, upright_side, offsets: [offset(BlockAnchor::FirstLeft), offset(BlockAnchor::LastRight)], outside };
        let mut text = block.clone().place([0.0, 0.0], BlockAnchor::BottomLeft, 0.0);
        // A length out of the table is a whole number and is written as one.
        let mut whole = false;
        let (score, way) = match (given(item, "angle"), given(item, "length")) {
            (Some(angle), Some(length)) => {
                let (angle, length) = (float(angle)?, float(length)?);
                let variant = item.get("variant").and_then(|v| v.as_str()).unwrap_or(search.variants()[0]);
                search.evaluate(angle, length, variant, false, &mut text).unwrap_or_else(|| (0.0, search.build(angle, length, variant)))
            }
            _ => {
                let best = search.best(&mut text);
                whole = LENGTHS.contains(&best.1.length);
                best
            }
        };
        let Way { tip, elbow, end, origin, aim, theta, length, variant } = way;
        text.origin = origin;
        let mut placed = Placed::new(own, "leader", Some(&rt.id));
        placed.lines.push((vec![tip, elbow, end], Role::Leader));
        match target {
            Target::Point { dot: true, .. } => placed.fills.push(g::arc_points(tip, 0.6, 0.0, 360.0, 30.0)),
            _ => placed.arrows.push((tip, aim)),
        }
        placed.texts.push(text);
        let near = |p: Pt, digits| p.map(|v| round_nd(v, digits));
        let mut info = json!({
            "score": round_nd(score, 2), "angle": round_nd(modulo(theta, 360.0), 1), "length": if whole { json!(length as i64) } else { json!(round_nd(length, 1)) }, "variant": variant,
            "tip": near(tip, 2), "elbow": near(elbow, 2),
        });
        if let Target::Round(round) = target {
            info["center"] = json!(near(round.center, 3));
            info["radius"] = json!(round_nd(round.r, 3));
            info["sweep"] = json!([round_nd(round.a0, 2), round_nd(round.a1, 2), round.full]);
        }
        if let serde_json::Value::Object(info) = info {
            placed.info = info;
        }
        Ok(placed)
    }
}
