//! The built-in guides: what to dimension and how, and the standards quick reference.
//!
//! They are plain Markdown files in `guides` in the data folder. The AI reads them a section at a time; the window shows
//! them under Help.

use std::path::Path;

use indexmap::IndexMap;
use serde::Serialize;

use crate::python::quoted;
use crate::{Result, read_text, said};

/// Each guide and what it is about.
pub const TOPICS: [(&str, &str); 4] = [
    ("dimensioning", "What to dimension and how: order of work, placement rules, choosing datums, what each kind of part and feature needs, where to tighten tolerances."),
    ("standards", "Quick reference for ASME Y14.5 and ISO practice: lines, symbols, tolerance forms, fits, hole callouts, geometric tolerances, datums, surface texture, views, title block."),
    ("review", "Showing the finished drawing to the person and acting on their marks: open_for_review, reading the marks, making the corrections, replying, and asking when a note is unclear."),
    ("fusion", "Handing a part from Fusion to Dimension with its threads, material, part number and fits: the exporter that writes the hand-over file, what comes across by itself, and how the tools use it."),
];

/// A `## ` section, or a `### ` one titled `Parent / Child`. The text includes the heading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Overview {
    pub about: &'static str,
    pub sections: Vec<String>,
}

pub fn guide_text(data: &Path, topic: &str) -> Result<String> {
    if !TOPICS.iter().any(|(name, _)| *name == topic) {
        let names: Vec<_> = TOPICS.iter().map(|t| t.0).collect();
        return said(format!("There is no guide {}. Guides are: {}.", quoted(topic), names.join(", ")));
    }
    read_text(&data.join("guides").join(format!("{topic}.md")))
}

pub fn sections(data: &Path, topic: &str) -> Result<Vec<Section>> {
    Ok(split(&guide_text(data, topic)?))
}

fn split(text: &str) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    let mut parent = "";
    for line in text.lines() {
        let title = if let Some(title) = line.strip_prefix("## ") {
            parent = title.trim();
            Some(parent.to_owned())
        } else {
            line.strip_prefix("### ").map(|title| format!("{parent} / {}", title.trim()))
        };
        if let Some(title) = title {
            out.push(Section { title, text: line.to_owned() });
        } else if let Some(section) = out.last_mut() {
            section.text.push('\n');
            section.text.push_str(line);
        }
    }
    for section in &mut out {
        section.text = section.text.trim().to_owned();
    }
    out
}

/// The section of that title, else those whose title holds the words, else the first three whose text does.
pub fn find_section(data: &Path, topic: &str, wanted: &str) -> Result<String> {
    let rows = sections(data, topic)?;
    let key = wanted.trim().to_lowercase();
    let titles: Vec<_> = rows.iter().map(|s| s.title.to_lowercase()).collect();
    let join = |texts: Vec<&str>| Ok(texts.join("\n\n"));
    let of_title = |test: &dyn Fn(&str) -> bool| -> Vec<&str> { rows.iter().zip(&titles).filter(|(_, title)| test(title)).map(|(s, _)| s.text.as_str()).collect() };

    if let Some(&exact) = of_title(&|title| title == key || title.rsplit(" / ").next() == Some(&key)).first() {
        if exact.lines().count() > 1 {
            return Ok(exact.to_owned());
        }
        // A heading with nothing of its own under it: with the sections beneath it.
        let start = format!("{key} / ");
        let below = of_title(&|title| format!("{title} / ").contains(&start));
        return join([exact].into_iter().chain(below.into_iter().filter(|text| *text != exact)).collect());
    }
    let partial = of_title(&|title| title.contains(&key));
    if !partial.is_empty() {
        return join(partial);
    }
    let hits: Vec<_> = rows.iter().map(|s| s.text.as_str()).filter(|text| text.to_lowercase().contains(&key)).take(3).collect();
    if !hits.is_empty() {
        return join(hits);
    }
    let have: Vec<_> = rows.into_iter().map(|s| s.title).collect();
    said(format!("The {topic} guide has no section about {}. Sections: {}.", quoted(wanted), have.join("; ")))
}

pub fn overview(data: &Path) -> Result<IndexMap<&'static str, Overview>> {
    let entry = |(topic, about)| Ok((topic, Overview { about, sections: sections(data, topic)?.into_iter().map(|s| s.title).collect() }));
    TOPICS.into_iter().map(entry).collect()
}
