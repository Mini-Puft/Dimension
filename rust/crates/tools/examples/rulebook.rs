//! Builds `rules/rulebook.json` from `rules/rules.yaml`, the documents that come with the program and the standards of
//! whoever runs it: `rulebook [write]`. Run it from the project after a change to the rules or the manual.

use std::path::Path;

use dimension_library::Standards;
use dimension_library::rulebook::build::build;
use dimension_library::standards::added_folder;
use dimension_review::RULES;
use dimension_tools::TOOLS;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../data");
    let rules = std::fs::read_to_string(data.join("rules/rules.yaml"))?;
    let tools: Vec<_> = TOOLS.iter().map(|t| t.name).collect();
    let checks: Vec<_> = RULES.iter().map(|r| r.0).collect();
    let built = build(&Standards::new(&data).with_added(added_folder()), &rules, &tools, &checks)?;
    print!("{}", built.report());
    if built.missing > 0 {
        return Err("Some of the standards the rules name are not in your library, so nothing was written: their links would be lost.".into());
    }
    if std::env::args().nth(1).as_deref() == Some("write") && built.problems.is_empty() {
        built.write(&data.join("rules"))?;
    }
    Ok(())
}
