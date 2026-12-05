//! The thread-safe bus: wraps [`HotCwdState`] and fans out debounced snapshots.
//!
//! Debouncing is a leading + trailing edge throttle run by one background thread per bus:
//! the first change after a quiet period is emitted immediately, further changes within the
//! next `debounce` window are coalesced into a single trailing emission carrying the latest
//! resolution. A burst therefore yields at most two emissions and the last value always wins.
//! The thread exits as soon as the bus is dropped.
use crate::context::ActiveContext;
use crate::state::{ChangeKey, HotCwdState};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TrySendError};
use parking_lot::Mutex;
use std::fmt;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use zenterm_view_api::{BlockId, HotCwdSnapshot, TermStateUpdate};

/// Default debounce window (DEC-05: `<= 50 ms`).
pub const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(50);
/// Upper clamp for [`HotCwdBus::with_debounce`].
pub const MAX_DEBOUNCE: Duration = Duration::from_secs(5);

struct Subscriber {
    tx: Sender<HotCwdSnapshot>,
    /// Change key of the last snapshot delivered to this subscriber.
    last: ChangeKey,
}

struct Inner {
    state: HotCwdState,
    subscribers: Vec<Subscriber>,
}

/// State shared between the bus handle and its worker thread.
struct Shared {
    inner: Mutex<Inner>,
}

impl Shared {
    /// Deliver the current resolution to every subscriber whose last key differs; prune
    /// subscribers whose receiver is gone.
    fn flush(&self) {
        let mut inner = self.inner.lock();
        if inner.subscribers.is_empty() {
            return;
        }
        let snap = inner.state.resolve();
        let key = ChangeKey::of(&snap);
        inner.subscribers.retain_mut(|sub| {
            if sub.last == key {
                return true;
            }
            if sub.tx.send(snap.clone()).is_err() {
                return false;
            }
            sub.last = key.clone();
            true
        });
    }
}

/// The Hot-Window CWD & Connection Resolution Bus. `Send + Sync`; share via the returned `Arc`.
pub struct HotCwdBus {
    shared: Arc<Shared>,
    /// Wakes the worker; `None` if the worker could not be spawned (synchronous fallback).
    notify: Option<Sender<()>>,
    worker: Option<JoinHandle<()>>,
    debounce: Duration,
}

impl HotCwdBus {
    /// New bus resolving to `home` at level 5, debouncing with [`DEFAULT_DEBOUNCE`].
    pub fn new(home: impl Into<String>) -> Arc<HotCwdBus> {
        Self::with_debounce(home, DEFAULT_DEBOUNCE)
    }

    /// New bus with a custom debounce window (clamped to [`MAX_DEBOUNCE`]; zero disables
    /// coalescing).
    ///
    /// If the worker thread cannot be spawned the bus still works, emitting synchronously
    /// (undebounced) from the mutating call.
    pub fn with_debounce(home: impl Into<String>, debounce: Duration) -> Arc<HotCwdBus> {
        let debounce = debounce.min(MAX_DEBOUNCE);
        let shared = Arc::new(Shared {
            inner: Mutex::new(Inner {
                state: HotCwdState::new(home),
                subscribers: Vec::new(),
            }),
        });
        let (tx, rx) = crossbeam_channel::bounded::<()>(1);
        let worker_shared = Arc::clone(&shared);
        let spawned = thread::Builder::new()
            .name("zt-hot-cwd".into())
            .spawn(move || run_worker(&worker_shared, &rx, debounce));
        let (notify, worker) = match spawned {
            Ok(handle) => (Some(tx), Some(handle)),
            Err(_) => (None, None),
        };
        Arc::new(HotCwdBus {
            shared,
            notify,
            worker,
            debounce,
        })
    }

    /// The effective debounce window.
    pub fn debounce(&self) -> Duration {
        self.debounce
    }

    /// Apply a terminal's state update (from the term leaf).
    pub fn publish(&self, u: TermStateUpdate) {
        self.mutate(|s| s.publish(u));
    }

    /// Replace the active workspace/tab context (from chrome).
    pub fn set_context(&self, ctx: ActiveContext) {
        self.mutate(|s| s.set_context(ctx));
    }

    /// Record the focused block (terminal or not). Terminals enter the MRU front; focusing a
    /// non-terminal never changes the hot terminal.
    pub fn set_focus(&self, block: Option<BlockId>) {
        self.mutate(|s| s.set_focus(block));
    }

    /// Forget a closed block.
    pub fn remove_block(&self, block: &BlockId) {
        self.mutate(|s| s.remove_block(block));
    }

    /// Set the git branch of a terminal's current cwd. Returns `false` for unknown blocks.
    pub fn set_git_branch(&self, block: &BlockId, branch: Option<String>) -> bool {
        let known = self.shared.inner.lock().state.set_git_branch(block, branch);
        self.wake();
        known
    }

    /// Resolve the 5-level chain now (undebounced).
    pub fn resolve(&self) -> HotCwdSnapshot {
        self.shared.inner.lock().state.resolve()
    }

