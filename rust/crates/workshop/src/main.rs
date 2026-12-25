//! The chores around the program. Run them from the folder `rust` with `cargo run -p dimension-workshop -- CHORE`:
//!
//! ```text
//! manual                    docs/manual/*.md to the manual inside the program
//! manual-pdf OUT.pdf        the manual as a PDF, printed by the Edge browser of Windows
//! guide                     docs/USER_GUIDE.md, with its tables straight from the program
//! icon                      the icon of the program
//! splash                    the picture of the start screen
//! licences META OUT.txt     the licences of the Rust libraries in the program
//! shareable FOLDER          stops a build that holds what may not be passed on
//! ```

mod guide;
mod icon;
mod licences;
mod manual;
mod manual_pdf;
mod shareable;
mod splash;

use std::path::Path;
use std::process::ExitCode;

/// What a chore answers: what it did, or why it could not.
type Done<T = ()> = Result<T, Box<dyn std::error::Error>>;

const USE: &str = "Give one of: manual | manual-pdf OUT.pdf | guide | icon | splash | licences METADATA.json OUT.txt | shareable FOLDER";

/// The folder of the project.
fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3).expect("the crate lies in rust/crates")
}

fn run(args: &[&str]) -> Done {
    match args {
        ["manual"] => manual::write(root()),
        ["manual-pdf", out] => manual_pdf::print(root(), Path::new(out)),
        ["guide"] => guide::write(root()),
        ["icon"] => icon::write(root()),
        ["splash"] => splash::write(root()),
        ["licences", metadata, out] => licences::write(Path::new(metadata), Path::new(out)),
        ["shareable", folder] => shareable::run(root(), Path::new(folder)),
        _ => Err(USE.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
