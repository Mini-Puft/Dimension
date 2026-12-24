//! Holds cut, common and fuse against `dimension-kernel` on the sections that views make of model files.
//!
//! cuts [-v] [-n] file.step ...      the sections: through the middle, through every round hole, half, offset, ...
//! cuts random COUNT file.step ...   random planes and blocks; each must divide the volume and leave closed solids
//! -v shows every difference, -n leaves the numbering out, -d prints both results, -c takes the other piece,
//! -s NAME asks for one section only.
use std::path::Path;
use std::time::Instant;

use dimension_kernel as occ;
use dimension_solid as own;

type V = [f64; 3];

fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn on(a: V, d: V, k: f64) -> V {
    std::array::from_fn(|i| a[i] + d[i] * k)
}
fn unit(a: V) -> V {
    let n = dot(a, a).sqrt();
    a.map(|x| x / n)
}

/// What a section removes, as `cut_body` of the crate `dimension-geom` builds it.
#[derive(Clone, Debug)]
enum Tool {
    Half { at: V, normal: V, reach: f64, towards: bool },
    Block { origin: V, z: V, x: V, size: V },
}

impl Tool {
    fn own(&self) -> own::Shape {
        match *self {
            Tool::Half { at, normal, reach, towards } => own::Shape::half_space(at, normal, reach, towards).unwrap(),
            Tool::Block { origin, z, x, size } => own::Shape::block(origin, z, x, size).unwrap(),
        }
    }
    fn occ(&self) -> occ::Shape {
        match *self {
            Tool::Half { at, normal, reach, towards } => occ::Shape::half_space(at, normal, reach, towards).unwrap(),
            Tool::Block { origin, z, x, size } => occ::Shape::block(origin, z, x, size).unwrap(),
        }
    }
}

/// With -c the piece in front of the plane is asked for instead of what lies behind it.
static KEPT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

struct Section {
    name: String,
    tools: Vec<Tool>,
    /// Turned halves joined again, as an aligned section has them.
    swing: Option<Swing>,
}

#[derive(Clone, Copy)]
struct Swing {
    at: V,
    keep: V,
    arm: Option<V>,
    angle: f64,
    reach: f64,
}

const X: V = [1.0, 0.0, 0.0];
const Y: V = [0.0, 1.0, 0.0];
const Z: V = [0.0, 0.0, 1.0];

fn sections(body: &occ::BodyRaw, b: [f64; 6]) -> Vec<Section> {
    let c: V = std::array::from_fn(|k| (b[k] + b[k + 3]) / 2.0);
    let size = (0..3).map(|k| (b[k + 3] - b[k]).powi(2)).sum::<f64>().sqrt();
    let reach = size * 4.0 + 10.0;
    let half = |at: V, normal: V| Tool::Half { at, normal, reach, towards: true };
    let mut all = Vec::new();
    let mut add = |name: &str, tools: Vec<Tool>, swing: Option<Swing>| all.push(Section { name: name.into(), tools, swing });
    for (name, n) in [("mid -Y", Y.map(|v| -v)), ("mid X", X), ("mid Z", Z)] {
        add(name, vec![half(c, n)], None);
    }
    let mut axes: Vec<(V, V)> = Vec::new();
    for f in body.faces.iter().filter(|f| f.reversed && matches!(f.kind, occ::SurfaceKind::Cylinder | occ::SurfaceKind::Cone)) {
        // The mouth of the hole, on its axis.
        let at = on(f.origin, f.axis, f.v[1] * if f.kind == occ::SurfaceKind::Cone { f.second.cos() } else { 1.0 });
        let known = |a: &(V, V)| {
            let d = on(at, a.0, -1.0);
            dot(a.1, f.axis).abs() > 1.0 - 1e-9 && dot(cross(d, a.1), cross(d, a.1)) < 1e-10
        };
        if !axes.iter().any(known) {
            axes.push((at, f.axis));
            for (name, n) in [("X", X), ("-Y", Y.map(|v| -v)), ("Z", Z)] {
                add(&format!("hole F{} {name}", f.id), vec![half(at, n)], None);
            }
        }
    }
    let (right, forward) = (X, [0.0, -1.0, 0.0]);
    let third = cross(right, forward);
    add("half", vec![Tool::Block { origin: on(c, third, -reach), z: third, x: right, size: [reach, reach, 2.0 * reach] }], None);
    if let Some(&(at, _)) = axes.first() {
        add("half at hole", vec![Tool::Block { origin: on(at, third, -reach), z: third, x: right, size: [reach, reach, 2.0 * reach] }], None);
    }
    let (u, v) = (size * 0.15, size * 0.08);
    add("window", vec![Tool::Block { origin: on(on(c, right, -u), third, -v), z: third, x: right, size: [2.0 * u, reach, 2.0 * v] }], None);
    let slab = |y: f64, lo: f64, hi: f64| {
        let p = [c[0], c[1] + y * size, c[2]];
        let (lo, hi) = (lo.max(p[0] - reach), hi.min(p[0] + reach));
        Tool::Block { origin: on(on(p, right, lo - p[0]), third, -reach), z: third, x: right, size: [hi - lo, reach, 2.0 * reach] }
    };
    add("offset", vec![slab(0.05, -1e9, c[0]), slab(-0.05, c[0], 1e9)], None);
    let turn = 150f64.to_radians();
    for (name, arm) in [("aligned", Some([turn.cos(), turn.sin(), 0.0])), ("aligned halves", None)] {
        add(name, vec![half(c, forward)], Some(Swing { at: c, keep: right, arm, angle: 30f64.to_radians(), reach }));
    }
    all
}

