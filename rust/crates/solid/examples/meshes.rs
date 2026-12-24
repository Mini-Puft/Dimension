//! Looks at the meshes: closed, how far off the faces, volume, and the same numbers for `dimension-kernel`.
//!
//! meshes [deflection] [angular] file.step ...
use std::path::Path;
use std::time::Instant;

use dimension_kernel as occ;
use dimension_solid as own;

type V = [f64; 3];

fn volume(triangles: &[[V; 3]]) -> f64 {
    let det = |[a, b, c]: &[V; 3]| a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
    triangles.iter().map(det).sum::<f64>() / 6.0
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut number = |or: f64| args.first().and_then(|a| a.parse::<f64>().ok()).inspect(|_| drop(args.remove(0))).unwrap_or(or);
    let (deflection, angular) = (number(0.1), number(0.5));
    let mut bad = 0;
    for file in &args {
        let path = Path::new(file);
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let (Ok(a), Ok(b)) = (own::Shape::read_step(path), occ::Shape::read(path, occ::FileKind::Step)) else { continue };
        let clock = Instant::now();
        let mesh = a.mesh(deflection, angular);
        let time = clock.elapsed().as_secs_f64();
        let clock = Instant::now();
        b.mesh(deflection, angular).unwrap();
        let time_occ = clock.elapsed().as_secs_f64();
        let theirs = b.triangles().unwrap();
        let exact = a.volume();
        let off = a.mesh_error(&mesh);
        let (vol, vol_occ) = (mesh.volume(), volume(&theirs));
        let ok = mesh.is_closed() && mesh.failed.is_empty() && off <= deflection * 1.05;
        bad += usize::from(!ok);
        println!(
            "{name:26} {:6} / {:6} triangles, {} {}, off by {off:.4}, volume {:+.2e} / {:+.2e}   {:7.1} / {:7.1} ms{}",
            mesh.corners.len(), theirs.len(), if mesh.is_closed() { "closed" } else { "OPEN" },
            if mesh.failed.is_empty() { String::new() } else { format!("FAILED {:?}", mesh.failed) },
            vol / exact - 1.0, vol_occ / exact - 1.0, time * 1e3, time_occ * 1e3, if ok { "" } else { "   <--" }
        );
    }
    println!("{} files, {bad} not as asked", args.len());
}
