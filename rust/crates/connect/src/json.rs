//! Settings in JSON, with the programs under `mcpServers`.

use std::io;
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::{NAMES, moved, not_understood, same_file};

const SERVERS: &str = "mcpServers";

fn read(text: &str) -> Option<Value> {
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() { Some(json!({})) } else { serde_json::from_str(text).ok() }
}

fn written(settings: &Value, before: &str) -> Option<String> {
    let mut text = serde_json::to_string_pretty(settings).ok()?;
    if before.is_empty() || before.ends_with('\n') {
        text.push('\n');
    }
    Some(text)
}

fn command(entry: &Value) -> Option<&str> {
    entry.get("command").and_then(Value::as_str)
}

pub fn has(text: &str, program: &Path) -> bool {
    let servers = read(text).and_then(|settings| settings.get(SERVERS)?.as_object().cloned());
    servers.is_some_and(|servers| servers.values().filter_map(command).any(|written| same_file(written, program)))
}

/// The settings with an entry for `program`; None when they have one.
pub fn with(text: &str, program: &Path, kind: bool, tools: bool) -> io::Result<Option<String>> {
    if has(text, program) {
        return Ok(None);
    }
    let mut settings = read(text).ok_or_else(not_understood)?;
    let servers = settings.as_object_mut().ok_or_else(not_understood)?.entry(SERVERS).or_insert_with(|| json!({}));
    let servers = servers.as_object_mut().ok_or_else(not_understood)?;
    let path = Value::from(program.to_string_lossy());
    if let Some(entry) = servers.values_mut().find(|entry| command(entry).is_some_and(|written| moved(written) && !Path::new(written).is_file())) {
        // Dimension was in another folder: what the person added to the entry stays.
        entry["command"] = path;
    } else {
        let name = NAMES.into_iter().find(|name| !servers.contains_key(*name)).ok_or_else(|| io::Error::other("there are other entries with its name"))?;
        let mut entry = Map::new();
        if kind {
            entry.insert("type".into(), "stdio".into());
        }
        entry.insert("command".into(), path);
        entry.insert("args".into(), json!(["mcp"]));
        if tools {
            entry.insert("tools".into(), json!(["*"]));
        }
        servers.insert(name.into(), entry.into());
    }
    written(&settings, text).map(Some).ok_or_else(not_understood)
}

/// The settings without the entries for `program`; None when they have none, or are not understood.
pub fn without(text: &str, program: &Path) -> Option<String> {
    fn take(within: &mut Value, program: &Path) -> bool {
        let Some(servers) = within.get_mut(SERVERS).and_then(Value::as_object_mut) else { return false };
        let before = servers.len();
        servers.retain(|_, entry| !command(entry).is_some_and(|written| same_file(written, program)));
        servers.len() < before
    }
    let mut settings = read(text)?;
    let mut found = take(&mut settings, program);
    // Claude Code keeps those of a single project with the project.
    for project in settings.get_mut("projects").and_then(Value::as_object_mut).into_iter().flat_map(|projects| projects.values_mut()) {
        found |= take(project, program);
    }
    if found { written(&settings, text) } else { None }
}