/// What keeps the mesh of a body from being closed: faces without one, and sides of triangles without a partner.
fn gaps(s: &own::Shape) -> Vec<String> {
    let b = s.bbox();
    let size = (0..3).map(|k| (b[k + 3] - b[k]).powi(2)).sum::<f64>().sqrt();
    let mesh = s.mesh(size * 1e-3, 0.5);
    let mut out: Vec<String> = mesh.failed.iter().map(|f| format!("F{f} has no mesh")).collect();
    let mut sides = std::collections::BTreeMap::new();
    for (t, f) in mesh.corners.iter().zip(&mesh.faces) {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let one = sides.entry((a.min(b), a.max(b))).or_insert((0i32, Vec::new()));
            one.0 += if a < b { 1 } else { -1 };
            one.1.push(*f);
        }
    }
    out.extend(sides.iter().filter(|(_, v)| v.0 != 0 || v.1.len() % 2 != 0).take(6).map(|(k, v)| format!("{:.4?}-{:.4?} of F{:?}", mesh.points[k.0], mesh.points[k.1], v.1)));
    out.extend(sides.iter().filter(|(_, v)| v.0 == 0 && v.1.len() > 2).take(3).map(|(k, v)| format!("{:.4?}-{:.4?} shared by F{:?}", mesh.points[k.0], mesh.points[k.1], v.1)));
    out
}

fn closed(s: &own::Shape) -> bool {
    let b = s.bbox();
    let size = (0..3).map(|k| (b[k + 3] - b[k]).powi(2)).sum::<f64>().sqrt();
    let mesh = s.mesh(size * 1e-3, 0.5);
    mesh.is_closed() && mesh.failed.is_empty()
}

