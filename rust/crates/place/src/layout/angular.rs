//! Angles between edges and about a point, and lengths along an arc.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::{modulo, round_nd, round0};
use dimension_geom::project::EntKind;
use dimension_sheet::Map;
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::style::{Standard, TextMode};
use dimension_sheet::textblock::{Align, BlockAnchor, BlockStyle, TextBlock};
use dimension_sheet::value::truthy;
use serde_json::json;

use super::conflicts::{SegCheck, USUAL, on_part};
use super::value_text::Measured;
use super::{Attempt, Layout, unresolved};
use crate::item::{given, group, number, on, word};
use crate::pen::text_line;
use crate::view::ViewRT;

/// One leg of the angle, from its vertex.
#[derive(Debug, Clone, Copy)]
struct Leg {
    u: Pt,
    /// Where its edge starts and ends, from the vertex; less than nothing where it lies on the other side of the vertex.
    near: f64,
    far: f64,
    /// Its direction in degrees.
    angle: f64,
}

impl Leg {
    fn new(u: Pt, near: f64, far: f64) -> Leg {
        Leg { u, near, far, angle: g::angle_deg(u) }
    }

    /// The same line on the other side of the vertex, where it has no edge: its extension line comes from the end of the
    /// edge through the vertex, for otherwise nothing would say what the angle belongs to.
    fn across(self) -> Leg {
        Leg { u: g::mul(self.u, -1.0), near: 0.0, far: -self.near.max(0.0), angle: modulo(self.angle + 180.0, 360.0) }
    }
}

/// The two legs, counter-clockwise.
type Sector = [Leg; 2];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    /// The value in the middle of the arc.
    Mid,
    /// Beyond the end of the arc, and beyond its start.
    After,
    Before,
    /// On the arc, so far along it.
    Slid(f64),
}

const MODES: [Mode; 13] = [
    Mode::Mid,
    Mode::After,
    Mode::Before,
    Mode::Slid(0.25),
    Mode::Slid(0.75),
    Mode::Slid(0.12),
    Mode::Slid(0.88),
    Mode::Slid(0.35),
    Mode::Slid(0.65),
    Mode::Slid(0.18),
    Mode::Slid(0.82),
    Mode::Slid(0.06),
    Mode::Slid(0.94),
];

/// What is drawn, whatever the radius.
struct Angle<'a> {
    layout: &'a Layout,
    rt: &'a ViewRT,
    own: &'a str,
    vertex: Pt,
    degrees: f64,
    /// What the dimension states: the angle, or the length along the arc.
    value: f64,
    block: TextBlock,
    /// Measured about a point the item names, not between two edges.
    about_point: bool,
}

/// A trial with what the search has to know of it.
struct Trial {
    placed: Placed,
    /// The value stands on its arc.
    on_arc: bool,
    slid: bool,
}

