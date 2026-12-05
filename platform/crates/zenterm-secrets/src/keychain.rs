//! OS keychain backend.
//!
//! macOS: generic-password items in the login keychain, with the service name
//! prefixed by [`KEYCHAIN_SERVICE_PREFIX`]. Other platforms currently report
//! [`SecretError::Unavailable`] rather than falling back to plaintext.

use secrecy::SecretString;

use crate::{SecretError, SecretStore};

/// Prefix applied to every keychain service name (`"ssh"` → `"zenterm.ssh"`).
pub const KEYCHAIN_SERVICE_PREFIX: &str = "zenterm.";

/// [`SecretStore`] backed by the operating-system keychain.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeychainStore;

impl KeychainStore {
    /// Creates a handle (no I/O happens until a method is called).
    pub fn new() -> Self {
        Self
    }

    /// Whether this platform has a keychain backend.
    pub fn is_supported() -> bool {
        cfg!(target_os = "macos")
    }

    /// Keychain service name used for `service`.
    pub fn service_name(service: &str) -> String {
        format!("{KEYCHAIN_SERVICE_PREFIX}{service}")
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use secrecy::{ExposeSecret, SecretString};
    use security_framework::base::Error as SfError;
    use security_framework::passwords::{
        PasswordOptions, delete_generic_password, generic_password, set_generic_password,
    };

    use super::KeychainStore;
    use crate::SecretError;

    /// `errSecItemNotFound`.
    const ITEM_NOT_FOUND: i32 = -25300;

    fn backend(e: SfError) -> SecretError {
        // Only the OSStatus code/message; never secret material.
        SecretError::Backend(format!(
            "OSStatus {}: {}",
            e.code(),
            e.message().unwrap_or_default()
        ))
    }

    pub(super) fn get(service: &str, account: &str) -> Result<Option<SecretString>, SecretError> {
        let opts = PasswordOptions::new_generic_password(&KeychainStore::service_name(service), account);
        match generic_password(opts) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(|s| Some(SecretString::from(s)))
                .map_err(|_| SecretError::InvalidEncoding),
            Err(e) if e.code() == ITEM_NOT_FOUND => Ok(None),
            Err(e) => Err(backend(e)),
        }
    }

    pub(super) fn set(service: &str, account: &str, secret: &SecretString) -> Result<(), SecretError> {
        set_generic_password(
            &KeychainStore::service_name(service),
            account,
            secret.expose_secret().as_bytes(),
        )
        .map_err(backend)
    }

    pub(super) fn delete(service: &str, account: &str) -> Result<(), SecretError> {
        match delete_generic_password(&KeychainStore::service_name(service), account) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == ITEM_NOT_FOUND => Ok(()),
            Err(e) => Err(backend(e)),
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use secrecy::SecretString;

    use crate::SecretError;

    pub(super) fn get(_service: &str, _account: &str) -> Result<Option<SecretString>, SecretError> {
        Err(SecretError::Unavailable)
    }

    pub(super) fn set(_service: &str, _account: &str, _secret: &SecretString) -> Result<(), SecretError> {
        Err(SecretError::Unavailable)
    }

    pub(super) fn delete(_service: &str, _account: &str) -> Result<(), SecretError> {
        Err(SecretError::Unavailable)
    }
}

impl SecretStore for KeychainStore {
    fn get(&self, service: &str, account: &str) -> Result<Option<SecretString>, SecretError> {
        imp::get(service, account)
    }

    fn set(&self, service: &str, account: &str, secret: &SecretString) -> Result<(), SecretError> {
        imp::set(service, account, secret)
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), SecretError> {
        imp::delete(service, account)
    }
}

#[cfg(test)]
mod tests {
    // The real keychain is never touched from tests (it may prompt or mutate
    // the developer's login keychain); only pure helpers are exercised.
    use super::*;

    #[test]
    fn service_names_are_prefixed() {
        assert_eq!(KeychainStore::service_name("ssh"), "zenterm.ssh");
    }

    #[test]
    fn support_matches_platform() {
        assert_eq!(KeychainStore::is_supported(), cfg!(target_os = "macos"));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn unsupported_platforms_report_unavailable() {
        let k = KeychainStore::new();
        assert!(matches!(k.get("s", "a"), Err(SecretError::Unavailable)));
    }
}
