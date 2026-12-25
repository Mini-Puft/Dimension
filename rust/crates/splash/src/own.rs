//! What a person has of their own in `Documents\Dimension`, counted the way they think of it: a standard is one document,
//! however many pictures of pages it has.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Own {
    pub standards: usize,
    /// The files beside the standards: drawings, templates, the title block and whatever else they keep there.
    pub projects: usize,
}

impl Own {
    pub fn count(folder: &Path) -> Own {
        let beside = fs::read_dir(folder).into_iter().flatten().flatten().filter(|entry| !entry.file_name().eq_ignore_ascii_case("Standards"));
        Own { standards: standards(&folder.join("Standards")), projects: beside.map(|entry| files(&entry.path())).sum() }
    }
}

/// How many files there are in it, or 1 when it is one. (A link to a folder elsewhere is one thing.)
fn files(path: &Path) -> usize {
    if fs::symlink_metadata(path).is_ok_and(|about| about.is_dir()) {
        fs::read_dir(path).into_iter().flatten().flatten().map(|entry| files(&entry.path())).sum()
    } else {
        1
    }
}

/// The documents: a folder with something in it, or a single Markdown or PDF file. A PDF that was read in has a folder
/// of the same name beside it, and the two are one.
fn standards(folder: &Path) -> usize {
    let mut names = BTreeSet::new();
    for path in fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()) {
        let is_folder = path.is_dir();
        let name = if is_folder { path.file_name() } else { path.file_stem() }.unwrap_or_default().to_string_lossy().to_lowercase();
        let ending = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let counts = if is_folder { fs::read_dir(&path).is_ok_and(|mut inside| inside.next().is_some()) } else { matches!(ending.as_str(), "md" | "markdown" | "pdf") && name != "readme" };
        if counts && !name.starts_with('.') {
            // As the library names them: only letters and digits tell two apart.
            names.insert(name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join("-"));
        }
    }
    names.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_standard_is_one_document_however_many_files_it_has() {
        let folder = std::env::temp_dir().join(format!("dimension-own-{}", std::process::id()));
        assert_eq!(Own::count(&folder), Own::default());
        for file in [
            "Standards/iso-1101/doc.md", "Standards/iso-1101/p001.png", "Standards/iso-1101/p002.png", "Standards/ISO 1101.pdf", "Standards/shop rules.md",
            "Standards/How to add your standards.txt", "Standards/README.md", "Templates/Shop A3.dsdt", "Title block.yaml", "Bracket.dsd", "Old/Shaft.DSD", "Old/shaft.pdf",
        ] {
            let file = folder.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "x").unwrap();
        }
        fs::create_dir_all(folder.join("Standards/empty")).unwrap();
        let own = Own::count(&folder);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(own, Own { standards: 2, projects: 5 });
    }
}
