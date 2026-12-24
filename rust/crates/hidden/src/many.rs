//! The same work on many things, shared among the processor's cores when it is worth it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Work done sooner than this stays on the spot: starting threads would cost more than it saves.
const SOON: Duration = Duration::from_millis(1);
const THREADS: usize = 8;

/// `work(i)` for every `i` below `count`, in order.
pub fn each<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(THREADS);
    let start = Instant::now();
    let mut out = Vec::with_capacity(count);
    while out.len() < count && (threads == 1 || start.elapsed() < SOON) {
        let from = out.len();
        out.extend((from..(from + 8).min(count)).map(&work));
    }
    let first = out.len();
    if first == count {
        return out;
    }
    // Small batches, since some things take a thousand times as long as others.
    let batch = ((count - first) / (threads * 32)).max(1);
    let next = AtomicUsize::new(first);
    let mut parts: Vec<(usize, Vec<T>)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let from = next.fetch_add(batch, Ordering::Relaxed);
                        if from >= count {
                            return done;
                        }
                        done.push((from, (from..(from + batch).min(count)).map(&work).collect::<Vec<T>>()));
                    }
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    parts.sort_by_key(|p| p.0);
    out.extend(parts.into_iter().flat_map(|p| p.1));
    out
}

/// The same, given up at a certain time.
pub fn each_until<T: Send>(until: Option<Instant>, count: usize, work: impl Fn(usize) -> T + Sync) -> Option<Vec<T>> {
    let Some(until) = until else { return Some(each(count, work)) };
    each(count, |i| (Instant::now() < until).then(|| work(i))).into_iter().collect()
}