/// Every number and edge list alike, faces and edges at the same places.
fn numbering(a: &own::BodyRaw, b: &occ::BodyRaw) -> Vec<String> {
    let mut out = Vec::new();
    let far = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
    for (x, y) in a.faces.iter().zip(&b.faces) {
        if format!("{:?}", x.kind) != format!("{:?}", y.kind) || far(&x.centroid, &y.centroid) > 1e-3 {
            out.push(format!("F{} is another face", y.id));
        } else if x.edges != y.edges {
            out.push(format!("F{} {:?}: edges {:?} for {:?}", y.id, y.kind, x.edges, y.edges));
        }
        if x.reversed != y.reversed {
            out.push(format!("F{} turned", y.id));
        }
    }
    for y in &b.edges {
        match a.edges.iter().find(|x| x.id == y.id) {
            None => out.push(format!("E{} is missing", y.id)),
            Some(x) if far(&x.mid, &y.mid) > 1e-3 && y.kind != occ::CurveKind::Other => out.push(format!("E{} is another edge", y.id)),
            Some(x) if far(&x.p0, &y.p0) > 1e-3 => out.push(format!("E{} runs the other way", y.id)),
            _ => {}
        }
    }
    out
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut option = |name: &str| args.iter().position(|a| a == name).map(|i| args.remove(i)).is_some();
    let (details, unnumbered, quiet) = (option("-v"), option("-n"), option("-q"));
    let dump = option("-d");
    KEPT.set(option("-c")).unwrap();
    let only = args.iter().position(|a| a == "-s").map(|i| {
        args.remove(i);
        args.remove(i)
    });
    if args.first().is_some_and(|a| a == "random") {
        return random(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "tools") {
        return tools();
    }
    if args.first().is_some_and(|a| a == "pairs") {
        return pairs(&args[1..]);
    }
    let mut total = [0usize; 6];
    for file in &args {
        let path = Path::new(file);
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let (Ok(a), Ok(b)) = (own::Shape::read_step(path), occ::Shape::read(path, occ::FileKind::Step)) else { continue };
        let raw = b.body(20000).unwrap();
        let mut sum = [0usize; 6];
        let (mut time_own, mut time_occ, mut slowest) = (0.0, 0.0, 0.0f64);
        for s in sections(&raw, b.bbox().unwrap()) {
            if only.as_ref().is_some_and(|o| *o != s.name) {
                continue;
            }
            sum[0] += 1;
            let clock = Instant::now();
            let mine = section_own(&a, &s);
            let t = clock.elapsed().as_secs_f64();
            time_own += t;
            slowest = slowest.max(t);
            // The yardstick alters the part it cuts, and its next answer with it; so it gets a new one each time.
            let b = occ::Shape::read(path, occ::FileKind::Step).unwrap();
            let clock = Instant::now();
            let theirs = section_occ(&b, &s);
            time_occ += clock.elapsed().as_secs_f64();
            let say = |k: usize, sum: &mut [usize; 6], text: String| {
                sum[k] += 1;
                if !quiet {
                    println!("  {name} / {}: {text}", s.name);
                }
            };
            let (mine, theirs) = match (mine, theirs) {
                (Ok(m), Ok(t)) => (m, t),
                (m, t) => {
                    say(1, &mut sum, format!("own {:?}, yardstick {:?}", m.err().map(|e| e.0), t.err().map(|e| e.0)));
                    continue;
                }
            };
            let (x, y) = (mine.body(20000), theirs.body(20000).unwrap());
            if dump {
                for f in &x.faces {
                    println!("own F{} {:?} rev {} area {:.4} c {:.3?} {:?}", f.id, f.kind, f.reversed, f.area, f.centroid, f.edges);
                }
                for f in &y.faces {
                    println!("occ F{} {:?} rev {} area {:.4} c {:.3?} {:?}", f.id, f.kind, f.reversed, f.area, f.centroid, f.edges);
                }
                for e in &x.edges {
                    println!("own E{} {:?} {:.4?} {:.4?} {:.4?}", e.id, e.kind, e.p0, e.mid, e.p1);
                }
                for e in &y.edges {
                    println!("occ E{} {:?} {:.4?} {:.4?} {:.4?}", e.id, e.kind, e.p0, e.mid, e.p1);
                }
            }
            if !closed(&mine) {
                let list = gaps(&mine);
                say(2, &mut sum, format!("OPEN {list:?}"));
            }
            let (v, w) = (mine.volume(), theirs.volume());
            if (v - w).abs() > 1e-6 * w.abs().max(1e-9) {
                say(3, &mut sum, format!("volume {v} for {w} ({:.1e}){}", v / w - 1.0, balance(&a, &occ::Shape::read(path, occ::FileKind::Step).unwrap(), &s)));
            }
            let counts = |f: usize, e: usize, s: usize| [f, e, s];
            let (m, t) = (counts(x.face_count, x.edge_count, x.solids.len()), counts(y.face_count, y.edge_count, y.solids.len()));
            if m != t {
                say(4, &mut sum, format!("{m:?} faces, edges, solids for {t:?}"));
            } else if !unnumbered {
                let n = numbering(&x, &y);
                if !n.is_empty() {
                    say(5, &mut sum, format!("{} numbers differ: {}", n.len(), if details { n.join("\n      ") } else { n[0].clone() }));
                }
            }
        }
        println!(
            "{name:26} {:3} sections: {} refused, {} open, {} volume, {} counts, {} numbering   {:7.1} / {:7.1} ms, slowest {:.1}",
            sum[0], sum[1], sum[2], sum[3], sum[4], sum[5], time_own * 1e3, time_occ * 1e3, slowest * 1e3
        );
        for k in 0..6 {
            total[k] += sum[k];
        }
    }
    println!("{} sections: {} refused, {} open, {} volume, {} counts, {} numbering", total[0], total[1], total[2], total[3], total[4], total[5]);
}

/// Which of the two is right: what a cut leaves and what it takes must make the whole again.
fn balance(a: &own::Shape, b: &occ::Shape, s: &Section) -> String {
    let [tool] = &s.tools[..] else { return String::new() };
    if let Some(w) = s.swing {
        return swung(a, b, w, tool).unwrap_or_default();
    }
    let (Ok(x), Ok(y)) = (a.common(&tool.own()), a.cut(&tool.own())) else { return String::new() };
    let (Ok(z), Ok(w)) = (b.common(&tool.occ()), b.cut(&tool.occ())) else { return String::new() };
    format!("; parts against the whole: own {:.1e}, yardstick {:.1e}", (x.volume() + y.volume()) / a.volume() - 1.0, (z.volume() + w.volume()) / b.volume() - 1.0)
}

/// The same for the steps of an aligned section: halving, joining and cutting.
fn swung(a: &own::Shape, b: &occ::Shape, w: Swing, tool: &Tool) -> Option<String> {
    let far = w.arm.unwrap_or(w.keep);
    let mine = {
        let (x, y) = (a.common(&own::Shape::half_space(w.at, w.keep, w.reach, true).ok()?).ok()?, a.common(&own::Shape::half_space(w.at, far, w.reach, w.arm.is_some()).ok()?).ok()?.moved(w.at, Z, w.angle, [0.0; 3]));
        let joined = if w.arm.is_some() { x.fuse(&y).ok()? } else { own::Shape::compound(&[x.clone(), y.clone()]) };
        let shared = if w.arm.is_some() { x.common(&y).ok()?.volume() } else { 0.0 };
        let (l, r) = (joined.cut(&tool.own()).ok()?, joined.common(&tool.own()).ok()?);
        [x.volume(), y.volume(), joined.volume() + shared - x.volume() - y.volume(), l.volume() + r.volume() - joined.volume()]
    };
    let theirs = {
        let (x, y) = (b.common(&occ::Shape::half_space(w.at, w.keep, w.reach, true).ok()?).ok()?, b.common(&occ::Shape::half_space(w.at, far, w.reach, w.arm.is_some()).ok()?).ok()?.moved(w.at, Z, w.angle, [0.0; 3]).ok()?);
        let joined = if w.arm.is_some() { x.fuse(&y).ok()? } else { occ::Shape::compound(&[x.clone(), y.clone()]).ok()? };
        let shared = if w.arm.is_some() { x.common(&y).ok()?.volume() } else { 0.0 };
        let (l, r) = (joined.cut(&tool.occ()).ok()?, joined.common(&tool.occ()).ok()?);
        [x.volume(), y.volume(), joined.volume() + shared - x.volume() - y.volume(), l.volume() + r.volume() - joined.volume()]
    };
    Some(format!("; halves, what joining loses, what cutting loses: own {mine:.3?}, yardstick {theirs:.3?}"))
}

/// Whether a body lies wholly in front of the plane or wholly behind it.
fn in_front(b: [f64; 6], tool: &Tool) -> Option<bool> {
    let Tool::Half { at, normal, .. } = *tool else { return None };
    let far: Vec<f64> = (0..8).map(|k| dot(on([b[if k & 4 == 0 { 0 } else { 3 }], b[if k & 2 == 0 { 1 } else { 4 }], b[if k & 1 == 0 { 2 } else { 5 }]], at, -1.0), normal)).collect();
    if far.iter().all(|d| *d <= 1e-9) {
        Some(false)
    } else {
        far.iter().all(|d| *d >= -1e-9).then_some(true)
    }
}

fn section_own(part: &own::Shape, s: &Section) -> own::Result<own::Shape> {
    let mut shape = part.clone();
    if let Some(w) = s.swing {
        let near = own::Shape::half_space(w.at, w.keep, w.reach, true)?;
        let far = own::Shape::half_space(w.at, w.arm.unwrap_or(w.keep), w.reach, w.arm.is_some())?;
        let (kept, turned) = (part.common(&near)?, part.common(&far)?.moved(w.at, Z, w.angle, [0.0; 3]));
        shape = if w.arm.is_some() { kept.fuse(&turned)? } else { own::Shape::compound(&[kept, turned]) };
    }
    // Plain sections of assemblies are cut solid by solid, as geom does it.
    if s.swing.is_none() && matches!(s.tools[..], [Tool::Half { .. }]) && shape.solid_count() > 1 {
        let mut parts = Vec::new();
        for k in 0..shape.solid_count() {
            let Some(solid) = shape.solid(k) else { continue };
            match in_front(solid.bbox(), &s.tools[0]) {
                Some(true) => {}
                Some(false) => parts.push(solid),
                None => parts.push(solid.cut(&s.tools[0].own())?),
            }
        }
        return Ok(own::Shape::compound(&parts));
    }
    for t in &s.tools {
        shape = if *KEPT.get_or_init(|| false) { shape.common(&t.own())? } else { shape.cut(&t.own())? };
    }
    Ok(shape)
}

fn section_occ(part: &occ::Shape, s: &Section) -> occ::Result<occ::Shape> {
    let mut shape = part.clone();
    if let Some(w) = s.swing {
        let near = occ::Shape::half_space(w.at, w.keep, w.reach, true)?;
        let far = occ::Shape::half_space(w.at, w.arm.unwrap_or(w.keep), w.reach, w.arm.is_some())?;
        let (kept, turned) = (part.common(&near)?, part.common(&far)?.moved(w.at, Z, w.angle, [0.0; 3])?);
        shape = if w.arm.is_some() { kept.fuse(&turned)? } else { occ::Shape::compound(&[kept, turned])? };
    }
    // Plain sections of assemblies are cut solid by solid, as geom does it.
    if s.swing.is_none() && matches!(s.tools[..], [Tool::Half { .. }]) && shape.solid_count() > 1 {
        let mut parts = Vec::new();
        for k in 0..shape.solid_count() {
            let Some(solid) = shape.solid(k) else { continue };
            match in_front(solid.bbox()?, &s.tools[0]) {
                Some(true) => {}
                Some(false) => parts.push(solid),
                None => parts.push(solid.cut(&s.tools[0].occ())?),
            }
        }
        return occ::Shape::compound(&parts);
    }
    for t in &s.tools {
        shape = if *KEPT.get_or_init(|| false) { shape.common(&t.occ())? } else { shape.cut(&t.occ())? };
    }
    Ok(shape)
}

/// A small random number maker (xorshift), so that every run asks the same.
struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn dir(&mut self) -> V {
        loop {
            let d: V = std::array::from_fn(|_| self.roll() * 2.0 - 1.0);
            if (0.01..1.0).contains(&dot(d, d)) {
                return unit(d);
            }
        }
    }
}

