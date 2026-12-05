//! `zenterm-core` — clean-room native domain types for zenterm's two-layer model.
//!
//! * **Window** — the singleton app window: Layer-1 workspace order and the active workspace.
//! * **Layer 1 — [`Workspace`]** — one project folder (or remote root) identified by its
//!   canonical `(connection, root_path)`, with a user alias, accent token and attention badge.
//! * **Layer 2 — [`Tab`]** — `Main` / `TermTab` / `GitWorktree` tabs inside a workspace.
//! * **[`LayoutRecord`]** — the persisted tiling tree of one tab (owned by `zenterm-layout`).
//! * **[`Block`]** — one pane (terminal, files explorer, …) inside a tab.
//! * **[`Job`]** — a process launched for (or detached from) a block.
//!
//! Every persisted record carries a `version` that the store bumps on each write.
//! Shared ids, connections, tab kinds and accents are re-exported from
//! [`zenterm_view_api`] so all crates speak the same types.
#![forbid(unsafe_code)]

mod block;
mod id;
mod tab;
mod workspace;

pub use block::{Block, Job, JobStatus};
pub use id::{new_id, now_ms};
pub use tab::{LayoutRecord, Tab};
pub use workspace::{Window, Workspace};
pub use zenterm_view_api::{AccentToken, BlockId, ConnectionRef, TabId, TabKind, WorkspaceId};

/// Free-form, ordered metadata attached to records (persisted as a JSON object).
pub type MetaMap = std::collections::BTreeMap<String, serde_json::Value>;
