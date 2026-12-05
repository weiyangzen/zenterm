//! Two-layer chrome events (DEC-04), consumed by the app and by tests.
use crate::{BlockId, TabId, WorkspaceId};
use serde::{Deserialize, Serialize};

/// Layer-2 tab flavour.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TabKind {
    /// Rooted at the Layer-1 folder; exactly one per workspace, never closable alone.
    Main,
    /// Free terminal tab (`Cmd+T`).
    TermTab,
    /// `git worktree` tab (`Cmd+Shift+T`) at `.zenterm-worktrees/<name>`.
    GitWorktree {
        name: String,
        branch: String,
        root: String,
    },
}

/// Events emitted by the two-layer chrome.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum TwoLayerChromeEvent {
    WorkspaceOpened {
        workspace: WorkspaceId,
        root: String,
    },
    WorkspaceSelectedExisting {
        workspace: WorkspaceId,
    },
    WorkspaceActivated {
        workspace: WorkspaceId,
    },
    WorkspaceClosed {
        workspace: WorkspaceId,
    },
    WorkspaceRenamed {
        workspace: WorkspaceId,
        alias: String,
    },
    WorkspacesReordered {
        order: Vec<WorkspaceId>,
    },
    TabOpened {
        workspace: WorkspaceId,
        tab: TabId,
        kind: TabKind,
    },
    TabActivated {
        workspace: WorkspaceId,
        tab: TabId,
    },
    TabClosed {
        workspace: WorkspaceId,
        tab: TabId,
    },
    TabRenamed {
        tab: TabId,
        title: String,
    },
    TabsReordered {
        workspace: WorkspaceId,
        order: Vec<TabId>,
    },
    BlockFocused {
        tab: TabId,
        block: BlockId,
    },
    /// Last workspace closed after confirmation: the app should quit.
    QuitRequested,
}
