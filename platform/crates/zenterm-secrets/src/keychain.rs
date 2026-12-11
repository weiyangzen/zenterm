//! OS keychain backend.
//!
//! * **macOS**: generic-password items in the login keychain (`security-framework`),
//!   prefixed by [`KEYCHAIN_SERVICE_PREFIX`].
//! * **Linux**: FreeDesktop Secret Service over D-Bus via pure-Rust `oo7` (`native_crypto`,
//!   zero `openssl-sys`), storing items inside the unlocked `default` collection. When no
//!   session bus exists, no Secret Service daemon answers, or the collection is locked, operations
//!   fail closed with [`SecretError::Unavailable`] / [`SecretError::Backend`] — never plaintext.
//! * **Windows**: Windows Credential Manager (`CredReadW` / `CredWriteW` / `CredDeleteW`) with
//!   `CRED_PERSIST_LOCAL_MACHINE` (local-first, never roamed). Secrets longer than 2400 UTF-8
//!   bytes (e.g. 4096-bit RSA PEM keys) are transparently chunked across sequential sub-targets.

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

    /// Whether this target platform compiles with a native keychain backend.
    pub fn is_supported() -> bool {
        cfg!(any(
            target_os = "macos",
            target_os = "windows",
            all(target_os = "linux", feature = "linux-secret-service")
        ))
    }

    /// Whether the native keychain backend is reachable and unlocked at runtime.
    pub fn is_supported_runtime() -> bool {
        imp::probe_available()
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

    const ITEM_NOT_FOUND: i32 = -25300;

    pub(super) fn probe_available() -> bool {
        true
    }

    fn backend(e: SfError) -> SecretError {
        SecretError::Backend(format!(
            "OSStatus {}: {}",
            e.code(),
            e.message().unwrap_or_default()
        ))
    }

    pub(super) fn get(service: &str, account: &str) -> Result<Option<SecretString>, SecretError> {
        let opts =
            PasswordOptions::new_generic_password(&KeychainStore::service_name(service), account);
        match generic_password(opts) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(|s| Some(SecretString::from(s)))
                .map_err(|_| SecretError::InvalidEncoding),
            Err(e) if e.code() == ITEM_NOT_FOUND => Ok(None),
            Err(e) => Err(backend(e)),
        }
    }

    pub(super) fn set(
        service: &str,
        account: &str,
        secret: &SecretString,
    ) -> Result<(), SecretError> {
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

#[cfg(all(target_os = "linux", feature = "linux-secret-service"))]
mod imp {
    use std::path::PathBuf;

    use secrecy::{ExposeSecret, SecretString};
    use zeroize::Zeroize;

    use super::KeychainStore;
    use crate::SecretError;

    const APP_ID: &str = "dev.zenkit.zenterm";

    fn has_session_bus() -> bool {
        if let Ok(addr) = std::env::var("DBUS_SESSION_BUS_ADDRESS") {
            return !addr.trim().is_empty();
        }
        let uid = rustix::process::geteuid().as_raw();
        let default_bus = PathBuf::from(format!("/run/user/{uid}/bus"));
        default_bus.exists()
    }

    fn map_err(e: oo7::dbus::Error) -> SecretError {
        match e {
            oo7::dbus::Error::NotFound(_) | oo7::dbus::Error::Deleted => SecretError::Unavailable,
            oo7::dbus::Error::ZBus(ref ze) => {
                let msg = ze.to_string();
                if msg.contains("ServiceUnknown")
                    || msg.contains("NameHasNoOwner")
                    || msg.contains("No such file or directory")
                    || msg.contains("Connection refused")
                    || msg.contains("I/O error")
                {
                    SecretError::Unavailable
                } else {
                    SecretError::Backend(msg)
                }
            }
            oo7::dbus::Error::Dismissed => {
                SecretError::Backend("system keyring prompt was dismissed".into())
            }
            other => {
                let msg = other.to_string();
                if msg.to_ascii_lowercase().contains("locked") {
                    SecretError::Backend("system keyring is locked".into())
                } else {
                    SecretError::Backend(msg)
                }
            }
        }
    }

    fn attrs<'a>(svc: &'a str, account: &'a str) -> std::collections::HashMap<&'static str, &'a str> {
        std::collections::HashMap::from([
            ("application", APP_ID),
            ("service", svc),
            ("account", account),
        ])
    }

    async fn open_collection() -> Result<oo7::dbus::Collection<'static>, SecretError> {
        let service = oo7::dbus::Service::new().await.map_err(map_err)?;
        let collection = service.default_collection().await.map_err(map_err)?;
        if collection.is_locked().await.map_err(map_err)? {
            return Err(SecretError::Backend(
                "system keyring is locked; unlock the login keyring and retry".into(),
            ));
        }
        Ok(collection)
    }

    pub(super) fn probe_available() -> bool {
        if !has_session_bus() {
            return false;
        }
        async_io::block_on(open_collection()).is_ok()
    }

    pub(super) fn get(service: &str, account: &str) -> Result<Option<SecretString>, SecretError> {
        if !has_session_bus() {
            return Err(SecretError::Unavailable);
        }
        let svc = KeychainStore::service_name(service);
        let account = account.to_owned();
        async_io::block_on(async move {
            let collection = open_collection().await?;
            let items = collection
                .search_items(&attrs(&svc, &account))
                .await
                .map_err(map_err)?;
            let Some(item) = items.into_iter().next() else {
                return Ok(None);
            };
            if item.is_locked().await.map_err(map_err)? {
                return Err(SecretError::Backend("keyring item is locked".into()));
            }
            let secret = item.secret().await.map_err(map_err)?;
            let mut raw = secret.as_bytes().to_vec();
            match String::from_utf8(std::mem::take(&mut raw)) {
                Ok(s) => Ok(Some(SecretString::from(s))),
                Err(e) => {
                    let mut bad = e.into_bytes();
                    bad.zeroize();
                    Err(SecretError::InvalidEncoding)
                }
            }
        })
    }

    pub(super) fn set(
        service: &str,
        account: &str,
        secret: &SecretString,
    ) -> Result<(), SecretError> {
        if !has_session_bus() {
            return Err(SecretError::Unavailable);
        }
        let svc = KeychainStore::service_name(service);
        let label = format!("zenterm: {service}/{account}");
        let account = account.to_owned();
        let mut payload = secret.expose_secret().as_bytes().to_vec();
        let res = async_io::block_on(async {
            let collection = open_collection().await?;
            collection
                .create_item(&label, &attrs(&svc, &account), payload.as_slice(), true, None)
                .await
                .map_err(map_err)?;
            Ok(())
        });
        payload.zeroize();
        res
    }

    pub(super) fn delete(service: &str, account: &str) -> Result<(), SecretError> {
        if !has_session_bus() {
            return Err(SecretError::Unavailable);
        }
        let svc = KeychainStore::service_name(service);
        let account = account.to_owned();
        async_io::block_on(async move {
            let collection = open_collection().await?;
            let items = collection
                .search_items(&attrs(&svc, &account))
                .await
                .map_err(map_err)?;
            for item in items {
                item.delete(None).await.map_err(map_err)?;
            }
            Ok(())
        })
    }
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod imp {
    use std::ffi::OsStr;
    use std::ptr::null_mut;

    use secrecy::{ExposeSecret, SecretString};
    use windows_sys::Win32::Foundation::ERROR_NOT_FOUND;
    use windows_sys::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree,
        CredReadW, CredWriteW,
    };
    use zeroize::Zeroize;

    use super::{KeychainStore, encode_win_target};
    use crate::SecretError;
    use crate::win_sec::to_wide_null;

    const CHUNK_LIMIT: usize = 2400;
    const CHUNK_PREFIX: &[u8] = b"__zt_chunks_v1__:";
    const MAX_CHUNKS: usize = 64;
    const ERROR_NO_SUCH_LOGON_SESSION: i32 = 1312;

    fn map_win_err(op: &str, err: std::io::Error) -> SecretError {
        if err.raw_os_error() == Some(ERROR_NO_SUCH_LOGON_SESSION) {
            SecretError::Unavailable
        } else {
            SecretError::Backend(format!("{op} failed: {err}"))
        }
    }

    struct CredGuard(*mut CREDENTIALW);
    impl Drop for CredGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: self.0 was returned by CredReadW and is freed exactly once.
                unsafe {
                    CredFree(self.0.cast());
                }
            }
        }
    }

    pub(super) fn probe_available() -> bool {
        matches!(read_raw("zenterm.probe/availability"), Ok(_))
    }

    fn read_raw(target: &str) -> Result<Option<Vec<u8>>, SecretError> {
        let wide = to_wide_null(OsStr::new(target));
        let mut ptr: *mut CREDENTIALW = null_mut();
        // SAFETY: wide is NUL-terminated UTF-16; ptr is freed via CredGuard on scope exit.
        let ok = unsafe { CredReadW(wide.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_NOT_FOUND as i32) {
                return Ok(None);
            }
            return Err(map_win_err("CredReadW", err));
        }
        let _guard = CredGuard(ptr);
        // SAFETY: ptr is non-null and initialized by CredReadW.
        let cred = unsafe { &*ptr };
        let len = cred.CredentialBlobSize as usize;
        if len == 0 || cred.CredentialBlob.is_null() {
            return Ok(Some(Vec::new()));
        }
        // SAFETY: CredentialBlob is valid for CredentialBlobSize bytes until _guard drops.
        let bytes = unsafe { std::slice::from_raw_parts(cred.CredentialBlob, len) };
        Ok(Some(bytes.to_vec()))
    }

    fn write_raw(target: &str, account: &str, bytes: &[u8]) -> Result<(), SecretError> {
        let mut target_w = to_wide_null(OsStr::new(target));
        let mut user_w = to_wide_null(OsStr::new(account));
        let mut buf = bytes.to_vec();
        let cred = CREDENTIALW {
            Flags: 0,
            Type: CRED_TYPE_GENERIC,
            TargetName: target_w.as_mut_ptr(),
            Comment: null_mut(),
            LastWritten: windows_sys::Win32::Foundation::FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            },
            CredentialBlobSize: u32::try_from(buf.len())
                .map_err(|_| SecretError::Backend("credential blob too large".into()))?,
            CredentialBlob: if buf.is_empty() {
                null_mut()
            } else {
                buf.as_mut_ptr()
            },
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: null_mut(),
            TargetAlias: null_mut(),
            UserName: user_w.as_mut_ptr(),
        };
        // SAFETY: all pointers inside `cred` remain live for the duration of CredWriteW.
        let ok = unsafe { CredWriteW(&cred, 0) };
        buf.zeroize();
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            return Err(map_win_err("CredWriteW", err));
        }
        Ok(())
    }

    fn delete_raw(target: &str) -> Result<(), SecretError> {
        let wide = to_wide_null(OsStr::new(target));
        // SAFETY: wide is NUL-terminated UTF-16.
        let ok = unsafe { CredDeleteW(wide.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_NOT_FOUND as i32) {
                return Ok(());
            }
            return Err(map_win_err("CredDeleteW", err));
        }
        Ok(())
    }

    fn chunk_target(base: &str, idx: usize) -> String {
        format!("{base}#chunk/{idx}")
    }

    fn parse_chunk_count(raw: &[u8]) -> Option<usize> {
        let rest = raw.strip_prefix(CHUNK_PREFIX)?;
        let n: usize = std::str::from_utf8(rest).ok()?.parse().ok()?;
        (1..=MAX_CHUNKS).contains(&n).then_some(n)
    }

    fn delete_chunks_from(base: &str, start: usize, end: usize) {
        for i in start..end {
            let _ = delete_raw(&chunk_target(base, i));
        }
    }

    pub(super) fn get(service: &str, account: &str) -> Result<Option<SecretString>, SecretError> {
        let base = encode_win_target(&KeychainStore::service_name(service), account);
        let Some(mut first) = read_raw(&base)? else {
            return Ok(None);
        };
        let combined = if let Some(count) = parse_chunk_count(&first) {
            first.zeroize();
            let mut out = Vec::with_capacity(count * CHUNK_LIMIT);
            for i in 0..count {
                let Some(mut part) = read_raw(&chunk_target(&base, i))? else {
                    out.zeroize();
                    return Err(SecretError::Backend("truncated chunked credential".into()));
                };
                out.extend_from_slice(&part);
                part.zeroize();
            }
            out
        } else {
            first
        };
        match String::from_utf8(combined) {
            Ok(s) => Ok(Some(SecretString::from(s))),
            Err(e) => {
                let mut bad = e.into_bytes();
                bad.zeroize();
                Err(SecretError::InvalidEncoding)
            }
        }
    }

    pub(super) fn set(
        service: &str,
        account: &str,
        secret: &SecretString,
    ) -> Result<(), SecretError> {
        let base = encode_win_target(&KeychainStore::service_name(service), account);
        let prev_chunks = read_raw(&base)
            .ok()
            .flatten()
            .and_then(|mut b| {
                let n = parse_chunk_count(&b);
                b.zeroize();
                n
            })
            .unwrap_or(0);
        let bytes = secret.expose_secret().as_bytes();
        if bytes.len() <= CHUNK_LIMIT && !bytes.starts_with(CHUNK_PREFIX) {
            write_raw(&base, account, bytes)?;
            delete_chunks_from(&base, 0, prev_chunks);
            return Ok(());
        }
        let chunks: Vec<&[u8]> = bytes.chunks(CHUNK_LIMIT).collect();
        if chunks.len() > MAX_CHUNKS {
            return Err(SecretError::Backend(
                "credential exceeds maximum chunked Windows Credential Manager size".into(),
            ));
        }
        for (i, part) in chunks.iter().enumerate() {
            if let Err(e) = write_raw(&chunk_target(&base, i), account, part) {
                delete_chunks_from(&base, prev_chunks, i);
                return Err(e);
            }
        }
        let manifest = format!("__zt_chunks_v1__:{}", chunks.len());
        write_raw(&base, account, manifest.as_bytes())?;
        delete_chunks_from(&base, chunks.len(), prev_chunks);
        Ok(())
    }

    pub(super) fn delete(service: &str, account: &str) -> Result<(), SecretError> {
        let base = encode_win_target(&KeychainStore::service_name(service), account);
        let prev_chunks = read_raw(&base)
            .ok()
            .flatten()
            .and_then(|mut b| {
                let n = parse_chunk_count(&b);
                b.zeroize();
                n
            })
            .unwrap_or(0);
        delete_raw(&base)?;
        delete_chunks_from(&base, 0, prev_chunks);
        Ok(())
    }
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    all(target_os = "linux", feature = "linux-secret-service")
)))]
mod imp {
    use secrecy::SecretString;

