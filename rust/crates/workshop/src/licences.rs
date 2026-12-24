//! The licences of every Rust library that goes into the two programs, as one text file.
//!
//! The metadata comes from `cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-msvc`. A library whose
//! source holds no licence file is listed with the licence its manifest names.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde_json::Value;

use crate::Done;

const PROGRAMS: [&str; 2] = ["dimension-window", "dimension-program"];
const NAMES: [&str; 6] = ["LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE"];

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

/// The packages the programs are linked from, without those only used to build or test, in the order of their names.
fn linked(meta: &Value) -> Done<Vec<&Value>> {
    let packages: HashMap<&str, &Value> = list(&meta["packages"]).map(|p| (text(p, "id"), p)).collect();
    let nodes: HashMap<&str, &Value> = list(&meta["resolve"]["nodes"]).map(|n| (text(n, "id"), n)).collect();
    let own: HashSet<&str> = list(&meta["workspace_members"]).filter_map(Value::as_str).collect();
    let mut todo: Vec<&str> = own.iter().copied().filter(|id| packages.get(id).is_some_and(|p| PROGRAMS.contains(&text(p, "name")))).collect();
    if todo.len() != PROGRAMS.len() {
        return Err("The list of libraries does not hold both programs.".into());
    }
    let mut seen: HashSet<&str> = todo.iter().copied().collect();
    while let Some(id) = todo.pop() {
        let node = nodes.get(id).ok_or_else(|| format!("The list of libraries says nothing about {id}."))?;
        for dep in list(&node["deps"]) {
            let id = text(dep, "pkg");
            if list(&dep["dep_kinds"]).any(|k| k["kind"].is_null()) && seen.insert(id) {
                todo.push(id);
            }
        }
    }
    let mut found = Vec::new();
    for id in seen.difference(&own) {
        found.push(*packages.get(id).ok_or_else(|| format!("The list of libraries does not describe {id}."))?);
    }
    found.sort_by_key(|p| (text(p, "name"), text(p, "version")));
    Ok(found)
}

/// The licence files beside a manifest, in the order of their names.
fn licence_texts(manifest: &Path) -> Done<Vec<String>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(manifest.parent().ok_or("A library has no folder.")?)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_uppercase();
        if entry.file_type()?.is_file() && NAMES.iter().any(|start| name.starts_with(start)) {
            files.push((name, entry.path()));
        }
    }
    files.sort();
    files.iter().map(|(_, path)| Ok(String::from_utf8_lossy(&std::fs::read(path)?).replace("\r\n", "\n").replace('\r', "\n").trim().to_owned())).collect()
}

pub fn write(metadata: &Path, out: &Path) -> Done {
    let raw = std::fs::read_to_string(metadata)?;
    let meta: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
    let packages = linked(&meta)?;
    let mut lines = vec!["Libraries written in Rust that Dimension is built from, each under its own licence.".to_owned(), String::new()];
    // Each text once, with the libraries it applies to.
    let mut texts: Vec<(String, Vec<String>)> = Vec::new();
    for package in &packages {
        let name = format!("{} {}", text(package, "name"), text(package, "version"));
        let licence = Some(text(package, "license")).filter(|l| !l.is_empty()).unwrap_or("see its licence file");
        lines.push(format!("{name}: {licence}  {}", text(package, "repository")).trim_end().to_owned());
        for found in licence_texts(Path::new(text(package, "manifest_path")))? {
            match texts.iter_mut().find(|(known, _)| *known == found) {
                Some((_, names)) if names.contains(&name) => {}
                Some((_, names)) => names.push(name.clone()),
                None => texts.push((found, vec![name.clone()])),
            }
        }
    }
    for (licence, names) in &texts {
        lines.extend([String::new(), "=".repeat(100), format!("Applies to: {}", names.join(", ")), String::new(), licence.clone()]);
    }
    // For the editor of Windows, like the other texts beside the programs.
    std::fs::write(out, (lines.join("\n") + "\n").replace('\n', "\r\n"))?;
    println!("{} libraries, {} different licence texts", packages.len(), texts.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_what_is_linked_into_the_programs_is_listed() {
        let package = |name: &str| json!({"id": name, "name": name, "version": "1.0.0"});
        let dep = |name: &str, kind: Value| json!({"pkg": name, "dep_kinds": [{"kind": kind}]});
        let packages = ["dimension-window", "dimension-program", "dimension-workshop", "inner", "outer", "builder", "chore"].map(package);
        let mut meta = json!({
            "packages": packages,
            "workspace_members": ["dimension-window", "dimension-program", "dimension-workshop"],
            "resolve": {"nodes": [
                {"id": "dimension-window", "deps": [dep("outer", Value::Null), dep("builder", json!("build"))]},
                {"id": "dimension-program", "deps": []},
                {"id": "dimension-workshop", "deps": [dep("chore", Value::Null)]},
                {"id": "outer", "deps": [dep("inner", Value::Null)]},
                {"id": "inner", "deps": []},
            ]},
        });
        let names: Vec<_> = linked(&meta).unwrap().iter().map(|p| text(p, "name").to_owned()).collect();
        assert_eq!(names, ["inner", "outer"]);
        meta["workspace_members"] = json!(["dimension-window"]);
        assert!(linked(&meta).is_err());
    }
}
