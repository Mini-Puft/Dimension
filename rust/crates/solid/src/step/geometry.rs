//! Points, frames, curves and surfaces of a STEP file, in millimetres and radians.

use std::sync::Arc;

use super::exchange::{Exchange, Id, Record, Value};
use crate::curve::Curve;
use crate::math::*;
use crate::spline::{Knots, Pole, SplineCurve, SplineSurface, pole};
use crate::surface::Surface;

/// How many millimetres and radians the numbers of a representation stand for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Units {
    pub length: f64,
    pub angle: f64,
}

impl Units {
    pub const PLAIN: Units = Units { length: 1.0, angle: 1.0 };

    /// The units of a representation context.
    pub fn of_context(file: &Exchange, context: Id) -> Units {
        let mut units = Units::PLAIN;
        let Some(assigned) = file.get(context).and_then(|r| r.part("GLOBAL_UNIT_ASSIGNED_CONTEXT")).and_then(|v| v.first()) else { return units };
        for id in assigned.references() {
            let Some(unit) = file.get(id) else { continue };
            if unit.is("LENGTH_UNIT") {
                units.length = factor(file, unit, 0).map_or(1.0, |k| k * 1000.0);
            } else if unit.is("PLANE_ANGLE_UNIT") {
                units.angle = factor(file, unit, 0).unwrap_or(1.0);
            }
        }
        units
    }
}

/// How many metres (or radians) a unit has.
fn factor(file: &Exchange, unit: &Record, depth: usize) -> Option<f64> {
    if let Some(si) = unit.part("SI_UNIT") {
        let power = match si.first()?.word().unwrap_or("") {
            "EXA" => 18,
            "PETA" => 15,
            "TERA" => 12,
            "GIGA" => 9,
            "MEGA" => 6,
            "KILO" => 3,
            "HECTO" => 2,
            "DECA" => 1,
            "DECI" => -1,
            "CENTI" => -2,
            "MILLI" => -3,
            "MICRO" => -6,
            "NANO" => -9,
            "PICO" => -12,
            _ => 0,
        };
        return Some(10f64.powi(power));
    }
    // One such unit is so many of another one.
    let measure = file.get(unit.part("CONVERSION_BASED_UNIT")?.get(1)?.reference()?)?;
    let values = &measure.parts.iter().find(|p| p.1.len() == 2)?.1;
    let base = file.get(values[1].reference()?)?;
    (depth < 8).then(|| factor(file, base, depth + 1)).flatten().map(|k| k * values[0].number().unwrap_or(1.0))
}

#[derive(Clone, Copy)]
pub struct Geometry<'a> {
    pub file: &'a Exchange,
    pub units: Units,
}