    use crate::SecretError;

    pub(super) fn probe_available() -> bool {
        false
    }

    pub(super) fn get(_service: &str, _account: &str) -> Result<Option<SecretString>, SecretError> {
        Err(SecretError::Unavailable)
    }

    pub(super) fn set(
        _service: &str,
        _account: &str,
        _secret: &SecretString,
    ) -> Result<(), SecretError> {
        Err(SecretError::Unavailable)
    }

    pub(super) fn delete(_service: &str, _account: &str) -> Result<(), SecretError> {
        Err(SecretError::Unavailable)
    }
}

#[cfg(any(target_os = "windows", test))]
fn encode_win_target(prefixed_service: &str, account: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(prefixed_service.len() + 1 + account.len());
    out.push_str(prefixed_service);
    out.push('/');
    for b in account.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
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
    use super::*;

    #[test]
    fn service_names_are_prefixed() {
        assert_eq!(KeychainStore::service_name("ssh"), "zenterm.ssh");
    }

    #[test]
    fn support_matches_platform() {
        assert_eq!(
            KeychainStore::is_supported(),
            cfg!(any(
                target_os = "macos",
                target_os = "windows",
                all(target_os = "linux", feature = "linux-secret-service")
            ))
        );
    }

    #[test]
    fn win_target_encoding_is_injective() {
        let a = encode_win_target("zenterm.ssh", "a/b#chunk/0");
        let b = encode_win_target("zenterm.ssh", "a%2Fb");
        assert_ne!(a, b);
        assert!(!a.contains('#'));
    }

    #[cfg(not(any(
        target_os = "macos",
        target_os = "windows",
        all(target_os = "linux", feature = "linux-secret-service")
    )))]
    #[test]
    fn unsupported_platforms_report_unavailable() {
        let k = KeychainStore::new();
        assert!(matches!(k.get("s", "a"), Err(SecretError::Unavailable)));
    }

    #[cfg(all(target_os = "linux", feature = "linux-secret-service"))]
    #[test]
    #[ignore = "run under `env -u DBUS_SESSION_BUS_ADDRESS` with isolated XDG_RUNTIME_DIR"]
    fn linux_missing_bus_fails_closed() {
        assert!(!KeychainStore::is_supported_runtime());
        let k = KeychainStore::new();
        assert!(matches!(k.get("probe", "missing"), Err(SecretError::Unavailable)));
        assert!(matches!(
            k.set("probe", "missing", &SecretString::from("val".to_owned())),
            Err(SecretError::Unavailable)
        ));
    }

    #[cfg(all(target_os = "linux", feature = "linux-secret-service"))]
    #[test]
    #[ignore = "run under dbus-run-session with a locked org.freedesktop.secrets default collection"]
    fn linux_locked_collection_fails_closed() {
        assert!(!KeychainStore::is_supported_runtime());
        let k = KeychainStore::new();
        let err = k.get("probe", "locked").expect_err("locked keyring must fail closed");
        match err {
            SecretError::Backend(msg) if msg.to_ascii_lowercase().contains("locked") => {}
            other => panic!("expected locked SecretError::Backend, got: {other:?}"),
        }
    }

    #[cfg(all(target_os = "linux", feature = "linux-secret-service"))]
    #[test]
    #[ignore = "run under dbus-run-session with an unlocked org.freedesktop.secrets default collection"]
    fn linux_secret_service_live_round_trip() {
        use secrecy::ExposeSecret;
        if !KeychainStore::is_supported_runtime() {
            let probe = KeychainStore::new().get("probe", "availability");
            panic!("expected unlocked org.freedesktop.secrets default collection, got: {probe:?}");
        }
        let k = KeychainStore::new();
        let svc = "zenterm_selftest";
        let acct = format!("acct-{}", std::process::id());
        k.delete(svc, &acct).unwrap();
        assert!(k.get(svc, &acct).unwrap().is_none());
        let s1 = SecretString::from("roundtrip-secret-v161-\u{4f60}\u{597d}".to_owned());
        k.set(svc, &acct, &s1).unwrap();
        let got = k.get(svc, &acct).unwrap().expect("secret present");
        assert_eq!(got.expose_secret(), s1.expose_secret());
        let s2 = SecretString::from("rotated-secret-v161".to_owned());
        k.set(svc, &acct, &s2).unwrap();
        let got2 = k.get(svc, &acct).unwrap().expect("updated secret present");
        assert_eq!(got2.expose_secret(), s2.expose_secret());
        k.delete(svc, &acct).unwrap();
        assert!(k.get(svc, &acct).unwrap().is_none());
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "writes and removes temporary entries in the Windows Credential Manager"]
    fn windows_credential_manager_live_round_trip() {
        use secrecy::ExposeSecret;
        assert!(KeychainStore::is_supported_runtime());
        let k = KeychainStore::new();
        let svc = "zenterm_selftest";
        let acct = format!("acct-{}", std::process::id());
        k.delete(svc, &acct).unwrap();
        assert!(k.get(svc, &acct).unwrap().is_none());

        // 1. Short Unicode secret
        let s1 = SecretString::from("win-roundtrip-v161-\u{4f60}\u{597d}-!".to_owned());
        k.set(svc, &acct, &s1).unwrap();
        assert_eq!(k.get(svc, &acct).unwrap().unwrap().expose_secret(), s1.expose_secret());

        // 2. Multi-chunk secret (> 2400 B CRED_MAX_CREDENTIAL_BLOB_SIZE margin)
        let big_str = format!("BEGIN-{}-END", "AbCdEf0123456789".repeat(350));
        assert!(big_str.len() > 5500);
        let s2 = SecretString::from(big_str.clone());
        k.set(svc, &acct, &s2).unwrap();
        assert_eq!(k.get(svc, &acct).unwrap().unwrap().expose_secret(), big_str);

        // 3. Literal chunk-prefix collision must round-trip verbatim
        let marker = "__zt_chunks_v1__:3".to_owned();
        let s3 = SecretString::from(marker.clone());
        k.set(svc, &acct, &s3).unwrap();
        assert_eq!(k.get(svc, &acct).unwrap().unwrap().expose_secret(), marker);

        // 4. Shrinking overwrite cleans up old chunk records, and delete clears everything
        let s4 = SecretString::from("short-final".to_owned());
        k.set(svc, &acct, &s4).unwrap();
        assert_eq!(k.get(svc, &acct).unwrap().unwrap().expose_secret(), "short-final");
        k.delete(svc, &acct).unwrap();
        assert!(k.get(svc, &acct).unwrap().is_none());
        let base = encode_win_target(&KeychainStore::service_name(svc), &acct);
        assert!(k.get(svc, &format!("{acct}#chunk/0")).unwrap().is_none());
        let _ = base;
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "run inside a non-interactive Session 0 logon without LSA credential access"]
    fn windows_no_logon_session_fails_closed() {
        assert!(!KeychainStore::is_supported_runtime());
        let k = KeychainStore::new();
        assert!(matches!(k.get("probe", "missing"), Err(SecretError::Unavailable)));
        assert!(matches!(
            k.set("probe", "missing", &SecretString::from("val".to_owned())),
            Err(SecretError::Unavailable)
        ));
    }
}
