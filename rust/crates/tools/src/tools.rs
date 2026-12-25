//! The tools themselves, each with its description, its parameters and what it does, by subject.

use std::path::Path;

use dimension_document::{Map, Result, marks, paths};
use serde::Serialize;
use serde_json::{Value, json};

use crate::session::Session;
use crate::tool::{Tool, map, refuse};

mod dimensions;
mod edit;
mod file;
mod look;
mod markups;
mod notes;
mod rules;
mod sheets;
mod views;

pub use look::NONE_ADDED;

pub fn all() -> Vec<Tool> {
    [file::tools(), sheets::tools(), views::tools(), look::tools(), dimensions::tools(), notes::tools(), edit::tools(), rules::tools(), markups::tools()].concat()
}

fn is_model(path: &Path) -> bool {
    ["step", "stp", "iges", "igs"].contains(&paths::ending(path).as_str())
}

/// The fields of a record, in their order.
fn fields(record: &impl Serialize) -> Map {
    match serde_json::to_value(record) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

/// Saves, and says which review notes the person had written into the file meanwhile.
fn save(s: &mut Session, target: Option<&Path>) -> Result<Map> {
    let over_its_own = target.is_none_or(|target| s.doc.path.as_deref().is_some_and(|path| paths::same_file(path, target)));
    if over_its_own && s.doc.would_undo_others() {
        refuse!(
            "{} was changed by someone else, the person or another AI assistant, since this session read it. Saving would undo that. \
             Call open_drawing to read it again (your changes since then are dropped) and make your changes in it, or save under another name with path='...'.",
            s.doc.path.as_deref().map(paths::name).unwrap_or_default()
        );
    }
    let mut out = map! {"saved": paths::shown(&s.doc.save(target)?)};
    let kept = &s.doc.merged_marks;
    if !kept.is_empty() {
        // The person saved in the window after this session last read the file: their marks were kept, not written over.
        let numbers: Vec<_> = kept.iter().map(u32::to_string).collect();
        out.insert("review_notes_kept".into(), json!(kept));
        out.insert("note".into(), format!("The person saved new or changed review notes meanwhile ({}). They are kept in the file: call list_markups to read them.", numbers.join(", ")).into());
    }
    Ok(out)
}

/// How many review marks there are, by what is to be done about them.
fn counted(s: &Session) -> Result<Map> {
    let n = marks::counts(&s.doc.marks()?);
    Ok(map! {"open": n.open, "awaiting_answer": n.question, "done": n.done})
}
