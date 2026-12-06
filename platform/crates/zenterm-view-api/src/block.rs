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
    /// Per-spawn environment overrides resolved from the GLOBAL/TAB/PAGE layers. May carry
    /// secret values, so it is never serialized or persisted.
    #[serde(skip)]
    pub env: Vec<EnvOverride>,
}

/// One per-spawn environment override carried to the backend (never serialized).
#[derive(Clone, PartialEq, Eq)]
pub enum EnvOverride {
    /// Set `NAME` to `value`.
    Set(String, String),
    /// Remove `NAME` from the inherited environment.
    Unset(String),
}

impl std::fmt::Debug for EnvOverride {
    /// Values may be secrets: only names are printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EnvOverride::Set(name, _) => write!(f, "Set({name:?}, \"…\")"),
            EnvOverride::Unset(name) => write!(f, "Unset({name:?})"),
        }
    }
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
            env: Vec::new(),
        }
    }
    /// Builder: set the per-spawn environment overrides.
    pub fn with_env(mut self, env: Vec<EnvOverride>) -> Self {
        self.env = env;
        self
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_is_never_serialized_or_debug_printed() {
        let spec = BlockSpec::new(BlockId::new("blk-1"), view_kind::TERM).with_env(vec![
            EnvOverride::Set("API_KEY".into(), "needle-123".into()),
            EnvOverride::Unset("X".into()),
        ]);
        let json = serde_json::to_string(&spec).unwrap();
        assert!(
            !json.contains("needle-123") && !json.contains("API_KEY"),
            "{json}"
        );
        let back: BlockSpec = serde_json::from_str(&json).unwrap();
        assert!(back.env.is_empty());
        let dbg = format!("{spec:?}");
        assert!(!dbg.contains("needle-123") && dbg.contains("API_KEY"), "{dbg}");
    }
}
