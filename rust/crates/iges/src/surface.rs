//! Surfaces, with the parameters that STEP and `dimension-solid` give them.

use std::f64::consts::{FRAC_PI_2, TAU};

use crate::curve::Curve;
use crate::maths::*;
use crate::spline::{Knots, Patch, place, pole};

#[derive(Debug, Clone, PartialEq)]
pub enum Surface {
    Plane { frame: Frame },
    Cylinder { frame: Frame, radius: f64 },
    /// `radius` where the frame sits; the angle is half of the opening.
    Cone { frame: Frame, radius: f64, angle: f64 },
    Sphere { frame: Frame, radius: f64 },
    Torus { frame: Frame, major: f64, minor: f64 },
    /// u along the curve, v along `way`; the surface ends where these end.
    Swept { curve: Curve, way: V3 },
    /// u round the axis of the frame from where the curve is, v along the curve.
    Turned { curve: Curve, frame: Frame, angle: f64 },
    Free(Patch),
}

/// The point turned about the axis of the frame.
fn turned(frame: &Frame, p: V3, by: f64) -> V3 {
    let q = frame.local(p);
    let (s, c) = by.sin_cos();
    frame.point([q[0] * c - q[1] * s, q[0] * s + q[1] * c, q[2]])
}

/// The movement that turns everything about the axis of the frame.
pub fn turning(frame: &Frame, by: f64) -> Move {
    let columns = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|e| sub(turned(frame, add(frame.o, e), by), frame.o));
    let turn = Move { rows: std::array::from_fn(|i| columns.map(|c| c[i])), shift: [0.0; 3] };
    Move { shift: sub(frame.o, turn.vector(frame.o)), ..turn }
}

/// The digits of a file end before a profile quite reaches the axis, or behind it. There a tip is meant, and its ends are
/// put on the axis.
fn up_to_axis(mut curve: Curve, axis: &Frame) -> Curve {
    if let Curve::Spline(s) = &mut curve {
        let last = s.poles.len() - 1;
        for i in [0, last] {
            let p = place(s.poles[i]);
            let [x, y, z] = axis.local(p);
            if x.hypot(y) < 1e-4 {
                s.poles[i] = pole(axis.point([0.0, 0.0, z]), s.poles[i][3]);
            }
        }
    }
    curve
}

impl Surface {
    pub fn point(&self, uv: V2) -> V3 {
        let [u, v] = uv;
        let ring = |f: &Frame, r: f64, h: f64| f.point([r * u.cos(), r * u.sin(), h]);
        match self {
            Surface::Plane { frame } => frame.point([u, v, 0.0]),
            Surface::Cylinder { frame, radius } => ring(frame, *radius, v),
            Surface::Cone { frame, radius, angle } => ring(frame, radius + v * angle.sin(), v * angle.cos()),
            Surface::Sphere { frame, radius } => ring(frame, radius * v.cos(), radius * v.sin()),
            Surface::Torus { frame, major, minor } => ring(frame, major + minor * v.cos(), minor * v.sin()),
            Surface::Swept { curve, way } => along(curve.point(u), *way, v),
            Surface::Turned { curve, frame, .. } => turned(frame, curve.point(v), u),
            Surface::Free(p) => p.point(uv),
        }
    }

    /// The parameter rectangle, where the surface has ends of its own.
    pub fn domain(&self) -> Option<[[f64; 2]; 2]> {
        Some(match self {
            Surface::Plane { .. } | Surface::Cylinder { .. } | Surface::Cone { .. } => return None,
            Surface::Sphere { .. } => [[0.0, TAU], [-FRAC_PI_2, FRAC_PI_2]],
            Surface::Torus { .. } => [[0.0, TAU], [0.0, TAU]],
            Surface::Swept { curve, .. } => [curve.range(), [0.0, 1.0]],
            Surface::Turned { curve, angle, .. } => [[0.0, *angle], curve.range()],
            Surface::Free(p) => [p.u.domain(), p.v.domain()],
        })
    }

    /// The curve on the surface with u (axis 0) or v (axis 1) fixed, over the whole of the other one.
    pub fn line_at(&self, axis: usize, at: f64) -> Option<Curve> {
        Some(match self {
            Surface::Swept { curve, way } if axis == 0 => {
                let from = curve.point(at);
                Curve::Line { from, to: add(from, *way) }
            }
            Surface::Swept { curve, way } => curve.moved(&Move { shift: mul(*way, at), ..Move::NONE })?,
            Surface::Turned { curve, frame, .. } if axis == 0 => curve.moved(&turning(frame, at))?,
            Surface::Turned { curve, frame, angle } => {
                let q = frame.local(curve.point(at));
                let radius = q[0].hypot(q[1]);
                let out = sub(frame.point([q[0], q[1], 0.0]), frame.o);
                let round = Frame::new(frame.point([0.0, 0.0, q[2]]), frame.z(), Some(out))?;
                Curve::Round { frame: round, major: radius, minor: radius, range: [0.0, *angle] }
            }
            Surface::Free(p) => Curve::Spline(p.line_at(axis, at)),
            _ => return None,
        })
    }

