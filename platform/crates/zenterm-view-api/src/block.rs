//! Block specs, header model, host requests and commands (data only).
use crate::{BlockId, ConnectionRef};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Metadata key for the self-maintained positive `#N` grid number on a block (`PLT-020`).
pub const META_GRID_NUM: &str = "grid:num";
/// Metadata key for the per-pane pinned state (`AGY GUI`-style) on a block (`PLT-020`).
pub const META_GRID_PINNED: &str = "grid:pinned";
/// Metadata key storing an archived block's original Layer-1 TAB (`WorkspaceId`) for direct restore.
pub const META_ARCHIVE_ORIGIN_WORKSPACE_ID: &str = "archive:origin_workspace_id";
/// Metadata key storing an archived block's original Layer-1 TAB display alias.
pub const META_ARCHIVE_ORIGIN_WORKSPACE_ALIAS: &str = "archive:origin_workspace_alias";
/// Metadata key storing an archived block's original Layer-2 PAGE title.
pub const META_ARCHIVE_ORIGIN_TAB_TITLE: &str = "archive:origin_tab_title";
/// Metadata key storing an archived block's original working directory.
pub const META_ARCHIVE_ORIGIN_CWD: &str = "archive:origin_cwd";
/// Metadata key storing whether the archived PAGE was pinned before archiving.
pub const META_ARCHIVE_ORIGIN_PINNED: &str = "archive:origin_pinned";
/// Metadata key grouping an archived main session block with any sibling `/btw` blocks.
pub const META_ARCHIVE_GROUP_ID: &str = "archive:group_id";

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
    /// the chrome leaf Termius-replacement vaults/hosts/tunnels/snippets views (`V15` §2.1).
    pub const HOSTS: &str = "hosts";
    pub const TUNNELS: &str = "tunnels";
    pub const SNIPPETS: &str = "snippets";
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
    /// Globally unique positive `#N` grid number on this block, if assigned (`PLT-020`).
    pub fn grid_num(&self) -> Option<u32> {
        self.meta
            .get(META_GRID_NUM)
            .and_then(serde_json::Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&n| n > 0)
    }
    /// Assign (or clear when `0`) the `#N` grid number on this block (`PLT-020`).
    pub fn set_grid_num(&mut self, num: u32) {
        if num > 0 {
            self.meta
                .insert(META_GRID_NUM.into(), serde_json::Value::from(num));
        } else {
            self.meta.remove(META_GRID_NUM);
        }
    }
    /// Whether this pane is pinned (`AGY GUI`-style) within its PAGE (`PLT-020`).
    pub fn is_pinned(&self) -> bool {
        self.meta
            .get(META_GRID_PINNED)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    }
    /// Set or clear the pinned state of this pane (`PLT-020`).
    pub fn set_pinned(&mut self, pinned: bool) {
        if pinned {
            self.meta
                .insert(META_GRID_PINNED.into(), serde_json::Value::Bool(true));
        } else {
            self.meta.remove(META_GRID_PINNED);
        }
    }
    /// Whether this block represents an unnamed/background agent session (e.g. temporary
    /// grill or subagent with no human interaction) that should be excluded from interactive
    /// pane restoration and auto-load (`v1.8.4-fix`). Only `main` and `btw` human-interactive
    /// agent sessions are displayed.
    pub fn is_hidden_background_agent(&self) -> bool {
        if self
            .meta
            .get("agy:human_interactive")
            .and_then(serde_json::Value::as_bool)
            == Some(false)
        {
            return true;
        }
        if let Some(role) = self.meta.get("agy:role").and_then(serde_json::Value::as_str) {
            if matches!(role, "subagent" | "background" | "grill" | "worker") {
                return true;
            }
            if matches!(role, "main" | "btw") {
                return false;
            }
        }
        if self.meta.contains_key("agy:conversation_id") {
            let title = self
                .meta
                .get("title")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if title.is_empty() || title == "-" || title.eq_ignore_ascii_case("(untitled)") {
                return true;
            }
        }
        false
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
    /// Wrap the tab's entire root tree horizontally (full-height right column).
    SplitRootRight,
    /// Wrap the tab's entire root tree vertically (full-width bottom row).
    SplitRootDown,
    NewTab,
    ReplaceFocused,
    Ephemeral,
}

/// Drop zone for layout move/re-dock requests (`V14_ZT_AGENTIC_LAYOUT_SPEC.md` §2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutZone {
    Left,
    Right,
    Top,
    Bottom,
    Center,
}

/// Target of a layout resize request: a split node id or a block id (its parent split).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResizeTarget {
    Node(u64),
    Block(BlockId),
}

/// Structured layout operations routed through [`crate::host::HostRequest::LayoutOp`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum LayoutControl {
    Move {
        block: BlockId,
        target: BlockId,
        zone: LayoutZone,
    },
    Swap {
        a: BlockId,
        b: BlockId,
    },
    Resize {
        target: ResizeTarget,
        ratio: f32,
    },
    Balance {
        node: Option<u64>,
    },
    Optimize {
        min_cols: u16,
        min_rows: u16,
        target_aspect: f32,
        rows: Option<u8>,
        cols: Option<u8>,
    },
}

