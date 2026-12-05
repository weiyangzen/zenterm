//! Typed model errors. Public APIs return `anyhow::Result`; callers that need to
//! branch on a cause can `downcast_ref::<ModelError>()`.
use crate::git::GitError;
use crate::names::{LabelError, WorktreeNameError};
use std::path::PathBuf;
use zenterm_core::{TabId, WorkspaceId};

/// Why a model operation was refused or failed.
#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    /// No workspace with this id is open.
    #[error("unknown workspace {0}")]
    UnknownWorkspace(WorkspaceId),
    /// No tab with this id exists in any open workspace.
    #[error("unknown tab {0}")]
    UnknownTab(TabId),
    /// The selected folder cannot be used as a workspace root.
    #[error("invalid folder {path:?}: {reason}")]
    InvalidPath {
        /// The path as given.
        path: PathBuf,
        /// Why it was refused.
        reason: &'static str,
    },
    /// The workspace folder vanished or now resolves elsewhere (L1-07).
    #[error("workspace folder {0} is missing or moved")]
    FolderMissing(String),
    /// A workspace alias or tab title was refused.
    #[error("invalid label: {0}")]
    Label(#[from] LabelError),
    /// A worktree name was refused.
    #[error("invalid worktree name: {0}")]
    WorktreeName(#[from] WorktreeNameError),
    /// The workspace already has the maximum number of tabs.
    #[error("a workspace holds at most {0} tabs")]
    TabLimit(usize),
    /// A worktree tab with this name exists, or its directory is already taken.
    #[error("worktree {0} already exists")]
    WorktreeExists(String),
    /// The managed worktree directory is unsafe (symlink, not a directory, escapes the root).
    #[error("unsafe worktree location {path:?}: {reason}")]
    UnsafeWorktreePath {
        /// Offending path.
        path: PathBuf,
        /// Why it was refused.
        reason: &'static str,
    },
    /// The operation needs a local filesystem (e.g. git worktrees on a remote workspace).
    #[error("{0} is only supported for local workspaces")]
    RemoteUnsupported(&'static str),
    /// A reorder request was not a permutation of the current items (or moved `Main`).
    #[error("invalid order: {0}")]
    InvalidOrder(&'static str),
    /// A git invocation failed.
    #[error(transparent)]
    Git(#[from] GitError),
    /// The store refused or failed a write.
    #[error(transparent)]
    Store(#[from] zenterm_store::StoreError),
}
