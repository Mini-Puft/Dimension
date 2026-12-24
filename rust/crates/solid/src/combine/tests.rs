//! Bodies whose volumes and faces are known by hand.

use std::f64::consts::{PI, TAU};

use crate::border::{Builder, Loop};
use crate::curve::Curve;
use crate::math::*;
use crate::surface::Surface;
use crate::topology::*;

const X: Vec3 = [1.0, 0.0, 0.0];
const Z: Vec3 = [0.0, 0.0, 1.0];

fn block(at: Vec3, size: Vec3) -> Shape {
    Shape::block(at, Z, X, size).unwrap()
}

fn solid(mut made: Builder, faces: Vec<FaceId>) -> Shape {
    made.shape.shells.push(Shell { faces: faces.into_iter().map(|face| FaceUse { face, flipped: false }).collect() });
    made.shape.solids.push(Solid { shells: vec![0] });
    made.shape.items.push(Item::Solid(0));
    made.shape
}

fn cylinder(o: Vec3, z: Vec3, radius: f64, height: f64) -> Shape {
    let low = Frame::new(o, z, None);
    let high = Frame { o: along(o, low.z, height), ..low };
    let mut b = Builder::default();
    let [bottom, top] = [low, high].map(|frame| {
        let curve = Curve::Circle { frame, radius };
        let v = b.vertex(curve.point(0.0));
        b.edge_between(curve, [v, v]).unwrap()
    });
    let rim = |e, against| Loop::Edges { walk: vec![(e, against)], turned: false };
    let faces = vec![
        b.face(Surface::Cylinder { frame: low, radius }, false, &[rim(bottom, false), rim(top, true)]),
        b.face(Surface::Plane { frame: low }, true, &[rim(bottom, true)]),
        b.face(Surface::Plane { frame: high }, false, &[rim(top, false)]),
    ];
    solid(b, faces)
}

fn whole(surface: Surface) -> Shape {
    let mut b = Builder::default();
    let face = b.face(surface, false, &[Loop::Point]);
    solid(b, vec![face])
}

#[track_caller]
fn check(s: &Shape, volume: f64, faces: usize) {
    assert!((s.volume() - volume).abs() < 1e-6 * volume.max(1.0), "volume {} for {volume}", s.volume());
    assert_eq!(s.faces.len(), faces);
    let mesh = s.mesh(0.05, 0.3);
    assert!(mesh.is_closed() && mesh.failed.is_empty());
}

#[test]
fn a_corner_is_taken_off_a_block() {
    let (a, b) = (block([0.0; 3], [10.0; 3]), block([6.0, 7.0, 8.0], [10.0; 3]));
    check(&a.cut(&b).unwrap(), 1000.0 - 4.0 * 3.0 * 2.0, 9);
    check(&a.common(&b).unwrap(), 24.0, 6);
    check(&a.fuse(&b).unwrap(), 2000.0 - 24.0, 12);
}

#[test]
fn a_plane_through_the_axis_halves_a_cylinder() {
    let rod = cylinder([0.0; 3], Z, 5.0, 20.0);
    check(&rod, PI * 25.0 * 20.0, 3);
    for towards in [true, false] {
        let half = rod.cut(&Shape::half_space([0.0, 0.0, 3.0], [1.0, 2.0, 0.0], 100.0, towards).unwrap()).unwrap();
        // The wall shows the seam it had, where that is left over.
        check(&half, PI * 25.0 * 10.0, half.faces.len());
        assert!((4..=5).contains(&half.faces.len()));
    }
}

#[test]
fn an_oblique_plane_halves_a_cylinder_in_its_middle() {
    let rod = cylinder([0.0; 3], Z, 5.0, 20.0);
    let half = rod.cut(&Shape::half_space([0.0, 0.0, 10.0], [1.0, 0.0, 1.0], 100.0, true).unwrap()).unwrap();
    check(&half, PI * 25.0 * 10.0, 3);
}

#[test]
fn a_plane_beside_or_on_a_part_changes_nothing() {
    let part = block([0.0; 3], [10.0, 20.0, 30.0]).cut(&cylinder([5.0, 5.0, -5.0], Z, 2.0, 50.0)).unwrap();
    for x in [10.0, 25.0] {
        let away = Shape::half_space([x, 0.0, 0.0], X, 100.0, true).unwrap();
        let left = part.cut(&away).unwrap();
        check(&left, 6000.0 - PI * 4.0 * 30.0, 7);
        let edges = |s: &Shape| s.faces.iter().map(|f| f.wires.iter().flat_map(|w| w.listed().map(|c| c.edge)).collect::<Vec<_>>()).collect::<Vec<_>>();
        assert_eq!(edges(&left), edges(&part));
        assert!(part.common(&away).unwrap().faces.is_empty());
        let all = Shape::half_space([x, 0.0, 0.0], X, 100.0, false).unwrap();
        assert!(part.cut(&all).unwrap().faces.is_empty());
    }
}

