//! What chrome tells the bus about the active window location.
use serde::{Deserialize, Serialize};
use zenterm_view_api::{BlockId, ConnectionRef};

/// A bound root folder: a Layer-1 workspace or a Layer-2 tab / git worktree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootRef {
    /// Workspace or tab id (opaque to the bus).
    pub id: String,
    /// Connection the root lives on.
    pub connection: ConnectionRef,
    /// Absolute root path on `connection`. An empty root is treated as absent.
    pub root: String,
    /// Branch checked out at `root`, if known.
    pub git_branch: Option<String>,
}

/// The active workspace/tab of the hot window, as reported by chrome.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveContext {
    /// Active Layer-1 workspace.
    pub workspace: Option<RootRef>,
    /// Active Layer-2 tab / worktree.
    pub tab: Option<RootRef>,
    /// Terminal blocks living in the active tab; only these are MRU candidates (level 2).
    pub tab_term_blocks: Vec<BlockId>,
}
