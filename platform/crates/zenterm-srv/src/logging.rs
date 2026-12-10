//! Owner-only, secret-redacting file logging for the daemon.
//!
//! Every formatted log line passes through [`scrub`] before it reaches disk:
//!
//! 1. every secret registered in the [`SecretRegistry`] (e.g. a password the user typed into
//!    an SSH prompt) is replaced by `***` via [`zenterm_secrets::redact`];
//! 2. well-known credential shapes (PEM private keys, `password=…`, GitHub / OpenAI style
//!    tokens, AWS access key ids) are masked as defence in depth.
//!
//! The log file is created `0600` (and tightened to `0600` if it already existed looser).

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, LazyLock};

use anyhow::Context;
use parking_lot::{Mutex, RwLock};
use regex::Regex;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;
use zenterm_secrets::{REDACTED, SecretString};

/// Log file name inside the data dir.
pub const LOG_FILE: &str = "srv.log";
/// Environment variable holding an `EnvFilter` directive (default `info`).
pub const ENV_LOG: &str = "ZENTERM_LOG";

/// Known secret values that must never be written to logs. Cheap to clone (shared).
#[derive(Clone, Default)]
pub struct SecretRegistry {
    secrets: Arc<RwLock<Vec<SecretString>>>,
}

impl std::fmt::Debug for SecretRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretRegistry")
            .field("len", &self.secrets.read().len())
            .finish()
    }
}

impl SecretRegistry {
    /// Empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a secret; every later log line containing it is redacted. Empty and already
    /// registered values are ignored.
    pub fn register(&self, secret: SecretString) {
        use zenterm_secrets::ExposeSecret;
        let mut guard = self.secrets.write();
        let value = secret.expose_secret();
        if value.is_empty() || guard.iter().any(|s| s.expose_secret() == value) {
            return;
        }
        guard.push(secret);
    }

    /// Number of registered secrets.
    pub fn len(&self) -> usize {
        self.secrets.read().len()
    }

    /// Whether no secret is registered.
    pub fn is_empty(&self) -> bool {
        self.secrets.read().is_empty()
    }

    /// `text` with every registered secret replaced by `***`.
    pub fn redact(&self, text: &str) -> String {
        let guard = self.secrets.read();
        if guard.is_empty() {
            return text.to_owned();
        }
        let refs: Vec<&SecretString> = guard.iter().collect();
        zenterm_secrets::redact(text, &refs)
    }
}

/// `(pattern, replacement)` pairs for credential shapes. Replacements keep at most three
/// non-space characters after a `password=` style separator so the masked line no longer
/// looks like a credential.
const PATTERNS: &[(&str, &str)] = &[
    (
        r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|\z)",
        "[private key redacted]",
    ),
    (
        r#"(?i)\b(password|passwd|passphrase|secret|token|api[_-]?key)("?\s*[:=]\s*)(?:"[^"]*"|'[^']*'|[^\s,;}]+)"#,
        "${1}${2}***",
    ),
    (r"\bgh[pousr]_[A-Za-z0-9]{20,}", "gh*_***"),
    (r"\bsk-[A-Za-z0-9_-]{16,}", "sk-***"),
    (r"\bAKIA[0-9A-Z]{16}\b", "AKIA***"),
];

static SCRUBBERS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    PATTERNS
        .iter()
        .filter_map(|(p, r)| Regex::new(p).ok().map(|re| (re, *r)))
        .collect()
});

/// Masks registered secrets and well-known credential shapes in `text`.
pub fn scrub(text: &str, registry: &SecretRegistry) -> String {
    let mut out = registry.redact(text);
    for (re, replacement) in SCRUBBERS.iter() {
        if re.is_match(&out) {
            out = re.replace_all(&out, *replacement).into_owned();
        }
    }
    out
}

/// Opens (creating if needed) `path` for appending with mode `0600`; an existing file with
/// looser permissions is tightened. The parent directory must already exist.
pub fn open_log_file(path: &Path) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = file.metadata()?.permissions().mode() & 0o777;
        if mode != 0o600 {
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
    }
    #[cfg(windows)]
    {
        zenterm_secrets::fs_sec::set_private_file_permissions(path)?;
    }
    Ok(file)
}

/// A [`MakeWriter`] that scrubs every formatted event before appending it to a file.
#[derive(Clone)]
pub struct RedactingMakeWriter {
    file: Arc<Mutex<File>>,
    registry: SecretRegistry,
}

