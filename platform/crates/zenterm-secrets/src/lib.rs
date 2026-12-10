//! `zenterm-secrets` — secret storage, redaction, and private filesystem hardening.
//!
//! Secrets travel as [`SecretString`] (zeroized on drop, `Debug` prints a
//! placeholder). Persistent storage goes to the OS keychain via
//! [`KeychainStore`] (macOS Keychain, Linux FreeDesktop Secret Service via `oo7`,
//! Windows Credential Manager); tests use [`MemoryStore`]. [`redact`] and [`Redacted`]
//! keep secrets out of logs and UI.
#![deny(unsafe_code)]
#![cfg_attr(not(windows), forbid(unsafe_code))]
#![deny(unsafe_op_in_unsafe_fn)]

pub mod fs_sec;
mod keychain;
mod memory;
mod redact;
#[cfg(windows)]
pub mod win_sec;

pub use keychain::{KEYCHAIN_SERVICE_PREFIX, KeychainStore};
pub use memory::MemoryStore;
pub use redact::{REDACTED, Redacted, redact};
pub use secrecy::{ExposeSecret, SecretString};

/// Failure of a [`SecretStore`] operation. Never carries secret material.
#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    /// No secure backend exists or is unlocked/reachable on this platform.
    #[error("secret storage is unavailable on this platform")]
    Unavailable,
    /// The backend refused or failed the operation.
    #[error("secret backend error: {0}")]
    Backend(String),
    /// Stored bytes are not valid UTF-8.
    #[error("stored secret is not valid UTF-8")]
    InvalidEncoding,
}

/// A keyed secret store: `(service, account)` → secret.
pub trait SecretStore: Send + Sync {
    /// Returns the secret, or `None` if absent.
    fn get(&self, service: &str, account: &str) -> Result<Option<SecretString>, SecretError>;
    /// Creates or replaces the secret.
    fn set(&self, service: &str, account: &str, secret: &SecretString) -> Result<(), SecretError>;
    /// Deletes the secret; deleting an absent secret succeeds.
    fn delete(&self, service: &str, account: &str) -> Result<(), SecretError>;
}
