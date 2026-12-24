//! The drawing file, sheets, title blocks, styles and lettering.
//!
//! One module for each module of the Python version, plus three that Python had for free: `data` (where the fonts and
//! tables lie), `value` (Python's own number and text rules) and `yaml` (the text form of a drawing file).

pub mod data;
pub mod drawing;
pub mod font;
pub mod placed;
pub mod sheets;
pub mod style;
pub mod templates;
pub mod textblock;
pub mod titleblock;
pub mod value;
pub mod yaml;

pub use data::DataFolder;
pub use serde_json::Value;

/// A group of values as a drawing file holds it: an item, a review mark, the title block entries. Keeps its order.
/// Take entries out with `shift_remove`; plain `remove` moves the last entry into the gap.
pub type Map = serde_json::Map<String, Value>;

/// Something a person can put right, said in a plain sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(text: impl Into<String>) -> Self {
        Error(text.into())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}
