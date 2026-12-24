//! What a tool is: its description for the agent and the window, and what it does.

use std::sync::LazyLock;

use dimension_document::{Map, Result};
use serde_json::{Value, json};

use crate::args::Args;
use crate::schema::Property;
use crate::session::Session;
use crate::tools;

/// What a tool gives back.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Answer {
    pub values: Map,
    /// A PNG picture that goes with them.
    pub picture: Option<Vec<u8>>,
}

impl From<Map> for Answer {
    fn from(values: Map) -> Self {
        Answer { values, picture: None }
    }
}

type Run = fn(&mut Session, &Args) -> Result<Answer>;

/// One tool. The same table feeds the agent's server, the forms of the window and the user guide.
#[derive(Debug, Clone)]
pub struct Tool {
    pub name: &'static str,
    /// The menu it stands in.
    pub group: &'static str,
    pub description: &'static str,
    /// A call as it is written, for the message about a missing parameter.
    pub example: &'static str,
    /// It changes nothing.
    pub read_only: bool,
    /// Its parameters in order: name to JSON schema.
    pub properties: Map,
    pub required: &'static [&'static str],
    pub(crate) run: Run,
}

impl Tool {
    pub(crate) fn new(name: &'static str, group: &'static str, description: &'static str, example: &'static str, run: Run) -> Self {
        Tool { name, group, description, example, read_only: false, properties: Map::new(), required: &[], run }
    }

    pub(crate) fn takes(mut self, properties: impl IntoIterator<Item = Property>) -> Self {
        self.properties.extend(properties.into_iter().map(|(name, schema)| (name.into(), schema)));
        self
    }

    pub(crate) fn needs(mut self, required: &'static [&'static str]) -> Self {
        self.required = required;
        self
    }

    pub(crate) fn only_looks(mut self) -> Self {
        self.read_only = true;
        self
    }

    /// The JSON schema of its arguments.
    pub fn schema(&self) -> Value {
        let mut out = map! {"type": "object", "properties": self.properties, "additionalProperties": false};
        if !self.required.is_empty() {
            out.insert("required".into(), json!(self.required));
        }
        Value::Object(out)
    }
}

/// Every tool, in the order in which they are listed.
pub static TOOLS: LazyLock<Vec<Tool>> = LazyLock::new(tools::all);

pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}

/// A group of values, written as `json!` writes one.
macro_rules! map {
    ($($entries:tt)*) => {
        match serde_json::json!({$($entries)*}) {
            serde_json::Value::Object(map) => map,
            _ => unreachable!("braces make a group"),
        }
    };
}
pub(crate) use map;

/// Leaves the function with a message for whoever asked.
macro_rules! refuse {
    ($($message:tt)*) => {
        return Err(dimension_document::DraftError(format!($($message)*)))
    };
}
pub(crate) use refuse;