    pub fn moved(&self, by: &Move) -> Option<Surface> {
        match self {
            Surface::Free(p) => return Some(Surface::Free(p.moved(by))),
            Surface::Swept { curve, way } => return Some(Surface::Swept { curve: curve.moved(by)?, way: by.vector(*way) }),
            _ => {}
        }
        let k = by.scale()?;
        // The axis of a round surface keeps its image, whether the matrix mirrors or not.
        let upright = |f: &Frame| Frame::new(by.point(f.o), by.vector(f.z()), Some(by.vector(f.x)));
        Some(match self {
            Surface::Plane { frame } => Surface::Plane { frame: by.frame(frame)? },
            Surface::Cylinder { frame, radius } => Surface::Cylinder { frame: upright(frame)?, radius: radius * k },
            Surface::Cone { frame, radius, angle } => Surface::Cone { frame: upright(frame)?, radius: radius * k, angle: *angle },
            Surface::Sphere { frame, radius } => Surface::Sphere { frame: upright(frame)?, radius: radius * k },
            Surface::Torus { frame, major, minor } => Surface::Torus { frame: upright(frame)?, major: major * k, minor: minor * k },
            Surface::Turned { curve, frame, angle } => {
                let frame = by.frame(frame)?;
                Surface::Turned { curve: up_to_axis(curve.moved(by)?, &frame), frame, angle: *angle }
            }
            Surface::Swept { .. } | Surface::Free(_) => return None,
        })
    }

    /// The same points with the normal on the other side; not for planes and the round surfaces of a solid, which are
    /// known by their frames.
    pub fn opposite(&self) -> Option<Surface> {
        Some(match self {
            Surface::Swept { curve, way } => Surface::Swept { curve: curve.clone(), way: mul(*way, -1.0) },
            Surface::Turned { curve, frame, angle } => Surface::Turned { curve: curve.clone(), frame: Frame { y: mul(frame.y, -1.0), ..*frame }, angle: *angle },
            Surface::Free(p) => Surface::Free(p.reversed()),
            _ => return None,
        })
    }

    /// Whether a seam alone can be the border of a face on this surface: it is a skin without an end, like a ball.
    pub fn is_closed(&self) -> bool {
        match self {
            Surface::Sphere { .. } | Surface::Torus { .. } => true,
            Surface::Turned { curve, frame, .. } => {
                let on_axis = |p: V3| frame.local(p)[0].hypot(frame.local(p)[1]) < 1e-4;
                self.finder().periods[1].is_some() || curve.ends().into_iter().all(on_axis)
            }
            Surface::Free(p) => p.closed().contains(&true),
            _ => false,
        }
    }

    pub fn finder(&self) -> Finder<'_> {
        let fine = |stops: Vec<f64>| -> Vec<f64> {
            let mut all: Vec<f64> = stops.windows(2).flat_map(|w| (0..4).map(|k| w[0] + (w[1] - w[0]) * k as f64 / 4.0).collect::<Vec<_>>()).collect();
            all.extend(stops.last());
            all
        };
        let round = |curve: &Curve| {
            let ([a, b], [p, q]) = (curve.range(), curve.ends());
            (dist(p, q) < 1e-6).then_some(b - a)
        };
        let (mut grid, mut periods) = (Vec::new(), [None; 2]);
        match self {
            Surface::Plane { .. } => {}
            Surface::Cylinder { .. } | Surface::Cone { .. } | Surface::Sphere { .. } => periods[0] = Some(TAU),
            Surface::Torus { .. } => periods = [Some(TAU); 2],
            Surface::Swept { curve, .. } => {
                grid = fine(curve.stops()).into_iter().map(|t| ([t, 0.0], curve.point(t))).collect();
                periods[0] = round(curve);
            }
            Surface::Turned { curve, .. } => {
                grid = fine(curve.stops()).into_iter().map(|t| ([0.0, t], curve.point(t))).collect();
                periods = [Some(TAU), round(curve)];
            }
            Surface::Free(p) => {
                let (us, vs) = (fine(p.u.stops()), fine(p.v.stops()));
                grid = us.iter().flat_map(|&u| vs.iter().map(move |&v| ([u, v], p.point([u, v])))).collect();
                let whole = |k: &Knots| k.domain()[1] - k.domain()[0];
                let closed = p.closed();
                periods = [closed[0].then(|| whole(&p.u)), closed[1].then(|| whole(&p.v))];
            }
        }
        Finder { surface: self, grid, periods }
    }
}

