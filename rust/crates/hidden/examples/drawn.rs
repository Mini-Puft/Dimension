//! What reaches the drawing: the lines after `dimension-geom` has tidied them, and the features it finds with them.
//!
//! drawn [-v] [--fast] [--view=NAME] file.step ...    --fast compares the lines made from meshes
use std::path::Path;
use std::sync::Arc;

use dimension_geom::body::Body;
use dimension_geom::geom2d as g;
use dimension_geom::project::{Entities, ViewGeom, ViewOptions};
use dimension_hidden::{FastModel, Model};
use dimension_kernel::{FileKind, Shape};

mod common;
use common::*;

fn text(e: &Entities) -> Vec<String> {
    let mut out: Vec<String> = e.by_id.values().map(|e| serde_json::to_string(e).unwrap()).collect();
    let mut alias: Vec<String> = e.alias.iter().map(|(a, b)| format!("{a} is {b}")).collect();
    alias.sort();
    out.extend(alias);
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let verbose = args.iter().any(|a| a == "-v");
    let only = args.iter().find_map(|a| a.strip_prefix("--view="));
    let loose: f64 = args.iter().find_map(|a| a.strip_prefix("--loose=")).map_or(0.0, |x| x.parse().unwrap());
    for f in args.iter().filter(|a| !a.starts_with('-')) {
        let body = Arc::new(Body::new(Shape::read(Path::new(f), FileKind::Step).unwrap(), "").unwrap());
        let own = dimension_solid::Shape::read_step(Path::new(f)).unwrap();
        let model = Model::new(&own);
        let fine = dimension_geom::project::mesh_deflection(&body);
        let mesh = args.iter().any(|a| a == "--fast").then(|| FastModel::of(&model, own.mesh(fine, 0.2), fine));
        println!("{}", Path::new(f).file_stem().unwrap().to_string_lossy());
        for (name, camera) in cameras() {
            if only.is_some_and(|o| o != name) {
                continue;
            }
            for tangent_edges in [false, true] {
                let options = ViewOptions { tangent_edges, fast: mesh.is_some(), ..Default::default() };
                let theirs = ViewGeom::new(body.clone(), camera, &options).unwrap();
                let mut ours = ViewGeom::new(body.clone(), camera, &options).unwrap();
                let theirs_deflection = theirs.deflection;
                let (visible, hidden) = if let Some(mesh) = &mesh {
                    let raw = mesh.lines(camera.eye, camera.right, tangent_edges).unwrap();
                    tidy_fast(raw.visible, raw.hidden, raw.smooth)
                } else {
                    let raw = model.lines(camera.eye, camera.right, theirs.deflection, tangent_edges).unwrap();
                    let points = |l: Vec<dimension_hidden::Line>| l.into_iter().map(|l| l.points).collect::<Vec<_>>();
                    tidy(points(raw.visible), points(raw.hidden), points(raw.smooth))
                };
                let c = ours.center3;
                let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
                let origin = [dot(c, camera.right), dot(c, camera.up)];
                let shift = |l: Vec<Polyline>| l.into_iter().map(|p| p.into_iter().map(|p| g::sub(p, origin)).collect()).collect::<Vec<Polyline>>();
                (ours.visible, ours.hidden) = (shift(visible), shift(hidden));
                ours.bbox = g::box_of(ours.visible.iter().flatten());
                (ours.vis_grid, ours.hid_grid) = grids(ours.bbox, &ours.visible, &ours.hidden);
                // Geom compares curves of 25 points with these lines; --loose=X makes room for how coarse those are.
                let (mut theirs, exact) = (theirs, theirs_deflection);
                (theirs.deflection, ours.deflection) = (exact + loose, exact + loose);
                let (a, b) = (text(ours.entities()), text(theirs.entities()));
                let mut report = String::new();
                for x in b.iter().filter(|x| !a.contains(x)) {
                    report += &format!("\n      theirs {}", &x[..x.len().min(200)]);
                }
                for x in a.iter().filter(|x| !b.contains(x)) {
                    report += &format!("\n      ours   {}", &x[..x.len().min(200)]);
                }
                if mesh.is_some() && a != b {
                    // Which of the two meshes is right? The exact lines tell.
                    let sure = text(ViewGeom::new(body.clone(), camera, &ViewOptions { tangent_edges, ..Default::default() }).unwrap().entities());
                    let id = |x: &String| x.split(',').next().unwrap_or_default().to_string();
                    let differ: Vec<String> = a.iter().filter(|x| !b.contains(x)).map(id).collect();
                    for x in sure.iter().filter(|x| differ.contains(&id(x))) {
                        report += &format!("\n      exact  {}", &x[..x.len().min(200)]);
                    }
                }
                let features = if a == b { "features equal".to_string() } else { format!("FEATURES DIFFER {} {}", a.len(), b.len()) };
                let mut counts = Vec::new();
                for (class, x, y) in [("V", &ours.visible, &theirs.visible), ("H", &ours.hidden, &theirs.hidden)] {
                    let (missing, extra, turned) = pair(x, y, 2.0 * exact);
                    counts.push(format!("{class} {}={} -{} +{} ~{turned}", x.len(), y.len(), missing.len(), extra.len()));
                    for (who, list, ids) in [("theirs", y, missing), ("ours  ", x, extra)] {
                        for i in ids {
                            let l = &list[i];
                            report += &format!("\n      {who} {class}{i} n{} {:.4?} {:.4?} {:.4?} length {:.4}", l.len(), l[0], at(l, 0.5), l[l.len() - 1], length(l));
                        }
                    }
                }
                // Two polylines drawn within the deflection of one curve may lie twice that apart.
                let tol = 2.0 * exact + 1e-4;
                let mut ink = Vec::new();
                for (class, x, y) in [("V", &ours.visible, &theirs.visible), ("H", &ours.hidden, &theirs.hidden)] {
                    let ((extra, a), (missing, b)) = (stray(x, y, tol), stray(y, x, tol));
                    if extra + missing > 1e-3 {
                        ink.push(format!("{class} extra {extra:.3} missing {missing:.3} far {:.3}", a.max(b)));
                    }
                }
                let ink = if ink.is_empty() { "ink equal".to_string() } else { format!("INK DIFFERS {}", ink.join(", ")) };
                let off = ours.bbox.iter().zip(&theirs.bbox).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
                println!("  {name:6} {} {features}  {ink}  box {off:.0e}  {}{}", if tangent_edges { "with tangents" } else { "plain        " }, counts.join("  "), if verbose { report.as_str() } else { "" });
            }
        }
    }
}
