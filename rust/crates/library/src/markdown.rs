//! Documents written as Markdown: Dimension's own manual, the free documents that come with it, and whatever a person adds.
//!
//! A document may begin with a few lines between `---` marks that give its title, family and licence. Headings become its
//! sections (`### 4.2 Holes` is section 4.2), pictures its figures (`![Figure 4-1. A blind hole](figures/4-1.png)`), and
//! a line `<!-- page 12 -->` says where page 12 of the printed original begins. Without such lines every chapter counts
//! as a page.

use std::sync::LazyLock;

use regex::Regex;

use crate::standards::{Figure, Index, Section};

/// A page of a document without page marks is closed at the next paragraph once it is this long, in characters.
const LONG_PAGE: usize = 6000;

/// A Markdown document taken apart. The text of the sections is cut out of `text`.
pub(crate) struct Parsed {
    pub index: Index,
    pub pages: Vec<String>,
    pub text: String,
    /// For each section of the index where its heading begins in the text, and its level.
    pub starts: Vec<(usize, usize)>,
}

static PAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^<!--\s*page\s+(\d{1,5})\s*-->$").expect("fixed pattern"));
static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(#{1,6})\s+(.+?)\s*#*$").expect("fixed pattern"));
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^((?:[A-Z]{1,2}[.-]?)?\d{1,3}(?:[.-]\d{1,3})*|[A-Z](?:\.\d{1,3})+)[.):]?\s+(\S.*)$").expect("fixed pattern"));
static ANNEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^((?i:annex|appendix|chapter|part|section)\s+(?:[A-Z]{1,4}|\d{1,3}))\b[\s.:–—-]*(.*)$").expect("fixed pattern"));
static PICTURE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"!\[([^\]]*)\]\(\s*<?([^)>"]+?)>?\s*(?:"[^"]*")?\)"#).expect("fixed pattern"));
static CAPTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?i:figure|fig\.?)\s+([A-Z]{0,2}[.-]?\d+(?:[.-]\d+)*[a-z]?)\s*(?:[.:–—-]+\s*)?(.*)$").expect("fixed pattern"));
static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\*\*|__|`").expect("fixed pattern"));

/// The value of a line of the opening lines, without its quotes.
fn value(text: &str) -> &str {
    text.trim().trim_matches(['"', '\''])
}

/// Takes a document apart. `id` names it, and is its title when the text gives none.
pub(crate) fn parse(id: &str, text: String) -> Parsed {
    let mut index = Index { id: id.into(), title: String::new(), family: String::new(), pages: 0, text: "markdown".into(), license: String::new(), sections: Vec::new(), figures: Vec::new() };
    let text = text.trim_start_matches('\u{feff}').to_owned();
    let mut body = 0;
    if let Some(rest) = text.strip_prefix("---\n")
        && let Some(end) = rest.find("\n---\n")
    {
        for line in rest[..end].lines() {
            let Some((key, given)) = line.split_once(':') else { continue };
            match key.trim().to_lowercase().as_str() {
                "title" => index.title = value(given).into(),
                "family" => index.family = value(given).into(),
                "license" | "licence" => index.license = value(given).into(),
                "text" if value(given) == "ocr" => index.text = "ocr".into(),
                _ => {}
            }
        }
        body = 4 + end + 5;
    }

    let marked = text[body..].lines().any(|line| PAGE.is_match(line.trim()));
    let mut pages: Vec<String> = Vec::new();
    // The page being filled; 0 before the first.
    let mut page = 0;
    let mut starts = Vec::new();
    let mut captions = Vec::new();
    let mut fenced = false;
    let mut blank = true;
    let mut at = body;
    for line in text[body..].split_inclusive('\n') {
        let (start, bare) = (at, line.trim());
        at += line.len();
        if bare.starts_with("```") || bare.starts_with("~~~") {
            fenced = !fenced;
        }
        if !fenced && let Some(mark) = PAGE.captures(bare) {
            page = mark[1].parse().unwrap_or(page + 1).max(1);
            pages.resize(pages.len().max(page), String::new());
            continue;
        }
        let head = if fenced { None } else { HEAD.captures(bare) };
        let level = head.as_ref().map_or(0, |h| h[1].len());
        if !marked && !bare.is_empty() {
            let filled = pages.last().is_none_or(|p| p.trim().is_empty());
            let long = blank && !fenced && pages.last().is_some_and(|p| p.len() > LONG_PAGE);
            if pages.is_empty() || !filled && (long || (1..=2).contains(&level)) {
                pages.push(String::new());
            }
            page = pages.len();
        }
        if page == 0 && !bare.is_empty() {
            // Text before the first page mark belongs to the first page.
            page = 1;
            pages.resize(pages.len().max(1), String::new());
        }
        if let Some(head) = head {
            let title = MARKS.replace_all(&head[2], "").trim().to_owned();
            if level == 1 && index.title.is_empty() {
                index.title.clone_from(&title);
            } else if title != index.title {
                let (number, title) = match (ANNEX.captures(&title), NUMBER.captures(&title)) {
                    (Some(c), _) => (c[1].to_owned(), c[2].to_owned()),
                    (_, Some(c)) => (c[1].to_owned(), c[2].to_owned()),
                    _ => (String::new(), title),
                };
                index.sections.push(Section { number, title, page });
                starts.push((start, level));
            }
        } else if !fenced {
            for picture in PICTURE.captures_iter(line) {
                let (says, file) = (picture[1].trim(), picture[2].trim());
                let (number, title) = match CAPTION.captures(says) {
                    Some(c) => (c[1].to_owned(), c[2].trim_end_matches('.').to_owned()),
                    None => (file.rsplit(['/', '\\']).next().and_then(|f| f.rsplit_once('.')).map_or(file, |f| f.0).to_owned(), says.to_owned()),
                };
                // A figure in two pictures: the second goes by its own name.
                let twice = index.figures.iter().any(|f| f.number == number);
                let number = if twice { format!("{number} continued") } else { number };
                index.figures.push(Figure { number, title, page, crop: Some(file.replace("%20", " ")), frame: None });
            }
            // A caption in the text, for a document whose pictures are its pages.
            if bare.len() < 140
                && let Some(c) = CAPTION.captures(MARKS.replace_all(bare, "").trim_matches(['*', '_', ' ']))
                && !c[2].ends_with(['.', ',', ';'])
                && c[2].starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
            {
                captions.push(Figure { number: c[1].to_owned(), title: c[2].to_owned(), page, crop: None, frame: None });
            }
        }
        if let Some(text) = page.checked_sub(1).and_then(|n| pages.get_mut(n)) {
            text.push_str(line);
        }
        blank = bare.is_empty();
    }
    for caption in captions {
        if !index.figures.iter().any(|f| f.number.eq_ignore_ascii_case(&caption.number)) {
            index.figures.push(caption);
        }
    }
    for page in &mut pages {
        *page = page.trim_matches('\n').to_owned();
    }
    if index.title.is_empty() {
        index.title = id.into();
    }
    index.pages = pages.len();
    Parsed { index, pages, text, starts }
}

