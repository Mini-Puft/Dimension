//! The box or circle a mark is dragged as.

use dimension_geom::geom2d::{self as g, Box2, Pt, dist};
use dimension_geom::num::{min_by, round_nd};
use dimension_sheet::value::float;
use serde_json::Value;

use super::{Kind, Rule, filled};
use crate::{DraftError, Result};

/// A drag shorter than this is a click, not a shape.
pub const CLICK_MM: f64 = 3.0;
/// A circle is written to the file, and drawn, as a polygon of this many points.
pub const CIRCLE_POINTS: usize = 48;
/// The smallest a shape can be made by its handles.
pub const LEAST_MM: f64 = 1.0;

/// Sheet millimetres, rounded to a hundredth as the file keeps them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Lower left and upper right corner.
    Box([Pt; 2]),
    Circle { centre: Pt, radius: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Handle {
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
    Nw,
}

impl Handle {
    fn north(self) -> bool {
        matches!(self, Handle::N | Handle::Ne | Handle::Nw)
    }
    fn south(self) -> bool {
        matches!(self, Handle::S | Handle::Se | Handle::Sw)
    }
    fn east(self) -> bool {
        matches!(self, Handle::E | Handle::Ne | Handle::Se)
    }
    fn west(self) -> bool {
        matches!(self, Handle::W | Handle::Nw | Handle::Sw)
    }
}

pub(super) fn cent(x: f64) -> f64 {
    // Adding zero turns -0.0, which would be written with its sign, into 0.0.
    round_nd(x, 2) + 0.0
}

impl Shape {
    /// A box from two opposite corners, whichever way it was dragged.
    pub fn boxed(a: Pt, b: Pt) -> Shape {
        let (a, b) = (a.map(cent), b.map(cent));
        Shape::Box([[a[0].min(b[0]), a[1].min(b[1])], [a[0].max(b[0]), a[1].max(b[1])]])
    }

    pub fn circle(centre: Pt, radius: f64) -> Shape {
        Shape::Circle { centre: centre.map(cent), radius: cent(radius.abs()) }
    }

    /// A box from its two corners, or a circle from its centre and radius, as a tool or a file gives them.
    pub fn read(corners: Option<&Value>, centre: Option<&Value>, radius: Option<&Value>) -> Result<Shape> {
        let bad = || DraftError::new("A box mark needs two corners; a circle mark its centre and radius.");
        let number = |value: Option<&Value>| value.and_then(|v| float(v).ok()).ok_or_else(bad);
        let point = |value: Option<&Value>| -> Result<Pt> {
            let value = value.ok_or_else(bad)?;
            Ok([number(value.get(0))?, number(value.get(1))?])
        };
        match (filled(corners), filled(centre), filled(radius)) {
            (Some(corners), ..) => Ok(Shape::boxed(point(corners.get(0))?, point(corners.get(1))?)),
            (None, Some(centre), Some(radius)) => Ok(Shape::circle(point(Some(centre))?, number(Some(radius))?)),
            _ => Err(bad()),
        }
    }

    pub fn word(&self) -> &'static str {
        self.kind().key()
    }

    pub fn kind(&self) -> Kind {
        match self {
            Shape::Box(_) => Kind::Box,
            Shape::Circle { .. } => Kind::Circle,
        }
    }

    /// The closed outline: a box as its four corners, a circle as a polygon.
    pub fn outline(&self) -> Vec<Pt> {
        match *self {
            Shape::Box([[x0, y0], [x1, y1]]) => g::box_poly([x0, y0, x1, y1]).to_vec(),
            Shape::Circle { centre, radius } => {
                let turn = |i: usize| 2.0 * std::f64::consts::PI * i as f64 / CIRCLE_POINTS as f64;
                (0..CIRCLE_POINTS).map(|i| [centre[0] + radius * turn(i).cos(), centre[1] + radius * turn(i).sin()].map(cent)).collect()
            }
        }
    }

    pub fn bounds(&self) -> Box2 {
        match *self {
            Shape::Box([[x0, y0], [x1, y1]]) => [x0, y0, x1, y1],
            Shape::Circle { centre: [x, y], radius: r } => [x - r, y - r, x + r, y + r].map(cent),
        }
    }

    /// True for a point inside, or on the edge.
    pub fn contains(&self, p: Pt) -> bool {
        match *self {
            Shape::Box([[x0, y0], [x1, y1]]) => g::box_contains([x0, y0, x1, y1], p, 1e-9),
            Shape::Circle { centre, radius } => dist(centre, p) <= radius + 1e-9,
        }
    }

    /// The grab handles, named by compass point: four corners and four sides of a box, four points on the rim of a circle.
    /// A box side shorter than `room` keeps its corner handles only, so that a small box is not buried under its handles.
    pub fn handles(&self, room: f64) -> Vec<(Handle, Pt)> {
        use Handle::{E, N, Ne, Nw, S, Se, Sw, W};
        match *self {
            Shape::Box([[x0, y0], [x1, y1]]) => {
                let (xm, ym) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                let all = [(Sw, [x0, y0]), (S, [xm, y0]), (Se, [x1, y0]), (E, [x1, ym]), (Ne, [x1, y1]), (N, [xm, y1]), (Nw, [x0, y1]), (W, [x0, ym])];
                let fits = |handle| match handle {
                    N | S => x1 - x0 >= room,
                    E | W => y1 - y0 >= room,
                    _ => true,
                };
                all.into_iter().filter(|&(handle, _)| fits(handle)).collect()
            }
            Shape::Circle { centre: [x, y], radius: r } => vec![(E, [x + r, y]), (N, [x, y + r]), (W, [x - r, y]), (S, [x, y - r])],
        }
    }

    /// The nearest handle within `slack` of a point.
    pub fn handle_at(&self, p: Pt, slack: f64, room: f64) -> Option<Handle> {
        let near = self.handles(room).into_iter().filter(|(_, q)| (q[0] - p[0]).abs() <= slack && (q[1] - p[1]).abs() <= slack);
        min_by(near, |(_, q)| dist(*q, p)).map(|(handle, _)| handle)
    }

    /// The shape after one of its handles is dragged to `p`: a box side moves one edge, a corner two; a circle keeps its
    /// centre. Nothing gets smaller than [`LEAST_MM`]: the edge being dragged stops short of the one opposite.
    #[must_use]
    pub fn reshaped(&self, handle: Handle, p: Pt) -> Shape {
        match *self {
            Shape::Box([[mut x0, mut y0], [mut x1, mut y1]]) => {
                if handle.west() {
                    x0 = p[0].min(x1 - LEAST_MM);
                } else if handle.east() {
                    x1 = p[0].max(x0 + LEAST_MM);
                }
                if handle.south() {
                    y0 = p[1].min(y1 - LEAST_MM);
                } else if handle.north() {
                    y1 = p[1].max(y0 + LEAST_MM);
                }
                Shape::boxed([x0, y0], [x1, y1])
            }
            Shape::Circle { centre, .. } => Shape::circle(centre, dist(centre, p).max(LEAST_MM)),
        }
    }

    #[must_use]
    pub fn shifted(&self, dx: f64, dy: f64) -> Shape {
        let by = |p: Pt| [p[0] + dx, p[1] + dy];
        match *self {
            Shape::Box([a, b]) => Shape::boxed(by(a), by(b)),
            Shape::Circle { centre, radius } => Shape::circle(by(centre), radius),
        }
    }
}

/// A press and release this close together is a click, not a drag.
pub fn is_click(start: Pt, end: Pt, limit: f64) -> bool {
    dist(start, end) < limit
}

/// Which rule a drag means, the way CAD programs have it: a box dragged left to right is a window (only what lies entirely
/// inside is taken), right to left it is crossing (everything it touches). A circle has no direction: it is a window.
/// Holding Alt gives the other rule.
pub fn drag_rule(circle: bool, start: Pt, end: Pt, alt: bool) -> Rule {
    let rule = if circle || end[0] >= start[0] { Rule::Window } else { Rule::Crossing };
    if alt { rule.other() } else { rule }
}
