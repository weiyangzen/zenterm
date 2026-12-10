//! Strict OpenSSH `known_hosts` parsing and verification.
//!
//! Supported line forms: plain host lists (`a,b,*.lan`, `!neg`), `[host]:port`,
//! hashed hosts (`|1|base64(salt)|base64(hmac-sha1(salt, name))`) and the
//! `@revoked` marker. `@cert-authority` lines are ignored (host certificates
//! are verified by their underlying public key only). Malformed lines are
//! skipped, never trusted.

use crate::pattern::match_pattern_list;
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use hmac::{Hmac, Mac};
use russh::keys::{HashAlg, PublicKey, ssh_key::public::KeyData};
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

/// SHA-256 fingerprint in OpenSSH format: `SHA256:` + unpadded base64 of the
/// digest over the key's SSH wire encoding (identical to `ssh-keygen -lf`).
pub fn fingerprint_sha256(key: &PublicKey) -> String {
    match key.to_bytes() {
        Ok(wire) => format!("SHA256:{}", STANDARD_NO_PAD.encode(Sha256::digest(&wire))),
        // Encoding an already-parsed key cannot realistically fail; fall back to
        // ssh-key's own formatter, which uses the same definition.
        Err(_) => key.fingerprint(HashAlg::Sha256).to_string(),
    }
}

/// Outcome of checking a presented host key against `known_hosts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostKeyVerdict {
    /// A matching entry pins exactly this key.
    Trusted,
    /// No entry exists for this host/port.
    Unknown,
    /// Entries exist for this host/port but none pins the presented key.
    Mismatch {
        /// Fingerprint of the pinned key (same algorithm preferred).
        expected_fingerprint: String,
        /// Fingerprint of the key the server presented.
        presented_fingerprint: String,
    },
    /// The presented key is listed under `@revoked`.
    Revoked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Marker {
    None,
    Revoked,
}

#[derive(Clone, Debug)]
enum HostMatcher {
    Patterns(Vec<String>),
    Hashed { salt: Vec<u8>, hash: Vec<u8> },
}

impl HostMatcher {
    fn matches(&self, name: &str) -> bool {
        match self {
            HostMatcher::Patterns(p) => match_pattern_list(p.iter().map(String::as_str), name),
            HostMatcher::Hashed { salt, hash } => {
                let Ok(mut mac) = Hmac::<sha1::Sha1>::new_from_slice(salt) else {
                    return false;
                };
                mac.update(name.as_bytes());
                // Constant-time comparison.
                mac.verify_slice(hash).is_ok()
            }
        }
    }
}

#[derive(Clone, Debug)]
struct Entry {
    marker: Marker,
    hosts: HostMatcher,
    key: PublicKey,
}

/// A parsed `known_hosts` database.
#[derive(Clone, Debug, Default)]
pub struct KnownHosts {
    entries: Vec<Entry>,
}

/// The name OpenSSH looks up: `host` for port 22, `[host]:port` otherwise.
pub(crate) fn lookup_name(host: &str, port: u16) -> String {
    let host = host.to_ascii_lowercase();
    if port == 22 {
        host
    } else {
        format!("[{host}]:{port}")
    }
}

fn parse_hosts(field: &str) -> Option<HostMatcher> {
    if let Some(rest) = field.strip_prefix("|1|") {
        let (salt, hash) = rest.split_once('|')?;
        let salt = STANDARD.decode(salt).ok()?;
        let hash = STANDARD.decode(hash).ok()?;
        if hash.len() != 20 {
            return None;
        }
        return Some(HostMatcher::Hashed { salt, hash });
    }
    let patterns: Vec<String> = field
        .split(',')
        .filter(|p| !p.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    (!patterns.is_empty()).then_some(HostMatcher::Patterns(patterns))
}

fn parse_line(line: &str) -> Option<Entry> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let mut fields = line.split_whitespace();
    let mut first = fields.next()?;
    let marker = if let Some(m) = first.strip_prefix('@') {
        let marker = match m {
            "revoked" => Marker::Revoked,
            // cert-authority (and any unknown marker) is deliberately ignored.
            _ => return None,
        };
        first = fields.next()?;
        marker
    } else {
        Marker::None
    };
    let hosts = parse_hosts(first)?;
    let algo = fields.next()?;
    let blob = fields.next()?;
    let key = PublicKey::from_openssh(&format!("{algo} {blob}")).ok()?;
    if key.algorithm().as_str() != algo {
        return None;
    }
    Some(Entry { marker, hosts, key })
}

fn same_key(a: &PublicKey, b: &PublicKey) -> bool {
    let (ka, kb): (&KeyData, &KeyData) = (a.key_data(), b.key_data());
    ka == kb
}

