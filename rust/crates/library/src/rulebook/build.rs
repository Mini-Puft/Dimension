//! Resolves the hand-written rules against the standards library into the rule book the program reads.
//!
//! For every source phrase of every rule it finds the best matching passage in that document and records its section,
//! page and the figure captioned on that page, if any. The rule book goes to everybody, so of a document that does not
//! come with the program it keeps the place only. It also checks that every tool and check a rule names exists.
//!
//! In `rules.yaml` a `find` entry of `{page, near, section}` pins the page and, when the section is given, the section
//! label as written. `at: {document: {section: "4.5.4", page: 71}}` pins a link by hand, and `checked: [document, ...]`
//! says that someone has looked at the page.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::LazyLock;

use saphyr::{LoadableYamlNode, Scalar, Yaml};
use serde::Serialize as _;
use serde_json::{Map, Value, json};

use super::WORD;
use crate::python::{repr, round2, text};
use crate::standards::Document;
use crate::{Error, Result, Standards, unreadable};

const SKIP: [&str; 19] = ["the", "of", "and", "or", "to", "in", "on", "for", "is", "are", "be", "by", "with", "as", "at", "a", "an", "shall", "not"];
/// The words of a phrase have to stand together within so many words of the text.
const WINDOW: usize = 70;

/// What came of building the rule book.
#[derive(Debug)]
pub struct Built {
    /// The text of `rulebook.json`.
    pub json: String,
    pub rules: usize,
    pub links: usize,
    /// Links that wait for a document that is not in the library.
    pub missing: usize,
    /// The checks that no rule explains, in order.
    pub orphans: Vec<String>,
    pub problems: Vec<String>,
}

impl Built {
    /// The outcome for the person who ran it.
    pub fn report(&self) -> String {
        let orphans = if self.orphans.is_empty() { "none".into() } else { self.orphans.join(", ") };
        let mut out = format!("{} rules, {} links to sources, {} links waiting for documents not in the library\nchecks with no rule yet: {orphans}\n", self.rules, self.links, self.missing);
        for problem in &self.problems {
            let _ = writeln!(out, "PROBLEM {problem}");
        }
        out
    }

    /// Writes `rulebook.json` to the folder of the rules, with the line ends of the system.
    pub fn write(&self, folder: &Path) -> Result<()> {
        let path = folder.join("rulebook.json");
        let text = if cfg!(windows) { self.json.replace('\n', "\r\n") } else { self.json.clone() };
        std::fs::write(&path, text).map_err(|e| Error::Said(format!("Could not write {}: {e}.", path.display())))
    }
}

/// `tools` and `checks` are the names of all the program's tools and the codes of all its checks.
pub fn build(standards: &Standards, rules_yaml: &str, tools: &[&str], checks: &[&str]) -> Result<Built> {
    let mut out = Built { json: String::new(), rules: 0, links: 0, missing: 0, orphans: Vec::new(), problems: Vec::new() };
    let have: HashSet<_> = standards.documents()?.into_iter().map(|d| d.id).collect();
    let (mut seen, mut covered) = (HashSet::new(), HashSet::new());
    let mut rules = read_rules(rules_yaml)?;
    for rule in &mut rules {
        let Some(rule) = rule.as_object_mut() else { return Err(Error::Said("Every entry of rules.yaml must be a group of values.".into())) };
        let id = rule.get("id").map(text).unwrap_or_default();
        if !seen.insert(id.clone()) {
            out.problems.push(format!("{id}: used twice"));
        }
        for name in names(rule.get("tools")).filter(|name| !tools.contains(&name.as_str())) {
            out.problems.push(format!("{id}: no tool named {name}"));
        }
        for code in names(rule.get("checks")) {
            if !checks.contains(&code.as_str()) {
                out.problems.push(format!("{id}: no check named {code}"));
            }
            covered.insert(code);
        }
        let checked: HashSet<_> = names(rule.shift_remove("checked").as_ref()).collect();
        let pinned = rule.shift_remove("at");
        let find = rule.shift_remove("find");
        let mut sources = Vec::new();
        for (document, phrase) in find.iter().filter_map(Value::as_object).flatten() {
            if !have.contains(document) {
                out.missing += 1;
                continue;
            }
            let source = standards.document(document)?;
            let mut entry = Map::from_iter([
                ("document".to_owned(), json!(document)),
                ("title".to_owned(), json!(source.index.title)),
                ("checked".to_owned(), json!(checked.contains(document))),
            ]);
            if let Some(pin) = pinned.as_ref().and_then(|p| p.get(document)).and_then(Value::as_object) {
                entry.extend(pin.clone());
            } else if let (Some(number), None) = (phrase.get("section").map(text), phrase.get("near")) {
                // The documents that come with the program have numbered sections to point at.
                let Some(section) = source.index.sections.iter().find(|s| s.number == number) else {
                    out.problems.push(format!("{id}: {document} has no section {number}"));
                    continue;
                };
                entry.insert("section".into(), format!("{} {}", section.number, section.title).into());
                entry.insert("page".into(), section.page.into());
            } else {
                let page = phrase.get("page").and_then(Value::as_u64).and_then(|p| usize::try_from(p).ok());
                let near = phrase.get("near").unwrap_or(phrase);
                let Some(hit) = locate(&source, &text(near), page)? else {
                    out.problems.push(format!("{id}: nothing close enough in {document} for {}", repr(phrase)));
                    continue;
                };
                entry.extend(hit);
                if let Some(section) = phrase.get("section") {
                    entry.insert("section".into(), text(section).into());
                }
            }
            let page = entry.get("page").and_then(Value::as_u64);
            if source.added {
                // Of a document someone else may not have, the rule book names the place and nothing of its text.
                entry.shift_remove("near");
                entry.shift_remove("match");
            } else if let Some(figure) = source.index.figures.iter().find(|f| Some(f.page as u64) == page) {
                entry.insert("figure".into(), json!({"number": figure.number, "title": figure.title}));
            }
            sources.push(Value::Object(entry));
            out.links += 1;
        }
        rule.insert("sources".into(), sources.into());
    }
    out.rules = rules.len();
    out.orphans = checks.iter().filter(|code| !covered.contains(**code)).map(|code| (*code).to_owned()).collect();
    out.orphans.sort_unstable();
    out.json = indented(&json!({"rules": rules, "checks_without_a_rule": out.orphans}))?;
    Ok(out)
}

