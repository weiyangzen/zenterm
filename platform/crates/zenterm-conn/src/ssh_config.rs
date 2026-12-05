//! Minimal `ssh_config(5)` resolver: `Host` / `HostName` / `User` / `Port` /
//! `IdentityFile` with OpenSSH "first obtained value wins" semantics and
//! `*`/`?`/`!` host patterns. `Match` blocks other than `Match all` are skipped
//! (never applied), `Include` is not followed.

use crate::pattern::match_pattern_list;
use std::path::{Path, PathBuf};
use zenterm_view_api::ConnectionRef;

/// A fully resolved SSH destination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshTarget {
    /// The alias the user typed (matched against `Host` patterns).
    pub host: String,
    /// The real host name / address to connect to (`HostName`, default `host`).
    pub hostname: String,
    /// Remote user (`User`, default: local user name).
    pub user: String,
    /// TCP port (`Port`, default 22).
    pub port: u16,
    /// Identity files in configuration order, `~` and `%` tokens expanded.
    pub identity_files: Vec<PathBuf>,
}

impl SshTarget {
    /// A target with OpenSSH defaults and no configuration applied.
    pub fn new(host: impl Into<String>) -> Self {
        let host = host.into();
        Self {
            hostname: host.clone(),
            host,
            user: local_user(),
            port: 22,
            identity_files: Vec::new(),
        }
    }

    /// The shared connection identity for this target.
    pub fn connection_ref(&self) -> ConnectionRef {
        ConnectionRef::Ssh {
            user: (!self.user.is_empty()).then(|| self.user.clone()),
            host: self.host.clone(),
            port: (self.port != 22).then_some(self.port),
        }
    }
}

fn local_user() -> String {
    ["USER", "LOGNAME", "USERNAME"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()))
        .unwrap_or_default()
}

/// Split a config line into whitespace-separated arguments, honouring double
/// quotes and stopping at an unquoted `#` that starts an argument.
fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut have = false;
    for c in s.chars() {
        match c {
            '"' => {
                in_quotes = !in_quotes;
                have = true;
            }
            '#' if !in_quotes && !have => break,
            c if c.is_whitespace() && !in_quotes => {
                if have {
                    out.push(std::mem::take(&mut cur));
                    have = false;
                }
            }
            c => {
                cur.push(c);
                have = true;
            }
        }
    }
    if have {
        out.push(cur);
    }
    out
}

/// Split `Keyword args` / `Keyword=args`.
fn split_keyword(line: &str) -> Option<(String, &str)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let end = line
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(line.len());
    let (kw, rest) = line.split_at(end);
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=').unwrap_or(rest).trim_start();
    Some((kw.to_ascii_lowercase(), rest))
}

/// Resolve `host` against ssh_config `text`.
pub fn parse_ssh_config(text: &str, host: &str) -> SshTarget {
    let mut hostname: Option<String> = None;
    let mut user: Option<String> = None;
    let mut port: Option<u16> = None;
    let mut identity_raw: Vec<String> = Vec::new();
    // Options before the first Host/Match apply to every host.
    let mut active = true;
    for (lineno, line) in text.lines().enumerate() {
        let Some((kw, rest)) = split_keyword(line) else {
            continue;
        };
        let args = split_args(rest);
        match kw.as_str() {
            "host" => active = match_pattern_list(args.iter().map(String::as_str), host),
            "match" => {
                active = args.len() == 1 && args[0].eq_ignore_ascii_case("all");
                if !active {
                    tracing::debug!(line = lineno + 1, "ssh_config: Match block skipped");
                }
            }
            _ if !active => {}
            "hostname" => {
                if hostname.is_none() {
                    hostname = args.into_iter().next();
                }
            }
            "user" => {
                if user.is_none() {
                    user = args.into_iter().next();
                }
            }
            "port" => {
                if port.is_none() {
                    match args.first().map(|p| p.parse::<u16>()) {
                        Some(Ok(p)) if p != 0 => port = Some(p),
                        _ => tracing::warn!(line = lineno + 1, "ssh_config: invalid Port ignored"),
                    }
                }
            }
            "identityfile" => identity_raw.extend(args.into_iter().take(1)),
            _ => {}
        }
    }
    let mut t = SshTarget::new(host);
    if let Some(h) = hostname {
        t.hostname = expand_tokens(&h, host, host, &t.user, 22);
    }
    if let Some(u) = user {
        t.user = u;
    }
    if let Some(p) = port {
        t.port = p;
    }
    t.identity_files = identity_raw
        .iter()
        .map(|f| PathBuf::from(expand_tokens(f, host, &t.hostname, &t.user, t.port)))
        .collect();
    t
}