#[test]
fn a_plane_that_touches_a_cylinder_takes_nothing() {
    let rod = cylinder([0.0; 3], Z, 5.0, 20.0);
    let beside = Shape::half_space([5.0, 0.0, 0.0], X, 100.0, true).unwrap();
    assert!((rod.cut(&beside).unwrap().volume() - PI * 500.0).abs() < 1e-6);
    assert!(rod.common(&beside).unwrap().faces.is_empty());
}

#[test]
fn a_hole_is_drilled_through_a_block() {
    let part = block([0.0; 3], [20.0, 20.0, 10.0]).cut(&cylinder([8.0, 9.0, -1.0], Z, 3.0, 12.0)).unwrap();
    check(&part, 4000.0 - PI * 90.0, 7);
    // Ending in the face it comes out of.
    let part = block([0.0; 3], [20.0, 20.0, 10.0]).cut(&cylinder([8.0, 9.0, 0.0], Z, 3.0, 10.0)).unwrap();
    check(&part, 4000.0 - PI * 90.0, 7);
}

#[test]
fn equal_rods_that_cross_have_the_known_common_part() {
    let (a, b) = (cylinder([0.0, 0.0, -10.0], Z, 3.0, 20.0), cylinder([-10.0, 0.0, 0.0], X, 3.0, 20.0));
    let common = a.common(&b).unwrap();
    assert!((common.volume() - 16.0 / 3.0 * 27.0).abs() < 1e-4);
    assert!(common.mesh(0.05, 0.3).is_closed());
    assert!((a.fuse(&b).unwrap().volume() - (2.0 * PI * 180.0 - 144.0)).abs() < 1e-4);
}

#[test]
fn a_ball_loses_a_cap() {
    let ball = whole(Surface::Sphere { frame: Frame::WORLD, radius: 6.0 });
    let cap = |h: f64| PI * h * h * (18.0 - h) / 3.0;
    for direction in [Z, X, [0.6, 0.0, 0.8]] {
        let tool = Shape::half_space(mul(direction, 4.0), direction, 50.0, true).unwrap();
        assert!((ball.common(&tool).unwrap().volume() - cap(2.0)).abs() < 1e-5);
        assert!((ball.cut(&tool).unwrap().volume() - (4.0 / 3.0 * PI * 216.0 - cap(2.0))).abs() < 1e-5);
    }
}

#[test]
fn a_plane_that_touches_a_ring_inside_cuts_a_figure_of_eight() {
    let ring = whole(Surface::Torus { frame: Frame::WORLD, major: 10.0, minor: 4.0 });
    let volume = TAU * PI * 10.0 * 16.0;
    let tool = Shape::half_space([6.0, 0.0, 0.0], X, 100.0, true).unwrap();
    let (left, taken) = (ring.cut(&tool).unwrap(), ring.common(&tool).unwrap());
    assert!((left.volume() + taken.volume() - volume).abs() < 1e-6 * volume);
    assert!(taken.volume() > 100.0 && left.mesh(0.05, 0.3).is_closed() && taken.mesh(0.05, 0.3).is_closed());
}

#[test]
fn blocks_side_by_side_become_one() {
    let made = block([0.0; 3], [10.0; 3]).fuse(&block([10.0, 0.0, 0.0], [5.0, 10.0, 10.0])).unwrap();
    check(&made, 1500.0, 6);
    assert_eq!(made.edges.len(), 12);
}

#[test]
fn halves_of_a_rod_become_the_rod_again() {
    let rod = cylinder([0.0; 3], Z, 5.0, 20.0);
    let half = |towards| rod.common(&Shape::half_space([0.0; 3], [0.0, 1.0, 0.0], 100.0, towards).unwrap()).unwrap();
    let made = half(true).fuse(&half(false)).unwrap();
    check(&made, PI * 500.0, 3);
    assert_eq!(made.edges.len(), 3);
}

#[test]
fn parts_of_an_assembly_stay_apart() {
    let pair = Shape::compound(&[block([0.0; 3], [10.0; 3]), block([0.0, 0.0, 10.0], [10.0; 3])]);
    let other = Shape::compound(&[block([10.0, 0.0, 0.0], [10.0; 3]), block([10.0, 20.0, 0.0], [10.0; 3])]);
    let made = pair.fuse(&other).unwrap();
    assert_eq!(made.solid_count(), 3);
    assert!((made.volume() - 4000.0).abs() < 1e-9);
    assert!((made.solid(0).unwrap().volume() - 2000.0).abs() < 1e-9);
}

