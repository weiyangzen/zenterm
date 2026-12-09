//! Envelope-encrypted `.ztvault` single-file BYO sync format (`V15` §2.1, `DEC-11`, `DEC-16`).
//!
//! Layout:
//! ```text
//! "ZTVAULT\0" (8 bytes) | header_len: u32 BE | header_json (UTF-8, AAD) | payload_ciphertext
//! ```
//! * Key derivation: Argon2id (`v0x13`) -> 256-bit KEK (`Zeroizing<[u8; 32]>`).
//! * Envelope encryption: random 256-bit DEK wrapped by KEK via AES-256-GCM; canonical JSON
//!   payload encrypted by DEK via AES-256-GCM with full header bytes as AAD.
//! * Future `v3.0.0` Team Vaults simply append X25519 per-member DEK wraps in the header
//!   without altering the DEK/payload envelope.
use crate::error::VaultError;
use crate::models::{VaultSnapshot, now_ms};
use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit, Payload},
};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;
use zenterm_secrets::{ExposeSecret, SecretStore, SecretString};
use zeroize::Zeroizing;

/// Service namespace in `zenterm-secrets` for all Vault credentials.
pub const VAULT_SECRET_SERVICE: &str = "zenterm.vault";

const MAGIC: &[u8; 8] = b"ZTVAULT\0";
const FORMAT_VERSION: u16 = 1;
const DEK_WRAP_AAD: &[u8] = b"zenterm-vault-dek-wrap-v1";
const MAX_HEADER_BYTES: usize = 1024 * 1024;

/// Argon2id parameters for `.ztvault` KEK derivation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    /// Memory cost in KiB (default 65_536 = 64 MiB).
    pub m_cost_kib: u32,
    /// Time cost / iterations (default 3).
    pub t_cost: u32,
    /// Parallelism lanes (default 1).
    pub p_cost: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        Self {
            m_cost_kib: 65_536,
            t_cost: 3,
            p_cost: 1,
        }
    }
}

