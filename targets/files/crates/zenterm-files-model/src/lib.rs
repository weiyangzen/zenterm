//! `zenterm-files-model` — the headless, hot-window-linked files explorer (DEC-05).
//!
//! [`FilesModel`] opens wherever the [`HotCwdBus`](zenterm_cwd::HotCwdBus) resolves (the
//! 5-level chain: focused terminal → MRU terminal → tab root → workspace root → `$HOME`
//! only when nothing else exists — never a hard-coded `~`), then live-follows the hot
//! terminal:
//!
//! - [`FollowState::Following`] (default): debounced bus snapshots move the explorer;
//!   focusing a non-terminal block (the files view itself) never steals the location.
//! - [`FollowState::AutoPinnedFile`]: opening a file pins; background `cd`s are ignored.
//! - [`FollowState::ManualPinned`]: explicit pin or manual navigation / history.
//! - [`FilesModel::follow`]: 1-click re-sync to the current resolution.
//!
//! It also owns back/forward history, the hidden toggle, sorting (directories first), an
//! incremental fuzzy filter, a background `git status` overlay, contained trash-first
//! mutations and the `Ready`-gated "cd hot terminal here" action. No UI toolkit is used.
//! Remote (SFTP) listings run on a background worker and are applied by
//! [`FilesModel::poll_loads`], so they never block the thread that drives the model.
#![forbid(unsafe_code)]

mod dual;
mod git;
mod history;
mod listing;
mod loader;
mod model;
mod ops;
pub mod path;
#[cfg(test)]
mod tests;
mod vfs;

pub use dual::{DualPaneModel, DualPaneSide, PaneSide, format_octal_mode, parse_octal_mode};
pub use git::{BADGE_ADDED, BADGE_MODIFIED, BADGE_UNTRACKED};
pub use history::{HISTORY_LIMIT, Location};
pub use listing::SortKey;
pub use model::{FilesModel, FollowState};
pub use vfs::{ConnVfsFactory, SshAutoOpener, SshEndpointLister, VfsFactory, canonical_conn_key};
pub use zenterm_fs::{ConflictPolicy, TransferEngine, TransferProgress, TransferState};
