//! Render snapshot: everything the bar draws, decoupled from the live model.
//!
//! The host builds a [`TabBarSnapshot`] from the [`WorkspaceModel`] plus live terminal
//! state ([`LiveState`]: hot CWD, running/error, dirty worktrees) and hands it to the
//! view. The view never mutates the model; it emits [`crate::TabBarEvent`]s instead.

use crate::labels;
use std::collections::HashMap;
use zenterm_core::{AccentToken, ConnectionRef, TabId, TabKind, WorkspaceId};
use zenterm_workspace_model::WorkspaceModel;

/// Running state of a Layer-2 tab (canon §12 "L2 status dot").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TabStatus {
    /// Idle: no dot (space reserved).
    #[default]
    Idle,
    /// A foreground command is running: accent dot (pulses unless Reduce Motion).
    Running,
    /// Last command failed: coral dot.
    Error,
}

/// One Layer-1 workspace card.
#[derive(Clone, Debug, PartialEq)]
pub struct L1Card {
    /// Stable id.
    pub id: WorkspaceId,
    /// Display label (alias → basename → path).
    pub label: String,
    /// Accent token for the dot / active underline / connector tint.
    pub accent: AccentToken,
    /// Pending attention count (`!N` badge).
    pub attention: u32,
    /// Where the workspace root lives (SSH cards get a host tag).
    pub connection: ConnectionRef,
    /// The folder vanished (canon E-04): drawn muted, selection refused by the host.
    pub missing: bool,
    /// Non-empty TAB env layer: the `ENV` indicator with this names-only tooltip.
    pub env: Option<String>,
    /// Whether this Layer-1 TAB is pinned to the front tier (`CHR-025`).
    pub pinned: bool,
}

/// Layer-2 tab flavour as drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum L2Kind {
    /// Index 0, rooted at the workspace folder; never closable.
    Main,
    /// Free terminal tab.
    Term,
    /// `git worktree` tab with its real branch (canon Z-9) and dirty flag.
    Worktree {
        /// Checked-out branch (or a sha when detached).
        branch: String,
        /// Uncommitted / untracked files present.
        dirty: bool,
    },
}

/// One Layer-2 tab.
#[derive(Clone, Debug, PartialEq)]
pub struct L2Item {
    /// Stable id.
    pub id: TabId,
    /// Kind (drives icon, pill and closability).
    pub kind: L2Kind,
    /// Display title.
    pub title: String,
    /// Running / error dot.
    pub status: TabStatus,
    /// Live CWD of the tab's hot terminal, if known.
    pub cwd: Option<String>,
    /// Non-empty PAGE env layer: the `ENV` indicator with this names-only tooltip.
    pub env: Option<String>,
    /// Whether this non-Main Layer-2 PAGE is pinned immediately after `Main` (`CHR-025`).
    pub pinned: bool,
}

impl L2Item {
    /// `Main` tabs cannot be closed (canon L2-03).
    pub fn closable(&self) -> bool {
        !matches!(self.kind, L2Kind::Main)
    }
}

/// Live, non-persisted state the host feeds in (from the hot-CWD bus and PTYs).
#[derive(Clone, Debug, Default)]
pub struct LiveState {
    /// Per-tab hot CWD.
    pub cwd: HashMap<TabId, String>,
    /// Per-tab running / error state.
    pub status: HashMap<TabId, TabStatus>,
    /// Worktree tabs with a dirty checkout.
    pub dirty: HashMap<TabId, bool>,
    /// Workspaces whose folder is gone.
    pub missing: HashMap<WorkspaceId, bool>,
    /// `$HOME`, for `~` contraction in the CWD chip.
    pub home: Option<String>,
    /// ENV indicator tooltips (names only) of workspaces with a non-empty TAB layer.
    pub env_ws: HashMap<WorkspaceId, String>,
    /// ENV indicator tooltips (names only) of tabs with a non-empty PAGE layer.
    pub env_tab: HashMap<TabId, String>,
}

