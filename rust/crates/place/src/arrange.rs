//! Where views go on a sheet.

use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_geom::model::Model;
use dimension_geom::num::{modulo, order};
use dimension_geom::project::{Camera, ISO_VIEWS, STANDARD_VIEWS, standard_camera};
use dimension_geom::vec::{Vec3, add, cross, dot, mul, unit};
use dimension_sheet::drawing::{Drawing, Sheet};
use dimension_sheet::sheets::margin_mm;
use dimension_sheet::titleblock::{Placement, place_block};
use dimension_sheet::value::{g as general, quoted};
use dimension_sheet::{Error, Result};
use indexmap::IndexMap;

use crate::view::{SCALES, ViewRT};

/// Border box and title block box in sheet mm.
pub fn drawable_area(drawing: &Drawing, sheet: &Sheet) -> Result<(Box2, Box2)> {
    let (width, height) = sheet.spec.size_mm()?;
    let margin = margin_mm(width, height);
    let block = place_block(width, height, &drawing.template);
    Ok(([margin, margin, width - margin, height - margin], [block.x, block.y, block.x + block.width, block.y + block.height]))
}

/// Sheet box of the revision table (top right), or None when the drawing has no revisions.
pub fn revision_box(drawing: &Drawing, sheet: &Sheet) -> Result<Option<Box2>> {
    if drawing.revisions.is_empty() {
        return Ok(None);
    }
    let (border, _) = drawable_area(drawing, sheet)?;
    let bottom = border[3] - 6.0 * (drawing.revisions.len() + 1) as f64;
    Ok(Some(if drawing.template.placement == Placement::TopRight {
        [border[0], bottom, border[0] + 124.0, border[3]] // the title block has the usual corner: the table takes the other
    } else {
        [border[2] - 124.0, bottom, border[2], border[3]]
    }))
}

/// Sheet centre for a view projected from `parent` along the child's viewing direction. `child_box` is what the child
/// shows, in its own view mm.
pub fn projected_position(drawing: &Drawing, parent: &ViewRT, child: &Camera, child_box: Box2, scale: f64, gap: f64) -> Pt {
    // Where the child's viewer stands, seen in the parent view.
    let mut side = parent.sheet_dir(g::unit([dot(child.eye, parent.camera.right), dot(child.eye, parent.camera.up)]));
    if drawing.projection == "first_angle" {
        side = [-side[0], -side[1]];
    }
    let pb = parent.bbox();
    let [x0, y0, x1, y1] = child_box;
    let [cx, cy] = parent.center;
    if side[0].abs() >= side[1].abs() {
        [if side[0] > 0.0 { pb[2] + gap - x0 * scale } else { pb[0] - gap - x1 * scale }, cy]
    } else {
        [cx, if side[1] > 0.0 { pb[3] + gap - y0 * scale } else { pb[1] - gap - y1 * scale }]
    }
}

/// A view with its place on the sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Arranged {
    pub name: String,
    pub center: Pt,
    pub scale: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Arrangement {
    pub views: Vec<Arranged>,
    /// Room between the views: less than asked for where they would not fit otherwise.
    pub gap: f64,
}

