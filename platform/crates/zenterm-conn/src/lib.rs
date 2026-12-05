#![forbid(unsafe_code)]
//! Hardened SSH connections for zenterm.
//!
//! - Strict `known_hosts` verification: a mismatching or revoked host key aborts
//!   the handshake with [`ConnError::HostKeyMismatch`] *before* any credential is
//!   sent. Unknown hosts go through [`HostKeyPrompt`] (TOFU) and are appended to
//!   `known_hosts` only on explicit acceptance.
//! - Agent forwarding is never requested unless [`ConnOptions::agent_forwarding`]
//!   is set, and server-initiated agent channels are refused otherwise.
//! - Secrets travel as [`secrecy::SecretString`] and are never logged.

mod error;
mod handler;
mod known_hosts;
mod pattern;
mod session;
mod ssh_config;
mod wsl;

pub use error::ConnError;
pub use handler::{HostKeyPrompt, RejectUnknownHosts};
pub use known_hosts::{HostKeyVerdict, KnownHosts, fingerprint_sha256};
pub use session::{Auth, ConnOptions, ExecOutput, MAX_EXEC_OUTPUT, PtyEvent, RemotePty, SshConnection};
pub use ssh_config::{SshTarget, load_ssh_config, parse_ssh_config};
pub use wsl::{wsl_command, wsl_list_distros};

/// Re-exported so callers can build [`Auth`] values without a direct `secrecy` dependency.
pub use secrecy::SecretString;
/// Re-exported for callers that handle keys and SFTP sessions directly.
pub use {russh, russh_sftp};
