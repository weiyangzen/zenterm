//! Full `ssh_config(5)` resolver, recursive `Include` loader, host discovery,
//! and Zenterm -> `~/.ssh/config` exporter (`V15` §2.2, `DEC-12`).
//!
//! Preserves OpenSSH "first obtained value wins" semantics, `*`/`?`/`!` host
//! patterns, recursive `Include` globs (cycle-guarded, max depth 8), and
//! parses `ProxyJump`, `ProxyCommand`, `LocalForward`, `RemoteForward`,
//! `DynamicForward`, `ForwardAgent`, `ServerAliveInterval`, `CertificateFile`,
//! and `IdentitiesOnly`.
use crate::pattern::match_pattern_list;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use zenterm_view_api::ConnectionRef;
use zenterm_view_api::platform::strip_verbatim_str;

/// Maximum recursive `Include` depth before stopping cleanly.
pub const MAX_INCLUDE_DEPTH: usize = 8;

/// Parsed `LocalForward` or `RemoteForward` directive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForwardSpec {
    pub bind_host: String,
    pub bind_port: u16,
    pub target_host: String,
    pub target_port: u16,
}

/// Parsed `DynamicForward` (`-D` SOCKS5) directive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamicForwardSpec {
    pub bind_host: String,
    pub bind_port: u16,
}

/// A concrete `Host` alias discovered from `~/.ssh/config` (and its `Include`s).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredHost {
    pub alias: String,
    pub hostname: String,
    pub user: String,
    pub port: u16,
    pub proxy_jump: Vec<String>,
    pub source_file: PathBuf,
}

/// Minimal host descriptor accepted by [`export_hosts_to_ssh_config`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportedSshHost {
    pub alias: String,
    pub hostname: String,
    pub user: Option<String>,
    pub port: u16,
    pub identity_file: Option<String>,
    pub proxy_jump: Option<String>,
    pub forward_agent: bool,
    pub server_alive_interval: Option<u16>,
}

/// A fully resolved SSH destination (5-field wire-stable shape for existing callers).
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

/// Complete `ssh_config(5)` resolution including Jump Hosts, proxies, forwards,
/// certificates, agent policy, and keepalive directives (`V15` §2.2, `DEC-12`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshConfigResolved {
    pub target: SshTarget,
    /// Certificate files (`CertificateFile`), expanded.
    pub certificate_files: Vec<PathBuf>,
    /// Ordered jump hops (`ProxyJump`), empty if none or `none`.
    pub proxy_jump: Vec<String>,
    /// Raw `ProxyCommand` when specified (requires explicit system-OpenSSH opt-in).
    pub proxy_command: Option<String>,
    /// `LocalForward` entries.
    pub local_forwards: Vec<ForwardSpec>,
    /// `RemoteForward` entries.
    pub remote_forwards: Vec<ForwardSpec>,
    /// `DynamicForward` entries.
    pub dynamic_forwards: Vec<DynamicForwardSpec>,
    /// `ForwardAgent yes` (default `false` per security invariant).
    pub forward_agent: bool,
    /// `ServerAliveInterval` in seconds.
    pub server_alive_interval: Option<u16>,
    /// `IdentitiesOnly yes`.
    pub identities_only: bool,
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

