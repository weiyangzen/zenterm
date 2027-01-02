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

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use zenterm_core::{Tab, TabId, Window, Workspace, WorkspaceId};
use zenterm_store::Store;

/// Legacy v1.0 maximum number of open Layer-1 workspaces (Z-1), preserved for [`WorkspaceModel::load`].
pub const MAX_WORKSPACES: usize = 64;
/// Legacy v1.0 maximum number of Layer-2 tabs per workspace, `Main` included (Z-1).
pub const MAX_TABS_PER_WORKSPACE: usize = 32;
/// Extreme-scale default Layer-1 workspace cap (`CHR-017`, `V170_EXTREME_SCALE_SPEC.md` §2).
pub const DEFAULT_SCALE_MAX_WORKSPACES: usize = 512;
/// Extreme-scale default Layer-2 tab cap per workspace (`CHR-017`).
pub const DEFAULT_SCALE_MAX_TABS_PER_WORKSPACE: usize = 512;
/// Directory (under the workspace root) that holds managed git worktrees (Z-8).
pub const WORKTREES_DIR: &str = ".zenterm-worktrees";
/// Title of the `Main` tab.
pub const MAIN_TAB_TITLE: &str = "main";

/// Configurable workspace / tab capacity bounds (`CHR-017`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelLimits {
    pub max_workspaces: usize,
    pub max_tabs_per_workspace: usize,
}

impl ModelLimits {
    /// Legacy v1.0 limits (`64 × 32`) used by [`WorkspaceModel::load`] for `CHR-001` non-regression.
    pub const fn legacy() -> Self {
        Self {
            max_workspaces: MAX_WORKSPACES,
            max_tabs_per_workspace: MAX_TABS_PER_WORKSPACE,
        }
    }

    /// Extreme-scale production defaults (`512 × 512`), wired by default in `ShellCore` / desktop.
    pub const fn scale_default() -> Self {
        Self {
            max_workspaces: DEFAULT_SCALE_MAX_WORKSPACES,
            max_tabs_per_workspace: DEFAULT_SCALE_MAX_TABS_PER_WORKSPACE,
        }
    }
}

impl Default for ModelLimits {
    fn default() -> Self {
        Self::scale_default()
    }
}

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

/// Result of [`WorkspaceModel::move_tab_to_workspace`]: moving an entire Layer-2 PAGE
/// (with all its blocks/layouts/durable jobs intact) into another Layer-1 TAB.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveTabOutcome {
    pub tab_id: TabId,
    pub from_ws: WorkspaceId,
    pub to_ws: WorkspaceId,
    pub title: String,
    pub moved: bool,
}

/// One open workspace and its lazily loaded tabs (in `tab_order`; `tabs[0]` is `Main`).
#[derive(Debug)]
struct Entry {
    ws: Mutex<Workspace>,
    /// `None` until this workspace's tabs are first accessed (`CHR-017` lazy loading).
    tabs: Mutex<Option<Vec<Tab>>>,
}

impl Entry {
    fn new(ws: Workspace, tabs: Option<Vec<Tab>>) -> Self {
        Self {
            ws: Mutex::new(ws),
            tabs: Mutex::new(tabs),
        }
    }

    fn ws_clone(&self) -> Workspace {
        self.ws.lock().expect("entry ws lock").clone()
    }

    fn ws_id(&self) -> WorkspaceId {
        self.ws.lock().expect("entry ws lock").id.clone()
    }

    fn tabs_loaded(&self) -> bool {
        self.tabs.lock().expect("entry tabs lock").is_some()
    }
}

/// The two-layer workspace / tab model, persisted through a shared [`Store`].
#[derive(Debug)]
pub struct WorkspaceModel {
    store: Arc<Store>,
    window: Window,
    limits: ModelLimits,
    /// Open workspaces in strip order (mirrors `window.workspace_order`).
    entries: Vec<Entry>,
    /// O(1) lookup from [`WorkspaceId`] to its index in `entries`.
    ws_index: HashMap<WorkspaceId, usize>,
    /// O(1) lookup from [`TabId`] to its owning [`WorkspaceId`].
    tab_to_ws: HashMap<TabId, WorkspaceId>,
    events: Vec<TwoLayerChromeEvent>,
}

impl WorkspaceModel {
    /// Configured workspace and per-workspace tab limits.
    pub fn limits(&self) -> ModelLimits {
        self.limits
    }