/// Finds the parameters of points on one surface, good enough to tell which way a border runs.
pub struct Finder<'a> {
    surface: &'a Surface,
    /// Points of the surface or of its profile, to start from.
    grid: Vec<(V2, V3)>,
    pub periods: [Option<f64>; 2],
}

impl Finder<'_> {
    fn find(&self, p: V3, near: Option<V2>) -> V2 {
        let angle = |x: f64, y: f64| y.atan2(x).rem_euclid(TAU);
        match self.surface {
            Surface::Plane { frame } => {
                let q = frame.local(p);
                [q[0], q[1]]
            }
            Surface::Cylinder { frame, .. } => {
                let q = frame.local(p);
                [angle(q[0], q[1]), q[2]]
            }
            Surface::Cone { frame, radius, angle: half } => {
                let q = frame.local(p);
                [angle(q[0], q[1]), (q[0].hypot(q[1]) - radius) * half.sin() + q[2] * half.cos()]
            }
            Surface::Sphere { frame, .. } => {
                let q = frame.local(p);
                [angle(q[0], q[1]), q[2].atan2(q[0].hypot(q[1]))]
            }
            Surface::Torus { frame, major, .. } => {
                let q = frame.local(p);
                [angle(q[0], q[1]), angle(q[0].hypot(q[1]) - major, q[2])]
            }
            Surface::Swept { curve, way } => {
                let w = unit(*way).unwrap_or([0.0, 0.0, 1.0]);
                let u = self.on_profile(curve, 0, |c| {
                    let d = sub(p, c);
                    norm(along(d, w, -dot(d, w)))
                });
                [u, dot(sub(p, curve.point(u)), *way) / dot(*way, *way).max(1e-300)]
            }
            Surface::Turned { curve, frame, .. } => {
                let q = frame.local(p);
                let (r, h) = (q[0].hypot(q[1]), q[2]);
                let v = self.on_profile(curve, 1, |c| {
                    let c = frame.local(c);
                    (c[0].hypot(c[1]) - r).hypot(c[2] - h)
                });
                let c = frame.local(curve.point(v));
                [(q[1].atan2(q[0]) - c[1].atan2(c[0])).rem_euclid(TAU), v]
            }
            Surface::Free(patch) => {
                let mut best = near.map_or((f64::INFINITY, [0.0; 2]), |n| self.walk(patch, p, n));
                if best.0 > 1e-3 {
                    let start = self.grid.iter().min_by(|a, b| dist(a.1, p).total_cmp(&dist(b.1, p)));
                    if let Some(found) = start.map(|s| self.walk(patch, p, s.0)).filter(|f| f.0 < best.0) {
                        best = found;
                    }
                }
                best.1
            }
        }
    }

    /// The place on the profile where `off` is least.
    fn on_profile(&self, curve: &Curve, axis: usize, off: impl Fn(V3) -> f64) -> f64 {
        let Some(i) = (0..self.grid.len()).min_by(|&i, &j| off(self.grid[i].1).total_cmp(&off(self.grid[j].1))) else { return 0.0 };
        let at = |i: usize| self.grid[i].0[axis];
        let (mut lo, mut hi) = (at(i.saturating_sub(1)), at((i + 1).min(self.grid.len() - 1)));
        for _ in 0..50 {
            let (a, b) = (lo + (hi - lo) * 0.382, lo + (hi - lo) * 0.618);
            if off(curve.point(a)) < off(curve.point(b)) { hi = b } else { lo = a }
        }
        (lo + hi) / 2.0
    }

    /// Steps towards `p`; how far off the end is, and where.
    fn walk(&self, patch: &Patch, p: V3, from: V2) -> (f64, V2) {
        let domain = [patch.u.domain(), patch.v.domain()];
        let mut uv: V2 = std::array::from_fn(|k| match self.periods[k] {
            Some(period) => domain[k][0] + (from[k] - domain[k][0]).rem_euclid(period),
            None => from[k],
        });
        let mut best = (f64::INFINITY, uv);
        for _ in 0..30 {
            let (q, du, dv) = patch.d1(uv);
            let r = sub(p, q);
            if norm(r) < best.0 {
                best = (norm(r), uv);
            }
            let (a, b, c) = (dot(du, du), dot(du, dv), dot(dv, dv));
            let (f, g) = (dot(r, du), dot(r, dv));
            let det = a * c - b * b;
            let step = if det > 1e-12 * a * c { [(f * c - g * b) / det, (g * a - f * b) / det] } else { [f / a.max(1e-300), g / c.max(1e-300)] };
            let mut moved = 0.0_f64;
            for k in 0..2 {
                let [lo, hi] = domain[k];
                let to = uv[k] + step[k];
                let to = if self.periods[k].is_some() { lo + (to - lo).rem_euclid(hi - lo) } else { to.clamp(lo, hi) };
                moved = moved.max((to - uv[k]).abs() / (hi - lo));
                uv[k] = to;
            }
            if moved.is_nan() || moved < 1e-12 {
                break;
            }
        }
        best
    }

    /// How far a point lies off the surface.
    pub fn off(&self, p: V3) -> f64 {
        dist(self.surface.point(self.find(p, None)), p)
    }

    /// The walk in the parameters, across the places where a closed direction begins anew.
    fn trace(&self, walk: &[V3]) -> Vec<V2> {
        let mut all: Vec<V2> = Vec::with_capacity(walk.len());
        for &p in walk {
            let before = all.last().copied();
            let uv = self.find(p, before);
            all.push(before.map_or(uv, |b| self.brought_near(uv, b)));
        }
        all
    }

    /// Twice the area the closed walk through the points encloses in the parameters, and how often it goes round each
    /// closed direction. The points of a walk are to lie close together.
    pub fn turn(&self, walk: &[V3]) -> (f64, [i64; 2]) {
        self.enclosed(&self.trace(walk))
    }

    fn enclosed(&self, all: &[V2]) -> (f64, [i64; 2]) {
        let (Some(&first), Some(&last)) = (all.first(), all.last()) else { return (0.0, [0; 2]) };
        let end = self.brought_near(first, last);
        let rounds = std::array::from_fn(|k| self.periods[k].map_or(0, |p| ((end[k] - first[k]) / p).round() as i64));
        let area = (0..all.len()).map(|i| (all[i], all[(i + 1) % all.len()])).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum();
        (area, rounds)
    }

    /// Whether a closed walk runs there and back in one place.
    pub fn is_seam(&self, walk: &[V3]) -> bool {
        let all = self.trace(walk);
        let size = all.iter().flat_map(|p| [0, 1].map(|k| (p[k] - all[0][k]).abs())).fold(0.0, f64::max);
        let (area, rounds) = self.enclosed(&all);
        rounds == [0; 2] && area.abs() <= size * size * 1e-9
    }

    fn brought_near(&self, uv: V2, to: V2) -> V2 {
        std::array::from_fn(|k| self.periods[k].map_or(uv[k], |p| uv[k] + ((to[k] - uv[k]) / p).round() * p))
    }

    /// The second parameter of a point, for telling the two rims of a tube apart.
    pub fn height(&self, p: V3, axis: usize) -> f64 {
        self.find(p, None)[axis]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spline::Spline;

    #[test]
    fn borders_turn_the_right_way() {
        let frame = Frame::new([1.0, 2.0, 3.0], [0.2, 0.3, 1.0], None).unwrap();
        let profile = Curve::Line { from: frame.point([3.0, 0.0, 0.0]), to: frame.point([5.0, 0.0, 6.0]) };
        let bow = Spline::broken_line(&[[0.0, 0.0, 0.0], [2.0, 1.0, 0.0], [4.0, 0.0, 0.0]]).unwrap();
        let all = [
            Surface::Plane { frame },
            Surface::Cylinder { frame, radius: 4.0 },
            Surface::Cone { frame, radius: 4.0, angle: 0.3 },
            Surface::Sphere { frame, radius: 5.0 },
            Surface::Torus { frame, major: 9.0, minor: 2.0 },
            Surface::Swept { curve: Curve::Spline(bow.clone()), way: [0.0, 0.0, 5.0] },
            Surface::Turned { curve: profile, frame, angle: TAU },
            Surface::Free(Patch::ruled(&bow, &bow.moved(&Move { shift: [0.0, 1.0, 5.0], ..Move::NONE })).unwrap()),
        ];
        for s in &all {
            // Across the place where the angle begins, if there is one.
            let middle = if s.finder().periods[0] == Some(TAU) { 0.0 } else { 0.5 };
            let walk: Vec<V3> = (0..24).map(|k| (k as f64 / 24.0 * TAU).sin_cos()).map(|(y, x)| s.point([middle + 0.3 * x, 0.5 + 0.3 * y])).collect();
            let (area, rounds) = s.finder().turn(&walk);
            assert!(area > 0.0 && rounds == [0, 0], "{s:?}");
        }
    }

    #[test]
    fn lines_on_surfaces_lie_on_them() {
        let frame = Frame::new([1.0, 2.0, 3.0], [0.2, 0.3, 1.0], None).unwrap();
        let s = Surface::Turned { curve: Curve::Line { from: frame.point([3.0, 0.0, 0.0]), to: frame.point([5.0, 1.0, 6.0]) }, frame, angle: 4.0 };
        assert!(dist(s.line_at(0, 1.3).unwrap().point(0.4), s.point([1.3, 0.4])) < 1e-12);
        assert!(dist(s.line_at(1, 0.4).unwrap().point(1.3), s.point([1.3, 0.4])) < 1e-12);
    }
}
