//! What the program knows besides the drawing: the standards library, the rule book, the guides, and the file a CAD
//! program hands over beside a model.
//!
//! The texts and pictures stay in the data folder and are read when they are asked for. Each part is opened with the
//! path of that folder; nothing of it is built in. Results serialise to the records the AI's tools answer with.

mod markdown;
#[cfg(windows)]
mod pdf;
mod python;

pub mod add;
pub mod guides;
pub mod handoff;
pub mod rulebook;
pub mod standards;

use std::path::{Path, PathBuf};

pub use rulebook::RuleBook;
pub use standards::Standards;

/// Every message is meant for the person or the AI that asked, and says what can be asked for instead.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("The file {} cannot be read: {reason}.", path.display())]
    Unreadable { path: PathBuf, reason: String },
    /// Something was asked for that is not there, or the wording of a hand-over file is wrong.
    #[error("{0}")]
    Said(String),
}

pub type Result<T> = std::result::Result<T, Error>;

fn said<T>(message: impl Into<String>) -> Result<T> {
    Err(Error::Said(message.into()))
}

fn unreadable(path: &Path, reason: impl ToString) -> Error {
    Error::Unreadable { path: path.to_path_buf(), reason: reason.to_string() }
}

/// A UTF-8 text file with plain line ends, whatever system wrote it.
fn read_text(path: &Path) -> Result<String> {
    let text = std::fs::read_to_string(path).map_err(|e| unreadable(path, e))?;
    Ok(plain_ends(text))
}

fn plain_ends(text: String) -> String {
    if text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n") } else { text }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    serde_json::from_str(&read_text(path)?).map_err(|e| unreadable(path, e))
}

/// The first `count` characters.
fn first_chars(text: &str, count: usize) -> &str {
    text.char_indices().nth(count).map_or(text, |(at, _)| &text[..at])
}
