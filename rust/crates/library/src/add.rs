//! Adding a document to the person's own folder of standards.
//!
//! A Markdown file is copied with the pictures it shows. A PDF becomes a Markdown document with a picture of every page;
//! the PDF is kept beside it. The file the person points at is never changed.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::python::quoted;
use crate::standards::{Standards, is_markdown, plain_id};
use crate::{Error, Result, markdown, read_text, said, unreadable};

/// What a person is told about how to write one.
pub const ADVICE: &str = "Markdown (.md) works best: headings with the section numbers ('## 4.2 Hole callouts'), tables as tables, and pictures beside the text. A PDF is accepted too; its text is taken out page by page and every page is kept as a picture.";

const HOW_TO: &str = include_str!("how_to_add.txt");

/// What can be said about a document besides its file.
#[derive(Debug, Clone, Default)]
pub struct About {
    pub title: Option<String>,
    /// Who issued it, for example `ASME`, `ISO`, `Company`; `Textbook` for a book, which ranks behind the standards.
    pub family: Option<String>,
    /// Put in place of one of the same name that was added before.
    pub replace: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Added {
    pub id: String,
    pub title: String,
    pub pages: usize,
    pub sections: usize,
    pub figures: usize,
    pub folder: String,
    /// What the person should know about how well it could be read.
    pub note: String,
}

/// Makes the folder and puts the page on how to add documents into it. Says where it is.
pub fn prepare_folder(standards: &Standards) -> Result<PathBuf> {
    let Some(folder) = standards.added_folder() else {
        return said("The folder for your own standards is not known: this person has no home folder. Set DIMENSION_STANDARDS to a folder.");
    };
    std::fs::create_dir_all(folder).map_err(|e| Error::Said(format!("The folder {} cannot be made: {e}.", folder.display())))?;
    let page = folder.join("How to add your standards.txt");
    if !page.exists() {
        std::fs::write(&page, HOW_TO.replace('\n', "\r\n")).map_err(|e| unreadable(&page, e))?;
    }
    Ok(folder.to_path_buf())
}

/// Adds a Markdown or PDF file. `progress` is told how many pages of how many are done.
pub fn add(standards: &Standards, file: &Path, about: &About, progress: &mut dyn FnMut(usize, usize)) -> Result<Added> {
    let ending = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let pdf = ending == "pdf";
    if !pdf && !is_markdown(file) {
        return said(format!("Dimension reads .md and .pdf files; {} is neither. {ADVICE}", file.display()));
    }
    if !file.is_file() {
        return said(format!("There is no file {}.", file.display()));
    }
    let folder = prepare_folder(standards)?;
    let id = plain_id(&file.file_stem().unwrap_or_default().to_string_lossy());
    let target = folder.join(&id);
    if target.exists() && !about.replace {
        return said(format!("There is already a document {} in {}. Give replace=true to put this one in its place.", quoted(&id), folder.display()));
    }
    // Made complete beside its place first: a fault on the way leaves what was there.
    let making = folder.join(format!(".{id}.part"));
    let clear = |path: &Path| if path.exists() { std::fs::remove_dir_all(path).map_err(|e| Error::Said(format!("{} cannot be replaced: {e}.", path.display()))) } else { Ok(()) };
    clear(&making)?;
    std::fs::create_dir_all(&making).map_err(|e| unreadable(&making, e))?;
    let made = if pdf { from_pdf(file, &making, about, progress) } else { from_markdown(file, &making, about) };
    let note = match made {
        Ok(note) => note,
        Err(why) => {
            let _ = clear(&making);
            return Err(why);
        }
    };
    clear(&target)?;
    std::fs::rename(&making, &target).map_err(|e| Error::Said(format!("{} cannot be written: {e}.", target.display())))?;
    let parsed = markdown::parse(&id, read_text(&target.join("document.md"))?);
    // Its id in the library may differ: what comes with the program keeps its own.
    let id = standards.id_at(&target.join("document.md")).unwrap_or(id);
    let index = parsed.index;
    Ok(Added { id, title: index.title, pages: index.pages, sections: index.sections.len(), figures: index.figures.len(), folder: target.display().to_string(), note })
}

/// The lines that open a document, with what was given and what the text already says.
fn opening(about: &About, title: &str, family: &str, more: &str) -> String {
    let line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = line(about.title.as_deref().unwrap_or(title));
    let family = line(about.family.as_deref().unwrap_or(family));
    let family = if family.is_empty() { String::new() } else { format!("family: {family}\n") };
    format!("---\ntitle: {title}\n{family}{more}---\n")
}

fn from_markdown(file: &Path, into: &Path, about: &About) -> Result<String> {
    let text = read_text(file)?;
    let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let parsed = markdown::parse(&name, text.clone());
    if parsed.pages.iter().all(|p| p.trim().is_empty()) {
        return said(format!("{} has no text in it.", file.display()));
    }
    let mut missing = Vec::new();
    let from = file.parent().unwrap_or(Path::new("."));
    for crop in parsed.index.figures.iter().filter_map(|f| f.crop.as_ref()) {
        let inside = Path::new(crop).components().all(|part| matches!(part, std::path::Component::Normal(_) | std::path::Component::CurDir)) && !crop.contains(':');
        let source = from.join(crop);
        if !inside || !source.is_file() {
            missing.push(crop.as_str());
            continue;
        }
        let target = into.join(crop);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| unreadable(parent, e))?;
        }
        std::fs::copy(&source, &target).map_err(|e| unreadable(&source, e))?;
    }
    let text = text.trim_start_matches('\u{feff}');
    // The opening lines are written afresh, so that a title given now counts.
    let text = if about.title.is_some() || about.family.is_some() {
        let (more, body) = match text.strip_prefix("---\n").and_then(|rest| rest.split_once("\n---\n")) {
            Some((head, body)) => (head.lines().filter(|l| !["title", "family"].contains(&l.split(':').next().unwrap_or_default().trim().to_lowercase().as_str())).map(|l| format!("{l}\n")).collect(), body),
            None => (String::new(), text),
        };
        opening(about, &parsed.index.title, &parsed.index.family, &more) + body
    } else {
        text.to_owned()
    };
    let target = into.join("document.md");
    std::fs::write(&target, text).map_err(|e| unreadable(&target, e))?;
    let mut note = Vec::new();
    if parsed.index.sections.is_empty() {
        note.push("It has no headings, so it can be searched but not read by section. Headings such as '## 4.2 Hole callouts' would help.".to_owned());
    }
    if !missing.is_empty() {
        let shown: Vec<_> = missing.iter().take(5).copied().collect();
        note.push(format!("{} of its pictures could not be found beside it and are left out: {}.", missing.len(), shown.join(", ")));
    }
    Ok(if note.is_empty() { "It can be searched and read now.".into() } else { note.join(" ") })
}

