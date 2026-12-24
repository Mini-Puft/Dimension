//! Shapes whose sizes follow from school geometry. The files in `data` were written for these tests.
use std::f64::consts::PI;
use std::path::Path;

use dimension_solid::{CurveKind, Place, Shape, SurfaceKind, Vec3};

fn read(name: &str) -> Shape {
    Shape::read_step(format!("{}/tests/data/{name}.step", env!("CARGO_MANIFEST_DIR")).as_ref()).unwrap()
}

#[track_caller]
fn near(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{a} for {b}");
}

#[track_caller]
fn box_is(shape: &Shape, wanted: [f64; 6]) {
    for (a, b) in shape.bbox().into_iter().zip(wanted) {
        assert!((a - b).abs() < 2e-7, "{:?} for {wanted:?}", shape.bbox());
    }
}

fn places(shape: &Shape, points: &[Vec3]) -> Vec<Place> {
    let inside = shape.classifier();
    points.iter().map(|&p| inside.place(p, 1e-6)).collect()
}

/// Every edge has two triangles, no triangle lies further off than asked, and the volume comes close.
#[track_caller]
fn mesh_is_sound(shape: &Shape, deflection: f64) {
    let mesh = shape.mesh(deflection, 0.3);
    assert!(mesh.failed.is_empty());
    assert!(mesh.is_closed());
    assert!(shape.mesh_error(&mesh) <= deflection * 1.000001);
    assert!((mesh.volume() / shape.volume() - 1.0).abs() < 0.03, "{} for {}", mesh.volume(), shape.volume());
}

#[test]
fn a_block_with_a_hollow() {
    let s = read("box_void");
    let b = s.body(1000);
    assert_eq!((b.face_count, b.edge_count, b.solids.len()), (12, 24, 1));
    near(s.volume(), 10.0 * 20.0 * 30.0 - 27.0);
    near(b.faces.iter().map(|f| f.area).sum(), 2.0 * (200.0 + 300.0 + 600.0) + 54.0);
    assert!(b.edges.iter().all(|e| e.kind == CurveKind::Line));
    box_is(&s, [0.0, 0.0, 0.0, 10.0, 20.0, 30.0]);
    let asked = places(&s, &[[1.0, 1.0, 1.0], [3.5, 3.5, 3.5], [11.0, 3.0, 3.0], [2.0, 3.0, 3.0]]);
    assert_eq!(asked, [Place::Inside, Place::Outside, Place::Outside, Place::OnSurface]);
    mesh_is_sound(&s, 0.1);
}

#[test]
fn a_cylinder_without_a_seam_in_the_file() {
    let s = read("cyl_noseam");
    let b = s.body(1000);
    assert_eq!((b.face_count, b.edge_count), (3, 3));
    // The seam has a number but is not listed.
    assert_eq!(b.edges.len(), 2);
    near(s.volume(), PI * 100.0 * 20.0);
    let side = b.faces.iter().find(|f| f.kind == SurfaceKind::Cylinder).unwrap();
    near(side.area, 2.0 * PI * 10.0 * 20.0);
    near(side.u[1] - side.u[0], 2.0 * PI);
    box_is(&s, [-10.0, -10.0, 0.0, 10.0, 10.0, 20.0]);
    mesh_is_sound(&s, 0.05);
}

#[test]
fn a_cone_up_to_its_tip_and_one_in_inches_and_degrees() {
    let s = read("cone_tip_none");
    near(s.volume(), PI * 100.0 * 20.0 / 3.0);
    assert_eq!(places(&s, &[[0.0, 0.0, 19.9], [0.1, 0.0, 19.9], [0.0, 0.0, 20.1]]), [Place::Inside, Place::Outside, Place::Outside]);
    mesh_is_sound(&s, 0.05);

    // From 1 to 2 inches of radius over 3 inches.
    let s = read("cone_deg_inch");
    near(s.volume(), PI * 3.0 * (1.0 + 2.0 + 4.0) / 3.0 * 25.4_f64.powi(3));
    box_is(&s, [-50.8, -50.8, 0.0, 50.8, 50.8, 76.2]);
}

