//! Giving up work that takes too long.
//!
//! The work asks now and then whether its time is up, by calling [`check`]; if so it is left the way a panic leaves
//! it, but without a message, up to the call of [`within`] that set the time. Shapes never change, so nothing is left
//! half done. That way even functions that cannot fail, such as the volume of a shape, can be given up.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::time::{Duration, Instant};

thread_local! {
    static UNTIL: Cell<Option<Instant>> = const { Cell::new(None) };
    static ASKED: Cell<u32> = const { Cell::new(0) };
}

struct TimeIsUp;

/// Does the work, or gives it up after this long: then there is no answer. Within a shorter limit the shorter one holds.
pub fn within<T>(limit: Duration, work: impl FnOnce() -> T) -> Option<T> {
    let until = Instant::now().checked_add(limit);
    let until = until.into_iter().chain(UNTIL.get()).min();
    match catch_unwind(AssertUnwindSafe(|| under(until, work))) {
        Ok(done) => Some(done),
        Err(why) if why.is::<TimeIsUp>() => None,
        Err(why) => resume_unwind(why),
    }
}

/// Leaves the work when its time is up. Cheap enough for the innermost loops: the clock is read every 64th time.
pub fn check() {
    let asked = ASKED.get().wrapping_add(1);
    ASKED.set(asked);
    if asked.is_multiple_of(64) {
        check_now();
    }
}

/// The same with a look at the clock every time.
pub(crate) fn check_now() {
    if UNTIL.get().is_some_and(|until| Instant::now() >= until) {
        resume_unwind(Box::new(TimeIsUp));
    }
}

/// The time by which the work on this thread has to be done, to be handed on to its helpers.
pub(crate) fn until() -> Option<Instant> {
    UNTIL.get()
}

/// Does the work with this limit, and puts back the one before.
pub(crate) fn under<T>(until: Option<Instant>, work: impl FnOnce() -> T) -> T {
    struct Before(Option<Instant>);
    impl Drop for Before {
        fn drop(&mut self) {
            UNTIL.set(self.0);
        }
    }
    let _before = Before(UNTIL.replace(until));
    ASKED.set(63); // the first time asked, the clock is read
    work()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parallel::all_in_parallel;

    /// Work that would never end by itself.
    fn endless() {
        loop {
            check();
        }
    }

    #[test]
    fn endless_work_is_given_up() {
        assert_eq!(within(Duration::from_millis(20), endless), None);
        assert_eq!(within(Duration::from_secs(60), || 7), Some(7));
        assert_eq!(until(), None);
    }

    #[test]
    fn helpers_are_given_up_too() {
        assert_eq!(within(Duration::from_millis(20), || all_in_parallel(100, 1, |_| endless()).len()), None);
    }

    #[test]
    fn the_shorter_limit_holds() {
        let inner = || within(Duration::from_secs(3600), endless);
        assert_eq!(within(Duration::from_millis(20), inner), Some(None));
    }

    #[test]
    fn another_panic_goes_on() {
        let done = catch_unwind(|| within(Duration::from_secs(60), || resume_unwind(Box::new("other"))));
        assert_eq!(done.unwrap_err().downcast_ref::<&str>(), Some(&"other"));
    }
}