/// JSON with one space for each level, as the Python version writes it.
fn indented(value: &Value) -> Result<String> {
    let mut out = Vec::new();
    let format = serde_json::ser::PrettyFormatter::with_indent(b" ");
    value.serialize(&mut serde_json::Serializer::with_formatter(&mut out, format)).map_err(|e| Error::Said(e.to_string()))?;
    String::from_utf8(out).map_err(|e| Error::Said(e.to_string()))
}

/// The texts of a list; nothing for a missing or empty entry.
fn names(list: Option<&Value>) -> impl Iterator<Item = String> {
    list.and_then(Value::as_array).into_iter().flatten().map(text)
}

/// The entries of `rules.yaml` as they are written.
pub fn read_rules(yaml: &str) -> Result<Vec<Value>> {
    let bad = |e: &dyn std::fmt::Display| unreadable(Path::new("rules.yaml"), e);
    let documents = Yaml::load_from_str(yaml).map_err(|e| bad(&e))?;
    match documents.first().map(plain) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(rules)) => Ok(rules),
        Some(_) => Err(bad(&"it must be a list of rules")),
    }
}

fn plain(yaml: &Yaml) -> Value {
    match yaml {
        Yaml::Value(Scalar::Boolean(yes)) => (*yes).into(),
        Yaml::Value(Scalar::Integer(n)) => (*n).into(),
        Yaml::Value(Scalar::FloatingPoint(x)) => x.into_inner().into(),
        Yaml::Value(Scalar::String(s)) => s.as_ref().into(),
        Yaml::Representation(s, ..) => s.as_ref().into(),
        Yaml::Sequence(items) => items.iter().map(plain).collect(),
        Yaml::Mapping(map) => Value::Object(map.iter().map(|(key, value)| (text(&plain(key)), plain(value))).collect()),
        Yaml::Tagged(_, inner) => plain(inner),
        Yaml::Value(Scalar::Null) | Yaml::Alias(_) | Yaml::BadValue => Value::Null,
    }
}

fn stem(word: &str) -> &str {
    let cut = ["ing", "ed", "es", "s"].into_iter().find_map(|end| word.strip_suffix(end).filter(|rest| rest.len() > 3));
    cut.unwrap_or(word)
}