/// Everything both strips render.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabBarSnapshot {
    /// Layer-1 cards in strip order.
    pub workspaces: Vec<L1Card>,
    /// Index of the active card.
    pub active_workspace: Option<usize>,
    /// Layer-2 tabs of the active workspace (`Main` first).
    pub tabs: Vec<L2Item>,
    /// Index of the active tab.
    pub active_tab: Option<usize>,
    /// `$HOME`, for `~` contraction.
    pub home: Option<String>,
}

impl TabBarSnapshot {
    /// Build from the model plus live state.
    pub fn from_model(model: &WorkspaceModel, live: &LiveState) -> Self {
        let active_id = model.active_id().cloned();
        let workspaces: Vec<L1Card> = model
            .workspaces()
            .into_iter()
            .map(|w| L1Card {
                label: labels::label(w.display_alias.as_deref(), &w.root_path),
                accent: w.accent,
                attention: w.attention,
                missing: live.missing.get(&w.id).copied().unwrap_or(false),
                env: live.env_ws.get(&w.id).cloned(),
                pinned: w.is_pinned(),
                connection: w.connection,
                id: w.id,
            })
            .collect();
        let active_workspace = active_id
            .as_ref()
            .and_then(|id| workspaces.iter().position(|c| &c.id == id));
        let (tabs, active_tab) = match &active_id {
            Some(ws) => {
                let active_tab_id = model.active_tab(ws).map(|t| t.id);
                let tabs: Vec<L2Item> = model
                    .tabs(ws)
                    .into_iter()
                    .map(|t| L2Item {
                        kind: match &t.kind {
                            TabKind::Main => L2Kind::Main,
                            TabKind::TermTab => L2Kind::Term,
                            TabKind::GitWorktree { branch, .. } => L2Kind::Worktree {
                                branch: branch.clone(),
                                dirty: live.dirty.get(&t.id).copied().unwrap_or(false),
                            },
                        },
                        title: t.title.clone(),
                        status: live.status.get(&t.id).copied().unwrap_or_default(),
                        cwd: live.cwd.get(&t.id).cloned(),
                        env: live.env_tab.get(&t.id).cloned(),
                        pinned: t.is_pinned(),
                        id: t.id,
                    })
                    .collect();
                let active = active_tab_id.and_then(|id| tabs.iter().position(|t| t.id == id));
                (tabs, active)
            }
            None => (Vec::new(), None),
        };
        Self {
            workspaces,
            active_workspace,
            tabs,
            active_tab,
            home: live.home.clone(),
        }
    }

    /// The active card.
    pub fn active_card(&self) -> Option<&L1Card> {
        self.active_workspace.and_then(|i| self.workspaces.get(i))
    }

    /// The active tab.
    pub fn active_item(&self) -> Option<&L2Item> {
        self.active_tab.and_then(|i| self.tabs.get(i))
    }

    /// Labels of every card except `except` (for alias uniqueness).
    pub fn other_labels(&self, except: &WorkspaceId) -> Vec<&str> {
        self.workspaces
            .iter()
            .filter(|c| &c.id != except)
            .map(|c| c.label.as_str())
            .collect()
    }

    /// Titles of every tab except `except` (for title uniqueness).
    pub fn other_titles(&self, except: &TabId) -> Vec<&str> {
        self.tabs
            .iter()
            .filter(|t| &t.id != except)
            .map(|t| t.title.as_str())
            .collect()
    }

    /// Clamp the active indices into range (defensive for hand-built snapshots).
    pub fn normalized(mut self) -> Self {
        self.active_workspace = self.active_workspace.filter(|&i| i < self.workspaces.len());
        self.active_tab = self.active_tab.filter(|&i| i < self.tabs.len());
        self
    }