impl std::fmt::Debug for RedactingMakeWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RedactingMakeWriter").finish_non_exhaustive()
    }
}

impl RedactingMakeWriter {
    /// Writes to `file`, redacting with `registry`.
    pub fn new(file: File, registry: SecretRegistry) -> Self {
        Self {
            file: Arc::new(Mutex::new(file)),
            registry,
        }
    }
}

/// Per-event writer produced by [`RedactingMakeWriter`].
pub struct RedactingWriter<'a> {
    inner: &'a RedactingMakeWriter,
}

impl Write for RedactingWriter<'_> {
    /// `tracing-subscriber` hands over one fully formatted event per call, so secrets are never
    /// split across writes. Reports the whole input as consumed.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        let clean = scrub(&text, &self.inner.registry);
        self.inner.file.lock().write_all(clean.as_bytes())?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.file.lock().flush()
    }
}

impl<'a> MakeWriter<'a> for RedactingMakeWriter {
    type Writer = RedactingWriter<'a>;

    fn make_writer(&'a self) -> Self::Writer {
        RedactingWriter { inner: self }
    }
}

/// Installs the global `tracing` subscriber writing scrubbed, ANSI-free lines to `path`
/// (`0600`). The filter comes from [`ENV_LOG`] (default `info`).
pub fn init_file_logging(path: &Path, registry: SecretRegistry) -> anyhow::Result<()> {
    let file = open_log_file(path).with_context(|| format!("open log file {}", path.display()))?;
    let filter = EnvFilter::try_from_env(ENV_LOG).unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(RedactingMakeWriter::new(file, registry))
        .try_init()
        .map_err(|e| anyhow::anyhow!("install log subscriber: {e}"))
}

/// The placeholder used for redacted material.
pub const fn placeholder() -> &'static str {
    REDACTED
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_compiles() {
        assert_eq!(SCRUBBERS.len(), PATTERNS.len());
    }

    #[test]
    fn registered_secrets_are_redacted() {
        let reg = SecretRegistry::new();
        reg.register(SecretString::from("hunter2-very-secret"));
        let out = scrub("login ok with hunter2-very-secret!", &reg);
        assert_eq!(out, "login ok with ***!");
        assert_eq!(reg.len(), 1);
    }

    #[test]
    fn credential_shapes_are_masked() {
        let reg = SecretRegistry::new();
        let cases = [
            "password=letmein123",
            "Password: \"correct horse\"",
            r#"{"token":"abcdef0123456789"}"#,
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "sk-ABCDEFGHIJKLMNOPQRSTUVWX",
            "AKIAABCDEFGHIJKLMNOP",
            "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END OPENSSH PRIVATE KEY-----",
        ];
        let leaks = [
            "letmein123",
            "correct horse",
            "abcdef0123456789",
            "qrstuvwxyz",
            "MNOPQRSTUVWX",
            "ABCDEFGHIJKLMNOP",
            "AAAA",
        ];
        for (case, leak) in cases.iter().zip(leaks) {
            let out = scrub(case, &reg);
            assert!(!out.contains(leak), "{case:?} -> {out:?}");
        }
        let pw = Regex::new(r"(?i)password\s*[:=]\s*\S{4,}").ok();
        assert!(pw.is_some_and(|re| !re.is_match(&scrub("password = \"abcd efgh\"", &reg))));
    }

    #[test]
    fn plain_text_is_untouched() {
        let reg = SecretRegistry::new();
        let line = "rpc server listening path=/tmp/x/srv.sock expected_uid=501";
        assert_eq!(scrub(line, &reg), line);
    }

    #[test]
    fn log_file_is_owner_only_and_writer_redacts() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(LOG_FILE);
        std::fs::write(&path, b"").expect("seed");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("chmod");
        }
        let file = open_log_file(&path).expect("open");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        let reg = SecretRegistry::new();
        reg.register(SecretString::from("s3cr3t-value"));
        let mw = RedactingMakeWriter::new(file, reg);
        let mut w = mw.make_writer();
        let input = b"user typed s3cr3t-value password=abcdefg\n";
        assert_eq!(w.write(input).expect("write"), input.len());
        w.flush().expect("flush");
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(
            !text.contains("s3cr3t-value") && !text.contains("abcdefg"),
            "{text}"
        );
        assert!(text.contains(placeholder()));
    }
}