    /// Snapshot of one terminal block; `None` if unknown or its cwd is not yet known.
    pub fn block_state(&self, block: &BlockId) -> Option<HotCwdSnapshot> {
        self.shared.inner.lock().state.block_snapshot(block)
    }

    /// A copy of the full state, for diagnostics and tests.
    pub fn state(&self) -> HotCwdState {
        self.shared.inner.lock().state.clone()
    }

    /// Subscribe to debounced snapshots. The first message is the current resolution; later
    /// messages arrive only when `(block_id, connection, cwd, level, shell_state)` changes.
    /// Dropping the receiver unsubscribes (pruned on the next emission). The channel
    /// disconnects when the bus is dropped.
    pub fn subscribe(&self) -> Receiver<HotCwdSnapshot> {
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut inner = self.shared.inner.lock();
        let snap = inner.state.resolve();
        let last = ChangeKey::of(&snap);
        // Cannot fail: `rx` is alive.
        let _ = tx.send(snap);
        inner.subscribers.push(Subscriber { tx, last });
        rx
    }

    /// Number of registered subscribers (dead ones are pruned lazily on emission).
    pub fn subscriber_count(&self) -> usize {
        self.shared.inner.lock().subscribers.len()
    }

    fn mutate(&self, f: impl FnOnce(&mut HotCwdState)) {
        f(&mut self.shared.inner.lock().state);
        self.wake();
    }

    fn wake(&self) {
        match &self.notify {
            // `Full` means a wake-up is already pending: coalesced.
            Some(tx) => {
                if let Err(TrySendError::Disconnected(())) = tx.try_send(()) {
                    self.shared.flush();
                }
            }
            None => self.shared.flush(),
        }
    }
}

impl Drop for HotCwdBus {
    fn drop(&mut self) {
        // Disconnecting the notify channel makes the worker return promptly.
        self.notify.take();
        if let Some(handle) = self.worker.take()
            && handle.thread().id() != thread::current().id()
        {
            let _ = handle.join();
        }
    }
}

impl fmt::Debug for HotCwdBus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let inner = self.shared.inner.lock();
        f.debug_struct("HotCwdBus")
            .field("debounce", &self.debounce)
            .field("threaded", &self.worker.is_some())
            .field("subscribers", &inner.subscribers.len())
            .field("state", &inner.state)
            .finish()
    }
}

