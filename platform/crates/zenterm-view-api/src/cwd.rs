//! Hot-CWD contract (DEC-05): what terminals publish and what `files` consumes.
use crate::{BlockId, ConnectionRef};
use serde::{Deserialize, Serialize};

/// Which signal produced a terminal's CWD.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CwdSource {
    /// OSC 7 `file://host/path` from shell integration (preferred, < 5 ms).
    Osc7,
    /// OSC 16162 shell-state payload carrying a cwd.
    Osc16162,
    /// Explicit `zt` push.
    ZtPush,
    /// OS process-CWD fallback (`proc_pidinfo` / `/proc/<pid>/cwd`); disabled once OSC 7 is confirmed.
    ProcFallback,
    /// Bound root of the active Layer-2 tab / git worktree.
    TabRoot,
    /// Bound folder of the active Layer-1 workspace.
    WorkspaceRoot,
    /// Last-resort `$HOME` (only when nothing else exists).
    HomeFallback,
}

/// The 5-level resolution chain; lower is better. Level 5 is only legal when 1–4 are absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolutionLevel {
    FocusedTerm = 1,
    MruTerm = 2,
    TabRoot = 3,
    WorkspaceRoot = 4,
    Home = 5,
}

/// Shell state as reported by OSC 16162 / OSC 133.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ShellState {
    /// No shell integration signal yet.
    #[default]
    Unknown,
    /// At an idle prompt: safe to inject `cd` (DEC-05).
    Ready,
    /// A command is running (do NOT inject keystrokes).
    Running { command: Option<String> },
    /// Last command finished with this exit code; prompt not yet redrawn.
    Exited { code: i32 },
}

impl ShellState {
    /// Only `Ready` permits files → terminal `cd` injection.
    pub fn accepts_injected_cd(&self) -> bool {
        matches!(self, ShellState::Ready)
    }
}

/// What a terminal block publishes into the hot-CWD bus.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermStateUpdate {
    pub block_id: BlockId,
    pub connection: ConnectionRef,
    /// Absolute path on `connection`; `None` keeps the previous value.
    pub cwd: Option<String>,
    pub source: CwdSource,
    /// `None` keeps the previous value.
    pub shell_state: Option<ShellState>,
    /// `true` once OSC 7 has been seen; disables OS polling for this block.
    pub has_cur_cwd: bool,
    /// Foreground program badge (`claude`, `codex`, `zenpi`, `opencode`, …).
    pub agent_badge: Option<String>,
}

/// Resolved hot location, emitted as `HotCwdChanged`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotCwdSnapshot {
    /// Terminal that produced the location (levels 1–2), else `None`.
    pub block_id: Option<BlockId>,
    pub connection: ConnectionRef,
    pub cwd: String,
    pub git_branch: Option<String>,
    pub source: CwdSource,
    pub level: ResolutionLevel,
    pub shell_state: ShellState,
    /// Monotonic sequence number; consumers drop stale snapshots.
    pub seq: u64,
}

impl HotCwdSnapshot {
    /// The level-5 fallback snapshot.
    pub fn home(home: impl Into<String>, seq: u64) -> Self {
        Self {
            block_id: None,
            connection: ConnectionRef::Local,
            cwd: home.into(),
            git_branch: None,
            source: CwdSource::HomeFallback,
            level: ResolutionLevel::Home,
            shell_state: ShellState::Unknown,
            seq,
        }
    }

    /// Whether the location is backed by a live terminal (levels 1–2).
    pub fn is_terminal_backed(&self) -> bool {
        self.level <= ResolutionLevel::MruTerm
    }
}