impl KdfParams {
    /// Lower-memory preset for unit tests (never use as production default).
    pub fn fast_for_tests() -> Self {
        Self {
            m_cost_kib: 4096,
            t_cost: 1,
            p_cost: 1,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct BundleHeader {
    format_version: u16,
    vault_id: Option<Uuid>,
    kdf: KdfHeader,
    wrapped_dek_nonce_b64: String,
    wrapped_dek_ct_b64: String,
    payload_nonce_b64: String,
    exported_ms: i64,
    includes_secrets: bool,
    /// Reserved for `v3.0.0` Team Vault X25519 per-member DEK wrapping (`DEC-16`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    team_member_wraps: Vec<TeamMemberDekWrap>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct KdfHeader {
    algo: String,
    m_cost_kib: u32,
    t_cost: u32,
    p_cost: u32,
    salt_b64: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TeamMemberDekWrap {
    member_id: String,
    ephemeral_pk_b64: String,
    nonce_b64: String,
    wrapped_dek_ct_b64: String,
}

/// Decrypted contents of a `.ztvault` bundle. Secrets are zeroized when dropped.
pub struct DecryptedBundle {
    pub snapshot: VaultSnapshot,
    pub secrets: BTreeMap<String, SecretString>,
    pub exported_ms: i64,
    pub includes_secrets: bool,
}

#[derive(Serialize, Deserialize)]
struct WirePayload {
    snapshot: VaultSnapshot,
    #[serde(default)]
    secrets: BTreeMap<String, String>,
}

fn random_bytes<const N: usize>() -> Result<[u8; N], VaultError> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).map_err(|e| VaultError::Crypto(format!("rng failed: {e}")))?;
    Ok(buf)
}

fn derive_kek(passphrase: &[u8], salt: &[u8], kdf: KdfParams) -> Result<Zeroizing<[u8; 32]>, VaultError> {
    if passphrase.is_empty() {
        return Err(VaultError::InvalidBundle("passphrase must not be empty".into()));
    }
    let params = Params::new(kdf.m_cost_kib, kdf.t_cost, kdf.p_cost, Some(32))
        .map_err(|e| VaultError::Crypto(format!("invalid argon2 params: {e}")))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut kek = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(passphrase, salt, kek.as_mut())
        .map_err(|e| VaultError::Crypto(format!("argon2 derivation failed: {e}")))?;
    Ok(kek)
}

/// Export `snapshot` (and optionally its referenced secrets from `secrets`) into an
/// authenticated, envelope-encrypted `.ztvault` byte vector using production Argon2id defaults.
pub fn export_vault(
    snapshot: &VaultSnapshot,
    passphrase: &SecretString,
    secrets: Option<&dyn SecretStore>,
) -> Result<Vec<u8>, VaultError> {
    export_vault_with_kdf(snapshot, passphrase, secrets, KdfParams::default())
}

/// Export a `.ztvault` bundle with explicit Argon2id parameters.
pub fn export_vault_with_kdf(
    snapshot: &VaultSnapshot,
    passphrase: &SecretString,
    secrets: Option<&dyn SecretStore>,
    kdf: KdfParams,
) -> Result<Vec<u8>, VaultError> {
    let mut secret_map = BTreeMap::new();
    let includes_secrets = secrets.is_some();
    if let Some(store) = secrets {
        for key in snapshot.referenced_secret_refs() {
            if let Some(sec) = store.get(VAULT_SECRET_SERVICE, &key)? {
                secret_map.insert(key, sec.expose_secret().to_owned());
            }
        }
    }

    let salt = random_bytes::<16>()?;
    let kek = derive_kek(passphrase.expose_secret().as_bytes(), &salt, kdf)?;
    let dek = Zeroizing::new(random_bytes::<32>()?);
    let wrap_nonce = random_bytes::<12>()?;
    let payload_nonce = random_bytes::<12>()?;

    let kek_cipher = Aes256Gcm::new((&*kek).into());
    let wrap_nonce_arr = Nonce::from(wrap_nonce);
    let wrapped_dek_ct = kek_cipher
        .encrypt(
            &wrap_nonce_arr,
            Payload {
                msg: dek.as_ref(),
                aad: DEK_WRAP_AAD,
            },
        )
        .map_err(|_| VaultError::Crypto("failed to wrap DEK".into()))?;

    let header = BundleHeader {
        format_version: FORMAT_VERSION,
        vault_id: snapshot.vaults.first().map(|v| v.id),
        kdf: KdfHeader {
            algo: "argon2id".into(),
            m_cost_kib: kdf.m_cost_kib,
            t_cost: kdf.t_cost,
            p_cost: kdf.p_cost,
            salt_b64: B64.encode(salt),
        },
        wrapped_dek_nonce_b64: B64.encode(wrap_nonce),
        wrapped_dek_ct_b64: B64.encode(wrapped_dek_ct),
        payload_nonce_b64: B64.encode(payload_nonce),
        exported_ms: now_ms(),
        includes_secrets,
        team_member_wraps: Vec::new(),
    };
    let header_bytes = serde_json::to_vec(&header)?;
    let header_len = u32::try_from(header_bytes.len())
        .map_err(|_| VaultError::InvalidBundle("header too large".into()))?;

    let wire = WirePayload {
        snapshot: snapshot.clone(),
        secrets: secret_map,
    };
    let plaintext = Zeroizing::new(serde_json::to_vec(&wire)?);

    let dek_cipher = Aes256Gcm::new((&*dek).into());
    let payload_nonce_arr = Nonce::from(payload_nonce);
    let ciphertext = dek_cipher
        .encrypt(
            &payload_nonce_arr,
            Payload {
                msg: plaintext.as_slice(),
                aad: header_bytes.as_slice(),
            },
        )
        .map_err(|_| VaultError::Crypto("failed to encrypt vault payload".into()))?;

    let mut out = Vec::with_capacity(MAGIC.len() + 4 + header_bytes.len() + ciphertext.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&header_len.to_be_bytes());
    out.extend_from_slice(&header_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Authenticate and decrypt a `.ztvault` bundle, verifying header AAD and DEK unwrap.
pub fn decrypt_vault(bundle: &[u8], passphrase: &SecretString) -> Result<DecryptedBundle, VaultError> {
    if bundle.len() < MAGIC.len() + 4 || &bundle[..MAGIC.len()] != MAGIC {
        return Err(VaultError::InvalidBundle("missing ZTVAULT magic header".into()));
    }
    let header_len = u32::from_be_bytes([bundle[8], bundle[9], bundle[10], bundle[11]]) as usize;
    if header_len == 0 || header_len > MAX_HEADER_BYTES || bundle.len() < 12 + header_len + 16 {
        return Err(VaultError::InvalidBundle("invalid header length".into()));
    }
    let header_bytes = &bundle[12..12 + header_len];
    let ciphertext = &bundle[12 + header_len..];

    let header: BundleHeader = serde_json::from_slice(header_bytes)
        .map_err(|e| VaultError::InvalidBundle(format!("corrupt header json: {e}")))?;
    if header.format_version != FORMAT_VERSION {
        return Err(VaultError::InvalidBundle(format!(
            "unsupported bundle version {}",
            header.format_version
        )));
    }
    if header.kdf.algo != "argon2id" {
        return Err(VaultError::InvalidBundle(format!(
            "unsupported kdf {}",
            header.kdf.algo
        )));
    }

    let salt = B64
        .decode(&header.kdf.salt_b64)
        .map_err(|_| VaultError::InvalidBundle("invalid salt encoding".into()))?;
    let wrap_nonce = B64
        .decode(&header.wrapped_dek_nonce_b64)
        .map_err(|_| VaultError::InvalidBundle("invalid wrap nonce".into()))?;
    let wrapped_dek_ct = B64
        .decode(&header.wrapped_dek_ct_b64)
        .map_err(|_| VaultError::InvalidBundle("invalid wrapped dek".into()))?;
    let payload_nonce = B64
        .decode(&header.payload_nonce_b64)
        .map_err(|_| VaultError::InvalidBundle("invalid payload nonce".into()))?;
    let wrap_nonce_fixed: [u8; 12] = wrap_nonce
        .try_into()
        .map_err(|_| VaultError::InvalidBundle("nonce must be 12 bytes".into()))?;
    let payload_nonce_fixed: [u8; 12] = payload_nonce
        .try_into()
        .map_err(|_| VaultError::InvalidBundle("nonce must be 12 bytes".into()))?;

    let kdf = KdfParams {
        m_cost_kib: header.kdf.m_cost_kib,
        t_cost: header.kdf.t_cost,
        p_cost: header.kdf.p_cost,
    };
    let kek = derive_kek(passphrase.expose_secret().as_bytes(), &salt, kdf)?;
    let kek_cipher = Aes256Gcm::new((&*kek).into());
    let wrap_nonce_arr = Nonce::from(wrap_nonce_fixed);
    let dek_vec = Zeroizing::new(
        kek_cipher
            .decrypt(
                &wrap_nonce_arr,
                Payload {
                    msg: wrapped_dek_ct.as_slice(),
                    aad: DEK_WRAP_AAD,
                },
            )
            .map_err(|_| VaultError::AuthenticationFailed)?,
    );
    let dek_fixed: Zeroizing<[u8; 32]> = Zeroizing::new(
        dek_vec
            .as_slice()
            .try_into()
            .map_err(|_| VaultError::InvalidBundle("unwrapped DEK length mismatch".into()))?,
    );

    let dek_cipher = Aes256Gcm::new((&*dek_fixed).into());
    let payload_nonce_arr = Nonce::from(payload_nonce_fixed);
    let plaintext = Zeroizing::new(
        dek_cipher
            .decrypt(
                &payload_nonce_arr,
                Payload {
                    msg: ciphertext,
                    aad: header_bytes,
                },
            )
            .map_err(|_| VaultError::AuthenticationFailed)?,
    );

    let wire: WirePayload = serde_json::from_slice(plaintext.as_slice())?;
    let secrets = wire
        .secrets
        .into_iter()
        .map(|(k, v)| (k, SecretString::from(v)))
        .collect();
    Ok(DecryptedBundle {
        snapshot: wire.snapshot,
        secrets,
        exported_ms: header.exported_ms,
        includes_secrets: header.includes_secrets,
    })
}