/// Structured pane lifecycle operations routed through [`crate::host::HostRequest::PaneOp`] (`PLT-020`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PaneOp {
    TogglePin { block_id: BlockId },
    SetPinned { block_id: BlockId, pinned: bool },
    Minimize { block_id: BlockId },
    Restore { block_id: BlockId },
    Archive { block_id: BlockId },
    /// Open (or reuse if already present) an Antigravity `/btw` side-conversation pane
    /// inside its parent conversation's PAGE and apply the 60/40 main + portrait `/btw`s layout.
    OpenBtw {
        parent_conv_id: String,
        btw_conv_id: String,
        title: String,
        argv: Vec<String>,
        cwd: Option<String>,
        source_block: Option<BlockId>,
    },
}

/// Structured tab operations routed through [`crate::host::HostRequest::TabOp`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum TabControl {
    New {
        title: Option<String>,
        cwd: Option<String>,
    },
    Focus {
        tab_id: crate::TabId,
    },
    Close {
        tab_id: crate::TabId,
    },
    /// Pin or unpin a non-Main Layer-2 PAGE (`PLT-020`).
    Pin {
        tab_id: crate::TabId,
        pinned: bool,
    },
    /// Non-destructively unpin (if needed) and push a non-Main Layer-2 PAGE to the end (`PLT-020`).
    SendToBack {
        tab_id: crate::TabId,
    },
}

/// Structured Layer-1 workspace operations routed through [`crate::host::HostRequest::WorkspaceOp`] (`PLT-020`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum WorkspaceControl {
    Pin {
        workspace_id: crate::WorkspaceId,
        pinned: bool,
    },
    SendToBack {
        workspace_id: crate::WorkspaceId,
    },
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
    /// Inject prompt text (simulating human paste) and optional Enter into an existing
    /// terminal PTY when explicitly authorized by `term.allow_pty_inject` (`V141` §2.2).
    InjectInput { text: String, enter: bool },
    /// Explicit user-triggered snippet / credential fill (`V15` §2.3, `DEC-13`).
    /// Never triggered automatically by terminal output; passes through T-05 hygiene.
    FillSnippet { text: String, execute: bool },
    /// Notify a terminal pane whether it participates in an active Broadcast Input group (`V15` §3.2).
    SetBroadcast { active: bool, peer_count: usize },
    /// Deliver already-encoded broadcast keystrokes from a sibling pane in the same group (`V15` §3.2).
    ReceiveBroadcastBytes { bytes: Vec<u8> },
    /// Files/preview: open this path.
    OpenPath { path: String },
    /// Generic focus request.
    Focus,
}

/// One prompt inside a `keyboard-interactive` (2FA / OTP / PAM) authentication challenge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardPrompt {
    pub prompt: String,
    pub echo: bool,
}

/// UI-agnostic authentication / host-key challenge emitted by `zenterm-conn` (`V15` §2.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InteractiveChallenge {
    /// First-seen SSH host key requiring explicit TOFU confirmation.
    HostKeyTofu {
        host: String,
        port: u16,
        algo: String,
        fingerprint_sha256: String,
    },
    /// Changed SSH host key — MUST fail closed with zero 1-click "accept anyway" bypass.
    HostKeyMismatch {
        host: String,
        port: u16,
        expected: String,
        presented: String,
    },
    /// Masked password prompt.
    Password { prompt: String, host: String },
    /// Private-key passphrase prompt.
    Passphrase { key_path: String },
    /// RFC 4256 `keyboard-interactive` challenge (2FA / TOTP / Duo / PAM).
    KeyboardInteractive {
        name: String,
        instructions: String,
        prompts: Vec<KeyboardPrompt>,
    },
}

/// User answer to an [`InteractiveChallenge`]. Secret payloads are redacted in `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub enum InteractiveResponse {
    AcceptTofu,
    Reject,
    Secret(String),
    KeyboardResponses(Vec<String>),
}

impl std::fmt::Debug for InteractiveResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InteractiveResponse::AcceptTofu => f.write_str("AcceptTofu"),
            InteractiveResponse::Reject => f.write_str("Reject"),
            InteractiveResponse::Secret(_) => f.write_str("Secret(\"••••\")"),
            InteractiveResponse::KeyboardResponses(v) => {
                write!(f, "KeyboardResponses(<{} hidden>)", v.len())
            }
        }
    }
}

/// Target endpoint for one side of the Dual-Pane SFTP view (`V15` §2.5, `DEC-10`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DualSftpTarget {
    Local {
        path: Option<String>,
    },
    Remote {
        connection: ConnectionRef,
        host_id: Option<String>,
        path: Option<String>,
    },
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
