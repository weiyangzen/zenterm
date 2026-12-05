//! Shared helpers for the term-leaf closure tests (`tests/*.rs`).
//!
//! Every blocking step in these tests is bounded: [`Watchdog`] aborts the whole test process
//! if a test overruns its budget (a hung PTY read must fail CI, never stall it), and
//! [`wait_until`] polls a condition against an explicit deadline.
#![forbid(unsafe_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Exits the process with status 101 if dropped later than `secs` after creation.
#[derive(Debug)]
pub struct Watchdog(Arc<AtomicBool>);

impl Watchdog {
    /// Arm a watchdog for test `name`.
    pub fn new(name: &'static str, secs: u64) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&done);
        std::thread::spawn(move || {
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_secs(secs) {
                if flag.load(Ordering::SeqCst) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            eprintln!("watchdog: test {name} exceeded {secs}s; aborting");
            std::process::exit(101);
        });
        Watchdog(done)
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Give the calling (test) thread the scheduling priority of an app's UI thread.
///
/// In the product the renderer is the GPUI main thread, which macOS runs in the
/// user-interactive band; libtest runs tests on default-priority worker threads. Perf probes
/// that play the renderer call this so they measure the product's scheduling, not libtest's.
/// The pipeline threads raise themselves (`PipelineConfig::interactive_priority`).
pub fn as_ui_thread() {
    if let Err(e) = thread_priority::set_current_thread_priority(thread_priority::ThreadPriority::Max) {
        eprintln!("note: could not raise the renderer thread priority: {e:?}");
    }
}

/// Poll `cond` every 5 ms until it holds; panics with `what` after `limit`.
pub fn wait_until(what: &str, limit: Duration, mut cond: impl FnMut() -> bool) {
    let t0 = Instant::now();
    while !cond() {
        assert!(
            t0.elapsed() < limit,
            "timed out after {limit:?} waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// `p`-th percentile (0..=100, nearest-rank) of `samples` (sorted in place).
pub fn percentile(samples: &mut [u64], p: f64) -> u64 {
    assert!(!samples.is_empty(), "no samples");
    samples.sort_unstable();
    let rank = ((p / 100.0) * samples.len() as f64).ceil() as usize;
    samples[rank.clamp(1, samples.len()) - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_rank_percentile() {
        let mut v: Vec<u64> = (1..=100).collect();
        assert_eq!(percentile(&mut v, 95.0), 95);
        assert_eq!(percentile(&mut v, 100.0), 100);
        assert_eq!(percentile(&mut [7], 50.0), 7);
    }
}
