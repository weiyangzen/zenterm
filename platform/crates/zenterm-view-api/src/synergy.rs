//! Cross-project synergy wire contracts shared with `zenpi` (`C-ZT-V180-ZENPI-SYNERGY-SPEC` §3).
//!
//! Pure serde data types with zero UI or I/O dependencies so `zenterm-layout`, `zenterm-srv`,
//! `zenterm-sh` (`zt`), and `zenterm-window-shell` agree identically on:
//! * `PageViewMode` / `PresetKind` / `PageModeOp` (`BentoLayoutSpec` v1 controls)
//! * `AgentGraphSnapshot` v1 (independent Bento cards vs layered Sugiyama DAGs)
//! * `AgentActionKind` (dashboard peek/attach/approve/steer/pause/cancel/retry)

use serde::{Deserialize, Serialize};

/// Schema version for [`AgentGraphSnapshot`].
pub const AGENT_GRAPH_SCHEMA_VERSION: u32 = 1;
/// Schema version for `BentoLayoutSpec`.
pub const BENTO_LAYOUT_SCHEMA_VERSION: u32 = 1;

/// Per-page layout mode shared across `zenterm` GUI and `zenpi` TUI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageViewMode {
    /// Full proportional binary-split BentoBox.
    #[default]
    Freeform,
    /// `zenpi`-style auto-formatted responsive 3-column named-slot preset.
    Preset,
    /// Headless agent overview: VT painting suspended; independent cards + relation DAG.
    Dashboard,
}

impl PageViewMode {
    /// Canonical lowercase name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Freeform => "freeform",
            Self::Preset => "preset",
            Self::Dashboard => "dashboard",
        }
    }
}

/// The five `zenpi` responsive 3-column BentoBox presets (`zenpi/src/layout.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresetKind {
    #[default]
    Project,
    Goal,
    Learn,
    Review,
    Session,
}

impl PresetKind {
    /// All presets in canonical display order.
    pub const ALL: [Self; 5] = [
        Self::Project,
        Self::Goal,
        Self::Learn,
        Self::Review,
        Self::Session,
    ];

    /// Canonical lowercase name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Goal => "goal",
            Self::Learn => "learn",
            Self::Review => "review",
            Self::Session => "session",
        }
    }

    /// Parse a preset name case-insensitively.
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "project" => Some(Self::Project),
            "goal" => Some(Self::Goal),
            "learn" => Some(Self::Learn),
            "review" => Some(Self::Review),
            "session" => Some(Self::Session),
            _ => None,
        }
    }
}

impl std::fmt::Display for PresetKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Filter applied in [`PageViewMode::Dashboard`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DashboardFilter {
    #[default]
    All,
    Running,
    Attention,
    Linked,
    Standalone,
}

/// RPC / host operation switching or tuning a page's synergy view mode.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PageModeOp {
    SetFreeform,
    SetPreset {
        kind: PresetKind,
    },
    SetDashboard {
        #[serde(default)]
        filter: DashboardFilter,
        #[serde(default = "default_true")]
        headless_suspend_vt: bool,
    },
    SetPresetRatios {
        left: u16,
        center: u16,
        right: u16,
    },
    ToggleCollapseSlot {
        slot: String,
    },
}

const fn default_true() -> bool {
    true
}

/// Query payload for `synergy.agent_graph`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentGraphQuery {
    #[serde(default)]
    pub project_root: Option<String>,
}

/// Producer classification of an agent node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    ZenpiHeadless,
    #[default]
    ZentermJob,
    Claude,
    Codex,
    Shell,
}

/// How the agent is currently attached/executed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRuntimeMode {
    #[default]
    Headless,
    AttachedPty,
    RemoteSsh,
}

/// Live operational status of an agent node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Running,
    #[default]
    Idle,
    WaitingApproval,
    Green,
    Red,
    Disconnected,
}

impl AgentStatus {
    /// Display priority for sorting cards (higher urgency first).
    pub const fn urgency_rank(self) -> u8 {
        match self {
            Self::WaitingApproval => 0,
            Self::Red => 1,
            Self::Disconnected => 2,
            Self::Running => 3,
            Self::Idle => 4,
            Self::Green => 5,
        }
    }

    /// Short status label shared by CLI and dashboards.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Idle => "idle",
            Self::WaitingApproval => "waiting_approval",
            Self::Green => "green",
            Self::Red => "red",
            Self::Disconnected => "disconnected",
        }
    }
}

/// Semantic kind of a directed edge in [`AgentGraphSnapshot`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentEdgeKind {
    #[default]
    Spawn,
    DependsOn,
    Handoff,
    WorktreeOf,
    SharedGoal,
}

impl AgentEdgeKind {
    /// Short label used in DAG edge tags.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Spawn => "spawn",
            Self::DependsOn => "depends_on",
            Self::Handoff => "handoff",
            Self::WorktreeOf => "worktree_of",
            Self::SharedGoal => "shared_goal",
        }
    }
}

/// One node in [`AgentGraphSnapshot`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentNodeDto {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub kind: AgentKind,
    #[serde(default)]
    pub runtime_mode: AgentRuntimeMode,
    #[serde(default = "default_local")]
    pub host: String,
    #[serde(default)]
    pub cwd: String,
    #[serde(default = "default_main")]
    pub worktree: String,
    #[serde(default)]
    pub status: AgentStatus,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub attention: u32,
    #[serde(default)]
    pub heartbeat_ms: u64,
    #[serde(default)]
    pub session_ref: Option<String>,
    #[serde(default)]
    pub block_id: Option<String>,
}

fn default_local() -> String {
    "local".to_owned()
}

fn default_main() -> String {
    "main".to_owned()
}

/// One directed edge in [`AgentGraphSnapshot`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentEdgeDto {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub kind: AgentEdgeKind,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub pending_messages: u32,
}

/// Cross-project agent relation snapshot (`schema_version = 1`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentGraphSnapshot {
    pub schema_version: u32,
    #[serde(default)]
    pub project_root: String,
    #[serde(default)]
    pub generated_ms: u64,
    #[serde(default)]
    pub agents: Vec<AgentNodeDto>,
    #[serde(default)]
    pub edges: Vec<AgentEdgeDto>,
}

impl Default for AgentGraphSnapshot {
    fn default() -> Self {
        Self {
            schema_version: AGENT_GRAPH_SCHEMA_VERSION,
            project_root: String::new(),
            generated_ms: 0,
            agents: Vec::new(),
            edges: Vec::new(),
        }
    }
}

/// Interactive action available from an agent card or DAG node drawer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentActionKind {
    Peek,
    Attach,
    Approve,
    Deny,
    Steer,
    Pause,
    Cancel,
    Retry,
}
