//! How many dimensions the views of drawings carry, and how often their lines cross.
//!
//!     view_loads drawing.dsd [drawing.dsd ...]

use std::path::Path;

use dimension_document::{Document, Kit};
use dimension_review::loads;
use dimension_sheet::DataFolder;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let kit = Kit::load(DataFolder::find()?, None)?;
    println!("lengths angles others crossings mixed dense  view");
    for path in std::env::args().skip(1) {
        let mut document = Document::new(kit.clone());
        document.open(Path::new(&path)).map_err(|e| e.0)?;
        let name = Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        for sheet in document.drawing.sheets.iter().map(|s| s.id.clone()).collect::<Vec<_>>() {
            let layout = document.layout(Some(&sheet)).map_err(|e| e.0)?;
            for l in loads(&layout).iter().filter(|l| l.lengths + l.angles + l.others > 2) {
                println!("{:7} {:6} {:6} {:9} {:5} {:5.1}  {name} {sheet} {}", l.lengths, l.angles, l.others, l.crossings, l.mixed, l.room, l.view);
            }
        }
    }
    Ok(())
}
