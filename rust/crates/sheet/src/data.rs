//! The folder with the fonts, the standard title block and the tables. It is found at run time, never built in, so a
//! font or a title block can be exchanged without a new program.

use std::path::{Path, PathBuf};

use crate::{Error, Result};

/// Where the data lie. Everything that needs a data file is given this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataFolder(PathBuf);

impl DataFolder {
    /// The folder at `path`, which must hold the standard title block (every use of the program needs it).
    pub fn at(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        if path.join("standard.yaml").is_file() {
            Ok(DataFolder(path))
        } else {
            Err(Error(format!("The program's data folder {} is missing or incomplete: it has no standard.yaml. Install Dimension again.", path.display())))
        }
    }

    /// The folder named by the environment variable DIMENSION_DATA; else `data` beside the program; else, for a program
    /// run from the source tree, `data` in a folder above it or above the current folder.
    pub fn find() -> Result<Self> {
        if let Some(given) = std::env::var_os("DIMENSION_DATA").filter(|v| !v.is_empty()) {
            return Self::at(given);
        }
        let program = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
        let beside = program.iter().map(|p| p.join("data"));
        let starts = program.iter().cloned().chain(std::env::current_dir().ok());
        let above = starts.flat_map(|s| s.ancestors().map(|a| a.join("data")).collect::<Vec<_>>());
        beside.chain(above).find_map(|p| Self::at(p).ok()).ok_or_else(|| {
            Error::new("The program's data folder (fonts, title blocks, tables) was not found beside the program. Install Dimension again, or set DIMENSION_DATA to the folder.")
        })
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn join(&self, name: impl AsRef<Path>) -> PathBuf {
        self.0.join(name)
    }

    /// A text file of the data folder.
    pub fn text(&self, name: impl AsRef<Path>) -> Result<String> {
        read_text(&self.join(name))
    }
}

/// A UTF-8 text file, with plain line ends whatever system wrote it.
pub(crate) fn read_text(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).map_err(|e| Error(format!("The file {} cannot be read: {e}.", path.display())))?;
    let text = String::from_utf8(bytes).map_err(|_| Error(format!("The file {} is not saved as UTF-8 text.", path.display())))?;
    Ok(plain_ends(&text))
}

pub(crate) fn plain_ends(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Text as it is written to disk: with the line ends of the system, as the Python version writes them.
pub fn for_disk(text: &str) -> String {
    if cfg!(windows) { text.replace('\n', "\r\n") } else { text.to_string() }
}
