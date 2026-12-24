//! The standards library: documents that can be searched and read.
//!
//! There are two shelves. What comes with the program is under `library` in the data folder: Dimension's own manual and
//! the documents that may be given to anyone. What a person adds is in their own folder, `Documents\Dimension\Standards`,
//! which no installation touches: there a Markdown file is a document as soon as it lies in the folder, and [`crate::add`]
//! turns a PDF into one.
//!
//! A document is a Markdown file, alone or in a folder with its pictures (see [`crate::markdown`]), or a folder in the
//! older form: `doc.md` with a block per page and `index.json` with its sections and figures. Beside the text there can be
//! a picture of every page. Figures are served as pictures because a drafting standard says as much in its figures as in
//! its words.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};
use std::time::SystemTime;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::markdown::{self, Parsed, heading_of};
use crate::python::{quoted, round2};
use crate::{Error, Result, first_chars, read_json, read_text, said, unreadable};

/// The longest text of a section that is returned, in characters.
const SECTION_CHARS: usize = 12_000;

static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[a-z0-9]+(?:\.[0-9]+)*").expect("fixed pattern"));
static STOP: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    "the a an of and or to in on for is are be by with as at it that this shall may see how what do i".split(' ').collect()
});

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Section {
    pub number: String,
    pub title: String,
    pub page: usize,
}

/// `crop` is the file of the cut-out picture, and `box` where it lies on the picture of the page (left, top, right,
/// bottom in pixels). Both are missing for a figure that could not be placed; it is served as the whole page.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Figure {
    pub number: String,
    #[serde(default)]
    pub title: String,
    pub page: usize,
    #[serde(default)]
    pub crop: Option<String>,
    #[serde(default, rename = "box")]
    pub frame: Option<[i64; 4]>,
}

/// The index file of a document.
#[derive(Debug, Clone, Deserialize)]
pub struct Index {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub family: String,
    pub pages: usize,
    #[serde(default)]
    pub(crate) text: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub sections: Vec<Section>,
    #[serde(default)]
    pub figures: Vec<Figure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub id: String,
    pub title: String,
    pub family: String,
    pub pages: usize,
    /// How many.
    pub sections: usize,
    /// How far the text can be trusted.
    pub text: &'static str,
    /// Whose it is: `added by the person` or `comes with Dimension`.
    pub from: &'static str,
}