impl Angle<'_> {
    fn build(&self, [a, b]: Sector, radius: f64, mode: Mode) -> Trial {
        let style = self.layout.style();
        let block = &self.block;
        let (x, gap, arrow) = (self.vertex, style.text_gap, style.arrow_len);
        let mut placed = Placed::new(self.own, "angular", Some(&self.rt.id));
        placed.value = Some(self.value);
        for leg in [a, b] {
            let at = |t: f64| g::add(x, g::mul(leg.u, t));
            if radius > leg.far + style.ext_gap + 0.2 {
                let start = self.layout.extension_start(&self.rt.id, at(leg.far), at(radius));
                placed.lines.push((vec![at(leg.far + start), at(radius + style.ext_over)], Role::Ext));
            } else if radius < leg.near - style.ext_gap - 0.2 {
                placed.lines.push((vec![at((radius - style.ext_over).max(0.0)), at(leg.near - self.layout.extension_start(&self.rt.id, at(leg.near), at(radius)))], Role::Ext));
            }
        }
        let arc_len = self.degrees.to_radians() * radius;
        let mid = a.angle + self.degrees / 2.0;
        let along = if mid.to_radians().sin().abs() > 0.5 { block.width } else { block.height + 1.0 };
        let fits = along + 2.0 * gap + 2.0 * arrow + 1.0 <= arc_len;
        let on_circle = |angle: f64| g::polar(x, radius, angle);
        let arc = |from: f64, to: f64| (g::arc_points(x, radius, from, to, 2.0), Role::Dim);
        let place = |p: Pt| block.clone().place(p, BlockAnchor::Center, 0.0);
        let (p_a, p_b) = (on_circle(a.angle), on_circle(b.angle));
        let (t_a, t_b) = (g::perp(a.u), g::perp(b.u));
        let back = |t: Pt| g::mul(t, -1.0);
        // Arrows on the arc pointing at its ends, or outside it pointing in.
        let within = [(p_a, back(t_a)), (p_b, t_b)];
        let outside = [(p_a, t_a), (p_b, back(t_b))];
        let beyond_end = matches!(mode, Mode::After | Mode::Before);
        let beside = fits && beyond_end && radius < a.far.max(b.far);
        let on_arc = fits && style.text_mode != TextMode::Above && !beside;
        let mut slid = false;
        if beside {
            // The arc lies between the two edges, on the face they bound, and the value would stand on that face too: it is
            // lettered just beyond one end of the arc instead, where the space may be open.
            placed.lines.push(arc(a.angle, b.angle));
            placed.arrows.extend(within);
            let (tip, way) = within[usize::from(mode == Mode::After)];
            let reach = gap + 1.0 + (way[0].abs() * block.width + way[1].abs() * block.height) / 2.0;
            placed.texts.push(place(g::add(tip, g::mul(way, reach))));
        } else if on_arc {
            let half = ((along / 2.0 + gap) / radius).to_degrees();
            // How far the value may slide from the middle.
            let room = self.degrees / 2.0 - half - ((arrow + 0.5) / radius).to_degrees();
            let at = if let Mode::Slid(at) = mode { at } else { 0.5 };
            let text_angle = if room > 0.0 { mid + ((at - 0.5) * self.degrees).min(room).max(-room) } else { mid };
            slid = (text_angle - mid).abs() > 1e-6;
            placed.lines.push(arc(a.angle, text_angle - half));
            placed.lines.push(arc(text_angle + half, b.angle));
            placed.texts.push(place(on_circle(text_angle)));
            placed.arrows.extend(within);
        } else if beyond_end {
            // Narrow angle: arrows outside pointing in, text beyond one end of the arc.
            let tail = (2.0 * arrow / radius).to_degrees();
            let to_text = (gap / radius).to_degrees();
            let span = ((2.0 * arrow + gap + block.width / 2.0) / radius).to_degrees();
            placed.lines.push(arc(a.angle, b.angle));
            placed.arrows.extend(outside);
            if mode == Mode::After {
                placed.lines.push(arc(b.angle, b.angle + tail + to_text));
                placed.lines.push(arc(a.angle - tail, a.angle));
                placed.texts.push(place(on_circle(b.angle + span)));
            } else {
                placed.lines.push(arc(a.angle - tail - to_text, a.angle));
                placed.lines.push(arc(b.angle, b.angle + tail));
                placed.texts.push(place(on_circle(a.angle - span)));
            }
        } else {
            placed.lines.push(arc(a.angle, b.angle));
            let way = mid.to_radians();
            let reach = gap + (way.cos().abs() * block.width + way.sin().abs() * block.height) / 2.0;
            placed.texts.push(place(g::polar(x, radius + reach + 0.3, mid)));
            if arc_len >= 2.0 * arrow + 1.5 {
                placed.arrows.extend(within);
            } else {
                let tail = (2.0 * arrow / radius).to_degrees();
                placed.lines.push(arc(a.angle - tail, a.angle));
                placed.lines.push(arc(b.angle, b.angle + tail));
                placed.arrows.extend(outside);
            }
        }
        for (key, value) in [("radius", json!(round_nd(radius, 2))), ("vertex", json!(x.map(|v| round_nd(v, 2)))), ("mode_same", json!(on_arc)), ("slid", json!(slid))] {
            placed.info.insert(key.into(), value);
        }
        placed.dxf = Some(json!({"kind": "angular", "center": x, "radius": radius, "a0": a.angle, "a1": b.angle}));
        Trial { placed, on_arc, slid }
    }

    /// The radii to try, best first.
    fn radii(&self, [a, b]: Sector) -> Vec<f64> {
        let style = self.layout.style();
        let far = a.far.max(b.far);
        let mut radii = Vec::new();
        if !self.about_point {
            radii.extend([12.0, 16.0, 20.0, 26.0, 34.0].into_iter().filter(|&r| r < far - 2.0));
            // Where the arc would cross both edges themselves no extension line is needed at all.
            let (lo, hi) = (a.near.max(b.near), a.far.min(b.far));
            if hi - lo > 8.0 {
                radii.extend([0.5, 0.75, 0.3].map(|f| lo + (hi - lo) * f));
            }
        }
        let first = far + if self.about_point { 5.0 } else { style.first_offset };
        radii.extend((0..8).map(|k| first + style.stack_gap * k as f64));
        // (between those and further out, for a view crowded with other dimensions: tried last)
        radii.extend((0..12).map(|k| first + style.stack_gap * (k as f64 + 0.5)));
        if !self.about_point && self.rt.clip.is_some() {
            // In a detail, whose circle nothing should stand on, every radius.
            radii.extend((0..18).map(|k| 10.0 + 3.0 * f64::from(k)));
        }
        radii
    }

    /// The best radius and place of the value for an angle in this sector, and its cost.
    fn search(&self, sector: Sector) -> Option<(f64, Placed)> {
        let Angle { layout, rt, .. } = *self;
        let far = sector[0].far.max(sector[1].far);
        let mut best: Option<(f64, Placed)> = None;
        for radius in self.radii(sector) {
            for mode in MODES {
                let trial = self.build(sector, radius, mode);
                let repeats = match mode {
                    Mode::Mid => false,
                    Mode::Slid(_) => !trial.slid,
                    Mode::After | Mode::Before => trial.on_arc,
                };
                if repeats {
                    continue;
                }
                let placed = trial.placed;
                let limit = best.as_ref().map_or(f64::INFINITY, |(least, _)| *least);
                let mut n = if mode == Mode::Mid { 0.0 } else { 0.5 };
                let mut on_face = false;
                if radius < far && placed.texts.iter().any(|t| on_part(rt, t, 0.2)) {
                    n += 20.0; // the value itself would stand on the part
                }
                for (line, role) in &placed.lines {
                    match role {
                        Role::Dim if radius < far => {
                            // An arc between the edges is best in clear space. Over part lines it is no good; on a clear face
                            // of the part it still reads, and beats an arc far out on long extension lines.
                            n += 20.0 * layout.part.crossings_along(line, 0.25).len() as f64;
                            on_face = on_face || line.windows(2).any(|w| rt.on_material(g::lerp(w[0], w[1], 0.5)));
                        }
                        Role::Ext => {
                            // An extension line that has to run through other part lines to reach the arc reads badly, and so
                            // does one that carries the arc far away from the feature.
                            let (from, to) = (line[0], line[line.len() - 1]);
                            let mut hits: Vec<[i64; 2]> = layout.part.crossings(from, to, 0.6).iter().map(|c| c.hit.map(|v| round0(v) as i64)).collect();
                            hits.sort_unstable();
                            hits.dedup();
                            n += 0.7 * hits.len() as f64;
                            n += 0.03 * (g::dist(from, to) - 25.0).max(0.0);
                        }
                        _ => {}
                    }
                }
                if on_face {
                    // Arrows inside the arc sooner than tails that run on over the face.
                    let inside = placed.arrows.first().is_some_and(|(_, d)| g::dot(*d, g::perp(sector[0].u)) < 0.0);
                    n += if inside { 2.0 } else { 2.4 };
                }
                // (what the checker calls an error weighs far more than what merely reads less well)
                let Some(cost) = layout.angular_cost_below(&placed, limit - n) else { continue };
                n += cost;
                if n < limit {
                    best = Some((n, placed));
                }
                if n < 1.0 {
                    return best;
                }
            }
        }
        best
    }
}

