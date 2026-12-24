//! Files in `data`: those named after a part were written by the OpenCascade writer, the small ones by hand for one
//! kind of entity each. What is expected follows from school geometry or from the part the file was made of.
use std::f64::consts::PI;
use std::path::{Path, PathBuf};

use dimension_iges::{LooseFaces, parse, read, read_as};
use dimension_solid::{BodyRaw, Shape, SurfaceKind};

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(format!("{name}.igs"))
}

#[track_caller]
fn whole(name: &str, loose: LooseFaces) -> Shape {
    let (shape, notes) = read_as(&data(name), loose).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    shape
}

#[track_caller]
fn body(name: &str) -> BodyRaw {
    whole(name, LooseFaces::AsWritten).body(1000)
}

#[track_caller]
fn near(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-7 * b.abs().max(1.0), "{a} for {b}");
}

fn counts(s: &Shape) -> [usize; 3] {
    let b = s.body(1000);
    [s.solid_count(), b.faces.len(), b.edges.len()]
}

/// Cut in two, the halves of a sound solid make up the whole.
#[track_caller]
fn can_be_cut(s: &Shape) {
    let b = s.bbox();
    let size = [b[3] - b[0] + 2.0, b[4] - b[1] + 2.0, (b[5] - b[2]) * 0.4 + 1.0];
    let low = Shape::block([b[0] - 1.0, b[1] - 1.0, b[2] - 1.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], size).unwrap();
    let high = [size[0], size[1], (b[5] - b[2]) * 0.6 + 1.0];
    let high = Shape::block([b[0] - 1.0, b[1] - 1.0, b[2] - 1.0 + size[2]], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], high).unwrap();
    near(s.cut(&low).unwrap().volume() + s.cut(&high).unwrap().volume(), s.volume());
}

#[test]
fn a_solid() {
    let s = whole("knob_solid", LooseFaces::AsWritten);
    assert_eq!(counts(&s), [1, 7, 6]);
    near(s.volume(), 36109.096321);
    can_be_cut(&s);
}

#[test]
fn trimmed_faces_as_written_and_joined() {
    let s = whole("knob_faces", LooseFaces::AsWritten);
    assert_eq!(counts(&s), [0, 7, 20]);
    let s = whole("knob_faces", LooseFaces::Joined);
    assert_eq!(counts(&s), [1, 7, 6]);
    near(s.volume(), 36109.096321);
    can_be_cut(&s);
    let bracket = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/models/bracket.igs");
    let (s, _) = read_as(&bracket, LooseFaces::Joined).unwrap();
    assert_eq!((s.solid_count(), s.body(1000).face_count), (1, 17));
    near(s.volume(), 65300.970073);
    can_be_cut(&s);
}

#[test]
fn a_hollow_and_a_ball_in_it() {
    let hollow = whole("hollow_faces", LooseFaces::Joined);
    assert_eq!(hollow.solid_count(), 1);
    let both = whole("ball_in_hollow_faces", LooseFaces::Joined);
    assert_eq!(both.solid_count(), 2);
    near(both.volume() - hollow.volume(), 4.0 / 3.0 * PI * 64.0);
}

#[test]
fn borders_given_in_different_ways() {
    // Copious data round a plane, and two ellipses, one of them moved by a matrix or not.
    near(body("ellipse_hole").faces[0].area, 1200.0 - 40.0 * PI);
    near(body("bounded").faces[0].area, 1200.0);
    // Only in the parameters of a cylinder of radius 10: 0.6 of its 30 long lines, and 2.5 rad round.
    let b = body("only_parameters");
    near(b.faces[0].area, 0.6 * 30.0 * 2.5 * 10.0);
    // An even power series stays one edge.
    assert_eq!(body("spline112").edge_count, 4);
    let b = body("patches114");
    assert_eq!((b.face_count, b.edge_count), (1, 4));
}

#[test]
fn copies_of_a_subfigure_and_moved_members_of_a_group() {
    let b = body("subfigure");
    assert_eq!(b.face_count, 2);
    near(b.faces[0].area, 1200.0);
    near(b.faces[1].area, 4800.0);
    let s = whole("group", LooseFaces::AsWritten);
    assert_eq!(s.body(1000).face_count, 2);
    for (a, b) in s.bbox().into_iter().zip([-90.0, 0.0, 5.0, 7.0, 48.0, 14.0]) {
        assert!((a - b).abs() < 2e-7, "{:?}", s.bbox());
    }
}

#[test]
fn a_surface_beside_another() {
    // Half a cylinder of radius 10, taken 3 inwards.
    near(body("offset").faces[0].area, PI * 7.0 * 30.0);
}

/// The numbers of edges are kept in drawings: a border that runs the wrong way round is counted from its other end.
#[test]
fn numbers_of_edges() {
    let b = body("plane_00");
    assert_eq!(b.faces[0].kind, SurfaceKind::Plane);
    near(b.faces[0].area, 1200.0 - 9.0 * PI - 50.0);
    let ends = |i: usize| [b.edges[i].p0, b.edges[i].p1];
    let mut first = ends(0);
    first.sort_by(|p, q| p[0].total_cmp(&q[0]));
    assert_eq!(first, [[0.0, 0.0, 5.0], [40.0, 0.0, 5.0]]);
    for name in ["curved120_10", "curved122_01"] {
        let b = body(name);
        assert_eq!(b.edge_count, 8);
        near(b.faces[0].area, 10.0 * (1.1 * 18.0 - 0.4 * 8.0));
    }
}

#[test]
fn units_and_line_ends() {
    let text = std::fs::read_to_string(data("bounded")).unwrap();
    let inches = text.replacen("2,2HMM", "1,2HIN", 1);
    assert_ne!(text, inches);
    let (s, _) = parse(inches.as_bytes(), LooseFaces::AsWritten).unwrap();
    near(s.body(10).faces[0].area, 1200.0 * 25.4 * 25.4);
    // Records of 80 letters without anything between them.
    let run_on: String = text.lines().map(|l| format!("{l:80}")).collect();
    let (s, _) = parse(run_on.as_bytes(), LooseFaces::AsWritten).unwrap();
    near(s.body(10).faces[0].area, 1200.0);
}

#[test]
fn what_is_said_of_files_that_hold_nothing() {
    let e = read(&data("only_curve")).unwrap_err();
    assert_eq!(e.0, "only_curve.igs contains no solid.");
    let e = read(Path::new("no such file.igs")).unwrap_err();
    assert_eq!(e.0, "no such file.igs could not be read as IGES. Export it again from the CAD system.");
    for text in ["", "ISO-10303-21;\nHEADER;\n", "\0\u{1}\u{2} nothing of the kind"] {
        assert!(parse(text.as_bytes(), LooseFaces::AsWritten).is_err());
    }
}
