//! Shapes simple enough to work out every line by hand.

use std::f64::consts::PI;

use dimension_hidden::{FastModel, Lines, Model, Polyline, V3, hidden_lines};
use dimension_solid::Shape;

const FRONT: [V3; 2] = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0]];
const TOP: [V3; 2] = [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]];

fn iso() -> [V3; 2] {
    let (a, b) = (1.0 / 3f64.sqrt(), 1.0 / 2f64.sqrt());
    [[a, -a, a], [b, b, 0.0]]
}

fn read(name: &str) -> Shape {
    Shape::read_step(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(format!("{name}.step"))).unwrap()
}

fn view(name: &str, [eye, right]: [V3; 2]) -> Lines<Polyline> {
    hidden_lines(&read(name), eye, right, 1e-5, true).unwrap()
}

fn length(lines: &[Polyline]) -> f64 {
    lines.iter().flat_map(|l| l.windows(2)).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum()
}

#[track_caller]
fn near(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() < by, "{a} instead of {b}");
}

/// The lengths of what is seen and what is hidden.
#[track_caller]
fn lengths(lines: &Lines<Polyline>, visible: f64, hidden: f64) {
    near(length(&lines.visible), visible, 1e-3);
    near(length(&lines.hidden), hidden, 1e-3);
}

#[test]
fn cube() {
    let l = view("cube", iso());
    assert_eq!((l.visible.len(), l.hidden.len(), l.smooth.len()), (9, 3, 0));
    let edge = 10.0 * (2.0_f64 / 3.0).sqrt();
    lengths(&l, 9.0 * edge, 3.0 * edge);
    // From the front the back edges lie exactly behind the front ones, and four edges are only points.
    let l = view("cube", FRONT);
    assert_eq!((l.visible.len(), l.hidden.len()), (4, 4));
    lengths(&l, 40.0, 40.0);
}

#[test]
fn cylinder() {
    // Each rim is seen edge-on: its front half visible, its back half behind it.
    lengths(&view("cylinder", FRONT), 2.0 * 20.0 + 2.0 * 10.0, 2.0 * 10.0);
    let l = view("cylinder", iso());
    // The outlines, 5 mm to either side of the axis, are shortened like the axis.
    let up = (2.0_f64 / 3.0).sqrt();
    let sides: Vec<_> = l.visible.iter().filter(|l| l.len() == 2).collect();
    assert_eq!(sides.len(), 2);
    for s in sides {
        near(s[0][0].abs(), 5.0, 1e-9);
        near((s[1][1] - s[0][1]).abs(), 20.0 * up, 1e-9);
    }
    // The rim on top is visible, of the lower one the front half: ellipses of 5 by 5 / √3.
    let (a, b) = (5.0_f64, 5.0 / 3f64.sqrt());
    let ellipse: f64 = (0..100_000).map(|i| (i as f64 + 0.5) * 2.0 * PI / 1e5).map(|t| (a * t.sin()).hypot(b * t.cos()) * 2.0 * PI / 1e5).sum();
    lengths(&l, 2.0 * 20.0 * up + 1.5 * ellipse, 0.5 * ellipse);
}

