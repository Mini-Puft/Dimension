//! Reads files and prints what is in them: `count [--present | --joined] file.igs ...`, with `--present` as the present reader
//! (OpenCascade) sees them, with `--joined` with loose faces joined.

use std::path::Path;
use std::time::Instant;

use dimension_iges::LooseFaces;

fn main() {
    let mut files: Vec<String> = std::env::args().skip(1).collect();
    let option = if files.first().is_some_and(|f| f.starts_with("--")) { files.remove(0) } else { String::new() };
    let present = option == "--present";
    let loose = if option == "--joined" { LooseFaces::Joined } else { LooseFaces::AsWritten };
    for file in files {
        let path = Path::new(&file);
        let start = Instant::now();
        let said = if present {
            match dimension_kernel::Shape::read(path, dimension_kernel::FileKind::Iges) {
                Ok(s) => {
                    let raw = s.body(100_000).expect("a body");
                    format!("{} solids {} faces {} edges volume {:.6}", s.solid_count(), raw.faces.len(), raw.edges.len(), s.volume())
                }
                Err(e) => e.to_string(),
            }
        } else {
            match dimension_iges::read_as(path, loose) {
                Ok((s, notes)) => {
                    let raw = s.body(100_000);
                    let notes: String = notes.iter().map(|n| format!("\n    {n}")).collect();
                    format!("{} solids {} faces {} edges volume {:.6}{notes}", s.solid_count(), raw.faces.len(), raw.edges.len(), s.volume())
                }
                Err(e) => e.to_string(),
            }
        };
        println!("{} [{:.0} ms] {said}", path.file_name().unwrap_or_default().to_string_lossy(), start.elapsed().as_secs_f64() * 1e3);
    }
}
