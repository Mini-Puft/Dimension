//! Whether another program wrote the drawing's file, or asked for this window.
//!
//! A thread of its own looks twice a second and wakes the window only when there is something to tell: a window at rest
//! is not drawn again, which counts on a computer without a graphics card.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use dimension_tools::presence::Presence;
use eframe::egui;

const LOOK_AGAIN: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The agent wants this drawing shown.
    Called,
    /// The file is not what it was at the last look. The window's own saving is told as well.
    Written,
}

pub struct Watch {
    /// None once the window is closing.
    tell: Option<Sender<Option<PathBuf>>>,
    heard: Receiver<Heard>,
    thread: Option<JoinHandle<()>>,
}

/// What tells one state of a file from another.
fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let about = std::fs::metadata(path).ok()?;
    Some((about.modified().ok()?, about.len()))
}

impl Watch {
    pub fn start(ctx: &egui::Context) -> Watch {
        let (tell, told) = channel::<Option<PathBuf>>();
        let (say, heard) = channel();
        let ctx = ctx.clone();
        let thread = std::thread::spawn(move || {
            // Says to the agent's server which drawing this window has open.
            let mut presence = Presence::default();
            let mut seen = None;
            loop {
                let news = if presence.path().is_some() { told.recv_timeout(LOOK_AGAIN) } else { told.recv().map_err(|_| RecvTimeoutError::Disconnected) };
                match news {
                    Ok(Some(path)) => {
                        presence.hold(&path);
                        seen = None; // the first look tells what was written since the drawing was read
                    }
                    Ok(None) => presence.release(),
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                let Some(path) = presence.path() else { continue };
                // A file that is just being replaced is gone for a moment.
                let now = stamp(path).filter(|now| Some(*now) != seen);
                seen = now.or(seen);
                let news = [presence.called().then_some(Heard::Called), now.map(|_| Heard::Written)];
                for one in news.into_iter().flatten() {
                    if say.send(one).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }
        });
        Watch { tell: Some(tell), heard, thread: Some(thread) }
    }

    /// The window has this file open now, or none.
    pub fn look_at(&self, path: Option<PathBuf>) {
        if let Some(tell) = &self.tell {
            let _ = tell.send(path); // the thread lives as long as this does
        }
    }

    pub fn heard(&self) -> Option<Heard> {
        self.heard.try_recv().ok()
    }
}

impl Drop for Watch {
    /// The drawing is free for another window as soon as this one is gone.
    fn drop(&mut self) {
        self.tell = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