/// The passage of the document that holds the most of the phrase's words close together, as the entries of a link.
///
/// A search hit on scattered words is not a source. This wants at least three quarters of the words inside one short
/// stretch of running text, and passes over contents pages and indexes, which hold every word and say nothing. With a
/// page given, only that page is looked at and a link is `found by reading`.
fn locate(document: &Document, phrase: &str, page: Option<usize>) -> Result<Option<Map<String, Value>>> {
    struct Best {
        score: f64,
        page: usize,
        near: String,
        /// Characters before the passage on its page.
        offset: usize,
    }
    let phrase = phrase.to_lowercase();
    let want: HashSet<_> = WORD.find_iter(&phrase).map(|m| m.as_str()).filter(|w| !SKIP.contains(w) && *w != "each").map(stem).collect();
    let needed = 0.75 * want.len() as f64;
    let mut best = Best { score: 0.0, page: 0, near: String::new(), offset: 0 };
    for (number, text) in (1..).zip(document.pages()?) {
        let is_listing = || text.matches("....").count() > 6 || text.matches(" . . . ").count() > 6;
        if page.is_some_and(|p| p != number) || (page.is_none() && is_listing()) {
            continue;
        }
        let lower = text.to_lowercase();
        let words: Vec<_> = WORD.find_iter(&lower).collect();
        // The wanted words of the page: which word of the page, and which stem.
        let marks: Vec<_> = words.iter().enumerate().map(|(i, w)| (i, stem(w.as_str()))).filter(|(_, s)| want.contains(s)).collect();
        if (marks.iter().map(|m| m.1).collect::<HashSet<_>>().len() as f64) < needed {
            continue;
        }
        for (at, &(start, _)) in marks.iter().enumerate() {
            let inside: Vec<_> = marks[at..].iter().take_while(|m| m.0 < start + WINDOW).map(|m| m.1).collect();
            let different = inside.iter().collect::<HashSet<_>>().len();
            let score = different as f64 / want.len() as f64 + 0.02 * inside.len() as f64 / WINDOW as f64;
            if score > best.score {
                let near = &words[start.saturating_sub(6)..words.len().min(start + 28)];
                let near = near.iter().map(|w| w.as_str()).collect::<Vec<_>>().join(" ");
                best = Best { score, page: number, near, offset: lower[..words[start].start()].chars().count() };
            }
        }
    }
    if best.score < 0.75 {
        return Ok(None);
    }
    Ok(Some(Map::from_iter([
        ("section".to_owned(), json!(heading(document, best.page, best.offset)?)),
        ("page".to_owned(), json!(best.page)),
        ("match".to_owned(), json!(round2(best.score))),
        ("near".to_owned(), json!(best.near)),
        ("found".to_owned(), json!(if page.is_some() { "by reading" } else { "by search" })),
    ])))
}

/// The numbered heading a passage stands under: the last one before it on its page, else on the page before.
fn heading(document: &Document, page: usize, offset: usize) -> Result<String> {
    static HEAD: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
        let pattern = r"(?<![\d.])(\d{1,2}(?:\.\d{1,2}){1,3})\.?\s+([A-Z][A-Za-z][A-Za-z ,/()-]{2,58}?)(?=\s{2,}|\n|\s+[A-Z][a-z]+\s+[a-z])";
        fancy_regex::Regex::new(pattern).expect("fixed pattern")
    });
    let pages = document.pages()?;
    let before = crate::first_chars(&pages[page - 1], offset);
    for text in std::iter::once(before).chain(page.checked_sub(2).map(|at| pages[at].as_str())) {
        // Only headings the contents list knows; another number is a size or a cross reference.
        let known = HEAD.captures_iter(text).flatten().filter(|c| document.index.sections.iter().any(|s| s.number == c[1]));
        if let Some(found) = known.last() {
            return Ok(format!("{} {}", &found[1], found[2].split_whitespace().collect::<Vec<_>>().join(" ")));
        }
    }
    Ok(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stems_leave_short_words_alone() {
        let cases = [("dimensioning", "dimension"), ("sizes", "size"), ("holes", "hole"), ("placed", "plac"), ("bosses", "boss"), ("uses", "uses"), ("used", "used"), ("ring", "ring")];
        for (word, expected) in cases {
            assert_eq!(stem(word), expected);
        }
    }

    #[test]
    fn the_hand_written_file_is_read_in_order() {
        let rules = read_rules("- id: a\n  rule: One line,\n    and the next.\n  find:\n    b-doc: some words\n    a-doc: {page: 7, near: other words, section: '4.10'}\n").unwrap();
        assert_eq!(rules[0]["rule"], "One line, and the next.");
        assert_eq!(rules[0]["find"].as_object().unwrap().keys().collect::<Vec<_>>(), ["b-doc", "a-doc"]);
        assert_eq!(rules[0]["find"]["a-doc"], json!({"page": 7, "near": "other words", "section": "4.10"}));
        assert!(read_rules("").unwrap().is_empty());
        assert!(read_rules("a: [").is_err() && read_rules("a: 1").is_err());
    }
}
