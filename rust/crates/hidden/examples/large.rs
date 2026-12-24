//! Times on a large model: large file.step [views]. Exact lines of ours; with --occ also OpenCascade's mesh lines.
use std::{path::Path, time::Instant};
use dimension_kernel::{FileKind, Shape};
mod common;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let t = Instant::now();
    let own = dimension_solid::Shape::read_step(Path::new(&a[0])).unwrap();
    println!("read {:.0?}, {} faces, {} edges", t.elapsed(), own.faces.len(), own.edges.len());
    let t = Instant::now();
    let model = dimension_hidden::Model::new(&own);
    println!("prepared {:.0?}", t.elapsed());
    let t = Instant::now();
    let deflection = 0.2;
    // --exact leaves the mesh out: it takes long on some shapes.
    let fast = (!a.iter().any(|x| x == "--exact")).then(|| {
        let mesh = own.mesh(deflection, 0.2);
        println!("meshed {:.0?}, {} triangles", t.elapsed(), mesh.corners.len());
        let t = Instant::now();
        let fast = dimension_hidden::FastModel::of(&model, mesh, deflection);
        println!("mesh prepared {:.0?}", t.elapsed());
        fast
    });
    let views: Vec<&str> = a[1..].iter().map(String::as_str).filter(|v| !v.starts_with('-')).collect();
    let occ = a.iter().any(|x| x == "--occ").then(|| {
        let t = Instant::now();
        let s = Shape::read(Path::new(&a[0]), FileKind::Step).unwrap();
        println!("OpenCascade reads {:.0?}", t.elapsed());
        let b = s.bbox().unwrap();
        let size = ((b[3] - b[0]).powi(2) + (b[4] - b[1]).powi(2) + (b[5] - b[2]).powi(2)).sqrt();
        let t = Instant::now();
        s.mesh((size * 2e-4).clamp(0.02, 0.2), 0.2).unwrap();
        println!("OpenCascade meshes {:.0?}", t.elapsed());
        s
    });
    for (name, c) in common::cameras() {
        if !views.is_empty() && !views.contains(&name) {
            continue;
        }
        let t = Instant::now();
        print!("{name:6}");
        if !a.iter().any(|x| x == "--mesh") {
            let l = model.lines(c.eye, c.right, 0.02, false).unwrap();
            let taken = t.elapsed();
            let long = |l: &[dimension_hidden::Line]| l.iter().flat_map(|l| l.points.windows(2)).map(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1])).sum::<f64>();
            print!(" ours exact {taken:.0?}, {} visible ({:.3} mm) {} hidden ({:.3} mm)", l.visible.len(), long(&l.visible), l.hidden.len(), long(&l.hidden));
        }
        if let Some(fast) = &fast {
            let t = Instant::now();
            let f = fast.lines(c.eye, c.right, false).unwrap();
            print!("; ours mesh {:.0?}, {} {}", t.elapsed(), f.visible.len(), f.hidden.len());
        }
        if let Some(s) = &occ {
            let t = Instant::now();
            let l = s.hidden_lines_fast(c.eye, c.right, false).unwrap();
            print!("; OpenCascade mesh {:.0?}, {} {}", t.elapsed(), l.visible.len(), l.hidden.len());
        }
        println!();
    }
}
