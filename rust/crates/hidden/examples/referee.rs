//! Checks every line against a judge that knows nothing of hidden lines: from places on the line it walks towards the
//! viewer and asks whether there is material on the way. A place that fails is asked again of OpenCascade's classifier.
//!
//! referee [-v] file.step ...
use std::path::Path;

use dimension_hidden::{Line, Model, Source};
use dimension_kernel::{FileKind, Place, Shape};

mod common;

type V = [f64; 3];
fn along(p: V, d: V, s: f64) -> V {
    std::array::from_fn(|i| p[i] + d[i] * s)
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Whether material lies between `p` and the viewer.
fn blocked(inside: &mut dyn FnMut(V) -> bool, bbox: [f64; 6], p: V, eye: V, fine: bool) -> bool {
    // Nothing is left beyond the box of the shape.
    let end = (0..3).filter(|&i| eye[i].abs() > 1e-9).map(|i| (bbox[if eye[i] > 0.0 { i + 3 } else { i }] - p[i]) / eye[i]).fold(f64::INFINITY, f64::min);
    let mut steps = vec![0.003, 0.01, 0.03, 0.1, 0.2, 0.3];
    steps.extend((1..=40).map(|k| end * k as f64 / 40.0));
    if fine {
        steps.extend((1..=1500).map(|k| end * k as f64 / 1500.0));
        steps.extend((0..200).map(|k| 1e-3 * 1.05f64.powi(k)));
    }
    steps.into_iter().filter(|&s| s < end).any(|s| inside(along(p, eye, s)))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let verbose = args.iter().any(|a| a == "-v");
    let only = args.iter().find_map(|a| a.strip_prefix("--view="));
    for f in args.iter().filter(|a| !a.starts_with('-')) {
        let theirs = Shape::read(Path::new(f), FileKind::Step).unwrap();
        let own = dimension_solid::Shape::read_step(Path::new(f)).unwrap();
        let (mut slow, bbox) = (theirs.classifier().unwrap(), theirs.bbox().unwrap());
        let quick = own.classifier();
        let mut inside = |p: V| quick.place(p, 1e-6) == dimension_solid::Place::Inside;
        let mut slow = |p: V| slow.place(p, 1e-6) == Place::Inside;
        let model = Model::new(&own);
        for (name, c) in common::cameras() {
            if only.is_some_and(|o| o != name) {
                continue;
            }
            let lines = model.lines(c.eye, c.right, 0.002, true).unwrap();
            let (mut places, mut wrong, mut border, mut report) = (0, 0, 0, String::new());
            let all = lines.visible.iter().chain(&lines.smooth).map(|l| (l, false)).chain(lines.hidden.iter().map(|l| (l, true)));
            for (l, hidden) in all {
                let l: &Line = l;
                let spots: Vec<V> = match l.source {
                    Source::Edge(e) => {
                        let curve = own.edges[e - 1].curve.as_ref().unwrap();
                        [0.5, 0.23].map(|k| curve.point(l.range[0] + (l.range[1] - l.range[0]) * k)).to_vec()
                    }
                    Source::Outline(_) => vec![std::array::from_fn(|i| c.right[i] * l.middle[0] + c.up[i] * l.middle[1] + c.eye[i] * l.middle[2])],
                };
                for p in spots {
                    places += 1;
                    if blocked(&mut inside, bbox, p, c.eye, false) == hidden || (hidden && blocked(&mut inside, bbox, p, c.eye, true)) || blocked(&mut slow, bbox, p, c.eye, false) == hidden {
                        continue;
                    }
                    // Seen exactly past a border: blocked on one side of the line of sight only.
                    let beside = hidden
                        && [[1.0, 0.3], [-1.0, -0.3], [-0.3, 1.0], [0.3, -1.0]].iter().flat_map(|k| [1e-3, 0.05].map(|side| (k, side))).any(|(k, side)| {
                        let q = along(along(p, c.right, k[0] * side), c.up, k[1] * side);
                        blocked(&mut inside, bbox, along(q, c.eye, 0.02), c.eye, false) || blocked(&mut inside, bbox, along(q, c.eye, 0.02), c.eye, true)
                    });
                    if beside {
                        border += 1;
                    } else {
                        wrong += 1;
                        report += &format!("\n    {} {:?} {:?} at {:.4?} {:.4?} length {:.5}", if hidden { "hidden " } else { "visible" }, l.source, l.range, [dot(p, c.right), dot(p, c.up)], p, common::length(&l.points));
                    }
                }
            }
            println!("{} {name:6} places {places} wrong {wrong} behind a border {border}{}", Path::new(f).file_stem().unwrap().to_string_lossy(), if verbose { report.as_str() } else { "" });
        }
    }
}
