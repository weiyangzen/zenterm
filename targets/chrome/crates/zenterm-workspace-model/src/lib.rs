//! `zenterm-workspace-model` — the headless two-layer workspace / tab engine behind the chrome.
//!
//! A clean-room re-implementation of zenpi's two-layer model
//! (`blueprints/learn/canon/zenpi_two_layer_tabs.md`) with the zenterm hardening deltas Z-1..Z-10:
//!
//! * **Layer 1 — workspaces.** One card per canonical folder (`(connection, root)` identity,
//!   deterministic id). Re-opening a folder selects the existing card
//!   ([`OpenOutcome::Selected`]); at most [`MAX_WORKSPACES`] cards ([`OpenOutcome::LimitReached`]);
//!   new cards are inserted right after the active one and get an accent via
//!   [`AccentToken::nth`](zenterm_core::AccentToken::nth). Closing a card drops only its own
//!   tabs/layouts/blocks; closing the last card asks for confirmation and then requests quit
//!   ([`CloseOutcome::QuitRequested`]) — the model never becomes empty.
//! * **Layer 2 — tabs.** Index 0 is always the workspace's single `Main` tab (never closable,
//!   never moved). `TermTab`s are free terminals; `GitWorktree` tabs are real `git worktree`
//!   checkouts at `<root>/.zenterm-worktrees/<name>`, created and removed with argv-only git
//!   ([`validate_worktree_name`] + `git check-ref-format --branch`), and a dirty worktree is
//!   never removed without `force` ([`TabCloseOutcome::RefusedDirty`]).
//! * **Persistence.** Every mutation is written through [`zenterm_store::Store`] before the
//!   in-memory state changes (window `workspace_order`/`active_workspace`, workspace
//!   `tab_order`/`active_tab`), so [`WorkspaceModel::load`] restores exactly.
//! * **Events.** Every mutation queues a [`TwoLayerChromeEvent`]; drain them with
//!   [`WorkspaceModel::drain_events`].
#![forbid(unsafe_code)]

mod error;
mod git;
mod layer1;
mod layer2;
mod load;
mod names;
mod path;

pub use error::ModelError;
pub use git::{GIT_OUTPUT_CAP, GIT_TIMEOUT, GitError};
pub use names::{
    ALIAS_MAX_CHARS, LabelError, TAB_TITLE_MAX_CHARS, WORKTREE_NAME_MAX, WorktreeNameError,
    validate_worktree_name,
};
pub use path::{MAX_PATH_BYTES, normalize_root, workspace_id};
pub use zenterm_view_api::TwoLayerChromeEvent;

use std::sync::Arc;
use zenterm_core::{Tab, Window, Workspace, WorkspaceId};
use zenterm_store::Store;

/// Maximum number of open Layer-1 workspaces (Z-1).
pub const MAX_WORKSPACES: usize = 64;
/// Maximum number of Layer-2 tabs per workspace, `Main` included (Z-1).
pub const MAX_TABS_PER_WORKSPACE: usize = 32;
/// Directory (under the workspace root) that holds managed git worktrees (Z-8).
pub const WORKTREES_DIR: &str = ".zenterm-worktrees";
/// Title of the `Main` tab.
pub const MAIN_TAB_TITLE: &str = "main";

/// Result of [`WorkspaceModel::open_folder`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenOutcome {
    /// A new workspace was created (and activated).
    Opened(WorkspaceId),
    /// The canonical folder was already open; that workspace was activated.
    Selected(WorkspaceId),
    /// [`MAX_WORKSPACES`] are already open; nothing changed.
    LimitReached,
}

/// Result of [`WorkspaceModel::close_workspace`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloseOutcome {
    /// The workspace and only its children were closed; `next_active` is now active.
    Closed {
        /// The workspace active after the close.
        next_active: Option<WorkspaceId>,
    },
    /// It is the last workspace: ask the user, then call again with `confirm_quit = true`.
    /// Nothing changed.
    NeedsQuitConfirmation,
    /// The user confirmed closing the last workspace: the app should quit. The workspace
    /// stays in the store so the next launch restores it (the model is never empty).
    QuitRequested,
}

/// Result of [`WorkspaceModel::close_tab`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabCloseOutcome {
    /// The tab was closed (and a clean worktree removed from disk).
    Closed,
    /// The worktree has uncommitted, untracked or ignored files; nothing changed.
    RefusedDirty {
        /// Number of `git status --porcelain` entries.
        changed_files: usize,
    },
    /// The `Main` tab can never be closed on its own.
    RefusedMain,
}

/// One open workspace and its tabs (in `tab_order`; `tabs[0]` is `Main`).
#[derive(Clone, Debug)]
struct Entry {
    ws: Workspace,
    tabs: Vec<Tab>,
}

/// The two-layer workspace / tab model, persisted through a shared [`Store`].
#[derive(Debug)]
pub struct WorkspaceModel {
    store: Arc<Store>,
    window: Window,
    /// Open workspaces in strip order (mirrors `window.workspace_order`).
    entries: Vec<Entry>,
    events: Vec<TwoLayerChromeEvent>,
}

impl WorkspaceModel {
    /// All open workspaces in strip order.
    pub fn workspaces(&self) -> Vec<Workspace> {
        self.entries.iter().map(|e| e.ws.clone()).collect()
    }

    /// The active workspace.
    pub fn active(&self) -> Option<Workspace> {
        let id = self.window.active_workspace.as_ref()?;
        self.entries.iter().find(|e| &e.ws.id == id).map(|e| e.ws.clone())
    }

    /// Id of the active workspace.
    pub fn active_id(&self) -> Option<&WorkspaceId> {
        self.window.active_workspace.as_ref()
    }

    /// Tabs of `ws` in order (`Main` first); empty for an unknown workspace.
    pub fn tabs(&self, ws: &WorkspaceId) -> Vec<Tab> {
        self.find(ws).map(|e| e.tabs.clone()).unwrap_or_default()
    }

    /// The active tab of `ws`.
    pub fn active_tab(&self, ws: &WorkspaceId) -> Option<Tab> {
        let e = self.find(ws)?;
        let id = e.ws.active_tab.as_ref()?;
        e.tabs.iter().find(|t| &t.id == id).cloned()
    }

    /// Take all events queued since the last drain, oldest first.
    pub fn drain_events(&mut self) -> Vec<TwoLayerChromeEvent> {
        std::mem::take(&mut self.events)
    }

    /// The backing store.
    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    fn find(&self, ws: &WorkspaceId) -> Option<&Entry> {
        self.entries.iter().find(|e| &e.ws.id == ws)
    }

    fn index_of(&self, ws: &WorkspaceId) -> Result<usize, ModelError> {
        self.entries
            .iter()
            .position(|e| &e.ws.id == ws)
            .ok_or_else(|| ModelError::UnknownWorkspace(ws.clone()))
    }

    /// Persist a candidate workspace with optimistic concurrency; updates its version.
    fn persist_ws(&self, ws: &mut Workspace) -> Result<(), ModelError> {
        ws.version = self.store.put_workspace_if_version(ws, ws.version)?;
        Ok(())
    }

    /// Persist a candidate window; keeps its in-memory version in step with the store.
    fn persist_window(&self, w: &mut Window) -> Result<(), ModelError> {
        self.store.put_window(w)?;
        w.version += 1;
        Ok(())
    }
}