/// The leg along the line p0-p1 as seen from the vertex.
fn leg(x: Pt, p0: Pt, p1: Pt, flip: bool) -> Leg {
    let (far, near) = if g::dist(p0, x) >= g::dist(p1, x) { (p0, p1) } else { (p1, p0) };
    let u = g::unit(g::sub(far, x));
    let to_near = g::sub(near, x);
    if flip {
        let u = g::mul(u, -1.0);
        let past = g::dot(to_near, u);
        return Leg::new(u, 0.0, past);
    }
    // Where the vertex lies on the edge itself the leg starts there.
    let near = if g::dot(to_near, u) < -1e-6 { 0.0 } else { g::dist(near, x) };
    Leg::new(u, near, g::dist(far, x))
}

impl Layout {
    fn line_of(&self, rt: &ViewRT, item: &Map, key: &str) -> Attempt<(Pt, Pt)> {
        let id = group(item, key).filter(|a| a.contains_key("ref")).map(|a| word(a, "ref", ""));
        match id.as_deref().and_then(|id| rt.entity(id)).filter(|e| e.kind == EntKind::Line) {
            Some(ent) => Ok((rt.to_sheet(ent.p0), rt.to_sheet(ent.p1))),
            None => unresolved(format!("{} is not a straight edge in view {}", id.unwrap_or("None".into()), rt.id)),
        }
    }

