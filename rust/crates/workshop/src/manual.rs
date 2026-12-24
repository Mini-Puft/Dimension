//! Puts Dimension's own manual together: docs/manual/*.md to the library of the program.
//!
//! The text is written by hand. A line `![@name: caption]` becomes a numbered figure of its chapter; the picture is that
//! of the rule book (rules/figures/NAME.png) or, for a name that starts with `extra-`, one that lies in the manual's own
//! folder already. References such as "section 6.2" and "chapter 7" are checked against the headings.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use regex::Regex;

use crate::Done;

const HEAD: &str = "---
title: Dimension's manual of dimensioning practice
family: Dimension
license: Copyright 2026 Mini-Puft (https://github.com/Mini-Puft). Creative Commons Attribution 4.0 International, https://creativecommons.org/licenses/by/4.0/
---
# Dimension's manual of dimensioning practice

";

/// Where the manual lies in the program.
pub fn folder(root: &Path) -> PathBuf {
    root.join("data/library/dimension-manual")
}

struct Manual {
    /// The document without its head.
    text: String,
    sections: usize,
    /// The names of its pictures, in their order.
    figures: Vec<String>,
    problems: Vec<String>,
}

/// Numbers the figures and checks what the text refers to.
fn put_together(source: &str) -> Done<Manual> {
    let heading = Regex::new(r"^(#{2,4}) (\d+(?:\.\d+)*) ")?;
    let picture = Regex::new(r"^!\[@([\w-]+): (.+)\]$")?;
    let (mut chapter, mut count) = (String::new(), 0);
    let mut heads = HashSet::new();
    let mut made = Manual { text: String::new(), sections: 0, figures: Vec::new(), problems: Vec::new() };
    for line in source.lines() {
        if let Some(found) = heading.captures(line) {
            heads.insert(found[2].to_owned());
            if found[1].len() == 2 {
                (chapter, count) = (found[2].to_owned(), 0);
            }
        }
        if let Some(found) = picture.captures(line) {
            count += 1;
            made.text += &format!("![Figure {chapter}-{count}. {}](figures/{}.png)\n", &found[2], &found[1]);
            made.figures.push(found[1].to_owned());
        } else {
            made.text += line;
            made.text.push('\n');
        }
    }
    made.sections = heads.len();
    for found in Regex::new(r"\b[Ss]ections? (\d+\.\d+)(?: to (\d+\.\d+))?(?: and (\d+\.\d+))?")?.captures_iter(&made.text) {
        made.problems.extend(found.iter().skip(1).flatten().filter(|n| !heads.contains(n.as_str())).map(|n| format!("no section {}", n.as_str())));
    }
    for found in Regex::new(r"\b[Cc]hapters? (\d+)")?.captures_iter(&made.text) {
        if !heads.contains(&found[1]) {
            made.problems.push(format!("no chapter {}", &found[1]));
        }
    }
    Ok(made)
}

/// The hand-written chapters, one after the other.
fn source(root: &Path) -> Done<String> {
    let mut files = std::fs::read_dir(root.join("docs/manual"))?.map(|e| Ok(e?.path())).collect::<Done<Vec<_>>>()?;
    files.retain(|p| p.extension().is_some_and(|e| e == "md"));
    files.sort();
    let texts = files.iter().map(|p| Ok(std::fs::read_to_string(p)?.replace("\r\n", "\n").trim_matches('\n').to_owned() + "\n")).collect::<Done<Vec<_>>>()?;
    Ok(texts.join("\n"))
}

pub fn write(root: &Path) -> Done {
    let out = folder(root);
    let figures = out.join("figures");
    std::fs::create_dir_all(&figures)?;
    let mut made = put_together(&source(root)?)?;
    for name in &made.figures {
        let target = figures.join(format!("{name}.png"));
        if !name.starts_with("extra-") {
            let from = root.join("data/rules/figures").join(format!("{name}.png"));
            std::fs::copy(&from, &target).map_err(|why| format!("{}: {why}", from.display()))?;
        } else if !target.is_file() {
            made.problems.push(format!("no picture {name}"));
        }
    }
    for entry in std::fs::read_dir(&figures)? {
        let path = entry?.path();
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        if path.extension().is_some_and(|e| e == "png") && !made.figures.iter().any(|f| *f == name) {
            made.problems.push(format!("picture not used: {name}.png"));
        }
    }
    std::fs::write(out.join("document.md"), format!("{HEAD}{}", made.text))?;
    println!("{} words, {} sections, {} figures", made.text.split_whitespace().count(), made.sections, made.figures.len());
    if made.problems.is_empty() { Ok(()) } else { Err(made.problems.join("\n").into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_are_numbered_and_references_checked() {
        let made = put_together("## 1 Lines\n![@thick: Thick lines]\n### 1.1 Thin\nSee sections 1.1 to 1.2, and chapter 3.\n![@thin: Thin]\n## 2 Views\n![@front: Front]\n").unwrap();
        assert_eq!(made.figures, ["thick", "thin", "front"]);
        assert!(made.text.contains("\n![Figure 1-2. Thin](figures/thin.png)\n## 2 Views\n![Figure 2-1. Front](figures/front.png)\n"));
        assert_eq!(made.problems, ["no section 1.2", "no chapter 3"]);
        assert_eq!(made.sections, 3);
    }

    #[test]
    fn the_manual_is_up_to_date() {
        let root = crate::root();
        let made = put_together(&source(root).unwrap()).unwrap();
        let kept = std::fs::read_to_string(folder(root).join("document.md")).unwrap().replace("\r\n", "\n");
        assert_eq!(made.problems, Vec::<String>::new());
        assert!(kept == format!("{HEAD}{}", made.text), "run: cargo run -p dimension-workshop -- manual");
    }
}
