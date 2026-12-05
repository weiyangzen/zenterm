//! Block specs, header model, host requests and commands (data only).
use crate::{BlockId, ConnectionRef};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Well-known `view` kinds registered by leaves.
pub mod view_kind {
    /// the term leaf terminal pane.
    pub const TERM: &str = "term";
    /// the files leaf hot-CWD explorer.
    pub const FILES: &str = "files";
    /// the files leaf single-file preview/quick-edit.
    pub const PREVIEW: &str = "preview";
    /// the files leaf optional P1 widgets.
    pub const SYSINFO: &str = "sysinfo";
    pub const PROCESSES: &str = "processes";
}

/// Everything needed to (re)create a block view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlockSpec {
    pub block_id: BlockId,
    /// One of [`view_kind`].
    pub view: String,
    pub connection: ConnectionRef,
    /// Initial directory (terminals) or path (files/preview). Resolved through the
    /// hot-CWD chain by the host when absent — never silently `~` (DEC-05).
    pub cwd: Option<String>,
    /// Free-form typed metadata (`term:durable`, `file`, `cmd`, …).
    pub meta: BTreeMap<String, serde_json::Value>,
}

impl BlockSpec {
    /// Convenience constructor.
    pub fn new(block_id: BlockId, view: &str) -> Self {
        Self {
            block_id,
            view: view.into(),
            connection: ConnectionRef::Local,
            cwd: None,
            meta: BTreeMap::new(),
        }
    }
    /// Builder: set cwd.
    pub fn with_cwd(mut self, cwd: impl Into<String>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }
    /// Builder: set connection.
    pub fn with_connection(mut self, c: ConnectionRef) -> Self {
        self.connection = c;
        self
    }
}

/// Status dot shown in pane headers and Layer-2 tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BlockStatus {
    #[default]
    Idle,
    Running,
    Error,
    Attention,
}

/// Header model rendered by the window shell around every block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BlockHeader {
    pub title: String,
    /// Short location label, e.g. `local · ~/Github/zenterm`.
    pub location: Option<String>,
    pub status: BlockStatus,
    /// e.g. `claude` agent badge.
    pub badge: Option<String>,
}

/// Where a newly opened block goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    SplitRight,
    SplitDown,
    NewTab,
    ReplaceFocused,
    Ephemeral,
}

/// Commands routed by the host to a specific block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum BlockCommand {
    /// Ask a terminal to `cd` to `path`. Terminals MUST refuse unless their
    /// shell state is `Ready`, and MUST quote `path` for their shell (DEC-05).
    CdTo { path: String },
    /// Paste text through the terminal's paste guard.
    Paste { text: String },
    /// Files/preview: open this path.
    OpenPath { path: String },
    /// Generic focus request.
    Focus,
}

/// Toast severity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

/// Transient notification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Toast {
    pub kind: ToastKind,
    pub message: String,
}

/// Errors surfaced across the host boundary.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum HostError {
    #[error("no such block: {0}")]
    NoSuchBlock(BlockId),
    #[error("no factory registered for view kind `{0}`")]
    UnknownViewKind(String),
    #[error("terminal is busy (shell state not ready); refusing to inject input")]
    TerminalBusy,
    #[error("command not supported by this block")]
    Unsupported,
    #[error("refused by security policy: {0}")]
    Refused(String),
    #[error("{0}")]
    Other(String),
}
