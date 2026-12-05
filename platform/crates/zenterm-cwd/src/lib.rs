//! `zenterm-cwd` — the Hot-Window CWD & Connection Resolution Bus (product Mandate 1, DEC-05).
//!
//! Terminals publish [`TermStateUpdate`]s (from OSC 7, OSC 16162, `zt` pushes or the OS
//! process-CWD fallback); chrome reports the active workspace/tab ([`ActiveContext`]) and the
//! focused block; consumers such as `files` [`subscribe`](HotCwdBus::subscribe) to debounced
//! [`HotCwdSnapshot`]s.
//!
//! Resolution is a deterministic 5-level chain (see [`HotCwdState::resolve`]):
//!
//! 1. the focused block, if it is a terminal with a known cwd → [`ResolutionLevel::FocusedTerm`];
//! 2. the most recently used terminal of the active tab with a known cwd → [`ResolutionLevel::MruTerm`];
//! 3. the active tab / worktree root → [`ResolutionLevel::TabRoot`];
//! 4. the active workspace root → [`ResolutionLevel::WorkspaceRoot`];
//! 5. `$HOME`, only when nothing above exists → [`ResolutionLevel::Home`].
//!
//! Focusing a non-terminal block (e.g. the files view itself) never changes the hot terminal
//! ("zero focus steal").
#![forbid(unsafe_code)]

mod bus;
mod context;
pub mod osc7;
mod state;

pub use bus::{DEFAULT_DEBOUNCE, HotCwdBus, MAX_DEBOUNCE};
pub use context::{ActiveContext, RootRef};
pub use state::{ChangeKey, HotCwdState, TermBlockState, is_acceptable_cwd};
pub use zenterm_view_api::{
    BlockId, ConnectionRef, CwdSource, HotCwdSnapshot, ResolutionLevel, ShellState, TermStateUpdate,
};