/// Read and resolve an ssh_config file. A missing file yields defaults.
pub fn load_ssh_config(path: &Path, host: &str) -> std::io::Result<SshTarget> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(parse_ssh_config(&text, host)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(SshTarget::new(host)),
        Err(e) => Err(e),
    }
}

/// Expand a leading `~` and the `%%`, `%d`, `%h`, `%n`, `%p`, `%r`, `%u` tokens.
fn expand_tokens(s: &str, alias: &str, hostname: &str, remote_user: &str, port: u16) -> String {
    let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
    let mut out = String::with_capacity(s.len());
    let rest = match (s.strip_prefix('~'), &home) {
        (Some(r), Some(h)) if r.is_empty() || r.starts_with('/') => {
            out.push_str(h);
            r
        }
        _ => s,
    };
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('%') => out.push('%'),
            Some('d') => out.push_str(home.as_deref().unwrap_or("~")),
            Some('h') => out.push_str(hostname),
            Some('n') => out.push_str(alias),
            Some('p') => out.push_str(&port.to_string()),
            Some('r') => out.push_str(remote_user),
            Some('u') => out.push_str(&local_user()),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_obtained_value_wins() {
        let cfg = "User global\nHost *\n  User star\n  Port 2200\nHost prod\n  HostName 10.0.0.5\n  User alice\n  Port 2222\n";
        let t = parse_ssh_config(cfg, "prod");
        assert_eq!(t.user, "global");
        assert_eq!(t.port, 2200);
        assert_eq!(t.hostname, "10.0.0.5");
    }

    #[test]
    fn specific_before_wildcard() {
        let cfg = "Host prod\n  HostName 10.0.0.5\n  User alice\n  Port 2222\n  IdentityFile ~/.ssh/id_prod\nHost *\n  User def\n  IdentityFile ~/.ssh/id_def\n";
        let t = parse_ssh_config(cfg, "prod");
        assert_eq!(
            (t.hostname.as_str(), t.user.as_str(), t.port),
            ("10.0.0.5", "alice", 2222)
        );
        assert_eq!(t.identity_files.len(), 2, "IdentityFile accumulates");
        assert!(t.identity_files[0].to_string_lossy().ends_with(".ssh/id_prod"));
        assert!(!t.identity_files[0].to_string_lossy().starts_with('~'));
        let o = parse_ssh_config(cfg, "other");
        assert_eq!(
            (o.hostname.as_str(), o.user.as_str(), o.port),
            ("other", "def", 22)
        );
    }

    #[test]
    fn syntax_variants() {
        let cfg = "# comment\nHOST web* !web-bad\n\tHostName=%h.internal\n  user = \"bob smith\"  # trailing\n  Port=abc\nMatch host foo\n  User matched\n";
        let t = parse_ssh_config(cfg, "web1");
        assert_eq!(t.hostname, "web1.internal");
        assert_eq!(t.user, "bob smith");
        assert_eq!(t.port, 22, "invalid port ignored");
        let bad = parse_ssh_config(cfg, "web-bad");
        assert_eq!(bad.hostname, "web-bad");
        assert_ne!(bad.user, "matched", "Match blocks are not applied");
    }

    #[test]
    fn token_expansion() {
        let cfg = "Host h\n  HostName real\n  User u\n  Port 2022\n  IdentityFile /keys/%n-%h-%r-%p-%%\n";
        let t = parse_ssh_config(cfg, "h");
        assert_eq!(t.identity_files, vec![PathBuf::from("/keys/h-real-u-2022-%")]);
    }

    #[test]
    fn connection_ref_shape() {
        let mut t = SshTarget::new("box");
        t.user = "me".into();
        t.port = 2222;
        assert_eq!(
            t.connection_ref(),
            ConnectionRef::Ssh {
                user: Some("me".into()),
                host: "box".into(),
                port: Some(2222)
            }
        );
    }
}