/// Lays out named views by projection rules. Without a scale the largest standard one that fits is taken.
pub fn arrange_standard_views(drawing: &Drawing, sheet: &Sheet, model: &Model, names: &[&str], scale: Option<f64>, gap: f64) -> Result<Arrangement> {
    let all = || STANDARD_VIEWS.iter().chain(ISO_VIEWS.iter());
    if let Some(bad) = names.iter().find(|n| !all().any(|v| v == *n)) {
        return Err(Error(format!("Unknown view {}. Choose from: {}.", quoted(bad), all().copied().collect::<Vec<_>>().join(", "))));
    }
    let front = (!names.contains(&"front")).then_some("front");
    let (border, title) = drawable_area(drawing, sheet)?;
    let mut boxes: IndexMap<&str, Box2> = IndexMap::new();
    for name in front.into_iter().chain(names.iter().copied()) {
        let camera = standard_camera(name, &drawing.front, &drawing.up).map_err(|e| Error(e.0))?;
        boxes.insert(name, model.view(camera, false, None, &[]).map_err(|e| Error(e.0))?.bbox);
    }
    let named = |group: &[&str]| front.into_iter().chain(names.iter().copied()).filter(|n| group.contains(n)).collect::<Vec<_>>();
    let desk = Desk { border, title, third: drawing.projection != "first_angle", ortho: named(&STANDARD_VIEWS), isos: named(&ISO_VIEWS), boxes };
    let scale = scale.filter(|&s| s != 0.0);
    for s in scale.map_or(SCALES.to_vec(), |s| vec![s]) {
        for gap in [gap, gap * 0.75, gap * 0.55] {
            if let Some(views) = desk.attempt(s, gap) {
                return Ok(Arrangement { views, gap });
            }
        }
    }
    Err(Error(match scale {
        Some(s) => format!("The views do not fit on this sheet at scale {}. Use a smaller scale or fewer views. A larger sheet is the person's choice.", general(s)),
        None => "The views do not fit on this sheet at any standard scale. Use fewer views, or ask the person about a larger sheet.".into(),
    }))
}

/// Room kept round the group of views for their dimensions.
const OUTER: f64 = 26.0;

struct Desk<'a> {
    border: Box2,
    title: Box2,
    /// Third angle projection; otherwise first angle.
    third: bool,
    ortho: Vec<&'a str>,
    isos: Vec<&'a str>,
    boxes: IndexMap<&'a str, Box2>,
}