impl SshConfigResolved {
    pub fn new(host: impl Into<String>) -> Self {
        Self {
            target: SshTarget::new(host),
            certificate_files: Vec::new(),
            proxy_jump: Vec::new(),
            proxy_command: None,
            local_forwards: Vec::new(),
            remote_forwards: Vec::new(),
            dynamic_forwards: Vec::new(),
            forward_agent: false,
            server_alive_interval: None,
            identities_only: false,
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

fn parse_bind_host_port(spec: &str, default_bind: &str) -> Option<(String, u16)> {
    let spec = spec.trim();
    if let Some(rest) = spec.strip_prefix('[') {
        let (addr, port_part) = rest.split_once("]:")?;
        let port = port_part.parse::<u16>().ok()?;
        return Some((addr.to_string(), port));
    }
    if let Some((host, port_str)) = spec.rsplit_once(':') {
        let port = port_str.parse::<u16>().ok()?;
        let bind = if host.is_empty() || host == "*" {
            default_bind.to_string()
        } else {
            host.to_string()
        };
        Some((bind, port))
    } else {
        let port = spec.parse::<u16>().ok()?;
        Some((default_bind.to_string(), port))
    }
}

fn parse_forward(args: &[String]) -> Option<ForwardSpec> {
    if args.len() < 2 {
        return None;
    }
    let (bind_host, bind_port) = parse_bind_host_port(&args[0], "127.0.0.1")?;
    let (target_host, target_port) = parse_bind_host_port(&args[1], "127.0.0.1")?;
    Some(ForwardSpec {
        bind_host,
        bind_port,
        target_host,
        target_port,
    })
}

fn parse_yes_no(val: &str) -> Option<bool> {
    if val.eq_ignore_ascii_case("yes") || val.eq_ignore_ascii_case("true") {
        Some(true)
    } else if val.eq_ignore_ascii_case("no") || val.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

#[derive(Default)]
struct ParseAccum {
    hostname: Option<String>,
    user: Option<String>,
    port: Option<u16>,
    identity_raw: Vec<String>,
    cert_raw: Vec<String>,
    proxy_jump: Option<Vec<String>>,
    proxy_command: Option<String>,
    local_forwards: Vec<ForwardSpec>,
    remote_forwards: Vec<ForwardSpec>,
    dynamic_forwards: Vec<DynamicForwardSpec>,
    forward_agent: Option<bool>,
    server_alive_interval: Option<u16>,
    identities_only: Option<bool>,
}

impl ParseAccum {
    fn feed_text(
        &mut self,
        text: &str,
        host: &str,
        base_dir: Option<&Path>,
        depth: usize,
        visited: &mut HashSet<PathBuf>,
    ) {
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
                "include" => {
                    if let Some(dir) = base_dir
                        && depth < MAX_INCLUDE_DEPTH
                    {
                        for pat in &args {
                            for inc_path in resolve_include_paths(dir, pat) {
                                let Ok(canon) = std::fs::canonicalize(&inc_path) else {
                                    continue;
                                };
                                if !visited.insert(canon.clone()) {
                                    continue;
                                }
                                if let Ok(inc_text) = std::fs::read_to_string(&canon) {
                                    let inc_dir = canon.parent().unwrap_or(dir);
                                    self.feed_text(&inc_text, host, Some(inc_dir), depth + 1, visited);
                                }
                            }
                        }
                    }
                }
                "hostname" => {
                    if self.hostname.is_none() {
                        self.hostname = args.into_iter().next();
                    }
                }
                "user" => {
                    if self.user.is_none() {
                        self.user = args.into_iter().next();
                    }
                }
                "port" => {
                    if self.port.is_none() {
                        match args.first().map(|p| p.parse::<u16>()) {
                            Some(Ok(p)) if p != 0 => self.port = Some(p),
                            _ => tracing::warn!(line = lineno + 1, "ssh_config: invalid Port ignored"),
                        }
                    }
                }
                "identityfile" => self.identity_raw.extend(args.into_iter().take(1)),
                "certificatefile" => self.cert_raw.extend(args.into_iter().take(1)),
                "proxyjump" => {
                    if self.proxy_jump.is_none()
                        && let Some(first) = args.first()
                    {
                        if first.eq_ignore_ascii_case("none") {
                            self.proxy_jump = Some(Vec::new());
                        } else {
                            let hops: Vec<String> = first
                                .split(',')
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned)
                                .collect();
                            self.proxy_jump = Some(hops);
                        }
                    }
                }
                "proxycommand" => {
                    if self.proxy_command.is_none() {
                        let cmd = rest.trim();
                        if !cmd.is_empty() && !cmd.eq_ignore_ascii_case("none") {
                            self.proxy_command = Some(cmd.to_string());
                        }
                    }
                }
                "localforward" => {
                    if let Some(f) = parse_forward(&args) {
                        self.local_forwards.push(f);
                    }
                }
                "remoteforward" => {
                    if let Some(f) = parse_forward(&args) {
                        self.remote_forwards.push(f);
                    }
                }
                "dynamicforward" => {
                    if let Some(first) = args.first()
                        && let Some((bind_host, bind_port)) = parse_bind_host_port(first, "127.0.0.1")
                    {
                        self.dynamic_forwards
                            .push(DynamicForwardSpec { bind_host, bind_port });
                    }
                }
                "forwardagent" => {
                    if self.forward_agent.is_none()
                        && let Some(v) = args.first().and_then(|a| parse_yes_no(a))
                    {
                        self.forward_agent = Some(v);
                    }
                }
                "serveraliveinterval" => {
                    if self.server_alive_interval.is_none()
                        && let Some(Ok(secs)) = args.first().map(|a| a.parse::<u16>())
                    {
                        self.server_alive_interval = Some(secs);
                    }
                }
                "identitiesonly" => {
                    if self.identities_only.is_none()
                        && let Some(v) = args.first().and_then(|a| parse_yes_no(a))
                    {
                        self.identities_only = Some(v);
                    }
                }
                _ => {}
            }
        }
    }

    fn finish(self, host: &str) -> SshConfigResolved {
        let mut t = SshTarget::new(host);
        if let Some(h) = self.hostname {
            t.hostname = expand_tokens(&h, host, host, &t.user, 22);
        }
        if let Some(u) = self.user {
            t.user = u;
        }
        if let Some(p) = self.port {
            t.port = p;
        }
        t.identity_files = self
            .identity_raw
            .iter()
            .map(|f| PathBuf::from(expand_tokens(f, host, &t.hostname, &t.user, t.port)))
            .collect();
        let certificate_files = self
            .cert_raw
            .iter()
            .map(|f| PathBuf::from(expand_tokens(f, host, &t.hostname, &t.user, t.port)))
            .collect();
        let proxy_command = self
            .proxy_command
            .map(|c| expand_tokens(&c, host, &t.hostname, &t.user, t.port));
        SshConfigResolved {
            target: t,
            certificate_files,
            proxy_jump: self.proxy_jump.unwrap_or_default(),
            proxy_command,
            local_forwards: self.local_forwards,
            remote_forwards: self.remote_forwards,
            dynamic_forwards: self.dynamic_forwards,
            forward_agent: self.forward_agent.unwrap_or(false),
            server_alive_interval: self.server_alive_interval,
            identities_only: self.identities_only.unwrap_or(false),
        }
    }
}

fn resolve_include_paths(base_dir: &Path, pattern: &str) -> Vec<PathBuf> {
    let expanded = if let Some(rest) = pattern
        .strip_prefix("~/")
        .or_else(|| pattern.strip_prefix(r"~\"))
    {
        dirs::home_dir()
            .map(|h| h.join(rest))
            .unwrap_or_else(|| PathBuf::from(pattern))
    } else {
        let p = Path::new(pattern);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            base_dir.join(p)
        }
    };
    let pat_str = strip_verbatim_str(&expanded.to_string_lossy());
    let mut paths: Vec<PathBuf> = match glob::glob(&pat_str) {
        Ok(entries) => entries.filter_map(Result::ok).filter(|p| p.is_file()).collect(),
        Err(_) => Vec::new(),
    };
    paths.sort();
    paths
}

/// Resolve `host` against ssh_config `text`, returning the full [`SshConfigResolved`].
pub fn parse_ssh_config_full(text: &str, host: &str) -> SshConfigResolved {
    let mut acc = ParseAccum::default();
    let mut visited = HashSet::new();
    acc.feed_text(text, host, None, 0, &mut visited);
    acc.finish(host)
}

/// Resolve `host` against ssh_config `text` (wire-stable [`SshTarget`]).
pub fn parse_ssh_config(text: &str, host: &str) -> SshTarget {
    parse_ssh_config_full(text, host).target
}

/// Read and resolve an ssh_config file (with recursive `Include` support and cycle guard),
/// returning full directives in [`SshConfigResolved`].
pub fn load_ssh_config_full(path: &Path, host: &str) -> std::io::Result<SshConfigResolved> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(SshConfigResolved::new(host)),
        Err(e) => return Err(e),
    };
    let mut visited = HashSet::new();
    if let Ok(canon) = std::fs::canonicalize(path) {
        visited.insert(canon);
    }
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut acc = ParseAccum::default();
    acc.feed_text(&text, host, Some(base_dir), 0, &mut visited);
    Ok(acc.finish(host))
}

