//! The rule book: drafting rules in plain words, each linked to where it comes from and to what draws and checks it.
//!
//! `rules/rules.yaml` in the data folder is written by hand: the rule, the tools that draw it, the checks that enforce it
//! and, per source document, a phrase that finds where the rule is stated. [`build`] resolves those phrases against the
//! standards library into section, page and figure and writes `rules/rulebook.json`, which is what the program reads. A
//! link found by search is marked `checked: false` until a person has compared it with the page.

pub mod build;

use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::python::quoted;
use crate::{Result, read_json, read_text, said, unreadable};

static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new("[a-z0-9]+").expect("fixed pattern"));

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub topic: String,
    pub title: String,
    pub rule: String,
    /// The tools that draw it.
    #[serde(default)]
    pub tools: Vec<String>,
    /// The codes of the checks that enforce it.
    #[serde(default)]
    pub checks: Vec<String>,
    #[serde(default)]
    pub sources: Vec<Source>,
    /// What the hand-written file holds beyond this; empty in a built rule book.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// Where a rule is stated.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub document: String,
    pub title: String,
    /// A person has compared the link with the page.
    pub checked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    pub page: usize,
    /// How well the passage fits the phrase; 1 is every word.
    #[serde(default, rename = "match", skip_serializing_if = "Option::is_none")]
    pub fit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub figure: Option<SourceFigure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFigure {
    pub number: String,
    pub title: String,
}

/// The worked example of a rule: a small drawing and the tool calls that drew it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Example {
    pub caption: String,
    pub part: String,
    pub calls: Vec<String>,
}

pub struct RuleBook {
    figures_folder: PathBuf,
    rules: Vec<Rule>,
    examples: IndexMap<String, Example>,
}

impl RuleBook {
    /// `data` is the program's data folder. Without a built rule book the hand-written rules are read, which have no links.
    pub fn open(data: &Path) -> Result<Self> {
        #[derive(Deserialize)]
        struct Built {
            rules: Vec<Rule>,
        }
        let folder = data.join("rules");
        let (built, source, figures_folder) = (folder.join("rulebook.json"), folder.join("rules.yaml"), folder.join("figures"));
        let rules = if built.is_file() {
            read_json::<Built>(&built)?.rules
        } else if source.is_file() {
            serde_json::from_value(Value::Array(build::read_rules(&read_text(&source)?)?)).map_err(|e| unreadable(&source, e))?
        } else {
            Vec::new()
        };
        let index = figures_folder.join("figures.json");
        let examples = if index.is_file() { read_json(&index)? } else { IndexMap::new() };
        Ok(RuleBook { figures_folder, rules, examples })
    }

    pub fn entries(&self) -> &[Rule] {
        &self.rules
    }

    /// The topics and how many rules each has.
    pub fn topics(&self) -> IndexMap<&str, usize> {
        let mut out = IndexMap::new();
        for rule in &self.rules {
            *out.entry(rule.topic.as_str()).or_default() += 1;
        }
        out
    }

    fn topic_names(&self) -> String {
        let mut names: Vec<_> = self.topics().into_keys().collect();
        names.sort_unstable();
        names.join(", ")
    }

    pub fn get(&self, id: &str) -> Result<&Rule> {
        match self.rules.iter().find(|r| r.id == id) {
            Some(rule) => Ok(rule),
            None => said(format!("There is no rule {}. find_rule lists them; topics are: {}.", quoted(id), self.topic_names())),
        }
    }

    /// Rules that match the words, the topic, a tool name or a check code, best first.
    pub fn find(&self, query: &str, topic: Option<&str>, tool: Option<&str>, check: Option<&str>, limit: i64) -> Result<Vec<&Rule>> {
        let [topic, tool, check] = [topic, tool, check].map(|given| given.filter(|text| !text.is_empty()));
        if topic.is_some_and(|t| !self.topics().contains_key(t)) {
            return said(format!("Topics are: {}.", self.topic_names()));
        }
        let query = query.to_lowercase();
        let words: Vec<_> = WORD.find_iter(&query).map(|m| m.as_str()).filter(|w| w.len() > 2).collect();
        let has = |list: &[String], wanted: Option<&str>| wanted.is_none_or(|w| list.iter().any(|entry| entry == w));
        let mut scored = Vec::new();
        for rule in &self.rules {
            if topic.is_some_and(|t| t != rule.topic) || !has(&rule.tools, tool) || !has(&rule.checks, check) {
                continue;
            }
            let (title, body) = (rule.title.to_lowercase(), rule.rule.to_lowercase());
            // A word of the title or the id counts for three of the text.
            let score: usize = words.iter().map(|w| 3 * usize::from(title.contains(w) || rule.id.contains(w)) + usize::from(body.contains(w))).sum();
            if words.is_empty() || score > 0 {
                scored.push((Reverse(score), &rule.id, rule));
            }
        }
        scored.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        Ok(scored.into_iter().take(usize::try_from(limit).unwrap_or(1).max(1)).map(|s| s.2).collect())
    }

    /// The rule a finding of the checker comes from, so that a finding can say why.
    pub fn for_check(&self, code: &str) -> Option<&Rule> {
        self.rules.iter().find(|r| r.checks.iter().any(|c| c == code))
    }

    pub fn example(&self, id: &str) -> Option<&Example> {
        self.examples.get(id)
    }

    /// The picture of a worked example; `kind` is `png` or `svg`.
    pub fn example_file(&self, id: &str, kind: &str) -> Result<PathBuf> {
        self.get(id)?;
        let path = self.figures_folder.join(format!("{id}.{kind}"));
        if self.examples.contains_key(id) && path.is_file() {
            return Ok(path);
        }
        let mut have: Vec<_> = self.examples.keys().map(String::as_str).collect();
        have.sort_unstable();
        said(format!("Rule {} has no example figure yet. Rules with one: {}.", quoted(id), have.join(", ")))
    }
}
