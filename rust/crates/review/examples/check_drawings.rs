//! Checks drawings and writes what was found, for rust/tools/compare_check.py.
//!
//!     check_drawings OUT.jsonl drawing.dsd [drawing.dsd ...]

use std::io::Write;
use std::path::Path;
use std::time::Instant;

use dimension_document::{Document, Kit};
use dimension_review::{Summary, check, coverage};
use dimension_sheet::DataFolder;
use serde_json::{Value, json};

fn said<T: serde::Serialize>(result: Result<T, dimension_document::DraftError>) -> Value {
    result.map_or_else(|e| json!({"error": e.0}), |v| serde_json::to_value(v).unwrap_or(Value::Null))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, drawings @ ..] = &args[..] else { return Err("check_drawings OUT.jsonl drawing.dsd ...".into()) };
    let kit = Kit::load(DataFolder::find()?, None)?;
    let mut out = std::fs::File::create(out)?;
    for path in drawings {
        let mut document = Document::new(kit.clone());
        let opened = document.open(Path::new(path)).map(|_| ());
        let row = match opened {
            Err(e) => json!({"path": path, "error": e.0}),
            Ok(()) => {
                let ids: Vec<String> = document.drawing.sheets.iter().map(|s| s.id.clone()).collect();
                for id in &ids {
                    drop(document.layout(Some(id)));
                }
                let start = Instant::now();
                let checked = said(check(&mut document, None).map(Summary::of));
                let check_ms = start.elapsed().as_secs_f64() * 1e3;
                let start = Instant::now();
                let covered = said(coverage(&mut document));
                json!({"path": path, "check": checked, "coverage": covered, "check_ms": check_ms, "coverage_ms": start.elapsed().as_secs_f64() * 1e3})
            }
        };
        writeln!(out, "{row}")?;
    }
    Ok(())
}
