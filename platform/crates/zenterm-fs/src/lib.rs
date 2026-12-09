#![forbid(unsafe_code)]
//! Unified, synchronous virtual filesystem for zenterm.
//!
//! - [`LocalVfs`]: local disk, optionally confined to a canonical root where
//!   every path (lexically and through symlinks) must stay inside.
//! - [`SftpVfs`]: the same contract over SFTP on a [`zenterm_conn::SshConnection`].
//! - [`TransferEngine`]: `64 KiB` chunked streaming copy engine across any
//!   `Local <-> Sftp` or `Sftp <-> Sftp` pair with recursive directories,
//!   conflict policy, and pause/resume/cancel/retry.
//!
//! Writes are atomic (`.zt-<name>.<rand>.tmp` in the same directory, mode
//! preserved, fsync, rename, fsync dir), detect external modification
//! ([`FsError::Conflict`]) and never follow a symlink in the final component.

mod local;
mod path;
mod posix;
mod sftp;
mod transfer;
mod types;

pub use local::LocalVfs;
pub use path::safe_join;
pub use sftp::SftpVfs;
pub use transfer::{
    ConflictPolicy, MAX_TRANSFER_DEPTH, TRANSFER_CHUNK_SIZE, TransferEngine, TransferProgress, TransferState,
};
pub use types::{DirEntry, FileStat, FsError, Vfs};
pub use zenterm_view_api::ConnectionRef;
