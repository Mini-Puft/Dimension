//! Stops a build that would pass on what may not be passed on.
//!
//! The library of the program may hold only documents that are named here. No file may share a run of words with one of
//! the licensed standards on this computer, and neither they nor the programs may name a person or a company: the user of
//! this computer, and the words listed one to a line in work/private-words.txt, if there is one.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use regex::bytes::Regex as Bytes;
use serde_json::Value;

use crate::Done;

const MANUAL: &str = "dimension-manual";
/// Our own manual; "Distribution Limits: Public" on NASA's report server; a work of the US Government without a copyright.
const FREE: [&str; 3] = [MANUAL, "nasa-ksc-gp-435", "navedtra-14040"];
/// So many words in a row that are the same are no accident.
const RUN: usize = 12;

/// What was looked at, and what is wrong with it.
struct Report {
    licensed: usize,
    problems: Vec<String>,
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// What lies in a folder, in the order of the names.
fn inside(folder: &Path) -> Done<Vec<PathBuf>> {
    let mut found = std::fs::read_dir(folder).map_err(|why| format!("{}: {why}", folder.display()))?.map(|e| Ok(e?.path())).collect::<Done<Vec<_>>>()?;
    found.sort();
    Ok(found)
}

fn files_below(folder: &Path, found: &mut Vec<PathBuf>) -> Done {
    for path in inside(folder)? {
        if path.is_dir() {
            files_below(&path, found)?;
        } else {
            found.push(path);
        }
    }
    Ok(())
}

fn read(path: &Path) -> Done<String> {
    std::fs::read_to_string(path).map_err(|why| format!("{}: {why}", path.display()).into())
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// The text of a file without what it says in the words of others by right: titles of documents, passages of free ones.
fn own_words(path: &Path) -> Done<String> {
    let text = read(path)?;
    if name(path) != "rulebook.json" {
        return Ok(text);
    }
    let mut book: Value = serde_json::from_str(&text)?;
    for rule in book["rules"].as_array_mut().ok_or("The rule book holds no rules.")? {
        for source in rule["sources"].as_array_mut().ok_or("A rule has no list of sources.")? {
            let free = source["document"].as_str().is_some_and(|d| FREE.contains(&d));
            let source = source.as_object_mut().ok_or("A source of a rule cannot be read.")?;
            source.shift_remove("title");
            if free {
                source.shift_remove("near");
            }
        }
    }
    Ok(book.to_string())
}

/// Finds any of the words in a program, whichever way it keeps its texts. The program must be in small letters.
fn finder(private: &[String]) -> Done<Bytes> {
    let mut ways: Vec<Vec<u8>> = Vec::new();
    for word in private {
        ways.extend([word.clone().into_bytes(), word.replace('\\', "/").into_bytes(), word.encode_utf16().flat_map(u16::to_le_bytes).collect()]);
    }
    let ways: Vec<String> = ways.iter().map(|way| way.iter().map(|b| format!(r"\x{b:02x}")).collect()).collect();
    Ok(Bytes::new(&format!("(?s-u:{})", ways.join("|")))?)
}

/// `private` are the words that name a person or a company, `here` the folder of the project.
fn check(root: &Path, program: &Path, person: &str, private: &[String]) -> Done<Report> {
    let data = program.join("data");
    let mut names: Vec<String> = private.iter().map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect();
    names.push(person.to_lowercase());
    let mut bad = Vec::new();
    for path in inside(&data.join("library"))? {
        if !FREE.contains(&name(&path).as_str()) {
            bad.push(format!("{} is in the library", name(&path)));
        }
    }
    for gone in ["standards", "rules/rules.yaml"] {
        if data.join(gone).exists() {
            bad.push(format!("{gone} is in the folder"));
        }
    }
    // Fonts may be passed on only together with their licences.
    for licence in ["LICENSE_OSIFONT", "LICENSE_ROUTED_GOTHIC", "LICENSE_DEJAVU"] {
        if !data.join("fonts").join(licence).is_file() {
            bad.push(format!("fonts/{licence} is missing"));
        }
    }
    // The programs themselves: the folder names of this computer hold the name of its user.
    let mut hidden = names.clone();
    hidden.push(root.to_string_lossy().to_lowercase());
    let hidden = finder(&hidden)?;
    for path in inside(program)?.iter().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))) {
        if hidden.is_match(&std::fs::read(path)?.to_ascii_lowercase()) {
            bad.push(format!("{} names a person, a company or a folder of this computer", name(path)));
        }
    }

    let mut paths = Vec::new();
    files_below(&data, &mut paths)?;
    let mut texts: Vec<(String, Vec<String>)> = Vec::new();
    for path in paths.iter().filter(|p| p.extension().is_some_and(|e| ["md", "yaml", "json", "txt"].iter().any(|k| e == *k))) {
        let text = own_words(path)?;
        let low = text.to_lowercase();
        if names.iter().any(|word| low.contains(word)) {
            bad.push(format!("{} names a person or a company", path.strip_prefix(&data)?.display()));
        }
        // The free documents quote each other and the standards as they please.
        let folder = path.parent().map(name).unwrap_or_default();
        if (folder != MANUAL && FREE.contains(&folder.as_str())) || name(path) == "b41.json" {
            continue;
        }
        texts.push((name(path), words(&text)));
    }
    let runs: HashMap<&[String], &str> = texts.iter().flat_map(|(file, found)| found.windows(RUN).map(move |run| (run, file.as_str()))).collect();

    let standards = root.join("data/standards");
    let mut licensed = 0;
    for folder in if standards.is_dir() { inside(&standards)? } else { Vec::new() } {
        let doc = folder.join("doc.md");
        if FREE.contains(&name(&folder).as_str()) || !doc.is_file() {
            continue;
        }
        licensed += 1;
        for run in words(&read(&doc)?).windows(RUN) {
            // Rows of numbers (scales, sizes) belong to nobody.
            if let Some(file) = runs.get(run)
                && run.iter().filter(|w| w.len() > 2 && w.bytes().all(|b| b.is_ascii_lowercase())).count() >= 6
            {
                bad.push(format!("{file} shares with {}: {}", name(&folder), run.join(" ")));
            }
        }
    }
    Ok(Report { licensed, problems: bad })
}

