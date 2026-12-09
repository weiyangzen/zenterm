//! Pure-Rust OpenSSH Ed25519 keypair generation (`PLT-017`, `V161` §3).
//!
//! Zero external `ssh-keygen` subprocesses, `#![forbid(unsafe_code)]`, and
//! private key material wrapped in [`SecretString`] (redacted in `Debug`).
use crate::error::ConnError;
use crate::known_hosts::fingerprint_sha256;
use russh::keys::ssh_key::{Algorithm, LineEnding};
use russh::keys::{PrivateKey, PublicKey};
use secrecy::SecretString;

/// Newly generated OpenSSH Ed25519 keypair.
pub struct GeneratedKeypair {
    /// OpenSSH-format private key PEM (`-----BEGIN OPENSSH PRIVATE KEY-----`).
    pub private_pem: SecretString,
    /// OpenSSH authorized_keys line (`ssh-ed25519 AAAA... comment`).
    pub public_openssh: String,
    /// SHA-256 fingerprint (`SHA256:...`).
    pub fingerprint_sha256: String,
    /// Public key type identifier (`ssh-ed25519`).
    pub key_type: String,
}

impl std::fmt::Debug for GeneratedKeypair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GeneratedKeypair")
            .field("private_pem", &"••••")
            .field("public_openssh", &self.public_openssh)
            .field("fingerprint_sha256", &self.fingerprint_sha256)
            .field("key_type", &self.key_type)
            .finish()
    }
}

/// Generate a fresh Ed25519 SSH keypair using OS CSPRNG (`OsRng`).
///
/// If `passphrase` is `Some` and non-empty, the OpenSSH private key is encrypted
/// with bcrypt-pbkdf + AES-256-CTR before encoding to PEM.
pub fn generate_ed25519_keypair(
    comment: &str,
    passphrase: Option<&str>,
) -> Result<GeneratedKeypair, ConnError> {
    let mut rng = russh::keys::key::safe_rng();
    let mut key = PrivateKey::random(&mut rng, Algorithm::Ed25519)
        .map_err(|e| ConnError::Key(format!("ed25519 keygen: {e}")))?;
    let clean_comment = comment
        .chars()
        .filter(|c| !c.is_control() && *c != '\n' && *c != '\r')
        .collect::<String>();
    if !clean_comment.is_empty() {
        key.set_comment(clean_comment);
    }
    let pub_key: PublicKey = key.public_key().clone();
    let public_openssh = pub_key
        .to_openssh()
        .map_err(|e| ConnError::Key(format!("encode public key: {e}")))?;
    let fp = fingerprint_sha256(&pub_key);
    let key_type = pub_key.algorithm().as_str().to_owned();

    let pem_zeroizing = match passphrase.filter(|p| !p.is_empty()) {
        Some(pass) => key
            .encrypt(&mut rng, pass)
            .map_err(|e| ConnError::Key(format!("encrypt private key: {e}")))?
            .to_openssh(LineEnding::LF)
            .map_err(|e| ConnError::Key(format!("encode encrypted private key: {e}")))?,
        None => key
            .to_openssh(LineEnding::LF)
            .map_err(|e| ConnError::Key(format!("encode private key: {e}")))?,
    };
    let private_pem = SecretString::from(pem_zeroizing.as_str().to_owned());
    Ok(GeneratedKeypair {
        private_pem,
        public_openssh,
        fingerprint_sha256: fp,
        key_type,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use secrecy::ExposeSecret;

    #[test]
    fn generates_valid_roundtrip_ed25519_keypair() {
        let kp = generate_ed25519_keypair("dev@zenterm", None).expect("keygen");
        assert!(kp.public_openssh.starts_with("ssh-ed25519 "));
        assert!(kp.public_openssh.ends_with(" dev@zenterm"));
        assert!(kp.fingerprint_sha256.starts_with("SHA256:"));
        assert_eq!(kp.key_type, "ssh-ed25519");
        assert!(
            kp.private_pem
                .expose_secret()
                .contains("BEGIN OPENSSH PRIVATE KEY")
        );
        // Must decode cleanly with russh::keys.
        let decoded = russh::keys::decode_secret_key(kp.private_pem.expose_secret(), None)
            .expect("decode generated key");
        assert_eq!(fingerprint_sha256(decoded.public_key()), kp.fingerprint_sha256);
        // Debug must never leak private key material.
        let dbg = format!("{kp:?}");
        assert!(!dbg.contains("BEGIN OPENSSH PRIVATE KEY"));
    }

    #[test]
    fn generates_passphrase_encrypted_keypair() {
        let kp = generate_ed25519_keypair("prod@zenterm", Some("hunter2-secret")).expect("keygen");
        assert!(russh::keys::decode_secret_key(kp.private_pem.expose_secret(), None).is_err());
        let decoded = russh::keys::decode_secret_key(kp.private_pem.expose_secret(), Some("hunter2-secret"))
            .expect("decode encrypted key");
        assert_eq!(fingerprint_sha256(decoded.public_key()), kp.fingerprint_sha256);
    }
}
