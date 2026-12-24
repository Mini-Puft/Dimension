//! What a shape takes, and which view it lies on.

use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_geom::num::{max_by, min_by};
use dimension_place::Layout;
use indexmap::IndexMap;

use super::{Rule, Shape};

/// What an item is really drawn with: its lines and arrow tips, and the outlines of its lettering and filled shapes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extent {
    pub segments: Vec<(Pt, Pt)>,
    pub outlines: Vec<Vec<Pt>>,
}

/// The sides of a closed outline.
pub(super) fn edges(outline: &[Pt]) -> impl Iterator<Item = (Pt, Pt)> + '_ {
    outline.iter().copied().zip(outline.iter().copied().cycle().skip(1))
}

impl Extent {
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty() && self.outlines.is_empty()
    }

    fn points(&self) -> impl Iterator<Item = Pt> + '_ {
        self.segments.iter().flat_map(|&(a, b)| [a, b]).chain(self.outlines.iter().flatten().copied())
    }

    pub fn bounds(&self) -> Option<Box2> {
        let points: Vec<Pt> = self.points().collect();
        (!points.is_empty()).then(|| g::box_of(&points))
    }

    /// The window rule. Box and circle are convex: with every end inside, all of it is inside.
    pub fn inside(&self, shape: &Shape) -> bool {
        !self.is_empty() && self.points().all(|p| shape.contains(p))
    }

    /// The crossing rule: the shape touches a line of the item or any of its lettering, or holds some of it.
    pub fn touched(&self, shape: &Shape) -> bool {
        let hit = |(a, b): (Pt, Pt)| match *shape {
            Shape::Box([[x0, y0], [x1, y1]]) => g::seg_box_hit(a, b, [x0, y0, x1, y1]),
            Shape::Circle { centre, radius } => g::point_seg_dist(centre, a, b) <= radius,
        };
        let middle = match *shape {
            Shape::Box([[x0, y0], [x1, y1]]) => g::box_center([x0, y0, x1, y1]),
            Shape::Circle { centre, .. } => centre,
        };
        self.segments.iter().copied().any(hit)
            // Lettering the shape lies wholly inside of is touched as well.
            || self.outlines.iter().any(|o| edges(o).any(hit) || o.len() >= 3 && g::point_in_poly(middle, o))
    }
}

/// The real extent of every item on a sheet. The lines are its dimension, extension and leader lines, symbols and table
/// rules, with the points of its arrowheads.
pub fn layout_extents(layout: &Layout) -> IndexMap<String, Extent> {
    let mut out = IndexMap::new();
    for placed in &layout.placed {
        let mut extent = Extent::default();
        for (line, _) in &placed.lines {
            if let [only] = line[..] {
                extent.segments.push((only, only));
            }
            extent.segments.extend(line.windows(2).map(|w| (w[0], w[1])));
        }
        extent.segments.extend(placed.arrows.iter().map(|&(tip, _)| (tip, tip)));
        extent.outlines.extend(placed.texts.iter().map(|t| t.polygon(0.0).to_vec()));
        extent.outlines.extend(placed.fills.iter().filter(|f| f.len() >= 2).cloned());
        if !extent.is_empty() {
            out.insert(placed.id.clone(), extent);
        }
    }
    out
}

/// The items a box or circle takes by its rule.
pub fn items_taken<'a>(shape: &Shape, extents: impl IntoIterator<Item = (&'a str, &'a Extent)>, rule: Rule) -> Vec<String> {
    let taken = |extent: &Extent| match rule {
        Rule::Window => extent.inside(shape),
        Rule::Crossing => !extent.is_empty() && extent.touched(shape),
    };
    extents.into_iter().filter(|(_, e)| taken(e)).map(|(id, _)| id.to_owned()).collect()
}

/// Views a shape holds whole. A shape on part of a view does not mean the view: it is a place on it.
pub fn views_taken<'a>(shape: &Shape, views: impl IntoIterator<Item = (&'a str, Box2)>) -> Vec<String> {
    views.into_iter().filter(|(_, b)| g::box_poly(*b).into_iter().all(|p| shape.contains(p))).map(|(id, _)| id.to_owned()).collect()
}

/// What is drawn on a sheet, as boxes by id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn {
    /// Each whole item.
    pub whole: IndexMap<String, Box2>,
    /// The pieces of its text.
    pub texts: IndexMap<String, Vec<Box2>>,
    pub views: IndexMap<String, Box2>,
    /// What a mark on it is drawn round: an item's lettering (or the whole item when it has none), or a view.
    pub shown: IndexMap<String, Box2>,
}

pub fn layout_boxes(layout: &Layout) -> Drawn {
    let mut out = Drawn { views: layout.views.iter().map(|(id, v)| (id.clone(), v.bbox())).collect(), ..Drawn::default() };
    for placed in &layout.placed {
        let Some(whole) = placed.bounds() else { continue };
        out.whole.insert(placed.id.clone(), whole);
        let pieces: Vec<Box2> = placed.texts.iter().map(|t| g::box_of(&t.polygon(0.0))).collect();
        out.shown.insert(placed.id.clone(), pieces.iter().copied().reduce(g::box_union).unwrap_or(whole));
        if !pieces.is_empty() {
            out.texts.insert(placed.id.clone(), pieces);
        }
    }
    for (id, view) in &out.views {
        out.shown.entry(id.clone()).or_insert(*view);
    }
    out
}

/// The view a mark lies on: the one whose box holds the middle of the mark, else the one it overlaps most.
pub fn view_under<'a>(bounds: Box2, views: impl IntoIterator<Item = (&'a str, Box2)>) -> Option<&'a str> {
    let views: Vec<_> = views.into_iter().collect();
    let middle = g::box_center(bounds);
    // The smallest such view: a detail view sitting inside the box of a large one wins.
    let holding = views.iter().filter(|(_, b)| g::box_contains(*b, middle, 0.0));
    if let Some((id, _)) = min_by(holding, |(_, b)| (b[2] - b[0]) * (b[3] - b[1])) {
        return Some(id);
    }
    let shared = |b: Box2| (bounds[2].min(b[2]) - bounds[0].max(b[0])).max(0.0) * (bounds[3].min(b[3]) - bounds[1].max(b[1])).max(0.0);
    max_by(views.into_iter().map(|(id, b)| (id, shared(b))).filter(|(_, area)| *area > 0.0), |(_, area)| *area).map(|(id, _)| id)
}

/// Where a point is on a view, in words: "upper left", "middle", "lower right, outside the outline".
pub fn where_in_view(p: Pt, view: Box2) -> String {
    let along = |k: usize| (p[k] - view[k]) / (view[k + 2] - view[k]).max(1e-9);
    let third = |f: f64, low: &'static str, high: &'static str| {
        if f < 1.0 / 3.0 {
            low
        } else if f > 2.0 / 3.0 {
            high
        } else {
            ""
        }
    };
    let (fx, fy) = (along(0), along(1));
    let words = match (third(fy, "lower", "upper"), third(fx, "left", "right")) {
        ("", "") => "middle".into(),
        ("", across) => format!("middle {across}"),
        (up, "") => format!("{up} middle"),
        (up, across) => format!("{up} {across}"),
    };
    let on = (0.0..=1.0).contains(&fx) && (0.0..=1.0).contains(&fy);
    if on { words } else { format!("{words}, outside the outline") }
}
