//! Settings in TOML, as Codex has them: a table `[mcp_servers.NAME]` for each program. The person's remarks and the order
//! of the lines must stay, so only the lines of the entry are changed; the result is read again to be sure of it.

use std::io;
use std::path::Path;

use toml::{Table, Value};

use crate::{NAMES, moved, not_understood, same_file};

const SERVERS: &str = "mcp_servers";

fn read(text: &str) -> Option<Table> {
    text.trim_start_matches('\u{feff}').parse().ok()
}

fn servers(settings: &Table) -> impl Iterator<Item = (&String, &str)> {
    let all = settings.get(SERVERS).and_then(Value::as_table).into_iter().flatten();
    all.filter_map(|(name, entry)| Some((name, entry.get("command")?.as_str()?)))
}

pub fn has(text: &str, program: &Path) -> bool {
    read(text).is_some_and(|settings| servers(&settings).any(|(_, written)| same_file(written, program)))
}

/// A header line as the names in it: `[mcp_servers.dimension.env]` gives `mcp_servers`, `dimension` and `env`.
fn header(line: &str) -> Option<Vec<String>> {
    let line = line.trim_start();
    if !line.starts_with('[') {
        return None;
    }
    // The line alone is a small document with one table inside the other.
    let mut table: Value = Value::Table(line.parse().ok()?);
    let mut names = Vec::new();
    loop {
        table = match table {
            Value::Table(inside) => match inside.into_iter().next() {
                Some((name, value)) => {
                    names.push(name);
                    value
                }
                None => return Some(names),
            },
            Value::Array(mut inside) => inside.pop()?,
            _ => return None,
        };
    }
}

pub fn with(text: &str, program: &Path) -> io::Result<Option<String>> {
    let settings = read(text).ok_or_else(not_understood)?;
    if servers(&settings).any(|(_, written)| same_file(written, program)) {
        return Ok(None);
    }
    // One from another folder has lost its program: it makes room.
    let old = servers(&settings).find(|(_, written)| moved(written) && !Path::new(written).is_file()).map(|(_, written)| written.to_owned());
    let text = old.and_then(|old| without(text, Path::new(&old))).unwrap_or_else(|| text.to_owned());
    let mut wanted = read(&text).ok_or_else(not_understood)?;
    let all = wanted.entry(SERVERS).or_insert_with(|| Value::Table(Table::new())).as_table_mut().ok_or_else(not_understood)?;
    let name = NAMES.into_iter().find(|name| !all.contains_key(*name)).ok_or_else(|| io::Error::other("there are other entries with its name"))?;
    let mut entry = Table::new();
    entry.insert("command".into(), program.to_string_lossy().into_owned().into());
    entry.insert("args".into(), Value::Array(vec!["mcp".into()]));
    // Laying out a full sheet takes longer than the minute Codex waits by itself.
    entry.insert("tool_timeout_sec".into(), Value::Integer(600));
    all.insert(name.into(), entry.clone().into());
    let gap = if text.is_empty() { "" } else if text.ends_with('\n') { "\n" } else { "\n\n" };
    let new = format!("{text}{gap}[{SERVERS}.{name}]\n{entry}");
    // (settings that keep all servers in one line cannot be added to like this)
    if read(&new).as_ref() == Some(&wanted) { Ok(Some(new)) } else { Err(not_understood()) }
}

pub fn without(text: &str, program: &Path) -> Option<String> {
    let settings = read(text)?;
    let names: Vec<&String> = servers(&settings).filter(|(_, written)| same_file(written, program)).map(|(name, _)| name).collect();
    if names.is_empty() {
        return None;
    }
    let mut wanted = settings.clone();
    let all = wanted.get_mut(SERVERS)?.as_table_mut()?;
    names.iter().for_each(|name| drop(all.remove(*name)));
    if all.is_empty() {
        wanted.remove(SERVERS);
    }
    let (mut new, mut ours) = (String::new(), false);
    for line in text.split_inclusive('\n') {
        if let Some(path) = header(line) {
            ours = matches!(&path[..], [servers, name, ..] if servers == SERVERS && names.contains(&name));
        }
        if !ours {
            new.push_str(line);
        }
    }
    while new.ends_with("\n\n") || new.ends_with("\r\n\r\n") {
        new.truncate(new.trim_end_matches(['\r', '\n']).len() + if new.ends_with("\r\n") { 2 } else { 1 });
    }
    let mut result = read(&new)?;
    if result.get(SERVERS).and_then(Value::as_table).is_some_and(Table::is_empty) {
        result.remove(SERVERS);
    }
    (result == wanted).then_some(new)
}
