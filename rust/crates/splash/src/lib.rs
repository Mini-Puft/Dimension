//! The start screen: a light card with a part standing out of it, shown while Dimension opens. The installer and the
//! uninstaller show it as well: there it asks its questions and then shows the progress, so no other window is needed.
//!
//! It is a window of its own on a thread of its own, so it is there before the program has read anything, and the
//! program never waits for it. While Dimension opens it takes no keyboard, and it goes by itself should nobody close it.

mod card;
#[cfg(windows)]
mod close;
#[cfg(windows)]
mod window;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

#[cfg(windows)]
pub use close::close;
pub use card::{CARD, Card, KEPT, Page, Part, SIZE, View};

/// What the window class of the screen of the installer is called: the installer finds the window by it.
pub const INSTALLER: &str = "DimensionInstallerSplash";
/// The messages of the installer. How much is done, of a thousand:
pub const PROGRESS: u32 = 0x8001;
/// Show another page: 1 Dimension is open, 2 the question about removing it (how many files of the person's own), 3 it is
/// removed (the sum of 1 the link in Claude stays, 2 files stay that should go, 4 the files were kept).
pub const PAGE: u32 = 0x8002;
/// What was answered since the last time: 0 nothing, 1 yes, 2 no, 3 yes and the person's own files as well.
pub const ANSWER: u32 = 0x8003;
/// The work is done: the screen goes.
pub const DONE: u32 = 0x8004;

/// What the program tells its start screen.
#[derive(Debug, Default)]
struct Told {
    status: Mutex<String>,
    /// How much is done, as the bits of an f32 from 0 to 1.
    share: AtomicU32,
    done: AtomicBool,
}

/// How a start screen behaves.
#[derive(Debug, Clone)]
pub enum Manner {
    /// While the program opens: a click puts it away.
    Opening,
    /// For the installer, a program with this number: when that ends, the screen goes too.
    Installer {
        owner: u32,
        first: Page,
        /// The file the chosen folder is written to.
        answer: Option<PathBuf>,
    },
}

/// The start screen on show. Cheap to clone; every clone speaks to the same screen.
#[derive(Debug, Clone, Default)]
pub struct Splash(Arc<Told>);

impl Splash {
    /// Shows the screen of the program while it opens.
    pub fn open(version: &str, status: &str) -> Splash {
        let splash = Splash::default();
        splash.say(0.15, status);
        #[cfg(windows)]
        {
            window::know_the_screen();
            let (told, version) = (splash.clone(), version.to_owned());
            std::thread::spawn(move || window::show(&told, &version, &Manner::Opening));
        }
        #[cfg(not(windows))]
        let _ = version;
        splash
    }

    /// Shows the screen in this thread, until it is closed.
    pub fn run(version: &str, status: &str, manner: Manner) {
        let splash = Splash::default();
        splash.say(0.0, status);
        #[cfg(windows)]
        {
            window::know_the_screen();
            window::show(&splash, version, &manner);
        }
        #[cfg(not(windows))]
        let _ = (version, manner);
    }

    /// How much is done, from 0 to 1, and what is going on.
    pub fn say(&self, share: f32, status: &str) {
        status.clone_into(&mut self.0.status.lock().unwrap_or_else(PoisonError::into_inner));
        self.0.share.store(share.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    /// The program is there: the screen fades away.
    pub fn close(&self) {
        self.0.share.store(1.0_f32.to_bits(), Ordering::Relaxed);
        self.0.done.store(true, Ordering::Relaxed);
    }

    #[cfg(windows)]
    fn heard(&self) -> (String, f32, bool) {
        let status = self.0.status.lock().unwrap_or_else(PoisonError::into_inner).clone();
        (status, f32::from_bits(self.0.share.load(Ordering::Relaxed)), self.0.done.load(Ordering::Relaxed))
    }
}