/// Read and resolve an ssh_config file (recursively following `Include` globs).
pub fn load_ssh_config(path: &Path, host: &str) -> std::io::Result<SshTarget> {
    Ok(load_ssh_config_full(path, host)?.target)
}

/// Discover all concrete (non-wildcard, non-negated) `Host` aliases declared in `path`
/// and its recursive `Include` files (`V15` §2.2, `DEC-12`).
pub fn discover_ssh_config_hosts(path: &Path) -> std::io::Result<Vec<DiscoveredHost>> {
    let mut aliases: Vec<(String, PathBuf)> = Vec::new();
    let mut seen_aliases = BTreeSet::new();
    let mut visited_files = HashSet::new();
    collect_aliases(path, 0, &mut visited_files, &mut seen_aliases, &mut aliases)?;

    let mut out = Vec::with_capacity(aliases.len());
    for (alias, source_file) in aliases {
        let resolved = load_ssh_config_full(path, &alias)?;
        out.push(DiscoveredHost {
            alias,
            hostname: resolved.target.hostname,
            user: resolved.target.user,
            port: resolved.target.port,
            proxy_jump: resolved.proxy_jump,
            source_file,
        });
    }
    Ok(out)
}

fn collect_aliases(
    path: &Path,
    depth: usize,
    visited: &mut HashSet<PathBuf>,
    seen_aliases: &mut BTreeSet<String>,
    out: &mut Vec<(String, PathBuf)>,
) -> std::io::Result<()> {
    if depth > MAX_INCLUDE_DEPTH {
        return Ok(());
    }
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canon.clone()) {
        return Ok(());
    }
    let base_dir = canon.parent().unwrap_or_else(|| Path::new("."));
    for line in text.lines() {
        let Some((kw, rest)) = split_keyword(line) else {
            continue;
        };
        let args = split_args(rest);
        match kw.as_str() {
            "host" => {
                for pat in args {
                    if !pat.is_empty()
                        && !pat.starts_with('!')
                        && !pat.starts_with('-')
                        && !pat.contains('*')
                        && !pat.contains('?')
                        && seen_aliases.insert(pat.clone())
                    {
                        out.push((pat, canon.clone()));
                    }
                }
            }
            "include" => {
                for pat in &args {
                    for inc in resolve_include_paths(base_dir, pat) {
                        let _ = collect_aliases(&inc, depth + 1, visited, seen_aliases, out);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn sanitize_ssh_cfg_token(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() && *c != '\n' && *c != '\r')
        .collect()
}

/// Emit a clean OpenSSH include snippet (`~/.ssh/config.d/zenterm.conf`) for Vault hosts (`DEC-12`).
/// Never writes secrets (passwords or passphrases).
pub fn export_hosts_to_ssh_config(hosts: &[ExportedSshHost]) -> String {
    let mut out =
        String::from("# Managed by Zenterm (export) — secrets stay in OS Keychain, never written here.\n");
    for h in hosts {
        let alias = sanitize_ssh_cfg_token(&h.alias);
        let hostname = sanitize_ssh_cfg_token(&h.hostname);
        if alias.is_empty() || hostname.is_empty() || alias.starts_with('-') {
            continue;
        }
        out.push_str(&format!("\nHost {alias}\n"));
        out.push_str(&format!("  HostName {hostname}\n"));
        if let Some(u) = &h.user {
            let u = sanitize_ssh_cfg_token(u);
            if !u.is_empty() {
                out.push_str(&format!("  User {u}\n"));
            }
        }
        if h.port != 0 && h.port != 22 {
            out.push_str(&format!("  Port {}\n", h.port));
        }
        if let Some(id) = &h.identity_file {
            let id = sanitize_ssh_cfg_token(id);
            if !id.is_empty() {
                out.push_str(&format!("  IdentityFile \"{id}\"\n"));
            }
        }
        if let Some(pj) = &h.proxy_jump {
            let pj = sanitize_ssh_cfg_token(pj);
            if !pj.is_empty() {
                out.push_str(&format!("  ProxyJump {pj}\n"));
            }
        }
        if h.forward_agent {
            out.push_str("  ForwardAgent yes\n");
        }
        if let Some(ka) = h.server_alive_interval
            && ka > 0
        {
            out.push_str(&format!("  ServerAliveInterval {ka}\n"));
        }
    }
    out
}

/// Expand a leading `~` and the `%%`, `%d`, `%h`, `%n`, `%p`, `%r`, `%u` tokens.
fn expand_tokens(s: &str, alias: &str, hostname: &str, remote_user: &str, port: u16) -> String {
    let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
    let mut out = String::with_capacity(s.len());
    let rest = match (s.strip_prefix('~'), &home) {
        (Some(r), Some(h)) if r.is_empty() || r.starts_with('/') || r.starts_with('\\') => {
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
        assert!(t.identity_files[0].ends_with(Path::new(".ssh").join("id_prod")));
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
    fn include_cycle_safe_discovery_and_extended_directives() {
        let d = tempfile::tempdir().unwrap();
        let conf_d = d.path().join("conf.d");
        std::fs::create_dir(&conf_d).unwrap();
        std::fs::write(
            conf_d.join("prod.conf"),
            "Include ../config\nHost api-prod\n  HostName 10.1.0.9\n  User deploy\n  Port 2222\n  ProxyJump bastion-1,bastion-2\n  LocalForward 5432 db.internal:5432\n  RemoteForward 9000 127.0.0.1:8080\n  DynamicForward 1080\n  ServerAliveInterval 30\n  IdentitiesOnly yes\n",
        )
        .unwrap();
        std::fs::write(
            d.path().join("config"),
            "Include conf.d/*.conf\nHost bastion-1\n  HostName 1.2.3.4\nHost *\n  User fallback\n",
        )
        .unwrap();
        let full = load_ssh_config_full(&d.path().join("config"), "api-prod").unwrap();
        assert_eq!(full.target.hostname, "10.1.0.9");
        assert_eq!(full.proxy_jump, vec!["bastion-1", "bastion-2"]);
        assert_eq!(full.local_forwards.len(), 1);
        assert_eq!(full.remote_forwards.len(), 1);
        assert_eq!(full.dynamic_forwards.len(), 1);
        assert_eq!(full.server_alive_interval, Some(30));
        assert!(full.identities_only);
        assert!(!full.forward_agent);

        let discovered = discover_ssh_config_hosts(&d.path().join("config")).unwrap();
        let names: Vec<_> = discovered.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(names, vec!["api-prod", "bastion-1"]);

        let exported = export_hosts_to_ssh_config(&[ExportedSshHost {
            alias: "api-prod".into(),
            hostname: "10.1.0.9".into(),
            user: Some("deploy".into()),
            port: 2222,
            identity_file: Some("~/.ssh/id_ed25519".into()),
            proxy_jump: Some("bastion-1".into()),
            forward_agent: false,
            server_alive_interval: Some(30),
        }]);
        let round = parse_ssh_config_full(&exported, "api-prod");
        assert_eq!(round.target.hostname, "10.1.0.9");
        assert_eq!(round.target.port, 2222);
        assert_eq!(round.proxy_jump, vec!["bastion-1"]);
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