    /// Inclusive drag/reorder slot range `(lo, hi)` for Layer-1 card `index` (`CHR-025`):
    /// pinned TABs drag freely within `[0, p - 1]`; normal TABs drag within `[p, n - 1]`.
    pub fn l1_drag_range(&self, index: usize) -> (usize, usize) {
        let n = self.workspaces.len();
        if n == 0 {
            return (0, 0);
        }
        let p = self.workspaces.iter().take_while(|c| c.pinned).count();
        if index < p {
            (0, p.saturating_sub(1))
        } else {
            (p.min(n - 1), n - 1)
        }
    }

    /// Inclusive drag/reorder slot range `(lo, hi)` for Layer-2 tab `index` (`CHR-025`):
    /// `Main` stays at `(0, 0)`; pinned PAGEs drag within `[1, p]`; normal PAGEs drag within `[1 + p, n - 1]`.
    pub fn l2_drag_range(&self, index: usize) -> (usize, usize) {
        let n = self.tabs.len();
        if n <= 1 || index == 0 {
            return (0, 0);
        }
        let p = self.tabs.iter().skip(1).take_while(|t| t.pinned).count();
        if index <= p {
            (1, p.max(1).min(n - 1))
        } else {
            ((1 + p).min(n - 1), n - 1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use zenterm_store::Store;
    use zenterm_workspace_model::OpenOutcome;

    #[test]
    fn snapshot_mirrors_model_and_live_state() {
        let store = Arc::new(Store::open_in_memory().expect("store"));
        let mut model = WorkspaceModel::load(store).expect("model");
        let a = tempfile::tempdir().expect("tmp");
        let b = tempfile::tempdir().expect("tmp");
        let OpenOutcome::Opened(wa) = model.open_folder(a.path(), ConnectionRef::Local).expect("open") else {
            panic!("expected Opened")
        };
        let OpenOutcome::Opened(wb) = model.open_folder(b.path(), ConnectionRef::Local).expect("open") else {
            panic!("expected Opened")
        };
        model.bump_attention(&wa);
        model.bump_attention(&wa);
        let term = model.new_term_tab(&wb).expect("term tab");

        let mut live = LiveState::default();
        live.status.insert(term.clone(), TabStatus::Running);
        live.cwd.insert(term.clone(), "/tmp/x".into());
        live.env_tab.insert(term.clone(), "A, B".into());
        let snap = TabBarSnapshot::from_model(&model, &live);

        assert_eq!(snap.workspaces.len(), 2);
        assert_eq!(snap.active_card().map(|c| &c.id), Some(&wb));
        let ca = snap.workspaces.iter().find(|c| c.id == wa).expect("card a");
        assert_eq!(ca.attention, 2);
        let base = a.path().file_name().and_then(|s| s.to_str()).expect("basename");
        assert!(
            ca.label.ends_with(base) || base.ends_with(&ca.label),
            "{} vs {base}",
            ca.label
        );
        assert_eq!(snap.tabs.len(), 2);
        assert_eq!(snap.tabs[0].kind, L2Kind::Main);
        assert!(!snap.tabs[0].closable());
        assert_eq!(snap.tabs[1].kind, L2Kind::Term);
        assert_eq!(snap.tabs[1].status, TabStatus::Running);
        assert_eq!(snap.tabs[1].cwd.as_deref(), Some("/tmp/x"));
        assert_eq!(snap.tabs[1].env.as_deref(), Some("A, B"));
        assert_eq!(snap.tabs[0].env, None);
        assert!(snap.workspaces.iter().all(|c| c.env.is_none()));
        assert_eq!(snap.active_item().map(|t| &t.id), Some(&term));
        assert_eq!(snap.other_labels(&wa).len(), 1);
        assert_eq!(snap.other_titles(&term), vec![snap.tabs[0].title.as_str()]);
    }

    #[test]
    fn normalized_drops_out_of_range_indices() {
        let s = TabBarSnapshot {
            active_workspace: Some(3),
            active_tab: Some(0),
            ..Default::default()
        }
        .normalized();
        assert_eq!(s.active_workspace, None);
        assert_eq!(s.active_tab, None);
    }
}