/// Something in the person's folder that cannot be read as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Waiting {
    pub file: String,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Contents {
    pub id: String,
    pub title: String,
    pub pages: usize,
    pub sections: Vec<String>,
    /// How many.
    pub figures: usize,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub license: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Page {
    pub document: String,
    pub page: usize,
    pub pages: usize,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SectionText {
    pub document: String,
    pub section: String,
    /// First and last.
    pub pages: [usize; 2],
    pub text: String,
    pub truncated: bool,
    pub figures: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hit {
    pub document: String,
    pub page: usize,
    pub section: String,
    pub score: f64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Found {
    pub query: String,
    pub results: Vec<Hit>,
    pub next: &'static str,
}

/// A piece of a page about the size of a paragraph.
struct Chunk {
    page: usize,
    text: String,
    /// The heading it stands under; empty before the first.
    heading: String,
    /// Its words as they are looked for, one after the other, with a space around each.
    said: String,
    /// Part of a table of contents or an index, which names everything and explains nothing.
    listing: bool,
    /// How many words count for the search.
    words: usize,
}

struct Chunks {
    all: Vec<Chunk>,
    /// For each word the chunks that hold it, and how often.
    places: HashMap<String, Vec<(usize, u32)>>,
}

/// One document. Its text is read when it is first needed and then kept.
pub struct Document {
    folder: PathBuf,
    pub index: Index,
    /// Added by the person, not part of the program.
    pub added: bool,
    pages: OnceLock<Vec<String>>,
    chunks: OnceLock<Chunks>,
    /// Of a document in Markdown.
    parsed: Option<Parsed>,
}

impl Document {
    /// The text of every page, in order.
    pub fn pages(&self) -> Result<&[String]> {
        if let Some(parsed) = &self.parsed {
            return Ok(&parsed.pages);
        }
        if let Some(pages) = self.pages.get() {
            return Ok(pages);
        }
        static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^## Page (\d+)\s*$").expect("fixed pattern"));
        let text = read_text(&self.folder.join("doc.md"))?;
        let mut pages = vec![String::new(); self.index.pages];
        let heads: Vec<_> = HEAD.captures_iter(&text).filter_map(|c| Some((c.get_match(), c[1].parse::<usize>().ok()?))).collect();
        for (at, (head, number)) in heads.iter().enumerate() {
            let end = heads.get(at + 1).map_or(text.len(), |next| next.0.start());
            if let Some(page) = number.checked_sub(1).and_then(|n| pages.get_mut(n)) {
                text[head.end()..end].trim_matches('\n').clone_into(page);
            }
        }
        Ok(self.pages.get_or_init(|| pages))
    }

    fn chunks(&self) -> Result<&Chunks> {
        if let Some(chunks) = self.chunks.get() {
            return Ok(chunks);
        }
        static GAP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n\s*\n").expect("fixed pattern"));
        let mut all = Vec::new();
        let mut heading = String::new();
        // The page on which the section of that heading began.
        let mut began = 0;
        for (page, text) in (1..).zip(self.pages()?) {
            // A section without a number, such as an appendix, is not seen in the text: the index says that it has begun.
            let begun = |s: &&Section| (began + 1..page).contains(&s.page);
            if self.parsed.is_none() && self.index.sections.iter().any(|s| begun(&s)) {
                heading = section_at(&self.index, page - 1);
                began = page - 1;
            }
            let mut piece: Vec<&str> = Vec::new();
            let mut size = 0;
            let mut close = |piece: &mut Vec<&str>, heading: &str| {
                let text = std::mem::take(piece).join("\n");
                let listing = text.matches("....").count() + text.matches(". . . .").count() > 3;
                all.push(Chunk { page, text, heading: heading.into(), said: String::new(), listing, words: 1 });
            };
            // So far there are only headings in the piece.
            let mut bare = true;
            let titles: Vec<_> = if self.parsed.is_some() { Vec::new() } else { self.index.sections.iter().filter(|s| s.page == page && !s.number.is_empty()).collect() };
            let paragraphs = GAP.split(text).flat_map(|p| at_titles(p, &titles));
            for (paragraph, title) in paragraphs.map(|(p, t)| (p.trim(), t)).filter(|p| !p.0.is_empty()) {
                // A passage is of one section, so that what is found is found under its own heading.
                let head = match title {
                    Some(title) => Some((format!("{} {}", title.number, title.title), paragraph.lines().nth(1).is_some())),
                    None => self.parsed.as_ref().and_then(|_| heading_of(paragraph)),
                };
                if head.is_some() && !bare {
                    close(&mut piece, &heading);
                    size = 0;
                    bare = true;
                }
                bare &= head.as_ref().is_some_and(|h| !h.1);
                if let Some((words, _)) = head {
                    heading = words;
                    began = page;
                }
                piece.push(paragraph);
                size += paragraph.chars().count();
                if size > 700 {
                    close(&mut piece, &heading);
                    size = 0;
                    bare = true;
                }
            }
            if !piece.is_empty() {
                close(&mut piece, &heading);
            }
        }
        let mut places: HashMap<String, Vec<(usize, u32)>> = HashMap::new();
        for (at, chunk) in all.iter_mut().enumerate() {
            let mut words = terms(&chunk.text);
            chunk.said = format!(" {} ", words.join(" "));
            chunk.words = words.len().max(1);
            // What the heading names is what the passage is about.
            let named = terms(&chunk.heading);
            words.extend(std::iter::repeat_n(&named, 4).flatten().cloned());
            for word in words {
                let list = places.entry(word).or_default();
                match list.last_mut() {
                    Some((last, count)) if *last == at => *count += 1,
                    _ => list.push((at, 1)),
                }
            }
        }
        Ok(self.chunks.get_or_init(|| Chunks { all, places }))
    }

    fn is_textbook(&self) -> bool {
        self.index.family == "Textbook"
    }

    /// How much a passage of it counts beside an equally good one of another document: the standards are the authority,
    /// our own manual puts them in plain words, and the textbooks explain them. What the person added goes before the rest.
    fn weight(&self) -> f64 {
        match self.index.family.as_str() {
            "Textbook" => 1.0,
            "Dimension" => 1.3,
            _ if self.added => 2.4,
            _ => 1.6,
        }
    }

    fn page_file(&self, page: i64) -> Option<PathBuf> {
        ["", "pages/"].iter().map(|sub| self.folder.join(format!("{sub}p{page:03}.png"))).find(|path| path.is_file())
    }

    /// There is a picture of this page.
    pub fn has_page_picture(&self, page: usize) -> bool {
        i64::try_from(page).is_ok_and(|page| self.page_file(page).is_some())
    }

    fn page_picture(&self, page: i64) -> Result<Vec<u8>> {
        if let Some(path) = self.page_file(page) {
            return std::fs::read(&path).map_err(|e| unreadable(&path, e));
        }
        let (id, last) = (&self.index.id, self.index.pages);
        if self.parsed.is_none() || usize::try_from(page).is_ok_and(|p| p == 0 || p > last) || page < 0 {
            return said(format!("{id} has pages 1 to {last}."));
        }
        let on_page: Vec<_> = self.index.figures.iter().filter(|f| Some(f.page) == usize::try_from(page).ok()).map(|f| f.number.as_str()).collect();
        let figures = if on_page.is_empty() { String::new() } else { format!(" Its figures: {} (show_figure).", on_page.join(", ")) };
        said(format!("{id} has no picture of page {page}: it is text. read_standard(document='{id}', page={page}) reads it.{figures}"))
    }

    /// The file of a figure's picture, when it lies in the folder of the document.
    pub fn figure_file(&self, figure: &Figure) -> Option<PathBuf> {
        static CROP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^fig/[A-Za-z0-9._-]+\.png$").expect("fixed pattern"));
        let crop = figure.crop.as_ref()?;
        let inside = match self.parsed {
            None => CROP.is_match(crop),
            Some(_) => {
                let plain = Path::new(crop).components().all(|part| matches!(part, std::path::Component::Normal(_) | std::path::Component::CurDir));
                let ending = crop.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
                plain && !crop.contains(':') && ["png", "jpg", "jpeg"].contains(&ending.as_str())
            }
        };
        Some(self.folder.join(crop)).filter(|path| inside && path.is_file())
    }

    /// The text of a page with its pictures given as whole paths, for a window that shows Markdown.
    pub fn page_to_show(&self, page: usize) -> Result<String> {
        let mut text = page.checked_sub(1).and_then(|n| self.pages().ok()?.get(n).cloned()).unwrap_or_default();
        for figure in self.index.figures.iter().filter(|f| f.page == page) {
            if let (Some(path), Some(crop)) = (self.figure_file(figure), &figure.crop) {
                let path = path.display().to_string().replace('\\', "/").replace(' ', "%20");
                text = text.replace(&format!("]({crop}"), &format!("](file:///{path}")).replace(&format!("]({}", crop.replace(' ', "%20")), &format!("](file:///{path}"));
            }
        }
        Ok(text)
    }
}

/// A passage answers a question when it holds this much of the weight of its words.
const COVERS: f64 = 0.8;

/// The words of a text that count for the search.
fn terms(text: &str) -> Vec<String> {
    let text = text.to_lowercase();
    WORD.find_iter(&text).map(|m| m.as_str()).filter(|w| w.len() > 1 && !STOP.contains(w)).map(one_of_many).collect()
}

/// Different words for one thing, by their stems: what people ask for and what the standards call it.
const SAME: [(&str, &str); 4] = [("keyway", "keyseat"), ("centr", "center"), ("bracket", "parenthes"), ("parenthesis", "parenthes")];

/// Words of a question that say nothing of what is looked for, by their stems, when others do: the standards have
/// "Counterbored Holes" for a counterbore callout and "45°" for 45 degrees.
const FILLER: [&str; 2] = ["callout", "degre"];

/// The stem of a word, so that "keyways" finds "keyway" and "counterbore" finds "counterbored".
fn one_of_many(word: &str) -> String {
    let keeps = ["ss", "us", "is"].iter().any(|end| word.ends_with(end));
    let single = if keeps { word } else { word.strip_suffix('s').unwrap_or(word) };
    let cut = ["ing", "ed", "e"].into_iter().find_map(|end| single.strip_suffix(end).filter(|rest| rest.len() > 3)).unwrap_or(single);
    let cut = if word.len() > 3 { cut } else { word };
    SAME.iter().find(|(said, _)| *said == cut).map_or(cut, |(_, named)| named).to_owned()
}

/// A paragraph parted where a section of the index begins in it: at a line that starts with the number of the section.
fn at_titles<'a, 'b>(paragraph: &'a str, titles: &[&'b Section]) -> Vec<(&'a str, Option<&'b Section>)> {
    let mut parts = vec![(0, None)];
    let mut at = 0;
    for line in paragraph.split_inclusive('\n') {
        let start = |s: &&&Section| line.trim().strip_prefix(s.number.as_str()).is_some_and(|rest| rest.starts_with(char::is_whitespace));
        if let Some(title) = titles.iter().find(start) {
            parts.push((at, Some(*title)));
        }
        at += line.len();
    }
    let ends: Vec<_> = parts.iter().skip(1).map(|p| p.0).chain([paragraph.len()]).collect();
    parts.into_iter().zip(ends).map(|((from, title), to)| (&paragraph[from..to], title)).collect()
}

/// Where a document lies.
struct Place {
    id: String,
    /// The folder of a document in the older form, or a Markdown file.
    path: PathBuf,
    added: bool,
}

type Stamp = (Option<SystemTime>, u64);

/// The documents of the program and of the person who uses it. Either folder may be missing.
pub struct Standards {
    data: PathBuf,
    added: Option<PathBuf>,
    /// By where they lie, with the time and size of the file they were read from: a person may edit theirs at any time.
    open: Mutex<HashMap<PathBuf, (Stamp, Arc<Document>)>>,
}

/// The folder for the person's own standards: `Documents\Dimension\Standards`, or wherever DIMENSION_STANDARDS points.
pub fn added_folder() -> Option<PathBuf> {
    let given = std::env::var_os("DIMENSION_STANDARDS").filter(|v| !v.is_empty()).map(PathBuf::from);
    given.or_else(|| Some(std::env::home_dir()?.join("Documents").join("Dimension").join("Standards")))
}

pub(crate) fn is_markdown(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

/// A name as a library id: small letters, digits and dashes.
pub(crate) fn plain_id(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() { "document".into() } else { out.into() }
}

fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The file that makes a folder a document: `index.json`, `document.md`, or the only Markdown file in it.
fn document_in(folder: &Path) -> Option<PathBuf> {
    if folder.join("index.json").is_file() {
        return Some(folder.to_path_buf());
    }
    let named = folder.join("document.md");
    if named.is_file() {
        return Some(named);
    }
    let mut texts = std::fs::read_dir(folder).ok()?.flatten().map(|e| e.path()).filter(|p| is_markdown(p) && !stem(p).eq_ignore_ascii_case("readme"));
    texts.next().filter(|_| texts.next().is_none())
}

fn places_in(folder: &Path, added: bool, out: &mut Vec<Place>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        // One that is just being made.
        if path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
            continue;
        }
        let found = if path.is_dir() {
            document_in(&path).map(|file| (path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), file))
        } else {
            (is_markdown(&path) && !stem(&path).eq_ignore_ascii_case("readme")).then(|| (stem(&path), path))
        };
        let Some((name, path)) = found else { continue };
        let plain = plain_id(&name);
        // One id for each: what comes with the program keeps its own.
        let id = (1..).map(|n| if n == 1 { plain.clone() } else { format!("{plain}-{n}") }).find(|id| !out.iter().any(|p| p.id == *id)).unwrap_or(plain);
        out.push(Place { id, path, added });
    }
}

impl Standards {
    /// What comes with the program. `data` is its data folder.
    pub fn new(data: &Path) -> Self {
        Standards { data: data.into(), added: None, open: Mutex::default() }
    }

    /// Together with what the person has put into this folder, which need not exist yet.
    pub fn with_added(mut self, folder: Option<PathBuf>) -> Self {
        self.added = folder;
        self
    }

    /// The folder of the person's own documents.
    pub fn added_folder(&self) -> Option<&Path> {
        self.added.as_deref()
    }

    fn places(&self) -> Vec<Place> {
        let mut out = Vec::new();
        places_in(&self.data.join("library"), false, &mut out);
        if let Some(added) = &self.added {
            places_in(added, true, &mut out);
        }
        out
    }

    /// The id of the document this file is.
    pub(crate) fn id_at(&self, file: &Path) -> Option<String> {
        self.places().into_iter().find(|p| p.path == file).map(|p| p.id)
    }

    /// The library has this document, perhaps as another edition the person added.
    pub fn has(&self, id: &str) -> bool {
        self.document(id).is_ok()
    }

    /// The person has added a document of their own.
    pub fn has_added(&self) -> bool {
        self.added.as_ref().is_some_and(|folder| {
            let mut out = Vec::new();
            places_in(folder, true, &mut out);
            !out.is_empty()
        })
    }

    /// What lies in the person's folder and cannot be read as it is: a PDF that has not been turned into text, or a
    /// document with something wrong with it.
    pub fn waiting(&self) -> Vec<Waiting> {
        let mut out = Vec::new();
        for place in self.places().iter().filter(|p| p.added) {
            if let Err(why) = self.load(place) {
                out.push(Waiting { file: place.path.display().to_string(), why: why.to_string() });
            }
        }
        let files = self.added.iter().filter_map(|folder| std::fs::read_dir(folder).ok()).flatten().flatten().map(|e| e.path());
        let mut pdfs: Vec<_> = files.filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))).collect();
        pdfs.sort();
        for pdf in pdfs {
            let done = self.added.as_ref().is_some_and(|folder| folder.join(plain_id(&stem(&pdf))).is_dir());
            if !done {
                out.push(Waiting { file: pdf.display().to_string(), why: "A PDF has to be read in first: add_standard(file=...) or Add your standards in the window.".into() });
            }
        }
        out
    }

    /// A document by its id, with its index and its pages.
    pub fn document(&self, id: &str) -> Result<Arc<Document>> {
        // The id is only compared with those found, never made into a path. A rule names `asme-y14-5`; someone's own
        // copy may be `asme-y14-5-2018`.
        let places = self.places();
        let edition = || {
            let start = format!("{id}-");
            let mut like = places.iter().filter(|p| !id.is_empty() && p.added && p.id.starts_with(&start));
            like.next().filter(|_| like.next().is_none())
        };
        match places.iter().find(|p| p.id == id).or_else(edition) {
            Some(place) => self.load(place),
            None => {
                let have: Vec<_> = self.documents()?.into_iter().map(|d| d.id).collect();
                let have = if have.is_empty() { "none are installed".into() } else { have.join(", ") };
                said(format!("There is no standard {} in the library. Documents: {have}.", quoted(id)))
            }
        }
    }

    fn load(&self, place: &Place) -> Result<Arc<Document>> {
        let old = place.path.is_dir();
        let file = if old { place.path.join("index.json") } else { place.path.clone() };
        let stamp: Stamp = std::fs::metadata(&file).map(|m| (m.modified().ok(), m.len())).unwrap_or_default();
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((read, document)) = open.get(&place.path)
            && *read == stamp
            && document.index.id == place.id
        {
            return Ok(document.clone());
        }
        let (mut index, parsed): (Index, _) = if old {
            (read_json(&file)?, None)
        } else {
            let parsed = markdown::parse(&place.id, read_text(&file)?);
            (parsed.index.clone(), Some(parsed))
        };
        index.id.clone_from(&place.id);
        let folder = if old { place.path.clone() } else { place.path.parent().map(Path::to_path_buf).unwrap_or_default() };
        let document = Arc::new(Document { folder, index, added: place.added, pages: OnceLock::new(), chunks: OnceLock::new(), parsed });
        open.insert(place.path.clone(), (stamp, document.clone()));
        Ok(document)
    }

    /// Every document that can be read. A fault in one the person added does not keep the others from being read.
    fn all(&self) -> Result<Vec<Arc<Document>>> {
        let read = self.places().into_iter().filter_map(|place| match self.load(&place) {
            Err(_) if place.added => None,
            read => Some(read),
        });
        let mut all = read.collect::<Result<Vec<_>>>()?;
        all.sort_by(|a, b| a.index.id.cmp(&b.index.id));
        Ok(all)
    }

    pub fn documents(&self) -> Result<Vec<Summary>> {
        let summary = |d: Arc<Document>| Summary {
            id: d.index.id.clone(),
            title: d.index.title.clone(),
            family: d.index.family.clone(),
            pages: d.index.pages,
            sections: d.index.sections.len(),
            text: if d.index.text == "ocr" { "recognised from page images (may contain small reading errors)" } else { "exact" },
            from: if d.added { "added by the person" } else { "comes with Dimension" },
        };
        Ok(self.all()?.into_iter().map(summary).collect())
    }

    pub fn contents(&self, document: &str) -> Result<Contents> {
        let index = &self.document(document)?.index;
        Ok(Contents {
            id: index.id.clone(),
            title: index.title.clone(),
            pages: index.pages,
            sections: index.sections.iter().map(|s| format!("{} {} (page {})", s.number, s.title, s.page).trim_start().to_owned()).collect(),
            figures: index.figures.len(),
            license: index.license.clone(),
        })
    }

    /// The figures of a document: all of them, the one with that number, or those whose number and title hold every word.
    pub fn figures(&self, document: &str, query: Option<&str>) -> Result<Vec<Figure>> {
        let document = self.document(document)?;
        let all = &document.index.figures;
        let Some(query) = query.filter(|q| !q.is_empty()) else { return Ok(all.clone()) };
        let query = query.trim().to_lowercase();
        let number = query.replace("figure", "").replace("fig.", "");
        let exact: Vec<_> = all.iter().filter(|f| f.number.to_lowercase() == number.trim()).cloned().collect();
        if !exact.is_empty() {
            return Ok(exact);
        }
        let words: Vec<_> = WORD.find_iter(&query).map(|m| m.as_str()).filter(|w| !STOP.contains(w)).collect();
        let holds_all = |f: &&Figure| {
            let text = format!("{} {}", f.number, f.title).to_lowercase();
            words.iter().all(|w| text.contains(w))
        };
        Ok(all.iter().filter(holds_all).cloned().collect())
    }

    pub fn read_page(&self, document: &str, page: i64) -> Result<Page> {
        let found = self.document(document)?;
        let pages = found.pages()?;
        let text = usize::try_from(page - 1).ok().and_then(|at| Some((at + 1, pages.get(at)?)));
        let Some((page, text)) = text else { return said(format!("{document} has pages 1 to {}.", pages.len())) };
        Ok(Page { document: document.into(), page, pages: pages.len(), text: text.clone() })
    }

    /// The text of a numbered section with its sub-sections, found by its number or by words of its title.
    pub fn read_section(&self, document: &str, section: &str) -> Result<SectionText> {
        let found = self.document(document)?;
        let rows = &found.index.sections;
        let want = section.trim().to_lowercase();
        let at = rows
            .iter()
            .position(|s| !want.is_empty() && s.number.to_lowercase() == want)
            .or_else(|| rows.iter().position(|s| s.title.to_lowercase() == want))
            .or_else(|| rows.iter().position(|s| s.title.to_lowercase().contains(&want)));
        let Some(at) = at else {
            return said(format!("{document} has no section {}. Call list_standards(document='{document}') for its sections, or search_standards.", quoted(section)));
        };
        let here = &rows[at];
        if let Some(parsed) = &found.parsed {
            let (first, last, text) = parsed.section(at);
            let shown = first_chars(&text, SECTION_CHARS);
            let drawn: Vec<_> = found.index.figures.iter().filter(|f| f.crop.as_ref().is_some_and(|c| text.contains(c.as_str()))).map(|f| f.number.as_str()).collect();
            return Ok(SectionText {
                document: document.into(),
                section: format!("{} {}", here.number, here.title).trim().into(),
                pages: [first, last],
                text: shown.into(),
                truncated: shown.len() < text.len(),
                figures: if drawn.is_empty() { "None in this section.".into() } else { format!("{}: call show_figure(document='{document}', figure=...) to see one.", drawn.join(", ")) },
            });
        }
        let numbered = |s: &Section| s.number.starts_with(|c: char| c.is_ascii_digit());
        let depth = |s: &Section| s.number.matches('.').count();
        let following = rows[at + 1..].iter().find(|s| numbered(s) == numbered(here) && depth(s) <= depth(here));
        let pages = found.pages()?;
        let (first, last) = (here.page, following.map_or(pages.len().min(here.page + 6), |s| s.page));
        let shown = (first..=last).filter_map(|n| Some(format!("[page {n}]\n{}", pages.get(n.checked_sub(1)?)?)));
        let mut text = shown.collect::<Vec<_>>().join("\n\n");
        // Trimmed to the section itself where its heading can be found in the text.
        let heading = |s: &Section, text: &str| -> Result<Option<usize>> {
            let pattern = format!(r"(?m)^\s*{}\s+{}", regex::escape(&s.number), regex::escape(first_chars(&s.title, 20)));
            let pattern = Regex::new(&pattern).map_err(|e| Error::Said(e.to_string()))?;
            Ok(pattern.find(text).map(|m| m.start()).filter(|&at| at > 0))
        };
        if let Some(start) = heading(here, &text)? {
            let label = text.find('\n').map_or(0, |end| end + 1);
            text = format!("{}{}", &text[..label], &text[start..]);
        }
        if let Some(end) = following.map(|s| heading(s, &text)).transpose()?.flatten() {
            text.truncate(end);
        }
        let shown = first_chars(&text, SECTION_CHARS);
        Ok(SectionText {
            document: document.into(),
            section: format!("{} {}", here.number, here.title),
            pages: [first, last],
            text: shown.into(),
            truncated: shown.len() < text.len(),
            figures: "Figures are pictures: call show_standard_page for a page to see them.".into(),
        })
    }

    /// The passages that answer the words best, from one document or from all.
    pub fn search(&self, query: &str, document: Option<&str>, limit: i64) -> Result<Found> {
        let mut wanted = terms(query);
        if wanted.iter().any(|w| !FILLER.contains(&w.as_str())) {
            wanted.retain(|w| !FILLER.contains(&w.as_str()));
        }
        if wanted.is_empty() {
            return said("Give one or more words to look for, for example 'radius foreshortened' or 'datum target area'.");
        }
        let document = document.filter(|d| !d.is_empty());
        let documents = match document {
            Some(id) => vec![self.document(id)?],
            None => self.all()?,
        };
        if documents.is_empty() {
            return said("No standards are installed in the library.");
        }
        let phrase = (wanted.len() > 1).then(|| format!(" {} ", wanted.join(" ")));
        let mut hits: Vec<(f64, &Document, &Chunk)> = Vec::new();
        // The best passage of the person's own standards that speaks to all of it.
        let mut own: Option<(f64, &Document, &Chunk)> = None;
        for document in &documents {
            let chunks = document.chunks()?;
            let total = chunks.all.len() as f64;
            // Per chunk: the score so far and the weight of the words it holds. A rare word says more than one that is
            // everywhere, such as "dimension": a passage without that one is hardly the worse for it.
            let mut scores = vec![(0.0, 0.0); chunks.all.len()];
            let mut asked = 0.0;
            for word in &wanted {
                let places = chunks.places.get(word).map_or(&[][..], Vec::as_slice);
                let rarity = (1.0 + total / (1 + places.len()) as f64).ln();
                asked += rarity;
                for &(at, count) in places {
                    scores[at].0 += (1.0 + f64::from(count).ln()) * rarity;
                    scores[at].1 += rarity;
                }
            }
            for (chunk, (mut score, matched)) in chunks.all.iter().zip(scores).filter(|(_, s)| s.1 > 0.0) {
                score *= (matched / asked).powi(2) / (1.0 + 0.15 * (chunk.words as f64).ln());
                if phrase.as_ref().is_some_and(|p| chunk.said.contains(p)) {
                    score *= 2.0;
                }
                if chunk.listing {
                    score *= 0.2;
                }
                // The standards are the authority and the textbooks explain them: a standard's passage ranks ahead of an
                // equally good one from a book, and a long book does not win on its length alone.
                score *= document.weight();
                hits.push((score, document, chunk));
                if document.added && !document.is_textbook() && !chunk.listing && matched >= COVERS * asked && own.is_none_or(|o| score > o.0) {
                    own = Some((score, document, chunk));
                }
            }
        }
        hits.sort_by(|a, b| b.0.total_cmp(&a.0));
        // What the person added goes first wherever it answers the question.
        if document.is_none()
            && let Some(own) = own
            && let Some(at) = hits.iter().position(|h| std::ptr::eq(h.2, own.2))
        {
            hits[..=at].rotate_right(1);
        }
        let keep = usize::try_from(limit.clamp(1, 20)).unwrap_or(1);
        let mut chosen: Vec<_> = hits.iter().take(keep).collect();
        if document.is_none()
            && chosen.iter().all(|h| h.1.is_textbook())
            && let Some(first) = hits.iter().find(|h| !h.1.is_textbook())
        {
            // Always show where a standard speaks to it, if one does.
            chosen.insert(0, first);
            chosen.truncate(keep);
        }
        let results = chosen.into_iter().map(|(score, document, chunk)| Hit {
            document: document.index.id.clone(),
            page: chunk.page,
            section: if chunk.heading.is_empty() { section_at(&document.index, chunk.page) } else { chunk.heading.clone() },
            score: round2(*score),
            text: first_chars(&chunk.text, 900).into(),
        });
        Ok(Found {
            query: query.into(),
            results: results.collect(),
            next: "read_standard(document=..., page=...) for the full page text, show_standard_page(document=..., page=...) for its figures.",
        })
    }

    /// The picture of a page, as a PNG file.
    pub fn page_image(&self, document: &str, page: i64) -> Result<Vec<u8>> {
        self.document(document)?.page_picture(page)
    }

    /// The picture of one figure: its cut-out with the caption, or the whole page where it was not cut out.
    pub fn figure_image(&self, document: &str, number: &str) -> Result<Vec<u8>> {
        static LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?i:figure|fig\.?)\s*").expect("fixed pattern"));
        let found = self.document(document)?;
        let want = LABEL.replace(number.trim(), "").to_lowercase();
        let Some(figure) = found.index.figures.iter().find(|f| f.number.to_lowercase() == want) else {
            return said(format!("{document} has no figure {}. Call list_figures(document='{document}') for its figures.", quoted(number)));
        };
        match found.figure_file(figure) {
            Some(path) => std::fs::read(&path).map_err(|e| unreadable(&path, e)),
            None => found.page_picture(i64::try_from(figure.page).unwrap_or(i64::MAX)),
        }
    }
}

/// The section a page belongs to: the last one that starts on it or before it.
fn section_at(index: &Index, page: usize) -> String {
    let last = index.sections.iter().filter(|s| s.page <= page).max_by(|a, b| (a.page, &a.number, &a.title).cmp(&(b.page, &b.number, &b.title)));
    last.map_or_else(String::new, |s| format!("{} {}", s.number, s.title).trim().to_owned())
}
