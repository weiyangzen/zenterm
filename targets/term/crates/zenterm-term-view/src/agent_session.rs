//! Agent-session tracking for crash restore (`V12_FIXES_SPEC.md` §4.2.3).
//!
//! While a pane runs `claude`, `codex`, `opencode` or `zenpi`, its spec meta
//! `term:agent` holds `{kind, session, flags}`; after a respawn the pane types the
//! one-shot resume command built by [`resume_command`] at the first ready prompt.
//!
//! * **Session ids** come from the agent's own command line (`claude --resume <id>`,
//!   `codex resume <id>`) or from its session store: the newest
//!   `$CLAUDE_CONFIG_DIR/projects/<slug>/<uuid>.jsonl` ([`resolve_claude`]) or
//!   `$CODEX_HOME/sessions/YYYY/MM/DD/rollout-*.jsonl` whose `session_meta` cwd is the pane cwd
//!   ([`resolve_codex`]), modified after the agent started and not claimed by another pane
//!   ([`Claims`]). Ids must match `^[0-9a-fA-F-]{8,64}$`.
//! * **Flags** are allowlisted per agent and every value must match
//!   `^[A-Za-z0-9._:/-]{1,64}$`; nothing else from the command line (or the PTY stream) is
//!   ever re-typed.
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde_json::{Value, json};
use zenterm_vt::detect_agent;

/// How often a running agent's session id is re-resolved (`/resume` and `/clear` change it).
pub const RECHECK: Duration = Duration::from_secs(10);
/// Clock slack when comparing session-file mtimes with the agent start.
const MTIME_SLACK: Duration = Duration::from_secs(2);
/// Longest `session_meta` first line read from a codex rollout.
const MAX_FIRST_LINE: u64 = 1 << 20;

/// The agents whose sessions are restored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AgentKind {
    Claude,
    Codex,
    Opencode,
    Zenpi,
}

impl AgentKind {
    /// The kind for a `detect_agent` badge / meta `kind`.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "claude" => Self::Claude,
            "codex" => Self::Codex,
            "opencode" => Self::Opencode,
            "zenpi" => Self::Zenpi,
            _ => return None,
        })
    }

    /// Lower-case name (`claude`, …), as stored in meta and shown in the toast.
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Opencode => "opencode",
            Self::Zenpi => "zenpi",
        }
    }

    /// Whether this agent needs a session id to be resumed.
    pub fn needs_session(self) -> bool {
        matches!(self, Self::Claude | Self::Codex)
    }

    /// Allowlisted flags: `(spelling, takes_value)`.
    fn allowed_flags(self) -> &'static [(&'static str, bool)] {
        match self {
            Self::Claude => &[
                ("--model", true),
                ("--permission-mode", true),
                ("--dangerously-skip-permissions", false),
            ],
            Self::Codex => &[
                ("-m", true),
                ("--model", true),
                ("--full-auto", false),
                ("-s", true),
                ("--sandbox", true),
                ("-a", true),
                ("--ask-for-approval", true),
                ("--dangerously-bypass-approvals-and-sandbox", false),
            ],
            Self::Opencode | Self::Zenpi => &[],
        }
    }
}

/// `^[0-9a-fA-F-]{8,64}$`.
pub fn valid_session_id(s: &str) -> bool {
    (8..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// `^[A-Za-z0-9._:/-]{1,64}$`.
pub fn valid_flag_value(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'/' | b'-'))
}

/// What `term:agent` holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentMeta {
    pub kind: AgentKind,
    pub session: Option<String>,
    /// Allowlisted flags as argv words (`["--model", "opus"]`).
    pub flags: Vec<String>,
}

impl AgentMeta {
    /// The meta JSON value.
    pub fn to_json(&self) -> Value {
        json!({"kind": self.kind.name(), "session": self.session, "flags": self.flags})
    }

    /// Parse and re-validate a stored value (ids and flags are checked again: the store is
    /// not trusted to hold only what this module wrote).
    pub fn from_json(v: &Value) -> Option<Self> {
        let kind = AgentKind::from_name(v.get("kind")?.as_str()?)?;
        let session = v
            .get("session")
            .and_then(Value::as_str)
            .filter(|s| valid_session_id(s))
            .map(str::to_owned);
        let words: Vec<String> = v
            .get("flags")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|w| w.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        Some(Self {
            kind,
            session,
            flags: allowlisted_flags(kind, &words),
        })
    }
}