#[test]
fn a_block_without_size_is_refused() {
    assert!(Shape::block([0.0; 3], Z, X, [1.0, 0.0, 1.0]).is_err());
    assert!(Shape::block([0.0; 3], [0.0; 3], X, [1.0; 3]).is_err());
}

#[test]
fn faces_that_the_shell_turns_over_count_as_turned() {
    let mut a = block([0.0; 3], [10.0; 3]);
    // The same block, written the other way: every second face looks inwards and is used turned over.
    for u in a.shells[0].faces.iter_mut().step_by(2) {
        u.flipped = true;
        a.faces[u.face].reversed ^= true;
    }
    assert!((a.volume() - 1000.0).abs() < 1e-9);
    let b = block([6.0, 7.0, 8.0], [10.0; 3]);
    check(&a.cut(&b).unwrap(), 1000.0 - 4.0 * 3.0 * 2.0, 9);
    check(&b.cut(&a).unwrap(), 1000.0 - 4.0 * 3.0 * 2.0, 9);
}

#[test]
fn cylinders_and_cones_written_as_turned_lines_are_cut_as_such() {
    // A blunt pencil: a cylinder of radius 3, 10 high, with a cone on it that would end 4 higher and is cut off at half.
    let world = Frame::WORLD;
    let at = |height: f64| Frame { o: [0.0, 0.0, height], ..world };
    let mut b = Builder::default();
    let [low, high, end] = [(0.0, 3.0), (10.0, 3.0), (12.0, 1.5)].map(|(height, radius)| {
        let curve = Curve::Circle { frame: at(height), radius };
        let v = b.vertex(curve.point(0.0));
        b.edge_between(curve, [v, v]).unwrap()
    });
    let rim = |e, against| Loop::Edges { walk: vec![(e, against)], turned: false };
    let wall = Surface::Revolution { curve: Curve::Line { origin: [3.0, 0.0, 0.0], dir: Z }, frame: world };
    let point = Surface::Revolution { curve: Curve::Line { origin: [3.0, 0.0, 10.0], dir: [-0.6, 0.0, 0.8] }, frame: world };
    let faces = vec![
        b.face(wall, false, &[rim(low, false), rim(high, true)]),
        b.face(point, false, &[rim(high, false), rim(end, true)]),
        b.face(Surface::Plane { frame: at(12.0) }, false, &[rim(end, false)]),
        b.face(Surface::Plane { frame: world }, true, &[rim(low, true)]),
    ];
    let pencil = solid(b, faces);
    let whole = PI * 9.0 * 10.0 + PI * 9.0 * 4.0 / 3.0 * (1.0 - 0.125);
    assert!((pencil.volume() - whole).abs() < 1e-9 * whole);
    for (at, normal) in [([0.0, 0.7, 0.0], [0.0, 1.0, 0.0]), ([0.0, 0.0, 11.0], Z), ([0.5, 0.0, 5.0], [1.0, 0.0, 0.3])] {
        let tool = Shape::half_space(at, normal, 100.0, true).unwrap();
        let (left, taken) = (pencil.cut(&tool).unwrap(), pencil.common(&tool).unwrap());
        assert!((left.volume() + taken.volume() - whole).abs() < 1e-6 * whole);
        assert!(left.mesh(0.05, 0.3).is_closed() && taken.mesh(0.05, 0.3).is_closed());
    }
}