#[cfg(not(windows))]
fn from_pdf(_: &Path, _: &Path, _: &About, _: &mut dyn FnMut(usize, usize)) -> Result<String> {
    said("A PDF can only be read in on Windows. Save it as Markdown (.md) and add that.")
}

#[cfg(windows)]
fn from_pdf(file: &Path, into: &Path, about: &About, progress: &mut dyn FnMut(usize, usize)) -> Result<String> {
    let read = crate::pdf::read(file, &into.join("pages"), progress)?;
    let known = read.pages.iter().filter(|p| !p.text.trim().is_empty()).count();
    if known == 0 {
        return said(format!("No text could be read from {}, not even from the pictures of its pages.", file.display()));
    }
    let scanned = read.pages.iter().filter(|p| p.recognised).count();
    let title = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut text = opening(about, &title, "", if scanned > 0 { "text: ocr\n" } else { "" });
    for (n, page) in (1..).zip(&read.pages) {
        text.push_str(&format!("<!-- page {n} -->\n{}\n\n", with_headings(&page.text)));
    }
    let target = into.join("document.md");
    std::fs::write(&target, text).map_err(|e| unreadable(&target, e))?;
    std::fs::copy(file, into.join("original.pdf")).map_err(|e| unreadable(file, e))?;
    let trust = match scanned {
        0 => "Its text came from the PDF itself.".to_owned(),
        n if n == read.pages.len() => "It is a scan: the text was recognised from the pictures of its pages, so look at the page picture before trusting a number.".to_owned(),
        n => format!("{n} of its pages are scans whose text was recognised from the picture: look at the page picture before trusting a number there."),
    };
    Ok(format!("{trust} A Markdown version, where someone has checked the tables and the reading order, is read more reliably than a PDF."))
}

/// Marks the lines that are numbered headings, such as `4.2 Hole callouts`.
#[cfg(windows)]
fn with_headings(text: &str) -> String {
    use std::sync::LazyLock;

    use regex::Regex;
    static HEADING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s{0,12}((?:\d{1,2})(?:\.\d{1,2}){0,3}|(?i:annex|appendix)\s+[A-Z])\s{1,4}([A-Z][A-Za-z][^\n]{2,90}?)\s*$").expect("fixed pattern")
    });
    let mut out = String::new();
    for line in text.lines() {
        let line = line.trim_end();
        match HEADING.captures(line) {
            // A line of the table of contents ends in dots or a page number, a sentence in a full stop.
            Some(c) if !c[2].contains("...") && !c[2].contains(". .") && !c[2].ends_with(['.', ',', ';', ':']) && !c[2].ends_with(|c: char| c.is_ascii_digit()) => {
                let level = 2 + c[1].matches('.').count();
                let title = c[2].split_whitespace().collect::<Vec<_>>().join(" ");
                out.push_str(&format!("\n{} {} {title}\n\n", "#".repeat(level), &c[1]));
            }
            // What would be taken for Markdown is only text here.
            _ if line.starts_with('#') || line.starts_with("---") => out.push_str(&format!("\\{line}\n")),
            _ => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out.trim_matches('\n').to_owned()
}
