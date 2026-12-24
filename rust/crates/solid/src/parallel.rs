//! Work on independent things spread over the processor's threads.

use crate::limit;

/// Does a piece of work for each number, on several threads when there is enough of it: `least` pieces for each. The
/// answers come in the order of the numbers.
pub fn in_parallel<T: Send>(numbers: &[usize], least: usize, work: impl Fn(usize) -> T + Sync) -> Vec<(usize, T)> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(numbers.len() / least);
    if threads < 2 {
        let one = |&i: &usize| {
            limit::check_now();
            (i, work(i))
        };
        return numbers.iter().map(one).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let take = || {
        let mut made = Vec::new();
        while let Some(&i) = numbers.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            limit::check_now();
            made.push((i, work(i)));
        }
        made
    };
    let mut all: Vec<(usize, T)> = std::thread::scope(|s| {
        // Helpers have no longer than the one they help.
        let until = limit::until();
        let workers: Vec<_> = (0..threads).map(|_| s.spawn(move || limit::under(until, take))).collect();
        workers.into_iter().flat_map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    all.sort_by_key(|m| m.0);
    all
}

/// The same for all numbers below `count`, giving only the answers.
pub fn all_in_parallel<T: Send>(count: usize, least: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    in_parallel(&(0..count).collect::<Vec<_>>(), least, work).into_iter().map(|a| a.1).collect()
}
