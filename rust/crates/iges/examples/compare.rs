//! Holds this reader against that of `dimension-kernel` (OpenCascade) on IGES files, field by field.
//!
//! compare [-v] [--no-sizes] file.igs ...
//! -v shows every difference and what the reader could not read; --no-sizes leaves areas and volume out, which take
//! dimension-solid minutes on some free-form faces.
//! Positions within 1e-7 mm, directions and angles within 1e-9, areas and volume within 1e-6 of their size; numbers,
//! kinds and edge lists identical. A u range that is off by whole turns is counted apart: it names the same places.
use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::path::Path;
use std::time::Instant;

use dimension_kernel as occ;
use dimension_solid as own;

const POSITION: f64 = 1e-7;
const DIRECTION: f64 = 1e-9;
const SIZE: f64 = 1e-6;

/// The largest difference seen in each field, and how many went over the tolerance.
#[derive(Default)]
struct Tally {
    fields: BTreeMap<&'static str, (f64, usize, String)>,
    details: bool,
}

impl Tally {
    fn note(&mut self, field: &'static str, off: f64, limit: f64, what: impl Fn() -> String) {
        let e = self.fields.entry(field).or_insert((0.0, 0, String::new()));
        if off > e.0 || off.is_nan() {
            e.0 = off;
        }
        if off > limit || off.is_nan() {
            if e.1 == 0 || self.details {
                e.2 += &format!("\n      {field}: {off:.3e} at {}", what());
            }
            e.1 += 1;
        }
    }
    fn same(&mut self, field: &'static str, equal: bool, what: impl Fn() -> String) {
        self.note(field, if equal { 0.0 } else { 1.0 }, 0.5, what);
    }
}

fn far(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max)
}

fn faces(t: &mut Tally, a: &own::BodyRaw, b: &occ::BodyRaw) {
    for (x, y) in a.faces.iter().zip(&b.faces) {
        let at = |s: String| format!("F{} {:?}: {s}", y.id, y.kind);
        t.same("face number", x.id == y.id, || at(format!("{} for {}", x.id, y.id)));
        t.same("face kind", format!("{:?}", x.kind) == format!("{:?}", y.kind), || at(format!("{:?}", x.kind)));
        t.same("face turned", x.reversed == y.reversed, || at(String::new()));
        t.same("edges of face", x.edges == y.edges, || at(format!("{:?} for {:?}", x.edges, y.edges)));
        t.note("area", (x.area - y.area).abs() / y.area.max(1e-12), SIZE, || at(format!("{} for {}", x.area, y.area)));
        t.note("centroid", far(&x.centroid, &y.centroid), POSITION, || at(format!("{:?} for {:?}", x.centroid, y.centroid)));
        t.note("face frame", far(&x.origin, &y.origin), POSITION, || at(format!("{:?} for {:?}", x.origin, y.origin)));
        t.note("face axes", far(&x.axis, &y.axis).max(far(&x.xdir, &y.xdir)), DIRECTION, || at(format!("{:?} {:?} for {:?} {:?}", x.axis, x.xdir, y.axis, y.xdir)));
        t.note("face radii", far(&[x.radius, x.second], &[y.radius, y.second]), POSITION, || at(format!("{} {} for {} {}", x.radius, x.second, y.radius, y.second)));
        let round = matches!(y.kind, occ::SurfaceKind::Cylinder | occ::SurfaceKind::Cone | occ::SurfaceKind::Sphere | occ::SurfaceKind::Torus);
        let turn = if round { TAU * ((y.u[0] - x.u[0]) / TAU).round() } else { 0.0 };
        // Angles are judged by the length they stand for.
        let reach = if round { (y.radius + y.second).max(1.0) } else { 1.0 };
        t.note("u range", far(&[x.u[0] + turn, x.u[1] + turn], &y.u) * reach, POSITION, || at(format!("{:?} for {:?}", x.u, y.u)));
        let turn_v = if y.kind == occ::SurfaceKind::Torus { TAU * ((y.v[0] - x.v[0]) / TAU).round() } else { 0.0 };
        t.note("v range", far(&[x.v[0] + turn_v, x.v[1] + turn_v], &y.v), POSITION, || at(format!("{:?} for {:?}", x.v, y.v)));
        t.note("(u, v by whole turns)", turn.abs().max(turn_v.abs()) / TAU, 0.5, || at(format!("{:?} for {:?}", x.u, y.u)));
    }
}

fn edges(t: &mut Tally, a: &own::BodyRaw, b: &occ::BodyRaw) {
    let ids = |v: Vec<usize>| v;
    let (ia, ib) = (ids(a.edges.iter().map(|e| e.id).collect()), ids(b.edges.iter().map(|e| e.id).collect()));
    t.same("edge numbers", ia == ib, || format!("{} and {} shown", ia.len(), ib.len()));
    for y in &b.edges {
        let Some(x) = a.edges.iter().find(|x| x.id == y.id) else { continue };
        let at = |s: String| format!("E{} {:?}: {s}", y.id, y.kind);
        t.same("edge kind", format!("{:?}", x.kind) == format!("{:?}", y.kind), || at(format!("{:?}", x.kind)));
        t.note("edge range", far(&x.u, &y.u), POSITION, || at(format!("{:?} for {:?}", x.u, y.u)));
        t.note("edge ends", far(&x.p0, &y.p0).max(far(&x.p1, &y.p1)).max(far(&x.mid, &y.mid)), POSITION, || at(format!("{:?} {:?} for {:?} {:?}", x.p0, x.p1, y.p0, y.p1)));
        t.same("edge samples", x.samples.len() == y.samples.len(), || at(String::new()));
        for (p, q) in x.samples.iter().zip(&y.samples) {
            t.note("edge samples", far(p, q), POSITION, || at(format!("{p:?} for {q:?}")));
        }
        t.note("edge centre", far(&x.center, &y.center).max((x.radius - y.radius).abs()), POSITION, || at(format!("{:?} {} for {:?} {}", x.center, x.radius, y.center, y.radius)));
        t.note("edge axis", far(&x.axis, &y.axis), DIRECTION, || at(format!("{:?} for {:?}", x.axis, y.axis)));
    }
}

