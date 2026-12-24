//! What the placement engine produces for one annotation.

use dimension_geom::geom2d::{self as g, Box2, Pt};
use serde_json::Value;

use crate::style::{Style, words};
use crate::textblock::PlacedText;
use crate::{Error, Map};

/// A stored or requested feature cannot be found in its view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unresolved(pub String);

impl std::fmt::Display for Unresolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unresolved {}

impl From<Unresolved> for Error {
    fn from(e: Unresolved) -> Self {
        Error(e.0)
    }
}

words! {
    /// What a line is, which decides its layer, weight and line type.
    Role {
        Dim = "dim",
        Ext = "ext",
        Leader = "leader",
        Frame = "frame",
        Symbol = "symbol",
        Center = "center",
        CenterSolid = "center_solid",
        Phantom = "phantom",
        Thick = "thick",
        Cut = "cut",
        HiddenThin = "hidden_thin",
        Chain = "chain",
    }
}

#[derive(Debug, Clone, Default)]
pub struct Placed {
    pub id: String,
    pub kind: String,
    pub view: Option<String>,
    pub lines: Vec<(Vec<Pt>, Role)>,
    /// Tip and direction.
    pub arrows: Vec<(Pt, Pt)>,
    pub texts: Vec<PlacedText>,
    /// Closed polygons.
    pub fills: Vec<Vec<Pt>>,
    pub value: Option<f64>,
    /// How it was placed, for the tools that move it.
    pub info: Map,
    pub problems: Vec<String>,
    /// What a DXF file needs to write it as a true dimension.
    pub dxf: Option<Value>,
}

impl Placed {
    pub fn new(id: impl Into<String>, kind: impl Into<String>, view: Option<&str>) -> Self {
        Placed { id: id.into(), kind: kind.into(), view: view.map(Into::into), ..Default::default() }
    }

    pub fn text(&self) -> String {
        self.texts.iter().map(|t| t.block.text()).collect::<Vec<_>>().join(" / ")
    }

    /// The box round its lines, lettering and arrow tips; None when it has none. Fills are not counted.
    pub fn bounds(&self) -> Option<Box2> {
        let mut points: Vec<Pt> = self.lines.iter().flat_map(|(line, _)| line).copied().collect();
        points.extend(self.texts.iter().flat_map(|t| t.polygon(0.0)));
        points.extend(self.arrows.iter().map(|(tip, _)| *tip));
        (!points.is_empty()).then(|| g::box_of(&points))
    }

    /// Every straight piece of its lines; only those of some roles when `roles` is given.
    pub fn segments<'a>(&'a self, roles: Option<&'a [Role]>) -> impl Iterator<Item = (Pt, Pt, Role)> + 'a {
        let wanted = self.lines.iter().filter(move |(_, role)| roles.is_none_or(|r| r.contains(role)));
        wanted.flat_map(|(line, role)| line.windows(2).map(|w| (w[0], w[1], *role)))
    }
}

/// The triangle of an arrowhead: its tip, then the two corners at its back.
pub fn arrow_polygon(tip: Pt, direction: Pt, style: &Style) -> [Pt; 3] {
    let d = g::unit(direction);
    let n = g::perp(d);
    let back = g::sub(tip, g::mul(d, style.arrow_len));
    let half = g::mul(n, style.arrow_w / 2.0);
    [tip, g::add(back, half), g::sub(back, half)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arrow_points_at_its_tip() {
        assert_eq!(arrow_polygon([10.0, 0.0], [2.0, 0.0], &Style::default()), [[10.0, 0.0], [7.0, 0.5], [7.0, -0.5]]);
    }

    #[test]
    fn bounds_and_segments() {
        let mut p = Placed::new("d1", "linear", Some("V1"));
        assert_eq!(p.bounds(), None);
        p.lines.push((vec![[0.0, 0.0], [5.0, 0.0], [5.0, 2.0]], Role::Dim));
        p.lines.push((vec![[0.0, 0.0], [0.0, 9.0]], Role::Ext));
        p.arrows.push(([-1.0, 0.0], [1.0, 0.0]));
        assert_eq!(p.bounds(), Some([-1.0, 0.0, 5.0, 9.0]));
        assert_eq!((p.segments(None).count(), p.segments(Some(&[Role::Dim])).count()), (3, 2));
    }
}
