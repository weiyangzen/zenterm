//! How the explorer receives hot-CWD snapshots.
//!
//! * [`HotLink::Shared`]: the app handed us the real [`HotCwdBus`]; we drain its
//!   debounced subscription.
//! * [`HotLink::Mirror`]: only the host's [`ShellHostApi::hot_cwd`] is available, so each
//!   polled snapshot is replayed into a private bus. The model then sees a consistent,
//!   monotonic sequence and its 1-click re-sync (`bus.resolve()`) lands on the host's
//!   current resolution.
//!
//! [`ShellHostApi::hot_cwd`]: zenterm_view_api::host::ShellHostApi::hot_cwd
use crossbeam_channel::Receiver;
use std::sync::Arc;
use zenterm_cwd::{ActiveContext, HotCwdBus, RootRef};
use zenterm_files_model::FilesModel;
use zenterm_view_api::{HotCwdSnapshot, ResolutionLevel, TermStateUpdate};

/// Snapshot source for one explorer.
pub enum HotLink {
    /// Subscription to the app's shared bus.
    Shared(Receiver<HotCwdSnapshot>),
    /// Private bus mirroring host snapshots.
    Mirror {
        bus: Arc<HotCwdBus>,
        last: Option<HotCwdSnapshot>,
    },
}

/// `$HOME` for a mirror bus's level-5 fallback.
fn home_dir() -> String {
    std::env::var("HOME").unwrap_or_else(|_| "/".into())
}

/// A private bus that already resolves to `initial`.
pub fn mirror_bus(initial: &HotCwdSnapshot) -> Arc<HotCwdBus> {
    let home = if initial.level == ResolutionLevel::Home {
        initial.cwd.clone()
    } else {
        home_dir()
    };
    let bus = HotCwdBus::with_debounce(home, std::time::Duration::ZERO);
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
            HotLink::Shared(rx) => model.drain(rx),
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
