//! Configuration errors.

use std::path::PathBuf;

/// Failure loading, validating or watching configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// A config file exists but could not be read.
    #[error("cannot read {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// A config file is not valid TOML for its schema.
    #[error("invalid {path}: {message}")]
    Parse { path: PathBuf, message: String },
    /// Parsed values violate a constraint.
    #[error("invalid configuration: {0}")]
    Invalid(String),
    /// The file watcher could not be set up.
    #[error("config watcher: {0}")]
    Watch(#[from] notify::Error),
    /// A background thread could not be started.
    #[error("config watcher thread: {0}")]
    Thread(std::io::Error),
}
