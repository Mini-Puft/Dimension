//! Holds this crate against OpenCascade on model files: lengths, distances and pieces of the lines of nine views.
//!
//! compare [-v] [-p] file.step ...     -v names every piece that only one side has, -p every pair out of order
use std::path::Path;
use std::time::Instant;

use dimension_hidden::{Line, Model, Source};
use dimension_kernel::{FileKind, Shape};

type V3 = [f64; 3];
type V2 = [f64; 2];
type Poly = Vec<V2>;

const VIEWS: [(&str, V3, V3); 9] = [
    ("front", [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]),
    ("back", [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]),
    ("top", [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
    ("bottom", [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]),
    ("right", [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ("left", [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
    ("iso", [1.0, -1.0, 1.0], [1.0, 1.0, 0.0]),
    ("odd1", [0.31, -0.77, 0.52], [0.77, 0.31, 0.0]),
    ("odd2", [-0.61, 0.27, -0.35], [-0.27, -0.61, 0.0]),
];

fn dist(a: V2, b: V2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn length(p: &[V2]) -> f64 {
    p.windows(2).map(|w| dist(w[0], w[1])).sum()
}
fn total(l: &[Poly]) -> f64 {
    l.iter().map(|p| length(p)).sum()
}
fn seg(p: V2, a: V2, b: V2) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = d[0] * d[0] + d[1] * d[1];
    let t = if l > 0.0 { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0.0, 1.0) } else { 0.0 };
    dist(p, [a[0] + d[0] * t, a[1] + d[1] * t])
}
fn to_line(p: V2, l: &[V2]) -> f64 {
    l.windows(2).map(|w| seg(p, w[0], w[1])).fold(f64::INFINITY, f64::min)
}
/// Points along a line, its corners and some in between.
fn dense(l: &[V2], step: f64) -> Vec<V2> {
    let mut out = vec![l[0]];
    for w in l.windows(2) {
        let n = (dist(w[0], w[1]) / step).ceil().max(1.0) as usize;
        out.extend((1..=n).map(|k| [w[0][0] + (w[1][0] - w[0][0]) * k as f64 / n as f64, w[0][1] + (w[1][1] - w[0][1]) * k as f64 / n as f64]));
    }
    out
}
struct Boxed<'a>(Vec<([f64; 4], &'a [V2])>);
impl<'a> Boxed<'a> {
    fn new(l: impl IntoIterator<Item = &'a Poly>) -> Self {
        Boxed(l.into_iter().map(|p| (p.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, q| [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])]), p.as_slice())).collect())
    }
    fn near(&self, p: V2, cap: f64) -> f64 {
        let mut best = cap;
        for (b, l) in &self.0 {
            if p[0] > b[0] - best && p[0] < b[2] + best && p[1] > b[1] - best && p[1] < b[3] + best {
                best = best.min(to_line(p, l));
            }
        }
        best
    }
}
/// Length of `a` that lies farther than `tol` from `b`, and the largest distance below it.
fn beyond(a: &[Poly], b: &Boxed, step: f64, tol: f64) -> (f64, f64) {
    let (mut out, mut worst) = (0.0, 0.0_f64);
    for l in a {
        for w in dense(l, step).windows(2) {
            let m = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
            let d = b.near(m, 1.0).max(b.near(w[0], 1.0).min(b.near(w[1], 1.0)));
            if d > tol { out += dist(w[0], w[1]) } else { worst = worst.max(d) }
        }
    }
    (out, worst)
}
fn at(l: &[V2], k: f64) -> V2 {
    let mut left = length(l) * k;
    for w in l.windows(2) {
        let d = dist(w[0], w[1]);
        if left <= d && d > 0.0 {
            return [w[0][0] + (w[1][0] - w[0][0]) * left / d, w[0][1] + (w[1][1] - w[0][1]) * left / d];
        }
        left -= d;
    }
    l[l.len() - 1]
}
fn same(a: &[V2], b: &[V2], tol: f64) -> bool {
    let (p, q) = ([a[0], at(a, 0.5), a[a.len() - 1]], [b[0], at(b, 0.5), b[b.len() - 1]]);
    let ends = (dist(p[0], q[0]) < tol && dist(p[2], q[2]) < tol) || (dist(p[0], q[2]) < tol && dist(p[2], q[0]) < tol);
    ends && dist(p[1], q[1]) < 2.0 * tol && (length(a) - length(b)).abs() < 4.0 * tol
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let verbose = args.iter().any(|a| a == "-v");
    let order = args.iter().any(|a| a == "-p");
    let only = args.iter().find_map(|a| a.strip_prefix("--view="));
    let mut sum = [0.0; 2];
    for f in args.iter().filter(|a| !a.starts_with('-')) {
        let occ = Shape::read(Path::new(f), FileKind::Step).unwrap();
        let own = dimension_solid::Shape::read_step(Path::new(f)).unwrap();
        let name = Path::new(f).file_stem().unwrap().to_string_lossy().to_string();
        let b = own.bbox();
        let size = (0..3).map(|i| (b[i + 3] - b[i]).powi(2)).sum::<f64>().sqrt();
        let normal = (size * 2e-5).clamp(0.002, 0.02);
        let clock = Instant::now();
        let model = Model::new(&own);
        let prepare = clock.elapsed().as_secs_f64();
        println!("{name}: {} faces, ready in {:.2} ms", own.faces.len(), prepare * 1e3);
        for (view, eye, right) in VIEWS {
            if only.is_some_and(|o| o != view) {
                continue;
            }
            let clock = Instant::now();
            let _ = occ.hidden_lines(eye, right, normal, true).unwrap();
            let t_occ = clock.elapsed().as_secs_f64();
            let clock = Instant::now();
            let _ = model.lines(eye, right, normal, true).unwrap();
            let t_own = clock.elapsed().as_secs_f64();
            sum[0] += t_occ;
            sum[1] += t_own;
            let fine = 1e-4;
            let b = occ.hidden_lines(eye, right, fine, true).unwrap();
            let a = model.lines(eye, right, fine, true).unwrap();
            let points = |l: &Vec<Line>| l.iter().map(|l| l.points.clone()).collect::<Vec<Poly>>();
            let (av, ah, asm) = (points(&a.visible), points(&a.hidden), points(&a.smooth));
            let step = size / 400.0;
            let tol = 2e-3;
            let r = |x: (f64, f64)| format!("{:.3}/{:.0e}", x.0, x.1);
            let vis = [beyond(&b.visible, &Boxed::new(&av), step, tol), beyond(&av, &Boxed::new(&b.visible), step, tol)];
            // A hidden line under a visible one is not drawn, so it may lie on either.
            let hid = [beyond(&b.hidden, &Boxed::new(ah.iter().chain(&av)), step, tol), beyond(&ah, &Boxed::new(b.hidden.iter().chain(&b.visible)), step, tol)];
            let smo = [beyond(&b.smooth, &Boxed::new(&asm), step, tol), beyond(&asm, &Boxed::new(&b.smooth), step, tol)];
            let mut marks = Vec::new();
            let mut lone = String::new();
            let mut out_of_order = 0;
            for (class, x, y) in [("V", &a.visible, &b.visible), ("H", &a.hidden, &b.hidden), ("S", &a.smooth, &b.smooth)] {
                let mut free = vec![true; x.len()];
                let mut missing = 0;
                let mut last = 0;
                for (j, q) in y.iter().enumerate() {
                    let found = (0..x.len()).filter(|&i| free[i] && same(&x[i].points, q, 2e-3)).min_by_key(|&i| (i as i64 - last as i64).abs());
                    match found {
                        Some(i) => {
                            free[i] = false;
                            if i < last {
                                out_of_order += 1;
                                if order {
                                    lone += &format!("\n      order {class}: theirs {j}, ours {i} {:?}", x[i].source);
                                }
                            }
                            last = i;
                        }
                        None => {
                            missing += 1;
                            lone += &format!("\n      theirs {class}{j} {:.4?} {:.4?} length {:.4}", q[0], q[q.len() - 1], length(q));
                        }
                    }
                }
                for (i, l) in x.iter().enumerate().filter(|(i, _)| free[*i]) {
                    let e = l.points[l.points.len() - 1];
                    lone += &format!("\n      ours   {class}{i} {:.4?} {:.4?} length {:.4} {:?} {:.4?}", l.points[0], e, length(&l.points), l.source, l.range);
                }
                marks.push(format!("{class} {}={} -{missing} +{}", x.len(), y.len(), free.iter().filter(|f| **f).count()));
            }
            println!(
                "  {view:6} {:6.1} {:6.2} ms  length V {:.2} {:.2} H {:.2} {:.2} S {:.2} {:.2}  off V {} {} H {} {} S {} {}  pieces {} order {out_of_order}{}",
                t_occ * 1e3, t_own * 1e3, total(&b.visible), total(&av), total(&b.hidden), total(&ah), total(&b.smooth), total(&asm),
                r(vis[0]), r(vis[1]), r(hid[0]), r(hid[1]), r(smo[0]), r(smo[1]), marks.join(" "),
                if verbose { &lone } else { "" }
            );
            let _ = Source::Edge(0);
        }
    }
    println!("all views: theirs {:.1} ms, ours {:.1} ms", sum[0] * 1e3, sum[1] * 1e3);
}