#[test]
fn a_ball_and_a_ring_with_a_mere_point_as_boundary() {
    let s = read("ball_vloop");
    near(s.volume(), 4.0 / 3.0 * PI * 1000.0);
    near(s.body(1000).faces[0].area, 400.0 * PI);
    box_is(&s, [-9.0, -8.0, -7.0, 11.0, 12.0, 13.0]);
    assert_eq!(places(&s, &[[1.0, 2.0, 12.99], [1.0, 2.0, 13.0], [7.0, 8.0, 9.0]]), [Place::Inside, Place::OnSurface, Place::Outside]);
    mesh_is_sound(&s, 0.05);

    let s = read("ring_vloop");
    near(s.volume(), 2.0 * PI * PI * 20.0 * 25.0);
    near(s.body(1000).faces[0].area, 4.0 * PI * PI * 20.0 * 5.0);
    assert_eq!(places(&s, &[[0.0; 3], [0.0, 20.0, 4.9], [0.0, 20.0, 5.1]]), [Place::Outside, Place::Inside, Place::Outside]);
    mesh_is_sound(&s, 0.05);
}

#[test]
fn a_bored_block_and_its_loops() {
    let s = read("bore_a1_b2");
    near(s.volume(), 40.0 * 40.0 * 20.0 - PI * 100.0 * 20.0);
    let b = s.body(1000);
    let bore = b.faces.iter().find(|f| f.kind == SurfaceKind::Cylinder).unwrap();
    assert!(bore.reversed);
    let holed = b.faces.iter().filter(|f| s.face_loops(f.id).unwrap().len() == 2);
    for f in holed {
        near(f.area, 1600.0 - 100.0 * PI);
        // The outer loop comes first.
        assert_eq!(s.face_loops(f.id).unwrap()[0].len(), 5);
        // The opening is drawn round: no straight piece strays from the circle of radius 10 by more than can be seen.
        for w in s.face_loops(f.id).unwrap()[1].windows(2) {
            let middle = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
            assert!(10.0 - middle[0].hypot(middle[1]) < 0.003);
        }
    }
    assert_eq!(places(&s, &[[0.0, 0.0, 10.0], [15.0, 15.0, 10.0]]), [Place::Outside, Place::Inside]);
    mesh_is_sound(&s, 0.05);
}

#[test]
fn an_assembly_in_two_levels() {
    // A block of 1 x 2 x 3, twice in a pair, the pair twice in the whole.
    let s = read("levels");
    assert_eq!((s.solid_count(), s.body(1000).face_count), (4, 24));
    near(s.volume(), 24.0);
    for i in 0..4 {
        near(s.solid(i).unwrap().volume(), 6.0);
    }
    assert!(s.solid(4).is_none());
    // The second pair stands 100 up: a block at 5 along x, and one turned at 5 along y.
    box_is(&s.solid(2).unwrap(), [5.0, 0.0, 100.0, 6.0, 2.0, 103.0]);
}

#[test]
fn moving_and_putting_together() {
    let s = read("cyl_noseam");
    let lying = s.moved([0.0; 3], [0.0, 1.0, 0.0], PI / 2.0, [100.0, 0.0, 0.0]);
    box_is(&lying, [100.0, -10.0, -10.0, 120.0, 10.0, 10.0]);
    let both = Shape::compound(&[s, lying]);
    assert_eq!((both.solid_count(), both.body(1000).face_count), (2, 6));
    near(both.volume(), 2.0 * PI * 2000.0);
    box_is(&both, [-10.0, -10.0, -10.0, 120.0, 10.0, 20.0]);
}

#[test]
fn a_ray_may_pass_a_spline_surface_several_times() {
    // A rational surface of revolution; these two points were once put on the wrong side.
    let s = read("spline_vase");
    let asked = places(&s, &[[-1.988688006602258, 7.801489780870922, 12.666646392633599], [-8.8832, -8.7694, 1.5572]]);
    assert_eq!(asked, [Place::Inside, Place::Outside]);
    // Integrated by hand from the profile.
    assert!((s.volume() - 6413.4566825).abs() < 1e-6);
    mesh_is_sound(&s, 0.05);
}