fn random(args: &[String]) {
    let count: usize = args[0].parse().unwrap();
    let (mut asked, mut failed) = (0, 0);
    for file in &args[1..] {
        let path = Path::new(file);
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let Ok(part) = own::Shape::read_step(path) else { continue };
        let b = part.bbox();
        let size = (0..3).map(|k| (b[k + 3] - b[k]).powi(2)).sum::<f64>().sqrt();
        let whole = part.volume();
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15 ^ file.len() as u64);
        let mut bad = 0;
        let clock = Instant::now();
        for n in 0..count {
            let at: V = std::array::from_fn(|k| b[k] + (b[k + 3] - b[k]) * dice.roll());
            let tool = if n % 2 == 0 {
                Tool::Half { at, normal: dice.dir(), reach: size * 4.0 + 10.0, towards: true }
            } else {
                let (z, x) = (dice.dir(), dice.dir());
                Tool::Block { origin: at, z, x, size: std::array::from_fn(|_| size * (0.05 + 0.5 * dice.roll())) }
            };
            let body = tool.own();
            let mut wrong = String::new();
            match (part.cut(&body), part.common(&body)) {
                (Ok(x), Ok(y)) => {
                    let sum = x.volume() + y.volume();
                    if (sum / whole - 1.0).abs() > 1e-6 {
                        wrong = format!("volumes {} + {} for {whole} ({:.1e})", x.volume(), y.volume(), sum / whole - 1.0);
                    } else if !closed(&x) || !closed(&y) {
                        wrong = format!("open {:?} {:?}", gaps(&x), gaps(&y));
                    }
                }
                (x, y) => wrong = format!("{:?} {:?}", x.err().map(|e| e.0), y.err().map(|e| e.0)),
            }
            if !wrong.is_empty() {
                bad += 1;
                println!("  {name} {n}: {wrong} {tool:?}");
            }
        }
        asked += count;
        failed += bad;
        println!("{name:26} {count} tools, {bad} failed, {:.1} ms each", clock.elapsed().as_secs_f64() * 1e3 / count as f64);
    }
    println!("{asked} tools, {failed} failed");
}