impl Desk<'_> {
    /// Centres of the views in projection about a front view at the origin.
    fn centers(&self, s: f64, gap: f64) -> Vec<Pt> {
        let fb = self.boxes["front"];
        let beside = if self.third { "right" } else { "left" };
        let center = |name: &str| -> Pt {
            let b = self.boxes[name];
            let right = |base: f64| [base - b[0] * s, 0.0];
            let left = || [fb[0] * s - gap - b[2] * s, 0.0];
            let above = || [0.0, fb[3] * s + gap - b[1] * s];
            let below = || [0.0, fb[1] * s - gap - b[3] * s];
            match (name, self.third) {
                ("top", true) | ("bottom", false) => above(),
                ("bottom", true) | ("top", false) => below(),
                ("right", true) | ("left", false) => right(fb[2] * s + gap),
                ("left", true) | ("right", false) => left(),
                ("back", _) => match self.boxes.get(beside) {
                    // Beyond the view that stands between it and the front view.
                    Some(between) => right(fb[2] * s + gap + (between[2] - between[0]) * s + gap),
                    None => right(fb[2] * s + gap),
                },
                _ => [0.0, 0.0],
            }
        };
        self.ortho.iter().map(|name| center(name)).collect()
    }

    fn attempt(&self, s: f64, gap: f64) -> Option<Vec<Arranged>> {
        let Desk { border, title, .. } = *self;
        let centers = self.centers(s, gap);
        let on_sheet = |(name, c): (&&str, &Pt)| {
            let b = self.boxes[*name];
            [c[0] + b[0] * s, c[1] + b[1] * s, c[0] + b[2] * s, c[1] + b[3] * s]
        };
        let rects: Vec<Box2> = self.ortho.iter().zip(&centers).map(on_sheet).collect();
        let least = |k: usize| rects.iter().map(|r| r[k]).fold(f64::INFINITY, f64::min);
        let most = |k: usize| rects.iter().map(|r| r[k]).fold(f64::NEG_INFINITY, f64::max);
        let (gx0, gy0, gx1, gy1) = (least(0) - OUTER, least(1) - OUTER, most(2) + OUTER, most(3) + OUTER);
        let (gw, gh) = (gx1 - gx0, gy1 - gy0);
        let (aw, ah) = (border[2] - border[0], border[3] - border[1]);
        if gw > aw || gh > ah {
            return None;
        }
        // Slide the group to the left; drop it as low as the title block allows.
        let ox = border[0] - gx0 + ((aw - gw) * 0.15).min(12.0);
        // Slide the group up or down to the position with the most room for dimensions both above it and below it (the
        // title block counts as the floor where it is under the views).
        let mut ranked: Vec<(f64, i32, f64)> = Vec::new();
        for step in 0..11 {
            let oy = border[1] - gy0 + (ah - gh) * step as f64 / 10.0;
            let group = [gx0 + ox, gy0 + oy, gx1 + ox, gy1 + oy];
            let tight = [group[0] + OUTER - 12.0, group[1] + OUTER - 12.0, group[2] - OUTER + 12.0, group[3] - OUTER + 12.0];
            if g::box_overlap(tight, title, 2.0) {
                continue;
            }
            let floor = if tight[2] > title[0] { title[3] } else { border[1] };
            let below = (group[1] + OUTER) - floor;
            let above = border[3] - (group[3] - OUTER);
            ranked.push((-below.min(above), (step - 5i32).abs(), oy));
        }
        ranked.sort_by(order);
        ranked.iter().find_map(|&(_, _, oy)| {
            let mut out: Vec<Arranged> = self.ortho.iter().zip(&centers).map(|(name, c)| Arranged { name: name.to_string(), center: [c[0] + ox, c[1] + oy], scale: s }).collect();
            let mut taken: Vec<Box2> = rects.iter().map(|r| [r[0] + ox - 14.0, r[1] + oy - 14.0, r[2] + ox + 14.0, r[3] + oy + 14.0]).collect();
            taken.push(title);
            for name in &self.isos {
                let (center, scale, rect) = self.free_spot(self.boxes[name], s, &taken)?;
                out.push(Arranged { name: name.to_string(), center, scale });
                taken.push(rect);
            }
            Some(out)
        })
    }

    /// Room for a pictorial view, at the scale of the others or smaller.
    fn free_spot(&self, b: Box2, s: f64, taken: &[Box2]) -> Option<(Pt, f64, Box2)> {
        let Desk { border, title, .. } = *self;
        [s, s * 0.5, s * 0.25].into_iter().find_map(|si| {
            let (w, h) = ((b[2] - b[0]) * si, (b[3] - b[1]) * si);
            let (right, top) = (border[2] - 12.0 - w, border[3] - 12.0 - h);
            let corners = [[right, top], [right, title[3] + 14.0], [border[0] + 12.0, top]];
            // Then anywhere free, scanning from the right edge inward and from the top down.
            let twenties = |room: f64| {
                let room = room.max(0.0);
                ((room - modulo(room, 20.0)) / 20.0).round() as i32 + 1
            };
            let (cols, rows) = (twenties(border[2] - border[0] - w - 24.0), twenties(border[3] - border[1] - h - 24.0));
            let scan = (0..cols).flat_map(|i| (0..rows).map(move |j| [right - (20 * i) as f64, top - (20 * j) as f64]));
            corners.into_iter().chain(scan).find_map(|[x, y]| {
                let rect = [x, y, x + w, y + h];
                let free = g::box_inside(rect, border, 4.0) && !taken.iter().any(|&t| g::box_overlap(rect, t, 2.0));
                free.then(|| ([x - b[0] * si, y - b[1] * si], si, rect))
            })
        })
    }
}

/// Eye and up vectors for a view looking square at an inclined edge of the parent view.
pub fn aux_camera(parent: &Camera, edge_dir: Pt, outward: Pt) -> (Vec3, Vec3) {
    let lift = |p: Pt| add(mul(parent.right, p[0]), mul(parent.up, p[1]));
    let eye = unit(lift(outward));
    let right = unit(lift(edge_dir));
    (eye, unit(cross(eye, right)))
}