/// The greatest distance between two closed rings of points that may begin at different places.
fn ring_gap(a: &[[f64; 3]], b: &[[f64; 3]]) -> f64 {
    let n = a.len() - 1;
    if a.len() != b.len() {
        return f64::INFINITY;
    }
    let walk = |by: usize, back: bool| (0..n).map(|k| far(&a[k], &b[(if back { by + n - k } else { by + k }) % n])).fold(0.0, f64::max);
    (0..n).map(|by| walk(by, false).min(walk(by, true))).fold(f64::INFINITY, f64::min)
}

fn loops(t: &mut Tally, a: &own::Shape, b: &occ::Shape, count: usize) {
    for f in 1..=count {
        let (x, y) = (a.face_loops(f).unwrap_or_default(), b.face_loops(f).unwrap_or_default());
        t.same("loop count", x.len() == y.len(), || format!("F{f}: {} for {}", x.len(), y.len()));
        for (k, (p, q)) in x.iter().zip(&y).enumerate() {
            let gap = ring_gap(p, q);
            if gap.is_finite() {
                t.note("loop points", gap, 1e-6, || format!("F{f} ring {k}"));
                t.note("(begin or sense of loop)", far(&p[0], &q[0]), 1e-6, || format!("F{f} ring {k}"));
            } else {
                t.same("loop size", false, || format!("F{f} ring {k}: {} for {}", p.len(), q.len()));
            }
        }
    }
}

/// Compares everything the two say about one shape and prints it; `true` when a difference matters.
fn check(name: &str, reading: [f64; 2], a: &own::Shape, b: &occ::Shape, sizes: bool, details: bool) -> bool {
    let heavy_faces = if sizes { 20000 } else { 0 };
    let clock = Instant::now();
    let bb = b.body(heavy_faces).unwrap();
    let (box_occ, volume_occ) = (b.bbox().unwrap(), if sizes { b.volume() } else { 0.0 });
    let ask_occ = clock.elapsed().as_secs_f64();
    let clock = Instant::now();
    let ab = a.body(heavy_faces);
    let (box_own, volume_own) = (a.bbox(), if sizes { a.volume() } else { 0.0 });
    let ask_own = clock.elapsed().as_secs_f64();
    let mut t = Tally { details, ..Default::default() };
    let counts = [ab.face_count, ab.edge_count, ab.solids.len()];
    t.same("counts", counts == [bb.face_count, bb.edge_count, bb.solids.len()], || format!("{counts:?} for {:?}", [bb.face_count, bb.edge_count, bb.solids.len()]));
    t.same("solids", ab.solids == bb.solids && a.solid_count() == b.solid_count(), String::new);
    faces(&mut t, &ab, &bb);
    edges(&mut t, &ab, &bb);
    loops(&mut t, a, b, bb.face_count.min(ab.face_count));
    t.note("box", far(&box_own, &box_occ), 2.0 * POSITION, || format!("{box_own:?} for {box_occ:?}"));
    t.note("volume", (volume_own - volume_occ).abs() / volume_occ.abs().max(1e-12), SIZE, || format!("{volume_own} for {volume_occ}"));
    // Names in brackets are differences without effect: the same place by another name.
    let over: Vec<_> = t.fields.iter().filter(|(_, v)| v.1 > 0).collect();
    let found = over.iter().map(|(k, v)| format!("{k} {} ({:.1e})", v.1, v.0)).collect::<Vec<_>>().join(", ");
    let [read_own, read_occ] = reading;
    println!(
        "{name:26} {:4} faces {:4} edges {:2} solids  read {:6.1} / {:6.1} ms  ask {:6.1} / {:6.1} ms  {}",
        counts[0],
        counts[1],
        counts[2],
        read_own * 1e3,
        read_occ * 1e3,
        ask_own * 1e3,
        ask_occ * 1e3,
        if over.is_empty() { "all equal" } else { &found }
    );
    for (_, v) in &over {
        println!("{}", v.2.trim_start_matches('\n'));
    }
    over.iter().any(|(k, _)| !k.starts_with('('))
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut option = |name: &str| args.iter().position(|a| a == name).map(|i| args.remove(i)).is_some();
    let (details, sizes) = (option("-v"), !option("--no-sizes"));
    let mut bad = 0;
    for file in &args {
        let path = Path::new(file);
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let clock = Instant::now();
        let b = occ::Shape::read(path, occ::FileKind::Iges);
        let read_occ = clock.elapsed().as_secs_f64();
        let clock = Instant::now();
        let a = dimension_iges::read(path);
        let read_own = clock.elapsed().as_secs_f64();
        match (a, b) {
            (Ok((a, notes)), Ok(b)) => {
                bad += usize::from(check(&name, [read_own, read_occ], &a, &b, sizes, details));
                if details {
                    notes.iter().for_each(|n| println!("      note: {n}"));
                }
            }
            (a, b) => {
                let [a, b] = [a.err().map(|e| e.0), b.err().map(|e| e.0)];
                println!("{name:26} own {a:?}, yardstick {b:?}");
                bad += usize::from(a != b);
            }
        }
    }
    println!("{} files, {bad} differences", args.len());
}