#[test]
fn files_that_are_not_whole_are_refused() {
    let text = std::fs::read(format!("{}/tests/data/box_void.step", env!("CARGO_MANIFEST_DIR"))).unwrap();
    assert!(Shape::parse_step(&text).is_ok());
    assert!(Shape::parse_step(&text[..text.len() * 9 / 10]).is_err());
    assert!(Shape::parse_step(b"").is_err());
}

/// One of the files with a line of it written another way.
fn altered(name: &str, line: &str, by: &str) -> Shape {
    let text = std::fs::read_to_string(format!("{}/tests/data/{name}.step", env!("CARGO_MANIFEST_DIR"))).unwrap();
    assert!(text.contains(line));
    let (shape, notes) = Shape::parse_step(text.replace(line, by).as_bytes()).unwrap();
    assert!(notes.is_empty());
    shape
}

#[test]
fn a_hollow_described_inside_out_still_takes_away() {
    let s = altered("box_void", "#299=ORIENTED_CLOSED_SHELL('',*,#298,.T.);", "#299=ORIENTED_CLOSED_SHELL('',*,#298,.F.);");
    near(s.volume(), 10.0 * 20.0 * 30.0 - 27.0);
    assert!(s.mesh(0.1, 0.3).is_closed());
    near(s.mesh(0.1, 0.3).volume(), 10.0 * 20.0 * 30.0 - 27.0);
}

#[test]
fn a_cone_beyond_the_tip_of_its_formula() {
    // The same cone, given from a circle on the far side of the tip: at z = 0 the formula's radius is -10.
    let s = altered(
        "cone_tip_none",
        "#9=CARTESIAN_POINT('',(0.0,0.0,0.0));\n#10=DIRECTION('',(0.0,0.0,-1.0));",
        "#9=CARTESIAN_POINT('',(0.0,0.0,40.0));\n#10=DIRECTION('',(0.0,0.0,1.0));",
    );
    near(s.volume(), PI * 100.0 * 20.0 / 3.0);
    box_is(&s, [-10.0, -10.0, 0.0, 10.0, 10.0, 20.0]);
    assert_eq!(places(&s, &[[0.0, 0.0, 19.9], [0.1, 0.0, 19.9], [0.0, 0.0, 20.1]]), [Place::Inside, Place::Outside, Place::Outside]);
    mesh_is_sound(&s, 0.05);
}

#[test]
fn numbers_that_are_hardly_zero_do_not_spoil_the_mesh() {
    let s = altered("cyl_noseam", "#17=CARTESIAN_POINT('',(0.0,0.0,0.0));", "#17=CARTESIAN_POINT('',(0.0,0.0,1.E-64));");
    mesh_is_sound(&s, 0.05);
}

#[test]
fn a_fillet_whose_border_runs_the_wrong_way_is_not_the_rest_of_its_ring() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/models/shaft.step");
    let shaft = Shape::read_step(&file).unwrap();
    // A quarter of the ring, by Pappus: the middle of the arc lies 2/pi off the middle of the tube, towards the axis.
    let fillet = &shaft.body(1000).faces[1];
    near(fillet.area, 0.5 * PI * 2.0 * PI * (11.0 - 2.0 / PI));
    assert_eq!(fillet.edges.len(), 4);
}

#[test]
fn a_border_that_runs_across_itself_is_given_up_in_good_time() {
    // A damaged ball whose border no dividing can put in order. It was divided over and over, for minutes.
    let ball = read("border_across_itself");
    for deflection in [1.0, 0.05] {
        assert!(ball.mesh(deflection, 0.3).points.len() < 10_000);
    }
}

/// Cuts a shape in two and gives the volumes of both parts, which have to be sound bodies.
#[track_caller]
fn halves(s: &Shape, at: Vec3, normal: Vec3) -> [f64; 2] {
    [true, false].map(|towards| {
        let part = s.cut(&Shape::half_space(at, normal, 200.0, towards).unwrap()).unwrap_or_else(|e| panic!("at {at:?} {normal:?}: {}", e.0));
        assert!(part.mesh(0.05, 0.3).is_closed(), "at {at:?} {normal:?}");
        part.volume()
    })
}