/// Split a command line into words (POSIX-ish: single/double quotes, backslash escapes).
pub fn split_words(cmdline: &str) -> Vec<String> {
    let (mut words, mut cur, mut in_word) = (Vec::new(), String::new(), false);
    let mut chars = cmdline.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            '\'' => {
                in_word = true;
                for c in chars.by_ref() {
                    if c == '\'' {
                        break;
                    }
                    cur.push(c);
                }
            }
            '"' => {
                in_word = true;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => {
                            if let Some(n) = chars.next() {
                                cur.push(n);
                            }
                        }
                        c => cur.push(c),
                    }
                }
            }
            '\\' => {
                in_word = true;
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            c => {
                in_word = true;
                cur.push(c);
            }
        }
    }
    if in_word {
        words.push(cur);
    }
    words
}

/// The arguments after the agent program in `cmdline` (`None` when no agent runs there).
fn agent_args(cmdline: &str) -> Option<(AgentKind, Vec<String>)> {
    let words = split_words(cmdline);
    // Stop at the first command separator: `claude; ls` runs claude with no args after it.
    let end = words
        .iter()
        .position(|w| matches!(w.as_str(), ";" | "&&" | "||" | "|" | "&"))
        .unwrap_or(words.len());
    let words = &words[..end];
    for (i, w) in words.iter().enumerate() {
        if w.starts_with('-') || w.contains('=') {
            continue;
        }
        // `node <w>` makes detect_agent look at `w` as a program or package entry script.
        if let Some(kind) = detect_agent(&format!("node {w}")).and_then(AgentKind::from_name) {
            return Some((kind, words[i + 1..].to_vec()));
        }
    }
    None
}

/// Keep only `kind`'s allowlisted flags (values validated), in order, as argv words.
pub fn allowlisted_flags(kind: AgentKind, words: &[String]) -> Vec<String> {
    let allowed = kind.allowed_flags();
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = &words[i];
        i += 1;
        let (name, inline) = match w.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v)),
            _ => (w.as_str(), None),
        };
        let Some(&(spelling, takes_value)) = allowed.iter().find(|(f, _)| *f == name) else {
            continue;
        };
        if !takes_value {
            if inline.is_none() {
                out.push(spelling.to_owned());
            }
            continue;
        }
        let value = match inline {
            Some(v) => Some(v.to_owned()),
            None => {
                let v = words.get(i).cloned();
                if v.is_some() {
                    i += 1;
                }
                v
            }
        };
        if let Some(v) = value.filter(|v| valid_flag_value(v)) {
            out.push(spelling.to_owned());
            out.push(v);
        }
    }
    out
}

/// The session id named on the agent's command line, if any.
fn session_from_args(kind: AgentKind, args: &[String]) -> Option<String> {
    let found = match kind {
        AgentKind::Claude => args.iter().enumerate().find_map(|(i, a)| {
            if let Some(v) = a
                .strip_prefix("--resume=")
                .or_else(|| a.strip_prefix("--session-id="))
            {
                return Some(v.to_owned());
            }
            matches!(a.as_str(), "--resume" | "-r" | "--session-id")
                .then(|| args.get(i + 1).cloned())
                .flatten()
        }),
        AgentKind::Codex => {
            // `codex resume <id>` (the first positional after the subcommand).
            let pos = args.iter().position(|a| a == "resume")?;
            args[pos + 1..].iter().find(|a| !a.starts_with('-')).cloned()
        }
        AgentKind::Opencode | AgentKind::Zenpi => None,
    };
    found.filter(|s| valid_session_id(s))
}

/// Parse a command line the shell reported as running: the agent kind, the session id on its
/// command line and its allowlisted flags.
pub fn parse_command(cmdline: &str) -> Option<AgentMeta> {
    let (kind, args) = agent_args(cmdline)?;
    Some(AgentMeta {
        kind,
        session: session_from_args(kind, &args),
        flags: allowlisted_flags(kind, &args),
    })
}

/// The one-shot resume command for `meta` (no trailing newline), or `None` when the agent
/// cannot be resumed (claude/codex without a valid session id). Every word is a fixed
/// spelling or matches a strict charset, so no quoting is needed in any shell.
pub fn resume_command(meta: &AgentMeta) -> Option<String> {
    let session = meta.session.as_deref().filter(|s| valid_session_id(s));
    let flags = allowlisted_flags(meta.kind, &meta.flags);
    let mut words: Vec<String> = match meta.kind {
        AgentKind::Claude => vec!["claude".into(), "--resume".into(), session?.into()],
        AgentKind::Codex => vec!["codex".into(), "resume".into(), session?.into()],
        AgentKind::Opencode => vec!["opencode".into(), "--continue".into()],
        AgentKind::Zenpi => vec!["zenpi".into(), "-c".into()],
    };
    words.extend(flags);
    Some(words.join(" "))
}

