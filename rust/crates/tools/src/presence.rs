//! Showing a drawing to the person for review: starting the window on a file, once.
//!
//! The agent's server and the window are two programs. [`show_window`] starts the window on a drawing file as a program
//! of its own and does not wait for it. A window that has a drawing open says so with a named object that lives in the
//! computer's memory for as long as the window has that file (nothing is written beside the drawing or anywhere else on
//! disk); when there is one, no second window is started: the one that is open is asked to come to the front, and it
//! reads the saved file again by itself. The names are those of the Python version, so either finds the other.

use std::path::{Path, PathBuf};

use dimension_document::{DraftError, Result, paths};
use sha1::{Digest, Sha1};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opened {
    /// A window had the drawing open already and was called to the front.
    Already,
    Started,
}

/// The name two programs know a drawing file by, however each of them writes its path.
#[cfg_attr(not(windows), allow(dead_code))]
fn key(path: &Path) -> String {
    let full = paths::shown(&paths::absolute(path));
    let full = if cfg!(windows) { full.replace('/', "\\").to_lowercase() } else { full };
    let digest = Sha1::digest(full.as_bytes());
    let hex: String = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
    format!("Local\\Dimension-{hex}")
}

#[cfg(windows)]
mod system {
    use std::path::Path;

    use single_instance::SingleInstance;
    use winsafe::guard::CloseHandleGuard;
    use winsafe::{HEVENT, co, prelude::*};

    use super::key;

    /// Held for as long as a drawing is open: a named mutex that says so, and an event another program sets to have
    /// the drawing shown.
    pub struct Held {
        _open: Option<SingleInstance>,
        show: Option<CloseHandleGuard<HEVENT>>,
    }

    impl Held {
        pub fn new(path: &Path) -> Held {
            let name = key(path);
            Held { _open: SingleInstance::new(&format!("{name}-open")).ok(), show: HEVENT::CreateEvent(None, false, false, Some(&format!("{name}-show"))).ok() }
        }

        pub fn called(&self) -> bool {
            self.show.as_ref().is_some_and(|show| show.WaitForSingleObject(Some(0)) == Ok(co::WAIT::OBJECT_0))
        }
    }

    pub fn call(path: &Path) -> bool {
        let name = key(path);
        // Only the mutex of a window that is open is there already; the one made to find out is gone at once.
        if SingleInstance::new(&format!("{name}-open")).map_or(true, |made| made.is_single()) {
            return false;
        }
        if let Ok(show) = HEVENT::NULL.OpenEvent(co::EVENT_RIGHTS::MODIFY_STATE, false, &format!("{name}-show")) {
            show.SetEvent().ok(); // the window is open either way
        }
        true
    }

    pub fn start(program: &Path, drawing: &Path, folder: &Path) -> std::result::Result<(), String> {
        let command = format!("\"{}\" \"{}\" --review", program.display(), drawing.display());
        // Nothing of the server's is handed to the window: its standard input and output carry the agent's messages.
        let flags = co::CREATE::DETACHED_PROCESS | co::CREATE::NEW_PROCESS_GROUP;
        let started = winsafe::CreateProcess(None, Some(&command), None, None, false, flags, &[], folder.to_str(), &mut winsafe::STARTUPINFO::default());
        started.map(drop).map_err(|e| e.to_string())
    }
}

#[cfg(not(windows))]
mod system {
    use std::path::Path;
    use std::process::{Command, Stdio};

    pub struct Held;

    impl Held {
        pub fn new(_: &Path) -> Held {
            Held
        }

        pub fn called(&self) -> bool {
            false
        }
    }

    pub fn call(_: &Path) -> bool {
        false
    }

    pub fn start(program: &Path, drawing: &Path, folder: &Path) -> std::result::Result<(), String> {
        let mut command = Command::new(program);
        command.arg(drawing).arg("--review").current_dir(folder).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        command.spawn().map(drop).map_err(|e| e.to_string())
    }
}

/// Held by a window for the drawing file it has open. [`Presence::called`] is true once each time another program asked
/// for that file to be shown.
#[derive(Default)]
pub struct Presence {
    held: Option<system::Held>,
    path: Option<PathBuf>,
}

impl Presence {
    pub fn hold(&mut self, path: &Path) {
        self.release();
        self.held = Some(system::Held::new(path));
        self.path = Some(path.to_owned());
    }

    pub fn release(&mut self) {
        self.held = None;
        self.path = None;
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn called(&self) -> bool {
        self.held.as_ref().is_some_and(system::Held::called)
    }
}

/// True when a window has this drawing open; it is then asked to come to the front.
pub fn call_window(path: &Path) -> bool {
    system::call(path)
}

/// Starts the window program, which lies beside this one, on a drawing, and does not wait for it. `--review` has the
/// window say what is wanted of the person.
pub fn start_window(path: &Path) -> Result<()> {
    let beside = std::env::current_exe().map(|own| paths::resolved(&own).with_file_name(format!("Dimension{}", std::env::consts::EXE_SUFFIX)));
    let program = beside.unwrap_or_else(|_| "Dimension".into());
    let refused = |why: &str| DraftError(format!("The window program {why} at {}. Open the drawing yourself: {}", program.display(), path.display()));
    if !program.is_file() {
        return Err(refused("was not found"));
    }
    let drawing = paths::resolved(path);
    system::start(&program, path, drawing.parent().unwrap_or(&drawing)).map_err(|why| refused(&format!("could not be started ({why})")))
}

/// Shows a drawing file to the person.
pub fn show_window(path: &Path) -> Result<Opened> {
    if call_window(path) {
        return Ok(Opened::Already);
    }
    start_window(path).map(|()| Opened::Started)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_found_and_called_once() {
        let file = std::env::temp_dir().join(format!("presence {}.dsd", std::process::id()));
        assert!(!call_window(&file));
        let mut window = Presence::default();
        window.hold(&file);
        assert!(!window.called());
        assert!(call_window(&file.with_file_name(format!("PRESENCE {}.dsd", std::process::id()))));
        assert!(window.called());
        assert!(!window.called());
        window.release();
        assert!(!call_window(&file));
    }
}
