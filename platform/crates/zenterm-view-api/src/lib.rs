//! `zenterm-view-api` — the only crate through which the three leaves
//! (the term leaf, the chrome leaf, the files leaf) meet.
//!
//! * Without features it is a pure data contract (ids, connections, hot-CWD
//!   snapshot, chrome events, block specs, design tokens) usable by headless crates.
//! * With `feature = "gpui"` it adds [`host::BlockView`], [`host::BlockViewFactory`],
//!   [`host::ShellHostApi`] and the [`host::BlockViewRegistry`].
#![forbid(unsafe_code)]

pub mod block;
pub mod chrome;
pub mod conn;
pub mod cwd;
pub mod ids;
pub mod platform;
pub mod tokens;

#[cfg(feature = "gpui")]
pub mod host;

pub use block::{
    BlockCommand, BlockHeader, BlockSpec, BlockStatus, DualSftpTarget, EnvOverride, HostError,
    InteractiveChallenge, InteractiveResponse, KeyboardPrompt, LayoutControl, LayoutZone, Placement,
    ResizeTarget, TabControl, Toast, ToastKind, view_kind,
};
pub use chrome::{TabKind, TwoLayerChromeEvent};
pub use conn::{ConnectionParseError, ConnectionRef};
pub use cwd::{CwdSource, HotCwdSnapshot, ResolutionLevel, ShellState, TermStateUpdate};
pub use ids::{BlockId, TabId, WorkspaceId};
pub use tokens::{AccentToken, DesignTokens, Oklch, Rgba, ThemeMode};

#[cfg(feature = "gpui")]
pub use host::{BlockView, BlockViewFactory, BlockViewRegistry, HostRequest, ShellHostApi};

/// Version of this contract. Bump on any breaking change to a public type.
pub const VIEW_API_VERSION: u32 = 1;
