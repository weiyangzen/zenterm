//! How the explorer receives hot-CWD snapshots.
//!
//! * [`HotLink::Shared`]: the app handed us the real [`HotCwdBus`]; we drain its
//!   debounced subscription and then apply the bus's current (undebounced) resolution, so a
//!   change still inside the bus's debounce window is followed as soon as we look. The
//!   view looks when its [`doorbell`] rings.
//! * [`HotLink::Mirror`]: only the host's [`ShellHostApi::hot_cwd`] is available, so each
//!   polled snapshot is replayed into a private bus. The model then sees a consistent,
//!   monotonic sequence and its 1-click re-sync (`bus.resolve()`) lands on the host's
//!   current resolution.
//!
//! [`ShellHostApi::hot_cwd`]: zenterm_view_api::host::ShellHostApi::hot_cwd
use crossbeam_channel::{Receiver, RecvTimeoutError};
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zenterm_cwd::{ActiveContext, HotCwdBus, RootRef};
use zenterm_files_model::FilesModel;
use zenterm_view_api::{HotCwdSnapshot, ResolutionLevel, TermStateUpdate};

/// Snapshot source for one explorer.
pub enum HotLink {
    /// Subscription to the app's shared bus (and the bus, for undebounced resolution).
    Shared {
        rx: Receiver<HotCwdSnapshot>,
        bus: Arc<HotCwdBus>,
    },
    /// Private bus mirroring host snapshots.
    Mirror {
        bus: Arc<HotCwdBus>,
        last: Option<HotCwdSnapshot>,
    },
}

/// How often a [`doorbell`] thread checks whether its explorer is gone.
const DOORBELL_IDLE: Duration = Duration::from_millis(250);
/// Cadence at which a [`doorbell`] watches the bus's undebounced resolution while the bus
/// is inside a debounce window.
const DOORBELL_WATCH: Duration = Duration::from_millis(3);

/// A wake-up whenever the shared `bus`'s resolution changes, so the explorer follows hot-CWD
/// changes as they are pushed instead of on its next poll tick.
///
/// A small thread blocks on a dedicated subscription (subscribed after the model's own, so
/// the model's receiver already holds a snapshot when the bell rings). An emission opens
/// the bus's debounce window — during which further changes (a `cd` right after the
/// command-started state) are only emitted at its trailing edge — so for that window the
/// thread also watches [`HotCwdBus::resolve`] and rings on every change. Rings coalesce.
/// The thread exits when the bus is dropped or the bell receiver is gone.
pub fn doorbell(bus: &Arc<HotCwdBus>) -> std::io::Result<UnboundedReceiver<()>> {
    let rx = bus.subscribe();
    // The first message is the current resolution, which the model already has.
    let _ = rx.try_recv();
    let (tx, bell) = unbounded();
    let weak = Arc::downgrade(bus);
    std::thread::Builder::new()
        .name("zt-files-hot".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            loop {
                match rx.recv_timeout(DOORBELL_IDLE) {
                    Ok(mut seen) => {
                        while let Ok(s) = rx.try_recv() {
                            seen = s;
                        }
                        if tx.unbounded_send(()).is_err() {
                            return;
                        }
                        let Some(bus) = weak.upgrade() else { return };
                        let end = Instant::now() + bus.debounce();
                        while Instant::now() < end {
                            std::thread::sleep(DOORBELL_WATCH);
                            let now = bus.resolve();
                            if !same_ignoring_seq(&seen, &now) {
                                seen = now;
                                if tx.unbounded_send(()).is_err() {
                                    return;
                                }
                            }
                        }
                    }
                    Err(RecvTimeoutError::Timeout) if tx.is_closed() => return,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        })?;
    Ok(bell)
}

/// Home directory fallback (with any Windows verbatim prefix stripped).
pub(crate) fn home_dir() -> String {
    dirs::home_dir()
        .map(|p| zenterm_view_api::platform::strip_verbatim_str(&p.to_string_lossy()))
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| if cfg!(windows) { "C:/".into() } else { "/".into() })
}

/// A private bus that already resolves to `initial`.
pub fn mirror_bus(initial: &HotCwdSnapshot) -> Arc<HotCwdBus> {
    let home = if initial.level == ResolutionLevel::Home {
        initial.cwd.clone()
    } else {
        home_dir()
    };
    let bus = HotCwdBus::with_debounce(home, Duration::ZERO);
    replay(&bus, initial);
    bus
}