/// Every solid of the files against a moved copy of itself and of its neighbour, at random and squarely, so that faces
/// lie in each other. Checked by the volumes and by closed meshes.
fn pairs(args: &[String]) {
    let count: usize = args[0].parse().unwrap();
    let solids: Vec<(String, own::Shape)> = args[1..]
        .iter()
        .filter_map(|file| {
            let path = Path::new(file);
            let part = own::Shape::read_step(path).ok()?;
            Some((path.file_stem()?.to_string_lossy().into_owned(), part.solid(0)?))
        })
        .collect();
    let mut dice = Dice(0x1234_5678_9ABC_DEF1);
    let (mut asked, mut refused, mut wrong) = (0, 0, 0);
    for (i, (name, a)) in solids.iter().enumerate() {
        let clock = Instant::now();
        let mut slowest = 0.0f64;
        for n in 0..count {
            let (other, b) = if n % 4 < 2 { (name, a) } else { let o = &solids[(i + 1) % solids.len()]; (&o.0, &o.1) };
            let (p, q) = (a.bbox(), b.bbox());
            let middle = |b: [f64; 6]| -> V { std::array::from_fn(|k| (b[k] + b[k + 3]) / 2.0) };
            let square = n % 2 == 1;
            let (axis, angle) = if square { ([X, Y, Z][n / 2 % 3], f64::from(n as u32 / 6 % 4) * std::f64::consts::FRAC_PI_2) } else { (dice.dir(), dice.roll() * 6.0) };
            let shift: V = std::array::from_fn(|k| middle(p)[k] - middle(q)[k] + (p[k + 3] - p[k]) * if square { [0.0, 0.5, -0.5][(n / 2 + k) % 3] } else { dice.roll() - 0.5 });
            let moved = b.moved(middle(q), axis, angle, shift);
            let one = Instant::now();
            let results = (a.cut(&moved), a.common(&moved), a.fuse(&moved));
            slowest = slowest.max(one.elapsed().as_secs_f64());
            asked += 1;
            let what = if square { "square" } else { "free" };
            match results {
                (Ok(c), Ok(m), Ok(f)) => {
                    let (va, vb) = (a.volume(), b.volume());
                    let off = [(c.volume() + m.volume() - va) / va, (f.volume() + m.volume() - va - vb) / (va + vb)];
                    let open = [&c, &m, &f].map(|s| !closed(s));
                    if off.iter().any(|x| x.abs() > 3e-6) || open.contains(&true) {
                        wrong += 1;
                        println!("  {name} {n} with {other}, {what}: volumes off {:.1e} {:.1e}, open {open:?}", off[0], off[1]);
                    }
                }
                (c, m, f) => {
                    refused += 1;
                    println!("  {name} {n} with {other}, {what}: {:?} {:?} {:?}", c.err().map(|e| e.0), m.err().map(|e| e.0), f.err().map(|e| e.0));
                }
            }
        }
        println!("{name:26} {count} pairs, {:.0} ms each, slowest {:.0}", clock.elapsed().as_secs_f64() * 1e3 / count as f64, slowest * 1e3);
    }
    println!("{asked} pairs, {refused} refused, {wrong} wrong");
}

/// Blocks against those of the yardstick. A half-space is a body of another kind there, and never seen by itself.
fn tools() {
    let mut dice = Dice(0x0F0F_1234_5678_9ABC);
    let mut wrong = 0;
    for n in 0..300 {
        // Along the axes as well as freely.
        let dir = |dice: &mut Dice| if n % 3 == 0 { [X, Y, Z, [0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]][(dice.roll() * 6.0) as usize % 6] } else { dice.dir() };
        let at: V = std::array::from_fn(|_| dice.roll() * 50.0 - 25.0);
        let z = dir(&mut dice);
        let mut x = dir(&mut dice);
        while (0..3).map(|k| x[k] * z[k]).sum::<f64>().abs() > 0.99 {
            x = dir(&mut dice);
        }
        let tool = Tool::Block { origin: at, z, x, size: std::array::from_fn(|_| 1.0 + dice.roll() * 20.0) };
        let list = numbering(&tool.own().body(100), &tool.occ().body(100).unwrap());
        if !list.is_empty() {
            wrong += 1;
            if wrong < 4 {
                println!("{tool:?}: {list:?}");
            }
        }
    }
    println!("300 blocks, {wrong} differ");
}