/// Files may write a corner some thousandths off its edges. A plane that passes as closely by it meets an edge both
/// there and at the corner, which must count as one.
#[test]
fn planes_right_beside_a_corner_that_is_written_loosely() {
    let mut block = Shape::block([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [30.0, 20.0, 10.0]).unwrap();
    let corner = block.vertices.iter().position(|v| dist(*v, [30.0, 20.0, 10.0]) < 1e-9).unwrap();
    block.vertices[corner] = add(block.vertices[corner], [0.002, -0.001, 0.0015]);
    for n in [[0.8, 0.6, 0.0], [0.48, 0.6, 0.64], [-0.8, 0.6, 0.0], [0.05, 0.03, 0.998_3]] {
        let n = unit(n).unwrap();
        for k in -40..=40 {
            let at = along([30.0, 20.0, 10.0], n, f64::from(k) * 2.5e-4);
            let halves = [true, false].map(|t| block.cut(&Shape::half_space(at, n, 200.0, t).unwrap()));
            let sum: f64 = halves.map(|h| h.unwrap_or_else(|e| panic!("{n:?} {k}: {}", e.0)).volume()).iter().sum();
            assert!((sum - 6000.0).abs() < 1.0, "{n:?} {k}: {sum}");
        }
    }
}

/// A plane that reaches a hair into a ring from above or from outside cuts off a cap that a grid of places would miss.
#[test]
fn a_small_cap_of_a_ring_is_found() {
    let ring = whole(Surface::Torus { frame: Frame::WORLD, major: 30.0, minor: 4.0 });
    let volume = TAU * PI * 30.0 * 16.0;
    for depth in [1e-5, 1e-4, 1e-3, 0.02] {
        for turn in [0.0f64, 0.37, 2.9] {
            // From outside: a cap of the depth d is an elliptic bowl with the area 2 pi d sqrt(R r), and half that times d.
            let n = [turn.cos(), turn.sin(), 0.0];
            let tool = Shape::half_space(along([0.0; 3], n, 34.0 - depth), n, 100.0, true).unwrap();
            let (left, cap) = (ring.cut(&tool).unwrap(), ring.common(&tool).unwrap());
            let wanted = PI * depth * depth * (34.0f64 * 4.0).sqrt();
            assert!((left.volume() + cap.volume() - volume).abs() < 1e-7 * volume, "{depth} {turn}");
            // A cap smaller than anything that can be seen may be left on.
            assert!((cap.volume() - wanted).abs() < 0.02 * wanted || (depth < 5e-5 && cap.volume() == 0.0), "{depth} {turn}: {} for {wanted}", cap.volume());
        }
    }
}

/// The corners of files may lie some thousandths off. Where an edge meets the plane at a flat angle, that moves the
/// crossing by many times as much. So close to a corner a cut may be refused, but it is never wrong; 0.005 mm
/// away from every corner it always succeeds.
#[test]
fn a_loose_corner_met_at_a_flat_angle_never_spoils_a_cut() {
    let mut block = block([0.0; 3], [30.0, 20.0, 10.0]);
    for (k, v) in block.vertices.iter_mut().enumerate() {
        let off = |n: usize| if (k >> n) & 1 == 0 { 0.0015 } else { -0.001 };
        *v = add(*v, [off(0), off(1), off(2)]);
    }
    let (mut refused, mut asked) = (0, 0);
    for slope in [0.002, 0.01, 0.05] {
        for n in [[slope, 0.0, 1.0], [slope, -slope * 0.7, 1.0], [-slope, slope * 2.0, 1.0]] {
            let n = unit(n).unwrap();
            let halves = |off: f64| [true, false].map(|t| block.cut(&Shape::half_space(add([30.0, 20.0, 10.0], [0.0, 0.0, off]), n, 200.0, t).unwrap()).map(|h| h.volume()));
            for k in -30..=30 {
                asked += 1;
                match halves(f64::from(k) * 1e-4) {
                    [Ok(a), Ok(b)] => assert!((a + b - 6000.0).abs() < 1.5, "{n:?} {k}: {a} and {b}"),
                    _ => refused += 1,
                }
                let off = f64::from(k) * 1e-3;
                if block.vertices.iter().any(|v| dot(sub(*v, [30.0, 20.0, 10.0 + off]), n).abs() < 0.005) {
                    continue;
                }
                let [Ok(a), Ok(b)] = halves(off) else { panic!("{n:?} {off}") };
                assert!((a + b - 6000.0).abs() < 1.5, "{n:?} {off}: {a} and {b}");
            }
        }
    }
    assert!(refused * 8 < asked, "{refused} of {asked}");
}

/// The last look at a cut: pieces that are not the whole face are no result.
#[test]
fn pieces_have_to_fill_their_face() {
    let (whole, part) = (block([0.0; 3], [10.0; 3]), block([0.0; 3], [10.0, 6.0, 10.0]));
    // The face at x = 0 or x = 10: 100 mm2 whole, 60 in the shorter block.
    let side = (0..6).find(|&f| (part.signed_area(f) - 60.0).abs() < 1e-9 && (whole.signed_area(f) - 100.0).abs() < 1e-9).unwrap();
    assert!(super::select::pieces_fill(&whole, side, &whole, &[side]));
    assert!(!super::select::pieces_fill(&whole, side, &part, &[side]));
    assert!(!super::select::pieces_fill(&whole, side, &whole, &[side, side]));
    assert!(!super::select::pieces_fill(&whole, side, &whole, &[]));
}
