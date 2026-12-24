//! Progress messages for work that takes more than a moment.
//!
//! `report` is called at the start of each slow stage (reading a model, projecting a view, cutting a section).
//! Whoever is listening (the AI connection, the window's status bar) sets the listener; without one it costs nothing.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

type Listener = Arc<dyn Fn(u64, &str) + Send + Sync>;

static LISTENER: RwLock<Option<Listener>> = RwLock::new(None);
static COUNT: AtomicU64 = AtomicU64::new(0);

/// The listener gets the number of the message, counted from the last `reset`, and its text.
pub fn set_listener(listener: Option<Listener>) {
    *LISTENER.write().unwrap_or_else(PoisonError::into_inner) = listener;
}

pub fn report(text: &str) {
    let count = COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    // Taken out of the lock first, so a listener may itself change the listener.
    let listener = LISTENER.read().unwrap_or_else(PoisonError::into_inner).clone();
    if let Some(listener) = listener {
        listener(count, text);
    }
}

pub fn reset() {
    COUNT.store(0, Ordering::Relaxed);
}
