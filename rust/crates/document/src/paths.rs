//! File names the way the Python version writes and compares them.

use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use dimension_sheet::value::quoted;

/// A path as text.
pub fn shown(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The full path; that of the working folder for an empty one.
pub fn absolute(path: &Path) -> PathBuf {
    let path = if path.as_os_str().is_empty() { Path::new(".") } else { path };
    normal(&std::path::absolute(path).unwrap_or_else(|_| path.to_owned()))
}

/// Without `.` and `..` and with the separators of the system.
pub fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => match out.components().next_back() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                Some(Component::RootDir) => {}
                _ => out.push(".."),
            },
            other => out.push(other),
        }
    }
    if out.as_os_str().is_empty() { ".".into() } else { out }
}

/// The full path without links, also of a file that is not there yet.
pub fn resolved(path: &Path) -> PathBuf {
    let full = absolute(path);
    let mut rest = Vec::new();
    let mut at = full.as_path();
    loop {
        if let Ok(real) = at.canonicalize() {
            let mut real = plain(&real);
            real.extend(rest.iter().rev());
            return real;
        }
        match (at.parent(), at.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name);
                at = parent;
            }
            _ => return full,
        }
    }
}

/// Windows puts a prefix before a resolved path that other programs do not understand.
fn plain(path: &Path) -> PathBuf {
    let Some(text) = path.to_str() else { return path.to_owned() };
    match text.strip_prefix(r"\\?\UNC\") {
        Some(share) => PathBuf::from(format!(r"\\{share}")),
        None => PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(text)),
    }
}

/// A path so written that two names of one file are equal: Windows does not tell capitals from small letters.
fn compared(path: &Path) -> String {
    let text = shown(path);
    if cfg!(windows) { text.replace('/', "\\").to_lowercase() } else { text }
}

pub fn same_file(a: &Path, b: &Path) -> bool {
    compared(&absolute(a)) == compared(&absolute(b))
}

/// `path` as seen from a folder, with forward slashes; None when they are on different drives.
pub fn relative(path: &Path, folder: &Path) -> Option<String> {
    let (path, folder) = (absolute(path), absolute(folder));
    let (to, from): (Vec<_>, Vec<_>) = (path.components().collect(), folder.components().collect());
    let same = |a: &Component, b: &Component| compared(a.as_ref()) == compared(b.as_ref());
    if !to.first().zip(from.first()).is_some_and(|(a, b)| same(a, b)) {
        return None;
    }
    let shared = to.iter().zip(&from).take_while(|(a, b)| same(a, b)).count();
    let up = std::iter::repeat_n("..".to_owned(), from.len() - shared);
    let parts: Vec<String> = up.chain(to[shared..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned())).collect();
    Some(if parts.is_empty() { ".".into() } else { parts.join("/") })
}

/// A path as a person types it: `~` at the start stands for their own folder.
pub fn from_home(path: &str) -> PathBuf {
    let whole = match (path.strip_prefix('~'), std::env::home_dir()) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with(['/', '\\']) => home.join(rest.trim_start_matches(['/', '\\'])),
        _ => path.into(),
    };
    // With the separators of the system, and none at the end.
    let plain: PathBuf = whole.components().filter(|part| *part != Component::CurDir).collect();
    if plain.as_os_str().is_empty() { ".".into() } else { plain }
}

/// The ending of a file name in small letters, without its dot.
pub fn ending(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

pub fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// What the system says about a file, in the words of the Python version.
pub fn failure(error: &std::io::Error, path: &Path) -> String {
    let path = quoted(&shown(path));
    match error.kind() {
        ErrorKind::NotFound => format!("[Errno 2] No such file or directory: {path}"),
        ErrorKind::PermissionDenied => format!("[Errno 13] Permission denied: {path}"),
        ErrorKind::InvalidData => error.to_string(),
        _ => format!("{error}: {path}"),
    }
}

/// A file that could not be written, for the person who asked for it.
pub fn unwritten(error: &std::io::Error, path: &Path) -> String {
    let path = path.display();
    let said = error.to_string();
    let reason = match error.kind() {
        ErrorKind::PermissionDenied => return format!("Windows would not allow that: {path} is read-only, open in another program, or in a protected folder."),
        ErrorKind::InvalidFilename => "Invalid argument",
        _ => said.split(" (os error").next().unwrap_or(&said).trim_end_matches('.'),
    };
    format!("The file could not be read or written ({reason}): {path}. Check the name for characters Windows does not allow (< > : \" | ? *) and that the folder exists.")
}

/// A UTF-8 text file with plain line ends. Text that is not UTF-8 is an error of the kind `InvalidData`.
pub fn read_text(path: &Path) -> std::io::Result<String> {
    let data = std::fs::read(path)?;
    match String::from_utf8(data) {
        Ok(text) => Ok(text.replace("\r\n", "\n").replace('\r', "\n")),
        Err(e) => Err(std::io::Error::new(ErrorKind::InvalidData, not_utf8(e.as_bytes(), e.utf8_error()))),
    }
}

fn not_utf8(data: &[u8], error: std::str::Utf8Error) -> String {
    let start = error.valid_up_to();
    let end = error.error_len().map_or(data.len(), |length| start + length);
    let reason = match (error.error_len(), data[start]) {
        (None, _) => "unexpected end of data",
        (_, 0x80..=0xc1 | 0xf5..) => "invalid start byte",
        _ => "invalid continuation byte",
    };
    if end - start == 1 {
        format!("'utf-8' codec can't decode byte 0x{:02x} in position {start}: {reason}", data[start])
    } else {
        format!("'utf-8' codec can't decode bytes in position {start}-{}: {reason}", end - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_loses_its_detours() {
        assert_eq!(normal(Path::new("a/./b/../c.step")), Path::new("a").join("c.step"));
        assert_eq!(normal(Path::new("../x")), Path::new("..").join("x"));
        assert_eq!(normal(Path::new("")), Path::new("."));
    }

    #[test]
    fn a_model_is_named_from_the_drawing() {
        let folder = std::env::temp_dir().join("drawings");
        assert_eq!(relative(&folder.join("part.step"), &folder).unwrap(), "part.step");
        assert_eq!(relative(&folder.join("../models/part.step"), &folder).unwrap(), "../models/part.step");
        assert_eq!(relative(&folder, &folder).unwrap(), ".");
    }

    #[cfg(windows)]
    #[test]
    fn windows_names_are_equal_whatever_their_capitals() {
        assert!(same_file(Path::new(r"C:\Parts\A.step"), Path::new("c:/parts/x/../a.STEP")));
        assert_eq!(relative(Path::new(r"D:\a.step"), Path::new(r"C:\x")), None);
    }
}