/// Leading + trailing edge throttle loop. Returns when the bus is dropped.
fn run_worker(shared: &Shared, rx: &Receiver<()>, debounce: Duration) {
    // `Some(deadline)` while inside a debounce window.
    let mut window: Option<Instant> = None;
    let mut dirty = false;
    loop {
        match window {
            None => {
                if rx.recv().is_err() {
                    return;
                }
                shared.flush();
                window = Some(Instant::now() + debounce);
                dirty = false;
            }
            Some(deadline) => match rx.recv_deadline(deadline) {
                Ok(()) => dirty = true,
                Err(RecvTimeoutError::Timeout) if dirty => {
                    shared.flush();
                    window = Some(Instant::now() + debounce);
                    dirty = false;
                }
                Err(RecvTimeoutError::Timeout) => window = None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_view_api::{ConnectionRef, CwdSource, ResolutionLevel, ShellState};

    fn id(s: &str) -> BlockId {
        BlockId::from(s)
    }

    fn upd(b: &str, cwd: &str) -> TermStateUpdate {
        TermStateUpdate {
            block_id: id(b),
            connection: ConnectionRef::Local,
            cwd: Some(cwd.into()),
            source: CwdSource::Osc7,
            shell_state: Some(ShellState::Ready),
            has_cur_cwd: true,
            agent_badge: None,
        }
    }

    fn term_ctx(terms: &[&str]) -> ActiveContext {
        ActiveContext {
            tab_term_blocks: terms.iter().map(|t| id(t)).collect(),
            ..Default::default()
        }
    }

    fn drain(rx: &Receiver<HotCwdSnapshot>, quiet: Duration) -> Vec<HotCwdSnapshot> {
        let mut out = vec![];
        while let Ok(s) = rx.recv_timeout(quiet) {
            out.push(s);
        }
        out
    }

    const QUIET: Duration = Duration::from_millis(200);

    #[test]
    fn bus_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<HotCwdBus>();
    }

    #[test]
    fn debounce_is_clamped() {
        assert_eq!(HotCwdBus::new("/h").debounce(), DEFAULT_DEBOUNCE);
        assert_eq!(
            HotCwdBus::with_debounce("/h", Duration::from_secs(3600)).debounce(),
            MAX_DEBOUNCE
        );
    }

    #[test]
    fn first_message_is_current_resolution() {
        let bus = HotCwdBus::new("/h");
        bus.set_context(term_ctx(&["t"]));
        bus.publish(upd("t", "/a"));
        let rx = bus.subscribe();
        let first = rx.recv_timeout(QUIET).unwrap();
        assert_eq!(
            (first.level, first.cwd.as_str()),
            (ResolutionLevel::MruTerm, "/a")
        );
        assert!(drain(&rx, QUIET).is_empty(), "no duplicate of the initial value");
    }

    #[test]
    fn single_change_emits_immediately() {
        let bus = HotCwdBus::new("/h");
        bus.set_context(term_ctx(&["t"]));
        let rx = bus.subscribe();
        rx.recv_timeout(QUIET).unwrap();
        thread::sleep(Duration::from_millis(80)); // leave the set_context window
        let t0 = Instant::now();
        bus.publish(upd("t", "/a"));
        let s = rx.recv_timeout(QUIET).unwrap();
        assert!(
            t0.elapsed() < Duration::from_millis(40),
            "leading edge, took {:?}",
            t0.elapsed()
        );
        assert_eq!(s.cwd, "/a");
    }

    #[test]
    fn burst_is_coalesced_last_value_wins() {
        let bus = HotCwdBus::new("/h");
        bus.set_context(term_ctx(&["t"]));
        let rx = bus.subscribe();
        rx.recv_timeout(QUIET).unwrap();
        for i in 0..50 {
            bus.publish(upd("t", &format!("/d/{i}")));
        }
        let got = drain(&rx, QUIET);
        assert!(!got.is_empty() && got.len() <= 3, "got {}", got.len());
        assert_eq!(got.last().unwrap().cwd, "/d/49");
        assert!(got.windows(2).all(|w| w[0].seq <= w[1].seq), "seq monotonic");
    }

    #[test]
    fn unchanged_resolution_does_not_emit() {
        let bus = HotCwdBus::new("/h");
        bus.set_context(term_ctx(&["t"]));
        bus.publish(upd("t", "/a"));
        let rx = bus.subscribe();
        rx.recv_timeout(QUIET).unwrap();
        bus.publish(upd("t", "/a"));
        bus.set_git_branch(&id("t"), Some("main".into()));
        bus.set_focus(Some(id("files")));
        assert!(drain(&rx, QUIET).is_empty());
    }

    #[test]
    fn shell_state_change_emits() {
        let bus = HotCwdBus::new("/h");
        bus.set_context(term_ctx(&["t"]));
        bus.publish(upd("t", "/a"));
        let rx = bus.subscribe();
        rx.recv_timeout(QUIET).unwrap();
        let mut u = upd("t", "/a");
        u.cwd = None;
        u.shell_state = Some(ShellState::Running { command: None });
        bus.publish(u);
        let got = drain(&rx, QUIET);
        assert_eq!(got.len(), 1);
        assert!(!got[0].shell_state.accepts_injected_cd());
    }

    #[test]
    fn zero_debounce_emits_every_change() {
        let bus = HotCwdBus::with_debounce("/h", Duration::ZERO);
        bus.set_context(term_ctx(&["t"]));
        let rx = bus.subscribe();
        rx.recv_timeout(QUIET).unwrap();
        bus.publish(upd("t", "/a"));
        assert_eq!(rx.recv_timeout(QUIET).unwrap().cwd, "/a");
        bus.publish(upd("t", "/b"));
        assert_eq!(rx.recv_timeout(QUIET).unwrap().cwd, "/b");
    }

    #[test]
    fn dead_subscribers_are_pruned() {
        let bus = HotCwdBus::new("/h");
        bus.set_context(term_ctx(&["t"]));
        let keep = bus.subscribe();
        drop(bus.subscribe());
        assert_eq!(bus.subscriber_count(), 2);
        bus.publish(upd("t", "/a"));
        let got = drain(&keep, QUIET);
        assert_eq!(got.last().unwrap().cwd, "/a");
        assert_eq!(bus.subscriber_count(), 1);
    }

    #[test]
    fn worker_exits_when_bus_dropped() {
        let bus = HotCwdBus::new("/h");
        let rx = bus.subscribe();
        rx.recv_timeout(QUIET).unwrap();
        let weak = Arc::downgrade(&bus.shared);
        drop(bus);
        assert_eq!(weak.strong_count(), 0, "worker released shared state");
        assert!(matches!(
            rx.recv_timeout(QUIET),
            Err(RecvTimeoutError::Disconnected)
        ));
    }

    #[test]
    fn concurrent_publishers() {
        let bus = HotCwdBus::new("/h");
        bus.set_context(term_ctx(&["a", "b", "c", "d"]));
        let rx = bus.subscribe();
        let handles: Vec<_> = ["a", "b", "c", "d"]
            .into_iter()
            .map(|t| {
                let bus = Arc::clone(&bus);
                thread::spawn(move || {
                    for i in 0..100 {
                        bus.publish(upd(t, &format!("/{t}/{i}")));
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        bus.set_focus(Some(id("c")));
        let got = drain(&rx, QUIET);
        assert_eq!(got.last().unwrap().cwd, "/c/99");
        assert_eq!(bus.resolve().level, ResolutionLevel::FocusedTerm);
    }
}
