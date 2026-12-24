//! How long the drawing takes for one edit and for getting the sheet ready to show: `edit_times DRAWING.dsd`

use std::time::Instant;

use dimension_document::Kit;
use dimension_sheet::DataFolder;
use dimension_window::desk::Desk;
use serde_json::json;

fn main() {
    let drawing = std::env::args().nth(1).expect("edit_times DRAWING.dsd");
    let mut desk = Desk::new(DataFolder::find().map_err(Into::into).and_then(|data| Kit::load(data, None)).expect("the program's data"));
    let ms = |since: Instant| since.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    desk.open(&drawing).expect("a drawing");
    println!("opened in {:.0} ms", ms(t));
    let t = Instant::now();
    let state = desk.state();
    let sheet = state.sheet.expect("a sheet");
    println!("first sheet ready in {:.0} ms: {} shapes, {} items, {} edges", ms(t), sheet.scene.prims.len(), sheet.items.len(), sheet.features.len());
    for n in 0..5 {
        let t = Instant::now();
        desk.run("add_note", json!({"text": format!("NOTE {n}"), "x": 50 + 5 * n, "y": 50})).expect("a note");
        let edit = ms(t);
        let t = Instant::now();
        desk.state();
        println!("a note added in {edit:.0} ms, the sheet ready again in {:.0} ms", ms(t));
    }
}
