//! Adds a document to a folder of standards and says what came of it: `add <file> <folder>`.
use std::path::{Path, PathBuf};
use dimension_library::{Standards, add};

fn main() -> dimension_library::Result<()> {
    let given: Vec<_> = std::env::args().skip(1).collect();
    let [file, folder] = given.as_slice() else { panic!("add <file> <folder>") };
    let standards = Standards::new(Path::new("none")).with_added(Some(PathBuf::from(folder)));
    let about = add::About { replace: true, ..Default::default() };
    println!("{:#?}", add::add(&standards, Path::new(file), &about, &mut |_, _| ())?);
    Ok(())
}