    pub(super) fn place_angular(&self, item: &Map) -> Attempt<Placed> {
        const PARALLEL: &str = "the two edges are parallel, so there is no angle between them";
        let rt = self.view_of(item)?;
        let about_point = on(item, "vertex");
        let (x, (a0, a1), (b0, b1)) = if about_point {
            // Angle at a point (for example the part centre) between two other points.
            let x = self.item_anchor(rt, item, "vertex", None)?;
            let (pa, pb) = (self.item_anchor(rt, item, "a", Some(x))?, self.item_anchor(rt, item, "b", Some(x))?);
            if g::dist(pa, x) < 1e-6 || g::dist(pb, x) < 1e-6 {
                return unresolved("a point of the angle coincides with its vertex");
            }
            (x, (x, pa), (x, pb))
        } else {
            let (a, b) = (self.line_of(rt, item, "a")?, self.line_of(rt, item, "b")?);
            let Some(x) = g::line_intersection(a.0, g::unit(g::sub(a.1, a.0)), b.0, g::unit(g::sub(b.1, b.0))) else { return unresolved(PARALLEL) };
            (x, a, b)
        };
        let flipped = on(item, "flip_a") || on(item, "flip_b");
        let along_arc = on(item, "arc_length");
        let mut a = leg(x, a0, a1, on(item, "flip_a"));
        let mut b = leg(x, b0, b1, on(item, "flip_b"));
        if about_point {
            // The rays are construction lines: only the end points are real, and an extension line starts where its ray has
            // left the part outline for good.
            for leg in [&mut a, &mut b] {
                leg.far = clear_of_part(rt, x, *leg);
                leg.near = leg.far;
            }
        }
        if modulo(b.angle - a.angle, 360.0) > 180.0 && !along_arc {
            (a, b) = (b, a);
        }
        let degrees = modulo(b.angle - a.angle, 360.0);
        if degrees < 1e-6 {
            return unresolved(PARALLEL);
        }
        // The equal angle across the vertex is tried when the first choice cannot be drawn clean.
        let (mut sector, mut other) = ([a, b], [a.across(), b.across()]);
        if !along_arc && given(item, "radius").is_none() && !flipped {
            // When the angle's own sector lies on the part, the equal angle across the vertex is dimensioned where there is
            // open space, on a short arc, not far out beyond the part.
            let mid = a.angle + degrees / 2.0;
            let (near, across) = (g::polar(x, 14.0, mid), g::polar(x, 14.0, mid + 180.0));
            if rt.on_material(near) && !rt.on_material(across) && self.in_sheet(across, 6.0) {
                std::mem::swap(&mut sector, &mut other);
            }
        }
        let (value, block) = if along_arc {
            // The same construction, lettered with the length along the arc.
            let length = degrees.to_radians() * g::dist(a1, x) / rt.scale;
            // ASME Y14.5 puts the arc over the value, ISO 129-1 before it.
            let over = given(item, "symbol_over").map_or(self.style().standard == Standard::Asme, truthy);
            let block = if over {
                // Older ASME practice: the arc symbol sits over the value.
                let under = self.dim_block(item, Measured::Length(length), "")?;
                let lines: Vec<_> = [text_line("⌒")].into_iter().chain(under.lines).collect();
                self.pen.block(&lines, under.h, BlockStyle { align: Align::Center, boxed: false, line_gap: 0.25 })
            } else {
                self.dim_block(item, Measured::Length(length), "⌒")?.set(&self.pen, Align::Center)
            };
            (length, block)
        } else {
            (degrees, self.dim_block(item, Measured::Angle(degrees), "")?.set(&self.pen, Align::Center))
        };
        let angle = Angle { layout: self, rt, own: item_id(item), vertex: x, degrees, value, block, about_point };
        if let Some(radius) = number(item, "radius")? {
            return Ok(angle.build(sector, radius, Mode::Mid).placed);
        }
        let Some((cost, best)) = angle.search(sector) else { return unresolved("there is no room for it") };
        if cost >= 20.0
            && !(along_arc || about_point || flipped)
            // Nowhere in that sector without something the checker would hold against it (the arc across a part line, the
            // value on the part): the same angle is tried in the sector across the vertex, between the edges and outside the
            // part on extension lines, and taken when it crosses fewer part lines.
            && let Some((second_cost, second)) = angle.search(other)
            && second_cost <= cost - 10.0
        {
            return Ok(second);
        }
        Ok(best)
    }