/// The words of the heading a paragraph begins with, and whether there is text under it in the same paragraph.
pub(crate) fn heading_of(paragraph: &str) -> Option<(String, bool)> {
    let (first, rest) = paragraph.split_once('\n').unwrap_or((paragraph, ""));
    let head = HEAD.captures(first.trim())?;
    Some((MARKS.replace_all(&head[2], "").trim().to_owned(), !rest.trim().is_empty()))
}

impl Parsed {
    /// The section at this place of the index with those below it: its first and last page and its text, with the page
    /// marks written `[page 12]`.
    pub fn section(&self, at: usize) -> (usize, usize, String) {
        let (start, level) = self.starts[at];
        let next = (at + 1..self.starts.len()).find(|&n| self.starts[n].1 <= level);
        let end = next.map_or(self.text.len(), |n| self.starts[n].0);
        let first = self.index.sections[at].page;
        let mut last = first;
        let mut out = format!("[page {first}]\n");
        for line in self.text[start..end].lines() {
            match PAGE.captures(line.trim()) {
                Some(mark) => {
                    out.push_str(&format!("[page {}]\n", &mark[1]));
                    last = mark[1].parse().unwrap_or(last);
                }
                None => {
                    out.push_str(line);
                    out.push('\n');
                }
            }
        }
        // A mark right before the next heading begins the page of that one.
        let out = out.trim_end();
        let (out, last) = match out.rsplit_once('\n') {
            Some((before, mark)) if last > first && mark == format!("[page {last}]") => (before.trim_end(), last - 1),
            _ => (out, last),
        };
        if !self.text.contains("<!-- page") {
            last_page(self, at, next)
                .map(|last| (first, last, out.to_owned()))
                .unwrap_or_else(|| (first, first, out.to_owned()))
        } else {
            (first, last, out.to_owned())
        }
    }
}

/// The page a section without page marks ends on.
fn last_page(parsed: &Parsed, at: usize, next: Option<usize>) -> Option<usize> {
    let first = parsed.index.sections[at].page;
    let last = next.map_or(parsed.index.pages, |n| {
        let page = parsed.index.sections[n].page;
        // The next one opens its own page unless it shares this one.
        if page > first { page - 1 } else { page }
    });
    Some(last.max(first))
}