impl Geometry<'_> {
    fn values(&self, id: Id, keyword: &str) -> Option<&[Value]> {
        self.file.get(id)?.part(keyword)
    }

    fn length(&self, v: Option<&Value>) -> Option<f64> {
        Some(v?.number()? * self.units.length)
    }

    pub fn point(&self, id: Id) -> Option<Vec3> {
        let c = self.values(id, "CARTESIAN_POINT")?.get(1)?.list()?;
        let at = |i: usize| c.get(i).map_or(Some(0.0), Value::number).map(|v| v * self.units.length);
        Some([at(0)?, at(1)?, at(2)?])
    }

    pub fn direction(&self, id: Id) -> Option<Vec3> {
        let c = self.values(id, "DIRECTION")?.get(1)?.list()?;
        let at = |i: usize| c.get(i).map_or(Some(0.0), Value::number);
        unit([at(0)?, at(1)?, at(2)?])
    }

    /// A point, an axis or a full placement, as far as given.
    pub fn frame(&self, id: Id) -> Option<Frame> {
        let r = self.file.get(id)?;
        let v = r.part("AXIS2_PLACEMENT_3D").or_else(|| r.part("AXIS1_PLACEMENT"))?;
        let dir = |i: usize| v.get(i).and_then(Value::reference).and_then(|d| self.direction(d));
        let o = self.point(v.get(1)?.reference()?)?;
        let z = dir(2).unwrap_or([0.0, 0.0, 1.0]);
        Some(Frame::new(o, z, dir(3)))
    }

    pub fn curve(&self, id: Id) -> Option<Curve> {
        self.curve_within(id, 0)
    }

    fn curve_within(&self, id: Id, depth: usize) -> Option<Curve> {
        let r = self.file.get(id)?;
        if depth > 16 {
            return None;
        }
        let v = &r.parts[0].1;
        let placed = || self.frame(v.get(1)?.reference()?);
        Some(match r.keyword() {
            "LINE" => {
                let vector = self.values(v.get(2)?.reference()?, "VECTOR")?;
                Curve::Line { origin: self.point(v.get(1)?.reference()?)?, dir: self.direction(vector.get(1)?.reference()?)? }
            }
            "CIRCLE" => Curve::Circle { frame: placed()?, radius: self.length(v.get(2))? },
            "ELLIPSE" => {
                let (a, b, f) = (self.length(v.get(2))?, self.length(v.get(3))?, placed()?);
                // The first half axis is to be the longer one.
                if a >= b { Curve::Ellipse { frame: f, major: a, minor: b } } else { Curve::Ellipse { frame: Frame { x: f.y, y: mul(f.x, -1.0), ..f }, major: b, minor: a } }
            }
            "PARABOLA" => Curve::Parabola { frame: placed()?, focal: self.length(v.get(2))? },
            "HYPERBOLA" => Curve::Hyperbola { frame: placed()?, major: self.length(v.get(2))?, minor: self.length(v.get(3))? },
            // The space curve counts; the curves on the surfaces are worked out from it.
            "SURFACE_CURVE" | "SEAM_CURVE" | "INTERSECTION_CURVE" | "TRIMMED_CURVE" => self.curve_within(v.get(1)?.reference()?, depth + 1)?,
            "POLYLINE" => {
                let points: Option<Vec<Vec3>> = v.get(1)?.references().map(|p| self.point(p)).collect();
                Curve::Spline(Arc::new(SplineCurve::polyline(&points?)?))
            }
            _ => Curve::Spline(Arc::new(self.spline_curve(r)?)),
        })
    }

    fn spline_curve(&self, r: &Record) -> Option<SplineCurve> {
        let simple = r.parts.len() == 1;
        // In a complex instance each part has only its own values, in a simple one they follow each other after the name.
        let base = if simple { r.parts[0].1.get(1..)? } else { r.part("B_SPLINE_CURVE")? };
        let degree = base.first()?.number()? as usize;
        let ids: Vec<Id> = base.get(1)?.references().collect();
        let own = if simple { base.get(5..).unwrap_or_default() } else { r.part("B_SPLINE_CURVE_WITH_KNOTS").unwrap_or_default() };
        let weights = r.part("RATIONAL_B_SPLINE_CURVE").and_then(|w| w.first()).map(numbers);
        let poles: Option<Vec<Pole>> = ids.iter().enumerate().map(|(i, &p)| Some(pole(self.point(p)?, weights.as_ref().map_or(Some(1.0), |w| w.get(i).copied())?))).collect();
        let poles = poles?;
        let knots = self.knots(r, degree, own.first(), own.get(1), poles.len())?;
        Some(SplineCurve { knots, poles })
    }

    fn knots(&self, r: &Record, degree: usize, multiplicities: Option<&Value>, values: Option<&Value>, poles: usize) -> Option<Knots> {
        if let (Some(m), Some(v)) = (multiplicities, values) {
            let m: Vec<usize> = numbers(m).into_iter().map(|m| m as usize).collect();
            return Knots::new(degree, &m, &numbers(v), poles);
        }
        // The kinds that leave their knots out because the kind says them all.
        if poles <= degree || degree == 0 {
            return None;
        }
        let row = |n: usize| (0..n).map(|i| i as f64).collect::<Vec<_>>();
        let any = |word: &str| r.parts.iter().any(|p| p.0.starts_with(word));
        if any("UNIFORM_") {
            let n = poles + degree + 1;
            let values: Vec<f64> = (0..n).map(|i| i as f64 - degree as f64).collect();
            Knots::new(degree, &vec![1; n], &values, poles)
        } else {
            let inner = if any("BEZIER_") { degree } else { 1 };
            let pieces = (poles - 1) / if any("BEZIER_") { degree } else { 1 };
            let count = if any("BEZIER_") { pieces + 1 } else { poles - degree + 1 };
            let mut m = vec![inner; count];
            (m[0], m[count - 1]) = (degree + 1, degree + 1);
            Knots::new(degree, &m, &row(count), poles)
        }
    }

    pub fn surface(&self, id: Id) -> Option<Surface> {
        let r = self.file.get(id)?;
        let v = &r.parts[0].1;
        let placed = || self.frame(v.get(1)?.reference()?);
        Some(match r.keyword() {
            "PLANE" => Surface::Plane { frame: placed()? },
            "CYLINDRICAL_SURFACE" => Surface::Cylinder { frame: placed()?, radius: self.length(v.get(2))? },
            "CONICAL_SURFACE" => Surface::Cone { frame: placed()?, radius: self.length(v.get(2))?, angle: v.get(3)?.number()? * self.units.angle },
            "SPHERICAL_SURFACE" => Surface::Sphere { frame: placed()?, radius: self.length(v.get(2))? },
            "TOROIDAL_SURFACE" | "DEGENERATE_TOROIDAL_SURFACE" => Surface::Torus { frame: placed()?, major: self.length(v.get(2))?, minor: self.length(v.get(3))? },
            "SURFACE_OF_LINEAR_EXTRUSION" => {
                let vector = self.values(v.get(2)?.reference()?, "VECTOR")?;
                Surface::Extrusion { curve: self.curve(v.get(1)?.reference()?)?, dir: self.direction(vector.get(1)?.reference()?)? }
            }
            "SURFACE_OF_REVOLUTION" => Surface::Revolution { curve: self.curve(v.get(1)?.reference()?)?, frame: self.frame(v.get(2)?.reference()?)? },
            "RECTANGULAR_TRIMMED_SURFACE" | "CURVE_BOUNDED_SURFACE" => self.surface(v.get(1)?.reference()?)?,
            _ => Surface::Spline(Arc::new(self.spline_surface(r)?)),
        })
    }

    fn spline_surface(&self, r: &Record) -> Option<SplineSurface> {
        let simple = r.parts.len() == 1;
        let base = if simple { r.parts[0].1.get(1..)? } else { r.part("B_SPLINE_SURFACE")? };
        let degree = |i: usize| Some(base.get(i)?.number()? as usize);
        let rows = base.get(2)?.list()?;
        let own = if simple { base.get(7..).unwrap_or_default() } else { r.part("B_SPLINE_SURFACE_WITH_KNOTS").unwrap_or_default() };
        let weights: Option<Vec<Vec<f64>>> = r.part("RATIONAL_B_SPLINE_SURFACE").and_then(|w| w.first()?.list()).map(|w| w.iter().map(numbers).collect());
        let width = rows.first()?.list()?.len();
        let mut poles = Vec::with_capacity(rows.len() * width);
        for (i, row) in rows.iter().enumerate() {
            for (j, p) in row.references().enumerate() {
                let weight = weights.as_ref().map_or(Some(1.0), |w| w.get(i)?.get(j).copied())?;
                poles.push(pole(self.point(p)?, weight));
            }
        }
        if poles.len() != rows.len() * width {
            return None;
        }
        let u = self.knots(r, degree(0)?, own.first(), own.get(2), rows.len())?;
        let v = self.knots(r, degree(1)?, own.get(1), own.get(3), width)?;
        Some(SplineSurface::new(u, v, poles))
    }

    /// What a placement or a transformation operator does to a thing described in the world frame.
    pub fn target(&self, id: Id) -> Option<(Frame, f64)> {
        if let Some(frame) = self.frame(id) {
            return Some((frame, 1.0));
        }
        let v = self.values(id, "CARTESIAN_TRANSFORMATION_OPERATOR_3D").or_else(|| self.values(id, "CARTESIAN_TRANSFORMATION_OPERATOR"))?;
        // Names and descriptions come first, in differing number: the values are found from the origin, the one point.
        let at = v.iter().position(|x| x.reference().is_some_and(|p| self.point(p).is_some()))?;
        let dir = |i: Option<usize>| i.and_then(|i| v.get(i)).and_then(Value::reference).and_then(|d| self.direction(d));
        let o = self.point(v[at].reference()?)?;
        let (x, y, z) = (dir(at.checked_sub(2)), dir(at.checked_sub(1)), dir(Some(at + 2)));
        let z = z.or_else(|| unit(cross(x?, y?))).unwrap_or([0.0, 0.0, 1.0]);
        let mut frame = Frame::new(o, z, x);
        if y.is_some_and(|y| dot(y, frame.y) < 0.0) {
            frame.y = mul(frame.y, -1.0);
        }
        Some((frame, v.get(at + 1).and_then(Value::number).unwrap_or(1.0)))
    }
}

fn numbers(list: &Value) -> Vec<f64> {
    list.list().unwrap_or_default().iter().filter_map(Value::number).collect()
}