impl KnownHosts {
    /// Load a `known_hosts` file. A missing file yields an empty database
    /// (every host is then [`HostKeyVerdict::Unknown`]); other I/O errors propagate.
    pub fn load(path: &Path) -> std::io::Result<KnownHosts> {
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(Self::parse(&text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    /// Parse `known_hosts` text. Malformed lines are skipped.
    pub fn parse(text: &str) -> KnownHosts {
        let entries = text
            .lines()
            .enumerate()
            .filter_map(|(i, l)| {
                let e = parse_line(l);
                if e.is_none() && !l.trim().is_empty() && !l.trim_start().starts_with('#') {
                    tracing::debug!(line = i + 1, "known_hosts: skipping unsupported line");
                }
                e
            })
            .collect();
        KnownHosts { entries }
    }

    /// Number of usable entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `true` if no usable entries were parsed.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Verify `key` presented by `host:port`.
    ///
    /// As in OpenSSH, `@revoked` lines are scoped by their host patterns (use
    /// `@revoked *` to revoke a key everywhere) and take precedence over any
    /// trust entry. Any pinned key for the host that differs from the presented
    /// one yields [`HostKeyVerdict::Mismatch`] (fail closed), even if its
    /// algorithm differs.
    pub fn verify(&self, host: &str, port: u16, key: &PublicKey) -> HostKeyVerdict {
        let name = lookup_name(host, port);
        if self
            .entries
            .iter()
            .any(|e| e.marker == Marker::Revoked && same_key(&e.key, key) && e.hosts.matches(&name))
        {
            return HostKeyVerdict::Revoked;
        }
        let mut expected: Option<&PublicKey> = None;
        for e in self
            .entries
            .iter()
            .filter(|e| e.marker == Marker::None && e.hosts.matches(&name))
        {
            if same_key(&e.key, key) {
                return HostKeyVerdict::Trusted;
            }
            let better = e.key.algorithm() == key.algorithm()
                && expected.is_none_or(|x| x.algorithm() != key.algorithm());
            if expected.is_none() || better {
                expected = Some(&e.key);
            }
        }
        match expected {
            Some(pinned) => HostKeyVerdict::Mismatch {
                expected_fingerprint: fingerprint_sha256(pinned),
                presented_fingerprint: fingerprint_sha256(key),
            },
            None => HostKeyVerdict::Unknown,
        }
    }

    /// Append a plain (unhashed) entry for `host:port` to the file at `path`,
    /// creating the file (`0600`) and its parent directory (`0700`) if needed.
    ///
    /// Hosts containing whitespace, pattern or list metacharacters are refused so a
    /// hostile host name can never inject extra `known_hosts` entries.
    pub fn append(path: &Path, host: &str, port: u16, key: &PublicKey) -> std::io::Result<()> {
        validate_host_for_append(host)?;
        let wire = key.to_bytes().map_err(std::io::Error::other)?;
        let line = format!(
            "{} {} {}\n",
            lookup_name(host, port),
            key.algorithm().as_str(),
            STANDARD.encode(wire)
        );
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            create_private_dir_all(parent)?;
        }
        let mut opts = std::fs::OpenOptions::new();
        opts.read(true).append(true).create(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(path)?;
        let meta = file.metadata()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o777 != 0o600 {
                file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
            }
        }
        #[cfg(windows)]
        {
            zenterm_secrets::fs_sec::set_private_file_permissions(path)?;
        }
        let len = meta.len();
        let mut buf = String::with_capacity(line.len() + 1);
        if len > 0 {
            let mut last = [0u8; 1];
            file.seek(SeekFrom::Start(len - 1))?;
            file.read_exact(&mut last)?;
            if last[0] != b'\n' {
                buf.push('\n');
            }
        }
        buf.push_str(&line);
        file.write_all(buf.as_bytes())?;
        file.sync_all()
    }
}

fn validate_host_for_append(host: &str) -> std::io::Result<()> {
    let bad = host.is_empty()
        || host.len() > 255
        || host.starts_with('|')
        || host.starts_with('@')
        || host
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || ",*?!#[]".contains(c));
    if bad {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "host name not allowed in known_hosts",
        ));
    }
    Ok(())
}