pub fn run(root: &Path, program: &Path) -> Done {
    let list = root.join("work/private-words.txt");
    let private: Vec<String> = if list.is_file() { read(&list)?.lines().map(str::to_owned).collect() } else { Vec::new() };
    let home = PathBuf::from(std::env::var_os("USERPROFILE").ok_or("Windows does not say who is using this computer.")?);
    let person = Some(name(&home)).filter(|n| !n.is_empty()).ok_or("Windows does not say who is using this computer.")?;
    let report = check(root, program, &person, &private)?;
    println!("Checked against {} licensed documents: {} problems.", report.licensed, report.problems.len());
    for line in report.problems.iter().take(20) {
        println!("  {line}");
    }
    if report.problems.is_empty() { Ok(()) } else { Err("Something in the folder may not be passed on.".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: &str = "The width of every visible line shall be twice that of the thin lines used beside it on the sheet.";

    fn put(folder: &Path, file: &str, text: impl AsRef<[u8]>) {
        let path = folder.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn problems(root: &Path) -> Vec<String> {
        check(root, &root.join("out"), "Pat Example", &["Acme Works".into(), String::new()]).unwrap().problems
    }

    #[test]
    fn what_may_not_be_passed_on_is_found() {
        let root = std::env::temp_dir().join(format!("dimension-shareable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let out = root.join("out");
        for licence in ["LICENSE_OSIFONT", "LICENSE_ROUTED_GOTHIC", "LICENSE_DEJAVU"] {
            put(&out, &format!("data/fonts/{licence}"), "free");
        }
        put(&root, "data/standards/sold/doc.md", RULE);
        put(&out, "data/library/dimension-manual/document.md", "Visible lines are drawn thick, thin lines at half that width.");
        put(&out, "data/library/navedtra-14040/document.md", RULE);
        put(&out, "data/rules/rulebook.json", format!(r#"{{"rules": [{{"sources": [{{"document": "sold", "title": "{RULE}"}}, {{"document": "navedtra-14040", "near": "{RULE}"}}]}}]}}"#));
        put(&out, "Dimension.exe", b"\x00nothing to see\xff");
        assert_eq!(problems(&root), Vec::<String>::new());

        // A passage of a licensed standard, whatever its case and punctuation, in a text of our own and in the rule book.
        put(&out, "data/guides/lines.md", RULE.to_uppercase().replace(' ', ", "));
        assert!(problems(&root).iter().all(|p| p.starts_with("lines.md shares with sold: ")) && !problems(&root).is_empty());
        put(&out, "data/guides/lines.md", "Nothing.");
        put(&out, "data/rules/rulebook.json", format!(r#"{{"rules": [{{"sources": [{{"document": "sold", "near": "{RULE}"}}]}}]}}"#));
        assert!(problems(&root)[0].starts_with("rulebook.json shares with sold: "));
        put(&out, "data/rules/rulebook.json", r#"{"rules": []}"#);

        // Names, in a text and in a program.
        put(&out, "data/guides/lines.md", "Drawn by PAT EXAMPLE.");
        assert_eq!(problems(&root).len(), 1);
        put(&out, "data/guides/lines.md", "Nothing.");
        let wide: Vec<u8> = "ACME Works".encode_utf16().flat_map(u16::to_le_bytes).collect();
        for raw in [b"\xff\x00Acme Works\x00".to_vec(), wide, root.to_string_lossy().replace('\\', "/").into_bytes()] {
            put(&out, "Dimension.exe", raw);
            assert_eq!(problems(&root), ["Dimension.exe names a person, a company or a folder of this computer"]);
        }
        put(&out, "Dimension.exe", "");

        put(&out, "data/library/sold/document.md", "Text.");
        std::fs::remove_file(out.join("data/fonts/LICENSE_DEJAVU")).unwrap();
        assert_eq!(problems(&root), ["sold is in the library", "fonts/LICENSE_DEJAVU is missing"]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