#[test]
fn a_ball_with_a_hole_cut_through_its_middle() {
    // The cut runs along the outline of the ball, except where the hole crosses it. What is left of the ball lies
    // behind the cut: nothing of it is in front of the hole.
    let hole = Shape::block([-3.0, -1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [8.0, 6.0, 30.0]).unwrap();
    let drilled = read("ball").cut(&hole).unwrap();
    for (side, eye) in [(true, [0.0, -1.0, 0.0]), (false, [0.0, 1.0, 0.0])] {
        let front = Shape::half_space([1.0, 2.0, 3.0], [0.0, 1.0, 0.0], 100.0, !side).unwrap();
        let l = hidden_lines(&drilled.cut(&front).unwrap(), eye, [1.0, 0.0, 0.0], 1e-5, true).unwrap();
        // The circle without the arc over the hole, which is 8 wide, the three sides of the hole, and the edge of its
        // back wall, 3 behind the middle.
        let (half, top, back) = (4.0_f64, 84.0_f64.sqrt(), 91.0_f64.sqrt());
        near(length(&l.visible), 20.0 * (PI - (half / 10.0).asin()) + 2.0 * (top + 3.0) + 8.0 + 2.0 * back * (half / back).asin(), 1e-3);
    }
}

#[test]
fn ball() {
    for eyes in [FRONT, TOP, iso()] {
        let l = view("ball", eyes);
        assert!(l.hidden.is_empty() && l.smooth.is_empty());
        near(length(&l.visible), 20.0 * PI, 1e-3);
        let up = [eyes[0][1] * eyes[1][2] - eyes[0][2] * eyes[1][1], eyes[0][2] * eyes[1][0] - eyes[0][0] * eyes[1][2], eyes[0][0] * eyes[1][1] - eyes[0][1] * eyes[1][0]];
        let c = [eyes[1], up].map(|d| d[0] + 2.0 * d[1] + 3.0 * d[2]);
        l.visible.iter().flatten().for_each(|p| near((p[0] - c[0]).hypot(p[1] - c[1]), 10.0, 1e-9));
    }
}

#[test]
fn ring() {
    let l = view("ring", TOP);
    assert!(l.hidden.is_empty());
    lengths(&l, 2.0 * PI * (25.0 + 15.0), 0.0);
    // From the side: a circle at either end whose outer half is visible, and the crest above and below, 40 mm wide. A
    // line of sight along the crest only touches the ring, so that nothing hides its back half: it is seen twice.
    lengths(&view("ring", FRONT), 4.0 * 40.0 + 10.0 * PI, 10.0 * PI);
}

#[test]
fn cone() {
    let side = 5f64.hypot(20.0);
    lengths(&view("cone", FRONT), 2.0 * side + 20.0 + 10.0, 20.0 + 10.0);
    // Looked at from above, a cone has no outline: both rims are visible.
    lengths(&view("cone", TOP), 2.0 * PI * 15.0, 0.0);
}

#[test]
fn tube() {
    let l = view("tube", FRONT);
    // Outside: two sides and the front halves of two rims. Inside: two sides, both rims whole, and the other halves.
    lengths(&l, 2.0 * 20.0 + 2.0 * 20.0, 2.0 * 20.0 + 4.0 * 12.0 + 2.0 * 20.0);
    lengths(&view("tube", TOP), 2.0 * PI * 16.0, 2.0 * PI * 16.0);
}

#[test]
fn blocks() {
    // The nearer block hides a corner of the other, 5 mm each way, and it goes through it as well.
    let l = view("overlapping", FRONT);
    near(length(&l.visible), 40.0 + 30.0, 1e-9);
    // Two blocks on top of each other: where they touch both have a visible edge, though the faces have no gap.
    let l = view("touching", FRONT);
    lengths(&l, 80.0, 80.0);
    let l = view("touching", iso());
    let edge = 10.0 * (2.0_f64 / 3.0).sqrt();
    // The upper one shows 9 edges. The lower one's top lies under the upper one: of its 9, the two at the back of the
    // top are hidden.
    lengths(&l, (9.0 + 7.0) * edge, (3.0 + 5.0) * edge);
}

#[test]
fn smooth_below_a_hundredth() {
    // Three walls that turn by 0.00999 and 0.01001 radians.
    let l = view("gentle_turns", FRONT);
    assert_eq!(l.smooth.len(), 1);
    near(l.smooth[0][0][0], 10.0, 1e-9);
    assert!(l.visible.iter().any(|v| v.len() == 2 && v.iter().all(|p| (p[0] - 10.0 - 10.0 * 0.00999_f64.cos()).abs() < 1e-9)));
}

#[test]
fn traced_outline() {
    // A vase with one free-form wall, turned about the z axis: seen from the front its outline is the same left and right.
    let l = view("vase_seam", FRONT);
    let sides = [1.0, -1.0].map(|s| length(&l.visible.iter().filter(|l| l.iter().all(|p| p[0] * s > 0.0)).cloned().collect::<Vec<_>>()));
    assert!(sides[0] > 10.0);
    near(sides[0], sides[1], 1e-4);
}

#[test]
fn from_a_mesh() {
    let fast = |name: &str, [eye, right]: [V3; 2]| {
        let l = FastModel::new(&read(name), 0.01, 0.2).lines(eye, right, true).unwrap();
        [l.visible, l.hidden, l.smooth].map(|k| length(&k.iter().map(|s| s.to_vec()).collect::<Vec<_>>()))
    };
    let edge = 10.0 * (2.0_f64 / 3.0).sqrt();
    let [v, h, _] = fast("cube", iso());
    // An edge starts to be hidden where the block is a ten-thousandth of a millimetre in front of it.
    near(v, 9.0 * edge, 1e-3);
    near(h, 3.0 * edge, 1e-3);
    near(fast("overlapping", FRONT)[0], 70.0, 1e-3);
    // On a ball the mesh has folds along the outline, so that short pieces lie on top of one another there: what
    // counts is that all of them lie on the circle and that they go all the way round.
    let [eye, right] = iso();
    let up = [eye[1] * right[2] - eye[2] * right[1], eye[2] * right[0] - eye[0] * right[2], eye[0] * right[1] - eye[1] * right[0]];
    let c = [right, up].map(|d| d[0] + 2.0 * d[1] + 3.0 * d[2]);
    let mut turns = Vec::new();
    for s in FastModel::new(&read("ball"), 0.01, 0.2).lines(eye, right, true).unwrap().visible {
        for p in [s[0], [(s[0][0] + s[1][0]) / 2.0, (s[0][1] + s[1][1]) / 2.0], s[1]] {
            near((p[0] - c[0]).hypot(p[1] - c[1]), 10.0, 0.02);
            turns.push((p[1] - c[1]).atan2(p[0] - c[0]));
        }
    }
    turns.sort_by(f64::total_cmp);
    assert!(turns.windows(2).all(|w| w[1] - w[0] < 0.1) && turns[0] + 2.0 * PI - turns[turns.len() - 1] < 0.1);
    let [v, h, _] = fast("tube", TOP);
    near(v, 32.0 * PI, 0.3);
    near(h, 32.0 * PI, 0.3);
}

#[test]
fn directions() {
    assert!(Model::new(&read("cube")).lines([0.0; 3], [1.0, 0.0, 0.0], 0.01, true).is_err());
}

#[test]
fn the_size_of_a_view_is_exact() {
    // Drawn coarsely and seen askew, where no corner of the polyline falls on an outermost point by itself. Upwards the
    // axis has the share 0.6: the length of 20 shows as 12, and either rim of radius 5 reaches 5 * 0.8 beyond it.
    let eye = [0.36, 0.48, 0.8];
    let right = [-0.8, 0.6, 0.0];
    let lines = Model::new(&read("cylinder")).lines(eye, right, 0.2, true).unwrap();
    let points: Vec<_> = lines.visible.iter().chain(&lines.hidden).flat_map(|l| &l.points).collect();
    let size = |k: usize| points.iter().map(|p| p[k]).fold(f64::MIN, f64::max) - points.iter().map(|p| p[k]).fold(f64::MAX, f64::min);
    near(size(0), 10.0, 1e-9);
    near(size(1), 12.0 + 8.0, 1e-9);
}

/// Programs write the edge of a rounding as a fitted curve that misses its faces a little: here a pin of 50 mm with a rim
/// rounded by 5 mm, whose edge lies 0.003 mm below the flat top. Seen from the side and hardly from above, the silhouette
/// of the far rim runs right beside that edge, and the top must not hide it.
#[test]
fn the_silhouette_of_a_rounding_beside_a_loose_edge_is_seen() {
    let pin = read("round_pin_loose_edge");
    for tilt in [0.1_f64, 0.3, 0.7, 1.0, 3.0] {
        let (s, c) = tilt.to_radians().sin_cos();
        let l = hidden_lines(&pin, [0.0, -c, s], [1.0, 0.0, 0.0], 1e-4, true).unwrap();
        // The top line: straight over the middle 40 mm, a quarter round at either end.
        let top: Vec<Polyline> = l.visible.iter().filter(|p| p.iter().all(|q| q[1] > -1e-3)).cloned().collect();
        near(length(&top), 40.0 + 5.0 * PI, 0.3);
        // And the two sides, and the front half of the rim below.
        near(length(&l.visible) - length(&top), 50.0 + 20.0, 1.0);
    }
}