    /// What the checker would hold against this placement of an angle: 20 for each thing it calls an error (text on the part
    /// or on other lettering, the arc across a part line, another dimension line or a text, anything off the sheet), 4 for
    /// each extension line of another dimension the arc has to cross (a warning: an arc round a vertex cannot always avoid
    /// the extension lines of the linear dimensions beside the view).
    pub(super) fn angular_cost(&self, placed: &Placed) -> f64 {
        self.angular_cost_below(placed, f64::INFINITY).unwrap_or(f64::INFINITY)
    }

    /// The same, given up as soon as it is no less than `limit`.
    fn angular_cost_below(&self, placed: &Placed, limit: f64) -> Option<f64> {
        let cost = |errors: usize, warnings: usize| Some((20 * errors + 4 * warnings) as f64).filter(|cost| *cost < limit);
        let own = placed.id.as_str();
        let view = placed.view.as_deref();
        let rt = self.view_named(view);
        let (mut errors, mut warnings) = (0, 0);
        for text in &placed.texts {
            errors += self.text_conflicts(text, own, view).len();
            errors += usize::from(rt.is_some_and(|rt| on_part(rt, text, 0.2)));
        }
        cost(errors, 0)?;
        for (a, b, role) in placed.segments(None) {
            match role {
                Role::Dim => {
                    errors += self.seg_conflicts(a, b, own, SegCheck::annotations(&[], 0.3)); // (the lettering in its way)
                    errors += usize::from(!self.in_sheet(a, 1.0) || !self.in_sheet(b, 1.0));
                }
                Role::Ext => {
                    errors += self.seg_conflicts(a, b, own, SegCheck::annotations(&[Role::Dim, Role::Leader], 0.05));
                    errors += self.foreign_crossings(a, b, view);
                }
                _ => {}
            }
            cost(errors, warnings)?;
        }
        for (line, _) in placed.lines.iter().filter(|(_, role)| *role == Role::Dim) {
            // The arc as a whole: chord by chord a crossing near a joint of two chords would go unseen.
            errors += self.part.crossings_along(line, 0.3).len();
            let met = self.ann.crossings_along(line, 0.3);
            let of = |roles: &[Role]| met.iter().filter(|c| *c.seg.tag.item != *own && roles.contains(&c.seg.tag.role)).count();
            errors += of(USUAL);
            warnings += of(&[Role::Ext]);
        }
        errors += placed.arrows.iter().filter(|(tip, _)| !self.in_sheet(*tip, 1.0)).count();
        Some(cost(errors, warnings)? + 14.0 * self.cramped(&self.too_near(placed)))
    }
}

/// How far from the vertex a ray has left the part outline for good.
fn clear_of_part(rt: &ViewRT, x: Pt, leg: Leg) -> f64 {
    let b = rt.bbox();
    let reach = (b[2] - b[0]).max(b[3] - b[1]) * 1.5;
    let (mut last, mut t) = (leg.far, leg.far);
    while t < leg.far + reach {
        if rt.on_material(g::add(x, g::mul(leg.u, t))) {
            last = t;
        }
        t += 0.4;
    }
    last
}