/// A wire of 3 x 1.5 mm wound ten times round the z axis, with 4 mm from turn to turn: like a thread, a straight line may
/// pass its faces twenty times.
#[test]
fn every_turn_of_a_coil_is_cut() {
    let coil = read("coil");
    let whole = 10.0 * 1.5 * PI * (121.0 - 64.0);
    assert!((coil.volume() - whole).abs() < 1e-3 * whole, "{}", coil.volume());
    // Through the axis: twenty half turns, ten to a side.
    for normal in [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.6, 0.8, 0.0]] {
        let [a, b] = halves(&coil, [0.0; 3], normal);
        assert!((a + b - coil.volume()).abs() < 1e-3 && (a - b).abs() < 1e-2, "{normal:?}: {a} and {b}");
    }
    let half = coil.cut(&Shape::half_space([0.0; 3], [0.0, 1.0, 0.0], 200.0, true).unwrap()).unwrap();
    assert_eq!(half.solid_count(), 10);
    // A groove 4 wide along the outside: its edges pass through each turn.
    let groove = Shape::block([9.5, -2.0, -5.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [10.0, 4.0, 60.0]).unwrap();
    let taken = coil.common(&groove).unwrap();
    let area = 2.0 * (121.0f64 - 4.0).sqrt() + 121.0 * (2.0f64 / 11.0).asin() - 4.0 * 9.5;
    assert!((taken.volume() - 10.0 * 1.5 * area).abs() < 0.05, "{} for {}", taken.volume(), 15.0 * area);
    assert!((coil.cut(&groove).unwrap().volume() + taken.volume() - coil.volume()).abs() < 1e-3);
}

/// One face of this bar is thinner than places can be told apart at one end. A cut across it may not leave a gap there.
#[test]
fn a_face_as_thin_as_a_hair_is_cut_without_a_gap() {
    let bar = read("wafer");
    for k in 1..40 {
        let at = 0.25 * f64::from(k);
        for normal in [[0.0, 0.0, 1.0], [0.1, 0.0, 1.0], [0.0, -0.2, 1.0]] {
            let [a, b] = halves(&bar, [30.0, 20.0, at], normal);
            assert!((a + b - 6000.0).abs() < 1e-3, "{at} {normal:?}: {a} and {b}");
        }
    }
}

/// The rims of this rod lie 0.004 mm inside its round face, and so do the ends of its seam. New edges beside the seam, some
/// shorter than that, must be counted on the right side of it.
#[test]
fn short_edges_beside_a_seam_stay_on_their_side() {
    let rod = read("rod_loose_rims");
    let whole = rod.volume();
    for k in -12..=12 {
        let y = 0.0017 * f64::from(k);
        // A small notch in the upper rim, across the seam or right beside it.
        let notch = Shape::block([4.0, y, 19.5], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [3.0, 0.5, 3.0]).unwrap();
        let (left, taken) = (rod.cut(&notch).unwrap(), rod.common(&notch).unwrap());
        assert!((taken.volume() - 0.25).abs() < 0.01, "{y}: {}", taken.volume());
        assert!((left.volume() + taken.volume() - whole).abs() < 0.01, "{y}");
        for normal in [[0.0, 1.0, 0.0], [0.02, 1.0, 0.0], [0.0, 1.0, 0.03]] {
            let [a, b] = halves(&rod, [5.0, y, 20.0], normal);
            // (a plane as close to the ends of the seam as they are loose is drawn to them: 0.004 mm of 200 mm2)
            assert!((a + b - whole).abs() < 0.4, "{y} {normal:?}: {a} and {b} for {whole}");
        }
    }
}

