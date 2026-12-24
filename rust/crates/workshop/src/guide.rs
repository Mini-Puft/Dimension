//! Writes docs/USER_GUIDE.md: the text of docs/user-guide.source.md, with the tables of the tools and checks in the
//! place marked `{{TOOLS}}`. They come straight from the program, so the guide cannot go stale.

use std::fmt::Write;
use std::path::Path;

use dimension_review::RULES;
use dimension_tools::TOOLS;

use crate::Done;

const PLACE: &str = "{{TOOLS}}";
/// The groups of tools, in the order of the guide, and what each is for.
const GROUPS: [(&str, &str); 8] = [
    ("Dimensions", "The dimensioning tools. Each takes feature ids and places itself."),
    ("Notes and symbols", "Notes, geometric tolerances, datums, surface finish and centre lines."),
    ("Views", "Put views of the part on the sheet."),
    ("Sheet", "Sheets, title block, revisions and the drafting standard."),
    ("File", "Start, open, save and export."),
    ("Look", "See what is there. These change nothing."),
    ("Edit", "Change, move, delete, undo."),
    ("Review", "Show the finished drawing to the person, read the marks they made on it, answer them. In the window, Open for review takes up the Mark box tool and List markups shows the Review notes panel."),
];

/// Everything the guide says about the tools and the checks.
fn tables() -> Done<String> {
    if let Some(tool) = TOOLS.iter().find(|t| GROUPS.iter().all(|(group, _)| *group != t.group)) {
        return Err(format!("The guide has no place for the group {} of {}.", tool.group, tool.name).into());
    }
    let mut out = String::from("## The tools\n\n");
    for (group, about) in GROUPS {
        write!(out, "### {group}\n\n{about}\n\n| Tool | What it does | Example |\n| --- | --- | --- |\n")?;
        for tool in TOOLS.iter().filter(|t| t.group == group) {
            writeln!(out, "| `{}` | {} | `{}` |", tool.name, tool.description, tool.example)?;
        }
        out.push('\n');
    }
    out.push_str("## What each tool needs\n\n");
    for (group, _) in GROUPS {
        for tool in TOOLS.iter().filter(|t| t.group == group && !t.properties.is_empty()) {
            write!(out, "**`{}`**\n\n", tool.name)?;
            for (name, schema) in &tool.properties {
                let need = if tool.required.contains(&name.as_str()) { "required" } else { "optional" };
                let mut text = schema["description"].as_str().unwrap_or_default().to_owned();
                if let (true, Some(choices)) = (text.is_empty(), schema["enum"].as_array()) {
                    let choices: Vec<String> = choices.iter().map(|c| c.as_str().map_or_else(|| c.to_string(), str::to_owned)).collect();
                    text = format!("One of: {}.", choices.join(", "));
                }
                writeln!(out, "{}", format!("- `{name}` ({need}): {text}").trim_end_matches([':', ' ']))?;
            }
            out.push('\n');
        }
    }
    out.push_str("## What the rule check tests\n\nErrors must be fixed. Warnings are advice.\n\n| Code | Meaning |\n| --- | --- |\n");
    for (code, text) in RULES {
        writeln!(out, "| `{code}` | {text} |")?;
    }
    Ok(out.trim_end().to_owned())
}

fn build(root: &Path) -> Done<String> {
    let source = std::fs::read_to_string(root.join("docs/user-guide.source.md"))?.replace("\r\n", "\n");
    let (before, after) = source.split_once(PLACE).ok_or_else(|| format!("docs/user-guide.source.md has no line {PLACE}."))?;
    Ok(format!("{before}{}{after}", tables()?))
}

pub fn write(root: &Path) -> Done {
    let target = root.join("docs/USER_GUIDE.md");
    std::fs::write(&target, build(root)?)?;
    println!("wrote docs/USER_GUIDE.md");
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_guide_is_up_to_date() {
        let root = crate::root();
        let kept = std::fs::read_to_string(root.join("docs/USER_GUIDE.md")).unwrap().replace("\r\n", "\n");
        assert!(kept == super::build(root).unwrap(), "run: cargo run -p dimension-workshop -- guide");
    }
}
