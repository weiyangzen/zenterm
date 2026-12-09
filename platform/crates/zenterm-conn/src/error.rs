//! Connection errors. Messages never contain secrets (passwords, passphrases, key material).

/// Errors produced by [`crate::SshConnection`] and helpers.
#[derive(Debug, thiserror::Error)]
pub enum ConnError {
    /// The server presented a host key that contradicts `known_hosts` (possible
    /// man-in-the-middle) or that is marked `@revoked`. Raised before any
    /// authentication data is sent.
    #[error(
        "host key verification failed for {host}:{port}: presented {presented_fingerprint}, {}",
        match expected_fingerprint {
            Some(fp) => format!("known_hosts expects {fp} (possible man-in-the-middle attack)"),
            None => "key is revoked in known_hosts".to_owned(),
        }
    )]
    HostKeyMismatch {
        /// Host name as looked up in `known_hosts`.
        host: String,
        /// TCP port.
        port: u16,
        /// Fingerprint pinned in `known_hosts`; `None` when the presented key is revoked.
        expected_fingerprint: Option<String>,
        /// Fingerprint of the key the server presented.
        presented_fingerprint: String,
    },
    /// The host is not in `known_hosts` and the user declined to trust it.
    #[error("host key for {host}:{port} ({fingerprint}) was not accepted")]
    HostKeyRejected {
        /// Host name.
        host: String,
        /// TCP port.
        port: u16,
        /// Fingerprint of the presented key.
        fingerprint: String,
    },
    /// `known_hosts` could not be read; verification fails closed.
    #[error("known_hosts unavailable: {0}")]
    KnownHosts(String),
    /// The server rejected every offered credential.
    #[error("authentication failed for user {user:?}")]
    AuthFailed {
        /// Remote user name.
        user: String,
    },
    /// User cancelled an interactive authentication or 2FA prompt.
    #[error("authentication cancelled by user")]
    AuthCancelled,
    /// Upstream HTTP CONNECT or SOCKS5 proxy failed.
    #[error("proxy error: {0}")]
    Proxy(String),
    /// SSH port-forwarding tunnel failed.
    #[error("tunnel error: {0}")]
    Tunnel(String),
    /// The connection did not complete within `ConnOptions::connect_timeout`.
    #[error("connection timed out")]
    Timeout,
    /// The target (host/user/port) is malformed or unsafe.
    #[error("invalid target: {0}")]
    InvalidTarget(String),
    /// A private key could not be loaded or decrypted.
    #[error("private key error: {0}")]
    Key(String),
    /// The SSH agent could not be reached or failed to sign.
    #[error("ssh agent error: {0}")]
    Agent(String),
    /// SFTP subsystem failure.
    #[error("sftp error: {0}")]
    Sftp(String),
    /// Channel-level failure (exec/shell).
    #[error("channel error: {0}")]
    Channel(String),
    /// Feature not available on this platform (e.g. WSL outside Windows).
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// Local I/O failure.
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    /// Transport/protocol error from `russh`.
    #[error("ssh error: {0}")]
    Ssh(#[from] russh::Error),
}

impl ConnError {
    /// `true` when the failure is a host-key trust failure (mismatch, revoked or rejected).
    pub fn is_host_key_failure(&self) -> bool {
        matches!(
            self,
            ConnError::HostKeyMismatch { .. } | ConnError::HostKeyRejected { .. }
        )
    }
}
