//! Set files: the drawings of one job in page order. The paths in one are relative to the file.

use std::path::{Component, Path, PathBuf};

use dimension_document::{DraftError, Map, Result, paths};
use dimension_sheet::data::for_disk;
use dimension_sheet::value::text;
use dimension_sheet::yaml;
use serde_json::{Value, json};

use crate::tool::refuse;

pub struct Set {
    pub title: String,
    pub drawings: Vec<PathBuf>,
}

/// The last part of a path as it was given, `..` too.
pub fn file_name(path: &Path) -> String {
    match path.components().next_back() {
        Some(last @ (Component::Normal(_) | Component::ParentDir)) => last.as_os_str().to_string_lossy().into_owned(),
        _ => String::new(),
    }
}

/// Lines longer than this are broken at a space, as every YAML writer does by default.
const WIDTH: usize = 80;

impl Set {
    pub fn read(file: &Path) -> Result<Set> {
        let name = file_name(file);
        if paths::ending(file) != "dset" {
            refuse!("{name} is not a set file (.dset).");
        }
        if !file.is_file() {
            refuse!("Set file not found: {}", file.display());
        }
        let written = paths::read_text(file).map_err(|e| DraftError(paths::failure(&e, file)))?;
        let (data, _) = yaml::read(&written).map_err(|e| DraftError(format!("The set file is damaged and cannot be read: {e}")))?;
        let drawings = data.get("dimension_set").and(data.get("drawings")).and_then(Value::as_array);
        let Some(drawings) = drawings.and_then(|all| all.iter().map(Value::as_str).collect::<Option<Vec<_>>>()) else {
            refuse!("{name} is not a Dimension set file.");
        };
        let beside = |d: &str| if Path::new(d).is_absolute() { d.into() } else { paths::resolved(&file.with_file_name("").join(d)) };
        let title = data.get("title").filter(|t| dimension_sheet::value::truthy(t)).map(text).unwrap_or_default();
        Ok(Set { title, drawings: drawings.into_iter().map(beside).collect() })
    }

    pub fn write(&self, file: &Path) -> Result<()> {
        let folder = file.parent().unwrap_or(file);
        // On another drive there is no way from the one to the other: then the full path.
        let listed: Vec<_> = self.drawings.iter().map(|d| paths::relative(d, folder).unwrap_or_else(|| paths::shown(d).replace('\\', "/"))).collect();
        let data: Map = [("dimension_set", json!(1)), ("title", json!(self.title)), ("drawings", json!(listed))].into_iter().map(|(k, v)| (k.into(), v)).collect();
        let written = folded(&yaml::write(&Value::Object(data), &yaml::Shared::default()));
        make_folder(folder)?;
        std::fs::write(file, for_disk(&written)).map_err(|e| DraftError(paths::unwritten(&e, file)))
    }
}

pub fn make_folder(folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder).map_err(|e| DraftError(paths::unwritten(&e, folder)))
}

/// The writer of drawing files breaks lines later than this file has them: long entries are broken again.
fn folded(written: &str) -> String {
    let mut out = String::new();
    for line in written.replace("\n  ", " ").lines() {
        let mut column = 0;
        for (n, word) in line.split(' ').enumerate() {
            let breaks = column > WIDTH && !word.is_empty();
            if n > 0 {
                out.push_str(if breaks { "\n  " } else { " " });
                column = if breaks { 2 } else { column + 1 };
            }
            out.push_str(word);
            column += word.chars().count();
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_title_is_broken_after_the_width() {
        let word = "abcdefghi ".repeat(12);
        let text = folded(&format!("title: {}\n- a\n", word.trim()));
        assert_eq!(text, format!("title: {}\n  {}\n- a\n", "abcdefghi ".repeat(8).trim(), "abcdefghi ".repeat(4).trim()));
    }
}
