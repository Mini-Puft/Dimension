//! Where on the sheet each finding is, as JSON, for a marked-up picture: `[x0, y0, x1, y1]` in sheet mm round the lettering,
//! the crossing or the narrow place it speaks of.
//!
//!     where_found drawing.dsd

use std::path::Path;

use dimension_document::{Document, Kit};
use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_review::{Finding, check};
use dimension_sheet::DataFolder;
use dimension_sheet::placed::Placed;

/// Everything an item draws as short steps along its lines and the edges of its lettering.
fn points(p: &Placed) -> Vec<Pt> {
    let edges = p.texts.iter().flat_map(|t| { let q = t.polygon(0.0); (0..q.len()).map(|i| (q[i], q[(i + 1) % q.len()])).collect::<Vec<_>>() });
    let lines = p.segments(None).map(|(a, b, _)| (a, b)).chain(edges);
    lines.flat_map(|(a, b)| { let n = g::dist(a, b).ceil().max(1.0) as usize; (0..=n).map(move |i| g::lerp(a, b, i as f64 / n as f64)) }).collect()
}

fn round(p: Pt, by: f64) -> Box2 {
    [p[0] - by, p[1] - by, p[0] + by, p[1] + by]
}

fn place(f: &Finding, own: Option<&Placed>, other: Option<&Placed>) -> Option<Box2> {
    let (Some(own), Some(other)) = (own, other) else {
        let lettering = |p: &Placed| p.texts.iter().map(|t| g::box_of(&t.polygon(0.0))).reduce(g::box_union).or(p.bounds());
        return f.at.map(|p| round(p, 4.0)).or_else(|| own.and_then(lettering));
    };
    if f.code.contains("CROSS") {
        let crossing = own.segments(None).find_map(|(a, b, _)| other.segments(None).find_map(|(c, d, _)| g::seg_intersection(a, b, c, d)));
        if let Some(p) = crossing {
            return Some(round(p, 4.0));
        }
    }
    if f.code == "TOO_CLOSE" || f.code.contains("CROSS") || f.code.ends_with("_ON_LINE") {
        let (one, two) = (points(own), points(other));
        let nearest = one.iter().flat_map(|a| two.iter().map(move |b| (g::dist(*a, *b), *a, *b))).min_by(|a, b| a.0.total_cmp(&b.0))?;
        return Some(round(g::lerp(nearest.1, nearest.2, 0.5), 5.0));
    }
    place(f, Some(own), None)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut document = Document::new(Kit::load(DataFolder::find()?, None)?);
    document.open(Path::new(&std::env::args().nth(1).ok_or("Which drawing?")?)).map_err(|e| e.0)?;
    let mut out = vec![];
    for f in check(&mut document, None).map_err(|e| e.0)? {
        let layout = document.layout(Some(&f.sheet)).map_err(|e| e.0)?;
        let find = |id: &Option<String>| id.as_deref().and_then(|id| layout.placed.iter().find(|p| p.id == id));
        out.push(serde_json::json!({"code": f.code, "sheet": f.sheet, "view": f.view, "box": place(&f, find(&f.item), find(&f.other_item))}));
    }
    println!("{}", serde_json::to_string(&out)?);
    Ok(())
}
