//! Server start-up configuration.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, bail};
use zenterm_config::paths;
use zenterm_secrets::SecretStore;

use crate::logging::SecretRegistry;

/// Test hook: when set to a UID, the daemon only serves peers running as that UID.
///
/// Used by the parity gate to prove that connections from any other user are rejected.
/// Only the `zenterm-srv` binary reads it (see [`expected_uid_from_env`]); an embedding
/// process decides explicitly through [`StartOptions::expected_uid`].
pub const ENV_TEST_EXPECT_UID: &str = "ZENTERM_TEST_EXPECT_UID";

/// Where the server keeps its state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerConfig {
    /// RPC Unix-domain socket (parent dir forced to `0700`, socket `0600`).
    pub socket_path: PathBuf,
    /// SQLite database file (`0600`, parent `0700`).
    pub db_path: PathBuf,
    /// Directory holding `settings.toml` / `widgets.toml` (watched for hot reload).
    pub config_dir: PathBuf,
    /// Level-5 hot-CWD fallback (the user's home directory).
    pub home: String,
}

impl ServerConfig {
    /// Locations from [`zenterm_config::paths`] (honours `ZENTERM_HOME` / `ZENTERM_SOCK`) and
    /// the home directory from `$HOME` (falling back to the OS user database).
    pub fn from_env() -> Self {
        Self {
            socket_path: paths::socket_path(),
            db_path: paths::db_path(),
            config_dir: paths::config_dir(),
            home: home_from_env(),
        }
    }

    /// Directory holding the database (and, for the binary, `srv.log`).
    pub fn data_dir(&self) -> PathBuf {
        self.db_path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(paths::data_dir)
    }
}

/// Optional knobs for [`Server::start_with`](crate::Server::start_with).
#[derive(Clone, Default)]
pub struct StartOptions {
    /// Serve only peers with this UID instead of the current effective UID (test hook).
    pub expected_uid: Option<u32>,
    /// Where env secrets (`{ secret = true }` values) live. `None` means the OS keychain
    /// ([`KeychainStore`](zenterm_secrets::KeychainStore)); tests inject a `MemoryStore` and never touch the real keychain.
    pub env_secrets: Option<Arc<dyn SecretStore>>,
    /// Log redaction registry: env secret values passing through the daemon are added to it
    /// so they can never reach `srv.log`.
    pub secret_registry: Option<SecretRegistry>,
}

impl std::fmt::Debug for StartOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StartOptions")
            .field("expected_uid", &self.expected_uid)
            .field("env_secrets", &self.env_secrets.as_ref().map(|_| "custom"))
            .field("secret_registry", &self.secret_registry)
            .finish()
    }
}

/// Parses [`ENV_TEST_EXPECT_UID`]. Unset or empty → `None`; a malformed value is an error so
/// the daemon fails closed instead of silently serving the default UID.
pub fn expected_uid_from_env() -> anyhow::Result<Option<u32>> {
    match std::env::var(ENV_TEST_EXPECT_UID) {
        Ok(v) if v.trim().is_empty() => Ok(None),
        Ok(v) => parse_uid(&v).map(Some),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => bail!("{ENV_TEST_EXPECT_UID} is not valid UTF-8"),
    }
}

fn parse_uid(v: &str) -> anyhow::Result<u32> {
    v.trim()
        .parse::<u32>()
        .with_context(|| format!("{ENV_TEST_EXPECT_UID} must be a numeric uid"))
}

fn home_from_env() -> String {
    std::env::var("HOME")
        .ok()
        .filter(|h| !h.is_empty())
        .or_else(|| dirs::home_dir().map(|p| p.to_string_lossy().into_owned()))
        .unwrap_or_else(|| {
            if cfg!(windows) {
                r"C:\".to_owned()
            } else {
                "/".to_owned()
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_uid_accepts_numbers_only() {
        assert_eq!(parse_uid(" 501 ").ok(), Some(501));
        assert!(parse_uid("root").is_err());
        assert!(parse_uid("-1").is_err());
        assert!(parse_uid("99999999999").is_err());
    }

    #[test]
    fn data_dir_is_db_parent() {
        let cfg = ServerConfig {
            socket_path: "/x/run/srv.sock".into(),
            db_path: "/x/data/zenterm.db".into(),
            config_dir: "/x/config".into(),
            home: "/home/u".into(),
        };
        assert_eq!(cfg.data_dir(), PathBuf::from("/x/data"));
    }
}