/// The same with notches hardly deeper than the rims are loose. Some of them cannot be cut, but none takes away the wrong
/// piece: once a notch of 0.01 mm took away all of the tool.
#[test]
fn notches_hardly_deeper_than_a_rim_is_loose_are_never_wrong() {
    let rod = read("rod_loose_rims");
    let whole = rod.volume();
    for depth in [0.005, 0.008, 0.0098, 0.01, 0.011, 0.015, 0.03] {
        for (y, low) in [(-0.25, false), (-0.02, false), (-0.0033, false), (0.0011, false), (0.02, false), (-0.0033, true), (0.02, true)] {
            let z = if low { depth - 3.0 } else { 20.0 - depth };
            let notch = Shape::block([4.0, y, z], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [3.0, 0.5, 3.0]).unwrap();
            match (rod.cut(&notch), rod.common(&notch)) {
                (Ok(left), Ok(taken)) => {
                    assert!((taken.volume() - 0.5 * depth).abs() < 2e-3, "{depth} {y}: {}", taken.volume());
                    assert!((left.volume() + taken.volume() - whole).abs() < 0.01, "{depth} {y}");
                }
                _ => assert!((0.0095..0.012).contains(&depth), "{depth} {y} is refused"),
            }
        }
    }
    // Small steps across the seam: the short edges of such a notch end where the seam is, on either side of it.
    for (k, low) in (-30..=30).flat_map(|k| [(k, false), (k, true)]) {
        let y = 0.0011 * f64::from(k);
        let notch = Shape::block([4.0, y, if low { -2.995 } else { 19.995 }], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [3.0, 0.5, 3.0]).unwrap();
        let taken = rod.common(&notch).unwrap_or_else(|e| panic!("{y} {low}: {}", e.0));
        assert!((taken.volume() - 0.0025).abs() < 2e-3, "{y} {low}: {}", taken.volume());
    }
}

/// The three arcs of this eighth of a ball lie 0.004 mm inside its round face. The parts of a face have to add up to the
/// face all the same, or a good cut is taken for a wrong one and refused.
#[test]
fn loose_edges_do_not_spoil_the_sum_of_the_pieces() {
    let ball = read("ball_loose_arcs");
    let whole = ball.volume();
    assert!((whole - PI * 8000.0 / 6.0).abs() < 2.0, "{whole}");
    for k in 1..20 {
        for normal in [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [0.6, 0.0, 0.8]] {
            let [a, b] = halves(&ball, [0.0, 0.93 * f64::from(k), 0.93 * f64::from(k)], normal);
            assert!((a + b - whole).abs() < 0.5, "{k} {normal:?}: {a} and {b} for {whole}");
        }
    }
}

/// The edge between the rounded rim and the top of this pin lies 0.003 mm below the top. A plane that passes the edge by
/// less than that, level or hardly tilted, runs along it for a long way. Then a cut may be refused, but it is never wrong,
/// and beyond that it succeeds.
#[test]
fn a_plane_along_a_loose_edge_is_cut_or_refused_but_never_wrong() {
    let pin = Shape::read_step(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../hidden/tests/data/round_pin_loose_edge.step")).unwrap();
    let whole = pin.volume();
    for tilt in [0.0, 1e-4, 1e-3, 0.02] {
        let normal = [-tilt, 0.0, 1.0];
        for k in -8..=8 {
            let at = [20.0, 0.0, 4.997 + 0.0005 * f64::from(k)];
            if let [Ok(a), Ok(b)] = [true, false].map(|t| pin.cut(&Shape::half_space(at, normal, 200.0, t).unwrap())) {
                assert!((a.volume() + b.volume() - whole).abs() < 5e-5 * whole, "{at:?} {tilt}");
            }
        }
        for below in [0.0065, 0.02, 0.3] {
            let [a, b] = halves(&pin, [20.0, 0.0, 4.997 - below], normal);
            assert!((a + b - whole).abs() < 1e-5 * whole, "{below} {tilt}: {a} and {b} for {whole}");
        }
    }
    // Upright along the edge at the end of its seam.
    for k in -8..=8 {
        let [a, b] = halves(&pin, [0.0004 * f64::from(k), 0.0, 4.997], [0.0, 1.0, 1e-3]);
        assert!((a + b - whole).abs() < 5e-5 * whole, "{k}: {a} and {b} for {whole}");
    }
}