/// Replay `snap` so that `bus.resolve()` yields the same location, terminal and shell state.
fn replay(bus: &HotCwdBus, snap: &HotCwdSnapshot) {
    let root = |snap: &HotCwdSnapshot| RootRef {
        id: "mirror".into(),
        connection: snap.connection.clone(),
        root: snap.cwd.clone(),
        git_branch: snap.git_branch.clone(),
    };
    match (&snap.block_id, snap.level) {
        (Some(block), ResolutionLevel::FocusedTerm | ResolutionLevel::MruTerm) => {
            bus.publish(TermStateUpdate {
                block_id: block.clone(),
                connection: snap.connection.clone(),
                cwd: Some(snap.cwd.clone()),
                source: snap.source,
                shell_state: Some(snap.shell_state.clone()),
                has_cur_cwd: true,
                agent_badge: None,
            });
            bus.set_git_branch(block, snap.git_branch.clone());
            bus.set_focus(Some(block.clone()));
        }
        (_, ResolutionLevel::TabRoot) => {
            bus.set_focus(None);
            bus.set_context(ActiveContext {
                tab: Some(root(snap)),
                ..Default::default()
            });
        }
        (_, ResolutionLevel::WorkspaceRoot) => {
            bus.set_focus(None);
            bus.set_context(ActiveContext {
                workspace: Some(root(snap)),
                ..Default::default()
            });
        }
        _ => {
            bus.set_focus(None);
            bus.set_context(ActiveContext::default());
        }
    }
}

fn same_ignoring_seq(a: &HotCwdSnapshot, b: &HotCwdSnapshot) -> bool {
    a.block_id == b.block_id
        && a.connection == b.connection
        && a.cwd == b.cwd
        && a.git_branch == b.git_branch
        && a.level == b.level
        && a.shell_state == b.shell_state
}

impl HotLink {
    /// Mirror link whose bus already reflects `initial`.
    pub fn mirror(bus: Arc<HotCwdBus>, initial: HotCwdSnapshot) -> Self {
        HotLink::Mirror {
            bus,
            last: Some(initial),
        }
    }

    /// Feed pending snapshots into `model`. `host` is the host's current snapshot (ignored by
    /// [`HotLink::Shared`]). Returns `true` if the explorer moved. Never touches focus.
    pub fn pump(&mut self, model: &mut FilesModel, host: Option<HotCwdSnapshot>) -> bool {
        match self {
            HotLink::Shared { rx, bus } => {
                let moved = model.drain(rx);
                let now = bus.resolve();
                if same_ignoring_seq(model.hot(), &now) {
                    moved
                } else {
                    model.on_hot_cwd(now) || moved
                }
            }
            HotLink::Mirror { bus, last } => {
                let Some(snap) = host else { return false };
                if last.as_ref().is_some_and(|l| same_ignoring_seq(l, &snap)) {
                    return false;
                }
                replay(bus, &snap);
                *last = Some(snap);
                model.on_hot_cwd(bus.resolve())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_view_api::{ConnectionRef, CwdSource, ShellState};

    pub(crate) fn term_snap(block: &str, cwd: &str, state: ShellState, seq: u64) -> HotCwdSnapshot {
        HotCwdSnapshot {
            block_id: Some(block.into()),
            connection: ConnectionRef::Local,
            cwd: cwd.into(),
            git_branch: Some("main".into()),
            source: CwdSource::Osc7,
            level: ResolutionLevel::FocusedTerm,
            shell_state: state,
            seq,
        }
    }

    #[test]
    fn doorbell_rings_on_bus_changes_and_stops_with_the_bus() {
        use futures::StreamExt as _;
        let bus = HotCwdBus::with_debounce("/home", std::time::Duration::ZERO);
        let mut bell = doorbell(&bus).expect("doorbell thread");
        assert!(bell.try_recv().is_err(), "no ring for the initial resolution");
        bus.publish(TermStateUpdate {
            block_id: "blk-1".into(),
            connection: ConnectionRef::Local,
            cwd: Some("/w".into()),
            source: CwdSource::Osc7,
            shell_state: Some(ShellState::Ready),
            has_cur_cwd: true,
            agent_badge: None,
        });
        bus.set_focus(Some("blk-1".into()));
        assert_eq!(futures::executor::block_on(bell.next()), Some(()));
        drop(bus);
        // Coalesced rings may still be queued; the stream then ends.
        while futures::executor::block_on(bell.next()).is_some() {}
    }

    #[test]
    fn mirror_replays_terminal_and_root_levels() {
        let s = term_snap("term-1", "/p", ShellState::Ready, 7);
        let bus = mirror_bus(&s);
        let r = bus.resolve();
        assert_eq!(r.block_id, s.block_id);
        assert_eq!(r.cwd, "/p");
        assert_eq!(r.shell_state, ShellState::Ready);
        assert_eq!(r.git_branch.as_deref(), Some("main"));
        let mut tab = s.clone();
        tab.block_id = None;
        tab.level = ResolutionLevel::TabRoot;
        tab.cwd = "/t".into();
        replay(&bus, &tab);
        let r = bus.resolve();
        assert_eq!((r.level, r.cwd.as_str()), (ResolutionLevel::TabRoot, "/t"));
        let home = HotCwdSnapshot::home("/h", 1);
        let bus2 = mirror_bus(&home);
        assert_eq!(bus2.resolve().cwd, "/h");
    }
}
