//! Store error type.
use std::path::PathBuf;
use zenterm_core::{ConnectionRef, WorkspaceId};

/// Errors returned by [`crate::Store`].
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// An SQLite error not covered by a more specific variant.
    #[error("sqlite: {0}")]
    Sqlite(rusqlite::Error),
    /// A filesystem operation on the database path failed.
    #[error("i/o on {path}: {source}")]
    Io {
        /// Path being operated on.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },
    /// The database path is unsafe to open (symlink, non-regular file, hard links, …).
    #[error("refusing unsafe database path {path}: {reason}")]
    UnsafePath {
        /// Offending path.
        path: PathBuf,
        /// Why it was refused.
        reason: &'static str,
    },
    /// A record could not be encoded to its JSON column.
    #[error("encoding {what}: {source}")]
    Encode {
        /// Which field.
        what: &'static str,
        /// Underlying error.
        #[source]
        source: serde_json::Error,
    },
    /// A stored column could not be decoded (corrupt or tampered row).
    #[error("corrupt row: column {column}: {reason}")]
    Corrupt {
        /// Column index.
        column: usize,
        /// Decoder message.
        reason: String,
    },
    /// The database was written by a newer (or unknown) schema.
    #[error("unsupported schema version {found} (this build supports {supported})")]
    SchemaVersion {
        /// `PRAGMA user_version` found on disk.
        found: i64,
        /// Version this build writes.
        supported: u32,
    },
    /// The SQLite connection could not be configured as required (WAL, foreign keys).
    #[error("database configuration failed: {0}")]
    Config(String),
    /// Another workspace already owns this canonical `(connection, root_path)`.
    #[error("workspace {existing} already owns {connection} {root}")]
    DuplicateRoot {
        /// Connection of the conflicting root.
        connection: ConnectionRef,
        /// Canonical root path.
        root: String,
        /// The workspace that already owns it.
        existing: WorkspaceId,
    },
    /// The record references a parent row that does not exist (e.g. a tab for an unknown workspace).
    #[error("referenced parent record does not exist")]
    MissingParent,
    /// Optimistic-concurrency check failed.
    #[error("version conflict: expected {expected}, found {found:?}")]
    VersionConflict {
        /// Version the caller expected (`0` = record must not exist yet).
        expected: u64,
        /// Version actually stored (`None` = record absent).
        found: Option<u64>,
    },
}

/// Store result alias.
pub type Result<T> = std::result::Result<T, StoreError>;

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        match e {
            rusqlite::Error::FromSqlConversionFailure(column, _, err) => StoreError::Corrupt {
                column,
                reason: err.to_string(),
            },
            rusqlite::Error::IntegralValueOutOfRange(column, v) => StoreError::Corrupt {
                column,
                reason: format!("integer {v} out of range"),
            },
            rusqlite::Error::SqliteFailure(f, _)
                if f.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY =>
            {
                StoreError::MissingParent
            }
            other => StoreError::Sqlite(other),
        }
    }
}

impl StoreError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        StoreError::Io {
            path: path.into(),
            source,
        }
    }

    pub(crate) fn unsafe_path(path: impl Into<PathBuf>, reason: &'static str) -> Self {
        StoreError::UnsafePath {
            path: path.into(),
            reason,
        }
    }
}
