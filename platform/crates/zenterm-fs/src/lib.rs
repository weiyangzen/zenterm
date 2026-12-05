#![forbid(unsafe_code)]
//! Unified, synchronous virtual filesystem for zenterm.
//!
//! - [`LocalVfs`]: local disk, optionally confined to a canonical root where
//!   every path (lexically and through symlinks) must stay inside.
//! - [`SftpVfs`]: the same contract over SFTP on a [`zenterm_conn::SshConnection`].
//!
//! Writes are atomic (`.zt-<name>.<rand>.tmp` in the same directory, mode
//! preserved, fsync, rename, fsync dir), detect external modification
//! ([`FsError::Conflict`]) and never follow a symlink in the final component.

mod local;
mod path;
mod posix;
mod sftp;
mod types;

pub use local::LocalVfs;
pub use path::safe_join;
pub use sftp::SftpVfs;
pub use types::{DirEntry, FileStat, FsError, Vfs};
pub use zenterm_view_api::ConnectionRef;