fn create_private_dir_all(dir: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        zenterm_secrets::fs_sec::ensure_private_dir(dir)
    }
    #[cfg(not(windows))]
    {
        let mut b = std::fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const K1: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIHREkbfA/C60gXoIfO/tGVc/ojdSNy/W0rPjo6L9wbeu";
    const K2: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAICPZan0RVP2R94dE07qs47EBdmIX2bquTUfVJPOipjpn";
    const K1_FP: &str = "SHA256:Hbn8e2vzVPDDHfSjmWQbLn4pYxNhdIx93LRtBH6Wq5o";
    const HASHED_K1: &str = "|1|WvecT2ikqDIFFYZtMeb4PBRNdjo=|jnwcaepRTslbl2hGzjJJbHp1tOc=";

    fn key(s: &str) -> PublicKey {
        PublicKey::from_openssh(s).unwrap()
    }

    #[test]
    fn fingerprint_matches_ssh_keygen_and_ssh_key() {
        assert_eq!(fingerprint_sha256(&key(K1)), K1_FP);
        let k2 = key(K2);
        assert_eq!(
            fingerprint_sha256(&k2),
            k2.fingerprint(HashAlg::Sha256).to_string()
        );
    }

    #[test]
    fn plain_lists_patterns_and_ports() {
        let kh = KnownHosts::parse(&format!(
            "a.lan,b.lan {K1}\n*.wild,!no.wild {K1}\n[c.lan]:2222 {K1}\n"
        ));
        assert_eq!(kh.verify("B.LAN", 22, &key(K1)), HostKeyVerdict::Trusted);
        assert_eq!(kh.verify("x.wild", 22, &key(K1)), HostKeyVerdict::Trusted);
        assert_eq!(kh.verify("no.wild", 22, &key(K1)), HostKeyVerdict::Unknown);
        assert_eq!(kh.verify("c.lan", 2222, &key(K1)), HostKeyVerdict::Trusted);
        assert_eq!(kh.verify("c.lan", 22, &key(K1)), HostKeyVerdict::Unknown);
        assert_eq!(kh.verify("a.lan", 2222, &key(K1)), HostKeyVerdict::Unknown);
    }

    #[test]
    fn hashed_hosts() {
        let kh = KnownHosts::parse(&format!("{HASHED_K1} {K1}\n"));
        assert_eq!(
            kh.verify("prod.example.com", 22, &key(K1)),
            HostKeyVerdict::Trusted
        );
        assert!(matches!(
            kh.verify("prod.example.com", 22, &key(K2)),
            HostKeyVerdict::Mismatch { .. }
        ));
        assert_eq!(
            kh.verify("other.example.com", 22, &key(K1)),
            HostKeyVerdict::Unknown
        );
    }

    #[test]
    fn mismatch_reports_both_fingerprints() {
        let kh = KnownHosts::parse(&format!("box {K1}\n"));
        match kh.verify("box", 22, &key(K2)) {
            HostKeyVerdict::Mismatch {
                expected_fingerprint,
                presented_fingerprint,
            } => {
                assert_eq!(expected_fingerprint, K1_FP);
                assert_eq!(presented_fingerprint, fingerprint_sha256(&key(K2)));
            }
            v => panic!("expected mismatch, got {v:?}"),
        }
    }

    #[test]
    fn revoked_is_host_scoped_and_wins() {
        let kh = KnownHosts::parse(&format!("@revoked * {K2}\nbox {K2}\n"));
        assert_eq!(kh.verify("box", 22, &key(K2)), HostKeyVerdict::Revoked);
        assert_eq!(kh.verify("elsewhere", 22, &key(K2)), HostKeyVerdict::Revoked);
        let scoped = KnownHosts::parse(&format!("@revoked bad.lan {K2}\nbox.lan {K1}\n"));
        assert_eq!(scoped.verify("bad.lan", 22, &key(K2)), HostKeyVerdict::Revoked);
        assert!(matches!(
            scoped.verify("box.lan", 22, &key(K2)),
            HostKeyVerdict::Mismatch { .. }
        ));
        assert_eq!(scoped.verify("new.lan", 22, &key(K2)), HostKeyVerdict::Unknown);
    }

    #[test]
    fn ignores_cert_authority_and_garbage() {
        let kh = KnownHosts::parse(&format!(
            "@cert-authority *.lan {K1}\n# c\n\ngarbage\nbox ssh-ed25519 !!!notbase64\nbox ssh-rsa {}\n",
            K1.split_whitespace().nth(1).unwrap()
        ));
        assert!(kh.is_empty(), "nothing usable: {kh:?}");
        assert_eq!(kh.verify("x.lan", 22, &key(K1)), HostKeyVerdict::Unknown);
    }

    #[test]
    fn append_creates_private_file_and_fixes_missing_newline() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("ssh").join("known_hosts");
        KnownHosts::append(&p, "fresh.lan", 22, &key(K1)).unwrap();
        std::fs::OpenOptions::new()
            .append(true)
            .open(&p)
            .unwrap()
            .write_all(b"# no newline")
            .unwrap();
        KnownHosts::append(&p, "Fresh2.lan", 2200, &key(K2)).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.ends_with('\n'));
        assert!(text.contains("\n[fresh2.lan]:2200 ssh-ed25519 "));
        let kh = KnownHosts::load(&p).unwrap();
        assert_eq!(kh.verify("fresh.lan", 22, &key(K1)), HostKeyVerdict::Trusted);
        assert_eq!(kh.verify("fresh2.lan", 2200, &key(K2)), HostKeyVerdict::Trusted);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn append_refuses_injection() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("known_hosts");
        for bad in ["a b", "a\nevil", "a,b", "*", "", "|1|x", "@revoked"] {
            assert!(KnownHosts::append(&p, bad, 22, &key(K1)).is_err(), "{bad:?}");
        }
        assert!(!p.exists());
    }

    #[test]
    fn load_missing_is_empty() {
        let d = tempfile::tempdir().unwrap();
        assert!(KnownHosts::load(&d.path().join("nope")).unwrap().is_empty());
    }
}