/// Claude's project directory name for `cwd`: every non-alphanumeric char becomes `-`.
pub fn claude_slug(cwd: &str) -> String {
    cwd.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Claude's config dir: `$CLAUDE_CONFIG_DIR`, else `~/.claude`.
pub fn claude_config_dir(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    env("CLAUDE_CONFIG_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home(env).map(|h| h.join(".claude")))
}

/// Codex's home: `$CODEX_HOME`, else `~/.codex`.
pub fn codex_home(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    env("CODEX_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home(env).map(|h| h.join(".codex")))
}

fn home(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    env("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::home_dir)
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// The newest `<uuid>.jsonl` in claude's project dir for `cwd`, modified at or after
/// `since` (minus a small clock slack) and not claimed by another pane.
pub fn resolve_claude(
    config_dir: &Path,
    cwd: &str,
    since: SystemTime,
    claimed_elsewhere: &dyn Fn(&str) -> bool,
) -> Option<String> {
    let dir = config_dir.join("projects").join(claude_slug(cwd));
    let floor = since.checked_sub(MTIME_SLACK).unwrap_or(UNIX_EPOCH);
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let id = path.file_name()?.to_str()?.strip_suffix(".jsonl")?.to_owned();
            if !valid_session_id(&id) || claimed_elsewhere(&id) {
                return None;
            }
            let t = mtime(&path).filter(|t| *t >= floor)?;
            Some((t, id))
        })
        .max()
        .map(|(_, id)| id)
}

/// Civil date (UTC) of `t` as `(year, month, day)`.
fn civil(t: SystemTime) -> (i64, u32, u32) {
    let days = t
        .duration_since(UNIX_EPOCH)
        .map(|d| (d.as_secs() / 86_400) as i64)
        .unwrap_or(0);
    // Howard Hinnant's days_from_civil inverse.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// Numeric child directories of `dir`, newest (largest) first.
fn numbered_dirs(dir: &Path) -> Vec<(i64, PathBuf)> {
    let mut v: Vec<(i64, PathBuf)> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_str()?.parse::<i64>().ok()?;
                    e.file_type().ok()?.is_dir().then(|| (n, e.path()))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|e| std::cmp::Reverse(e.0));
    v
}

/// `payload.id` of a codex rollout whose first line is a `session_meta` for `cwd`.
fn codex_session_of(path: &Path, cwd: &str) -> Option<String> {
    let f = std::fs::File::open(path).ok()?;
    let mut line = Vec::new();
    BufReader::new(f.take(MAX_FIRST_LINE))
        .read_until(b'\n', &mut line)
        .ok()?;
    let v: Value = serde_json::from_slice(&line).ok()?;
    if v.get("type")?.as_str()? != "session_meta" {
        return None;
    }
    let payload = v.get("payload")?;
    if payload.get("cwd")?.as_str()? != cwd {
        return None;
    }
    let id = payload.get("id")?.as_str()?;
    valid_session_id(id).then(|| id.to_owned())
}

/// The newest `sessions/YYYY/MM/DD/rollout-*.jsonl` under `codex_home` whose `session_meta`
/// cwd equals `cwd`, modified at or after `since` and not claimed by another pane. Only day
/// directories from a day before `since` onward are scanned.
pub fn resolve_codex(
    codex_home: &Path,
    cwd: &str,
    since: SystemTime,
    claimed_elsewhere: &dyn Fn(&str) -> bool,
) -> Option<String> {
    let floor = since.checked_sub(MTIME_SLACK).unwrap_or(UNIX_EPOCH);
    let (fy, fm, fd) = civil(
        since
            .checked_sub(Duration::from_secs(86_400))
            .unwrap_or(UNIX_EPOCH),
    );
    let first_day = fy * 10_000 + i64::from(fm) * 100 + i64::from(fd);
    let mut candidates: Vec<(SystemTime, PathBuf)> = Vec::new();
    'years: for (y, ydir) in numbered_dirs(&codex_home.join("sessions")) {
        for (m, mdir) in numbered_dirs(&ydir) {
            for (d, ddir) in numbered_dirs(&mdir) {
                if y * 10_000 + m * 100 + d < first_day {
                    break 'years;
                }
                let Ok(rd) = std::fs::read_dir(&ddir) else {
                    continue;
                };
                for e in rd.flatten() {
                    let path = e.path();
                    let name = e.file_name();
                    let Some(name) = name.to_str() else { continue };
                    if !(name.starts_with("rollout-") && name.ends_with(".jsonl")) {
                        continue;
                    }
                    if let Some(t) = mtime(&path).filter(|t| *t >= floor) {
                        candidates.push((t, path));
                    }
                }
            }
        }
    }
    candidates.sort_by_key(|c| std::cmp::Reverse(c.0));
    candidates
        .iter()
        .filter_map(|(_, p)| codex_session_of(p, cwd))
        .find(|id| !claimed_elsewhere(id))
}

/// Process-global claim set: a session id belongs to at most one pane, so two panes running
/// claude in the same directory never resume the same session.
pub struct Claims;

static CLAIMS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);

impl Claims {
    /// `true` when `id` is claimed by a pane other than `owner`.
    pub fn claimed_elsewhere(id: &str, owner: &str) -> bool {
        CLAIMS.lock().get(id).is_some_and(|o| o != owner)
    }

    /// Claim `id` for `owner` (dropping `owner`'s previous claims). `false` if another pane
    /// holds it.
    pub fn claim(id: &str, owner: &str) -> bool {
        let mut c = CLAIMS.lock();
        if c.get(id).is_some_and(|o| o != owner) {
            return false;
        }
        c.retain(|_, o| o != owner);
        c.insert(id.to_owned(), owner.to_owned());
        true
    }

    /// Release every claim of `owner`.
    pub fn release(owner: &str) {
        CLAIMS.lock().retain(|_, o| o != owner);
    }
}

/// A running agent being tracked in one pane.
#[derive(Debug)]
pub struct AgentTracker {
    owner: String,
    cwd: Option<String>,
    started: SystemTime,
    meta: AgentMeta,
    last_check: Option<Instant>,
}

impl AgentTracker {
    /// Start tracking `meta` (parsed from the command line) for pane `owner` in `cwd`.
    /// A session id given on the command line is claimed right away.
    pub fn new(owner: &str, cwd: Option<String>, meta: AgentMeta, started: SystemTime) -> Self {
        let mut t = Self {
            owner: owner.to_owned(),
            cwd,
            started,
            meta,
            last_check: None,
        };
        if let Some(id) = t.meta.session.clone()
            && !Claims::claim(&id, &t.owner)
        {
            t.meta.session = None;
        }
        t
    }

    /// The current meta.
    pub fn meta(&self) -> &AgentMeta {
        &self.meta
    }

    /// Adopt the session id persisted before a GUI crash (same kind, not claimed elsewhere,
    /// none known yet).
    pub fn adopt(&mut self, prior: &AgentMeta) {
        if prior.kind == self.meta.kind
            && self.meta.session.is_none()
            && let Some(id) = prior.session.as_deref()
            && Claims::claim(id, &self.owner)
        {
            self.meta.session = Some(id.to_owned());
        }
    }

    /// Re-resolve the session id from the agent's store if [`RECHECK`] has passed since the
    /// last check (or `force`). Returns `true` when the session changed.
    pub fn check(&mut self, now: Instant, force: bool, env: &dyn Fn(&str) -> Option<String>) -> bool {
        if !force && self.last_check.is_some_and(|t| now.duration_since(t) < RECHECK) {
            return false;
        }
        self.last_check = Some(now);
        let Some(cwd) = self.cwd.as_deref() else {
            return false;
        };
        let owner = self.owner.clone();
        let elsewhere = |id: &str| Claims::claimed_elsewhere(id, &owner);
        let found = match self.meta.kind {
            AgentKind::Claude => {
                claude_config_dir(env).and_then(|d| resolve_claude(&d, cwd, self.started, &elsewhere))
            }
            AgentKind::Codex => {
                codex_home(env).and_then(|d| resolve_codex(&d, cwd, self.started, &elsewhere))
            }
            AgentKind::Opencode | AgentKind::Zenpi => None,
        };
        match found {
            Some(id) if self.meta.session.as_deref() != Some(id.as_str()) && Claims::claim(&id, &owner) => {
                self.meta.session = Some(id);
                true
            }
            _ => false,
        }
    }
}

impl Drop for AgentTracker {
    fn drop(&mut self) {
        Claims::release(&self.owner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_values_are_validated() {
        assert!(valid_session_id("0b7c2a3e-1111-4222-8333-944455556666"));
        assert!(valid_session_id("deadbeef"));
        assert!(!valid_session_id("dead"));
        assert!(!valid_session_id("deadbeef; rm -rf ~"));
        assert!(!valid_session_id(&"a".repeat(65)));
        assert!(valid_flag_value("claude-opus-4.1"));
        assert!(valid_flag_value("gpt-5:high/x_y"));
        assert!(!valid_flag_value("a b"));
        assert!(!valid_flag_value("$(id)"));
        assert!(!valid_flag_value(""));
    }

    #[test]
    fn claude_command_lines() {
        let m = parse_command(
            "claude --resume 0b7c2a3e-1111-4222-8333-944455556666 --model opus --verbose --dangerously-skip-permissions",
        )
        .expect("agent");
        assert_eq!(m.kind, AgentKind::Claude);
        assert_eq!(m.session.as_deref(), Some("0b7c2a3e-1111-4222-8333-944455556666"));
        assert_eq!(m.flags, ["--model", "opus", "--dangerously-skip-permissions"]);
        let m = parse_command("npx @anthropic-ai/claude-code -r deadbeef00 --model='$(id)'").expect("agent");
        assert_eq!(m.session.as_deref(), Some("deadbeef00"));
        assert!(m.flags.is_empty(), "unsafe value dropped: {:?}", m.flags);
        let m = parse_command("claude --permission-mode=plan --session-id=abcdef12").expect("agent");
        assert_eq!(m.flags, ["--permission-mode", "plan"]);
        assert_eq!(m.session.as_deref(), Some("abcdef12"));
        assert!(parse_command("vim claude.md").is_none());
        assert!(parse_command("ls -la").is_none());
    }

    #[test]
    fn codex_and_others() {
        let m = parse_command("codex resume 0b7c2a3e-1111 -m o3 --full-auto -s workspace-write -a never")
            .expect("codex");
        assert_eq!(m.kind, AgentKind::Codex);
        assert_eq!(m.session.as_deref(), Some("0b7c2a3e-1111"));
        assert_eq!(
            m.flags,
            ["-m", "o3", "--full-auto", "-s", "workspace-write", "-a", "never"]
        );
        assert_eq!(
            resume_command(&m).as_deref(),
            Some("codex resume 0b7c2a3e-1111 -m o3 --full-auto -s workspace-write -a never")
        );
        let o = parse_command("opencode --model x").expect("opencode");
        assert!(o.flags.is_empty() && o.session.is_none());
        assert_eq!(resume_command(&o).as_deref(), Some("opencode --continue"));
        let z = parse_command("zenpi").expect("zenpi");
        assert_eq!(resume_command(&z).as_deref(), Some("zenpi -c"));
        let c = parse_command("claude").expect("claude");
        assert_eq!(resume_command(&c), None, "claude needs a session id");
    }

    #[test]
    fn meta_round_trip_revalidates() {
        let v = json!({"kind": "claude", "session": "x; rm", "flags": ["--model", "a b", "--evil", "--dangerously-skip-permissions"]});
        let m = AgentMeta::from_json(&v).expect("meta");
        assert_eq!(m.session, None);
        assert_eq!(m.flags, ["--dangerously-skip-permissions"]);
        assert!(AgentMeta::from_json(&json!({"kind": "bash"})).is_none());
        let m = AgentMeta {
            kind: AgentKind::Claude,
            session: Some("deadbeef00".into()),
            flags: vec!["--model".into(), "opus".into()],
        };
        assert_eq!(AgentMeta::from_json(&m.to_json()), Some(m));
    }

    #[test]
    fn slug_matches_claude() {
        assert_eq!(
            claude_slug("/Users/mac/Github/zenterm"),
            "-Users-mac-Github-zenterm"
        );
        assert_eq!(claude_slug("/a/b c/d.e_f"), "-a-b-c-d-e-f");
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil(UNIX_EPOCH), (1970, 1, 1));
        assert_eq!(
            civil(UNIX_EPOCH + Duration::from_secs(1_765_000_000)),
            (2025, 12, 6)
        );
    }

    #[test]
    fn claims_are_exclusive() {
        assert!(Claims::claim("aaaabbbb-unit", "blk-a"));
        assert!(!Claims::claim("aaaabbbb-unit", "blk-b"));
        assert!(Claims::claimed_elsewhere("aaaabbbb-unit", "blk-b"));
        assert!(!Claims::claimed_elsewhere("aaaabbbb-unit", "blk-a"));
        Claims::release("blk-a");
        assert!(Claims::claim("aaaabbbb-unit", "blk-b"));
        Claims::release("blk-b");
    }
}