    /// Number of open workspaces (O(1), zero cloning).
    pub fn workspace_count(&self) -> usize {
        self.entries.len()
    }

    /// Number of workspaces whose Layer-2 tabs have been hydrated from SQLite (`CHR-017`).
    pub fn loaded_workspace_tab_count(&self) -> usize {
        self.entries.iter().filter(|e| e.tabs_loaded()).count()
    }

    /// All open workspaces in strip order.
    pub fn workspaces(&self) -> Vec<Workspace> {
        self.entries.iter().map(Entry::ws_clone).collect()
    }

    /// The active workspace (O(1)).
    pub fn active(&self) -> Option<Workspace> {
        let id = self.window.active_workspace.as_ref()?;
        self.find(id).map(Entry::ws_clone)
    }

    /// Id of the active workspace.
    pub fn active_id(&self) -> Option<&WorkspaceId> {
        self.window.active_workspace.as_ref()
    }

    /// Tabs of `ws` in order (`Main` first); empty for an unknown workspace.
    /// Lazily hydrates `ws`'s tabs from SQLite on first access (`CHR-017`).
    pub fn tabs(&self, ws: &WorkspaceId) -> Vec<Tab> {
        let Some(entry) = self.find(ws) else {
            return Vec::new();
        };
        if let Err(e) = self.ensure_entry_tabs(entry) {
            tracing::warn!(workspace = %ws, error = %e, "failed to lazily load workspace tabs");
            return Vec::new();
        }
        entry
            .tabs
            .lock()
            .expect("entry tabs lock")
            .clone()
            .unwrap_or_default()
    }

    /// Tab count of `ws` without triggering SQLite hydration when `tab_order` is populated.
    pub fn tab_count(&self, ws: &WorkspaceId) -> usize {
        let Some(entry) = self.find(ws) else {
            return 0;
        };
        if let Some(tabs) = entry.tabs.lock().expect("entry tabs lock").as_ref() {
            return tabs.len();
        }
        entry.ws.lock().expect("entry ws lock").tab_order.len()
    }

    /// The active tab of `ws` (lazily hydrates `ws` on first access).
    pub fn active_tab(&self, ws: &WorkspaceId) -> Option<Tab> {
        let entry = self.find(ws)?;
        if let Err(e) = self.ensure_entry_tabs(entry) {
            tracing::warn!(workspace = %ws, error = %e, "failed to lazily load workspace active tab");
            return None;
        }
        let id = entry.ws.lock().expect("entry ws lock").active_tab.clone()?;
        entry
            .tabs
            .lock()
            .expect("entry tabs lock")
            .as_ref()?
            .iter()
            .find(|t| t.id == id)
            .cloned()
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
        self.ws_index.get(ws).and_then(|&i| self.entries.get(i))
    }

    fn index_of(&self, ws: &WorkspaceId) -> Result<usize, ModelError> {
        self.ws_index
            .get(ws)
            .copied()
            .ok_or_else(|| ModelError::UnknownWorkspace(ws.clone()))
    }

    pub(crate) fn rebuild_ws_index(&mut self) {
        self.ws_index.clear();
        self.ws_index.reserve(self.entries.len());
        for (i, e) in self.entries.iter().enumerate() {
            self.ws_index.insert(e.ws_id(), i);
        }
    }

    /// Workspace owning `tab` in O(1) via the reverse index (falls back to store lookup for
    /// unindexed tabs, `CHR-017`).
    pub fn workspace_of_tab(&self, tab: &TabId) -> Option<WorkspaceId> {
        if let Some(ws) = self.tab_to_ws.get(tab) {
            return Some(ws.clone());
        }
        self.store.get_tab(tab).ok().flatten().map(|t| t.workspace_id)
    }

    /// Ensure entry `idx` has its tabs hydrated and indexed in `tab_to_ws`.
    pub(crate) fn ensure_loaded_idx(&mut self, idx: usize) -> Result<(), ModelError> {
        let entry = &self.entries[idx];
        let was_loaded = entry.tabs_loaded();
        self.ensure_entry_tabs(entry)?;
        if !was_loaded {
            let ws_id = entry.ws_id();
            let ids: Vec<TabId> = entry
                .tabs
                .lock()
                .expect("entry tabs lock")
                .as_ref()
                .map(|v| v.iter().map(|t| t.id.clone()).collect())
                .unwrap_or_default();
            for tid in ids {
                self.tab_to_ws.insert(tid, ws_id.clone());
            }
        }
        Ok(())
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
