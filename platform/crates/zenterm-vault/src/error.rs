//! Errors returned by `zenterm-vault`. Never carries secret material.
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("store error: {0}")]
    Store(#[from] zenterm_store::StoreError),
    #[error("secret store error: {0}")]
    Secret(#[from] zenterm_secrets::SecretError),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{kind} not found: {id}")]
    NotFound { kind: &'static str, id: Uuid },
    #[error("cycle detected while resolving {kind}: {id}")]
    CycleDetected { kind: &'static str, id: Uuid },
    #[error("{kind} chain exceeded maximum depth ({max})")]
    DepthExceeded { kind: &'static str, max: usize },
    #[error("invalid .ztvault bundle: {0}")]
    InvalidBundle(String),
    #[error("decryption or authentication failed (wrong passphrase or tampered bundle)")]
    AuthenticationFailed,
    #[error("crypto error: {0}")]
    Crypto(String),
}
