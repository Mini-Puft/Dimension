//! The start screen for the installer and the uninstaller, which find it by the class of its window:
//!
//! ```text
//! Dimension-splash VERSION PROGRAM progress                     only the progress
//! Dimension-splash VERSION PROGRAM install FOLDER OPEN ANSWER   asks first; OPEN is 1 while Dimension is running, and the
//!                                                               chosen folder is written to the file ANSWER
//! Dimension-splash VERSION PROGRAM remove FOLDER                asks first; FOLDER is where the person has files of their own
//! Dimension-splash VERSION PROGRAM open                         says that Dimension is still running
//! Dimension-splash close FOLDER                                 shows nothing: closes Dimension; 1 when a window stays open
//! ```
//!
//! PROGRAM is the number of the program that started it. See [`dimension_splash::PROGRESS`] for the messages.

#![windows_subsystem = "windows"]

use std::process::ExitCode;

use dimension_splash::{Manner, Own, Page, Splash};

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    #[cfg(windows)]
    if let ["close", folder] = words[..] {
        return if dimension_splash::close(folder.as_ref()) { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    let [version, owner, ref page @ ..] = words[..] else { return ExitCode::FAILURE };
    let Ok(owner) = owner.parse() else { return ExitCode::FAILURE };
    let (first, status, answer) = match *page {
        ["install", folder, open, answer] => (Page::Install { folder: folder.into(), open: open == "1" }, "Installing Dimension", Some(answer.into())),
        ["remove", folder] => (Page::Remove { own: Own::count(folder.as_ref()), standards: true, projects: true }, "Removing Dimension", None),
        ["open"] => (Page::Open, "Removing Dimension", None),
        _ => (Page::Progress, "Installing Dimension", None),
    };
    Splash::run(version, status, Manner::Installer { owner, first, answer });
    ExitCode::SUCCESS
}
