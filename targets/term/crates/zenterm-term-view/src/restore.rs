//! Crash restore for local panes (`V12_FIXES_SPEC.md` §4).
//!
//! * [`open`] — **reattach or respawn** when a pane is built: a live durable job named by
//!   `spec.meta["term:job"]` is reattached (ring replay, then a resize redraw); otherwise the
//!   shell is spawned again in `spec.cwd` (else the hot CWD, never `~`) with the layered env
//!   plus the captured env delta `spec.meta["term:env"]`, and — when `spec.meta["term:agent"]`
//!   is present — a one-shot resume command ([`crate::agent_session::resume_command`]) is
//!   queued for the first ready prompt.
//! * [`PaneRestore`] — the per-pane runtime state driven by the session: token-checked
//!   `OSC 16162;E;<token>;<b64 json>` env reports become `term:env`, the running agent becomes
//!   `term:agent` (cleared at the next prompt), and the queued resume command is typed exactly
//!   once.
//!
//! Spec meta keys: [`META_JOB`], [`META_ENV`], [`META_AGENT`]. Changes leave the session as
//! [`Effect::Meta`] (`null` removes a key); the view merges them into its spec and hands them
//! to the host (see [`MetaSink`]).
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use base64::Engine as _;
use gpui::{App, Window};
use serde_json::{Map, Value, json};
use zenterm_view_api::{BlockId, BlockSpec, EnvOverride, Toast, ToastKind};
use zenterm_vt::TermSignal;

use crate::agent_session::{AgentMeta, AgentTracker, parse_command, resume_command};
use crate::backend::{GridSize, PtyBackend};
use crate::durable::DurableJobs;
use crate::local::{LocalPty, spawn_spec, user_shell};
use crate::session::Effect;

/// Spec meta key: the durable job id of the pane.
pub const META_JOB: &str = "term:job";
/// Spec meta key: the shell-exported env delta `{"set":{..},"unset":[..],"skipped":N}`.
pub const META_ENV: &str = "term:env";
/// Spec meta key: the running agent `{"kind","session","flags"}`.
pub const META_AGENT: &str = "term:agent";
/// Spec meta key: unsubmitted injected input draft `{"text","submit","injected_job"}`,
/// preserved across crash or restart and re-injected once the respawned pane is ready.
pub const META_PENDING_INPUT: &str = "term:pending_input";
/// Largest pending injected input draft persisted (matches [`crate::session::MAX_INJECT_BYTES`]).
pub const MAX_PENDING_INPUT_BYTES: usize = crate::session::MAX_INJECT_BYTES;

/// Unsubmitted injected input sitting in a pane's input box, persisted so it survives crashes
/// and restarts without being lost or double-pasted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingInput {
    /// Sanitized UTF-8 draft text (no NUL bytes, no bracketed-paste spoof markers).
    pub text: String,
    /// Whether an explicit Enter submission was interrupted before `\r` was written.
    pub submit: bool,
    /// Durable job id that already received `text` in its live input box, if any.
    /// Reattaching to the same job skips re-injection; respawning (or reattaching to a new job
    /// whose injection never finished) re-injects `text`.
    pub injected_job: Option<String>,
}

impl PendingInput {
    /// Decode from untrusted JSON (`{"text", "submit", "injected_job"}` or a plain string).
    pub fn from_json(v: &Value) -> Option<Self> {
        let (raw_text, submit, injected_job) = match v {
            Value::String(s) => (s.as_str(), false, None),
            Value::Object(map) => (
                map.get("text").and_then(Value::as_str)?,
                map.get("submit").and_then(Value::as_bool).unwrap_or(false),
                map.get("injected_job")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
            ),
            _ => return None,
        };
        let text = sanitize_pending_text(raw_text)?;
        Some(Self {
            text,
            submit,
            injected_job,
        })
    }

    /// Encode to spec meta JSON.
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("text".into(), Value::String(self.text.clone()));
        if self.submit {
            m.insert("submit".into(), Value::Bool(true));
        }
        if let Some(job) = &self.injected_job {
            m.insert("injected_job".into(), Value::String(job.clone()));
        }
        Value::Object(m)
    }
}

/// Sanitize draft text for persistence/re-injection: reject NUL bytes, strip bracketed-paste
/// markers, cap at [`MAX_PENDING_INPUT_BYTES`].
pub fn sanitize_pending_text(raw: &str) -> Option<String> {
    if raw.is_empty() || raw.as_bytes().contains(&0) {
        return None;
    }
    let mut cleaned = raw.to_owned();
    const MARKERS: [&str; 4] = ["\x1b[200~", "\x1b[201~", "\u{9b}200~", "\u{9b}201~"];
    while let Some(m) = MARKERS.iter().find(|m| cleaned.contains(**m)) {
        cleaned = cleaned.replace(m, "");
    }
    if cleaned.is_empty() {
        return None;
    }
    if cleaned.len() > MAX_PENDING_INPUT_BYTES {
        let mut end = MAX_PENDING_INPUT_BYTES;
        while end > 0 && !cleaned.is_char_boundary(end) {
            end -= 1;
        }
        cleaned.truncate(end);
    }
    (!cleaned.is_empty()).then_some(cleaned)
}

/// Heuristic guard against persisting obvious credentials from manual clipboard pastes.
pub fn looks_like_secret(text: &str) -> bool {
    let upper = text.to_ascii_uppercase();
    if upper.contains("BEGIN ") && upper.contains("PRIVATE KEY") {
        return true;
    }
    for prefix in ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "sk-", "AKIA"] {
        if let Some(pos) = text.find(prefix) {
            let tail = &text[pos + prefix.len()..];
            let token_len = tail
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                .count();
            if token_len >= 16 {
                return true;
            }
        }
    }
    false
}

/// Pending injected input stored in `spec`, if any.
pub fn pending_input_of(spec: &BlockSpec) -> Option<PendingInput> {
    spec.meta
        .get(META_PENDING_INPUT)
        .and_then(PendingInput::from_json)
}
/// Per-spawn token authenticating env reports (a protected `ZENTERM_` name).
pub const ENV_REPORT_TOKEN: &str = "ZENTERM_REPORT_TOKEN";
/// Largest env delta persisted (serialized JSON bytes).
pub const MAX_ENV_DELTA: usize = 64 * 1024;

// ── env delta ─────────────────────────────────────────────────────────────────────────────

/// Names whose values are never captured (identity, per-shell bookkeeping, loader paths).
pub fn never_capture(name: &str) -> bool {
    zenterm_config::env::is_protected(name)
        || matches!(
            name,
            "PWD" | "OLDPWD" | "SHLVL" | "_" | "COLUMNS" | "LINES" | "ZDOTDIR"
        )
        || name.starts_with("TERM")
        || name.starts_with("DYLD_")
        || name.starts_with("LD_")
}

/// Secret-like names (`*TOKEN*`, `*SECRET*`, `*PASSWORD*`, `*PASSWD*`, `*CREDENTIAL*`,
/// `*API_KEY*`, `*PRIVATE*`, case-insensitive): skipped and counted, never written to disk.
pub fn is_secret_like(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    [
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "CREDENTIAL",
        "API_KEY",
        "PRIVATE",
    ]
    .iter()
    .any(|s| n.contains(s))
}

/// The shell-exported environment delta of a pane.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct EnvDelta {
    pub set: BTreeMap<String, String>,
    pub unset: BTreeSet<String>,
    /// Secret-like names left out.
    pub skipped: u32,
}

impl std::fmt::Debug for EnvDelta {
    /// Names only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnvDelta")
            .field("set", &self.set.keys().collect::<Vec<_>>())
            .field("unset", &self.unset)
            .field("skipped", &self.skipped)
            .finish()
    }
}

impl EnvDelta {
    /// Build from untrusted JSON (`{"set":{..},"unset":[..],"skipped":N}`): invalid,
    /// never-captured and secret-like names are dropped (secret-like ones counted).
    pub fn from_json(v: &Value) -> Option<Self> {
        let obj = v.as_object()?;
        let mut d = EnvDelta {
            skipped: obj
                .get("skipped")
                .and_then(Value::as_u64)
                .map_or(0, |n| u32::try_from(n.min(10_000)).unwrap_or(0)),
            ..Self::default()
        };
        let keep = |name: &str, d: &mut EnvDelta| -> bool {
            if !zenterm_config::env::is_valid_name(name) || never_capture(name) {
                false
            } else if is_secret_like(name) {
                d.skipped += 1;
                false
            } else {
                true
            }
        };
        if let Some(set) = obj.get("set").and_then(Value::as_object) {
            for (k, v) in set {
                let Some(v) = v.as_str() else { continue };
                if keep(k, &mut d) && !v.contains('\0') {
                    d.set.insert(k.clone(), v.to_owned());
                }
            }
        }
        if let Some(unset) = obj.get("unset").and_then(Value::as_array) {
            for k in unset.iter().filter_map(Value::as_str) {
                if keep(k, &mut d) && !d.set.contains_key(k) {
                    d.unset.insert(k.to_owned());
                }
            }
        }
        Some(d)
    }

    /// The meta JSON value.
    pub fn to_json(&self) -> Value {
        json!({"set": self.set, "unset": self.unset, "skipped": self.skipped})
    }

    /// `true` when nothing is set or unset.
    pub fn is_empty(&self) -> bool {
        self.set.is_empty() && self.unset.is_empty()
    }

    /// Serialized size in bytes.
    pub fn size(&self) -> usize {
        self.to_json().to_string().len()
    }

    /// Spawn overrides, applied after the layered env.
    pub fn overrides(&self) -> Vec<EnvOverride> {
        self.unset
            .iter()
            .map(|k| EnvOverride::Unset(k.clone()))
            .chain(
                self.set
                    .iter()
                    .map(|(k, v)| EnvOverride::Set(k.clone(), v.clone())),
            )
            .collect()
    }
}

/// `report` (relative to a shell spawned with `base`) as a delta relative to the original
/// spawn env.
pub fn compose(base: Option<&EnvDelta>, report: EnvDelta) -> EnvDelta {
    let Some(base) = base else { return report };
    let mut m = base.clone();
    for k in report.unset {
        m.set.remove(&k);
        m.unset.insert(k);
    }
    for (k, v) in report.set {
        m.unset.remove(&k);
        m.set.insert(k, v);
    }
    m.skipped = report.skipped;
    m
}

/// Why an env report was dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportError {
    /// No token was issued for this pane, or the report's token is missing / wrong.
    Token,
    /// Not base64 / JSON of the expected shape.
    Malformed,
    /// Larger than [`MAX_ENV_DELTA`].
    TooLarge,
}

fn tokens_equal(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Decode an env report (`token`, `data` = base64 JSON) against the pane's `expected` token.
pub fn parse_env_report(expected: Option<&str>, token: &str, data: &str) -> Result<EnvDelta, ReportError> {
    match expected {
        Some(want) if !want.is_empty() && tokens_equal(want, token) => {}
        _ => return Err(ReportError::Token),
    }
    if data.len() > 4 * MAX_ENV_DELTA {
        return Err(ReportError::TooLarge);
    }
    let raw = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .map_err(|_| ReportError::Malformed)?;
    let v: Value = serde_json::from_slice(&raw).map_err(|_| ReportError::Malformed)?;
    let d = EnvDelta::from_json(&v).ok_or(ReportError::Malformed)?;
    if d.size() > MAX_ENV_DELTA {
        return Err(ReportError::TooLarge);
    }
    Ok(d)
}

/// A fresh per-spawn report token (128 cryptographically random bits, hex).
///
/// # Panics
/// Panics if the OS CSPRNG (`getrandom`) fails instead of falling back to a predictable seed.
pub fn new_token() -> String {
    let mut b = [0u8; 16];
    if let Err(err) = getrandom::fill(&mut b) {
        panic!("OS CSPRNG unavailable while generating env report token: {err}");
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ── reattach or respawn ───────────────────────────────────────────────────────────────────

/// Explicit argv for a spec (e.g. `zt run` blocks); `None` runs the user's shell.
pub type ArgvFn = Arc<dyn Fn(&BlockSpec) -> Option<Vec<String>> + Send + Sync>;

/// How [`open`] starts panes.
#[derive(Clone, Default)]
pub struct RestoreConfig {
    /// Run panes as durable jobs (falls back to an in-process PTY if the holder is down).
    pub durable: Option<Arc<DurableJobs>>,
    /// Shell program (default [`user_shell`]).
    pub shell: Option<String>,
    /// Explicit argv per spec (run without shell integration or resume).
    pub argv_of: Option<ArgvFn>,
    /// Type the agent resume command after a respawn (`term.resume_agents`).
    pub resume_agents: bool,
}

impl std::fmt::Debug for RestoreConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RestoreConfig")
            .field(
                "durable",
                &self.durable.as_ref().map(|d| d.socket_path().to_path_buf()),
            )
            .field("shell", &self.shell)
            .field("resume_agents", &self.resume_agents)
            .finish()
    }
}

/// How a pane came up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// New pane: no restore state in the spec.
    Spawned,
    /// A live durable job was reattached.
    Reattached,
    /// The spec carried restore state but no live job: spawned again.
    Respawned,
}

/// The resume command queued for the first ready prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumePlan {
    pub agent: AgentMeta,
    /// The command line (no trailing newline).
    pub command: String,
}

impl ResumePlan {
    /// `Resumed <kind> session <id8>` (`Resumed <kind> session` without an id).
    pub fn notice(&self) -> String {
        match self.agent.session.as_deref() {
            Some(id) => format!(
                "Resumed {} session {}",
                self.agent.kind.name(),
                id.chars().take(8).collect::<String>()
            ),
            None => format!("Resumed {} session", self.agent.kind.name()),
        }
    }
}

/// A started pane process and what [`open`] decided.
pub struct Opened {
    pub backend: Box<dyn PtyBackend>,
    /// Output to show before live output (the durable ring).
    pub replay: Vec<u8>,
    /// The durable job, if the pane runs as one.
    pub job: Option<String>,
    /// The env report token of the running shell.
    pub token: Option<String>,
    pub outcome: Outcome,
    /// Resume command for the first prompt (respawn with `term:agent` only).
    pub resume: Option<ResumePlan>,
    /// The env delta applied at respawn.
    pub env: Option<EnvDelta>,
    /// The delta the running shell was spawned with (its reports are relative to it).
    pub base: Option<EnvDelta>,
    /// Persisted unsubmitted injected input draft, if any.
    pub pending_input: Option<PendingInput>,
    /// Whether `pending_input` must be re-injected once the newly started process is ready.
    pub restore_pending_input: bool,
    /// `true` when this pane was spawned with an explicit `argv` command rather than a login shell.
    pub is_argv: bool,
}

impl std::fmt::Debug for Opened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Opened")
            .field("job", &self.job)
            .field("outcome", &self.outcome)
            .field("replay_len", &self.replay.len())
            .field("resume", &self.resume)
            .field("env", &self.env)
            .finish()
    }
}

impl Opened {
    /// Parse the ring replay into `terminal` (its stale terminal replies are discarded) and
    /// return the state signals to apply ([`replay_state_signals`]).
    pub fn replay_into(&self, terminal: &mut zenterm_vt::Terminal) -> Vec<TermSignal> {
        if self.replay.is_empty() {
            return Vec::new();
        }
        let signals = terminal.advance(&self.replay);
        let _ = terminal.take_pty_replies();
        replay_state_signals(signals)
    }

    /// The session-side restore state for the pane `spec` opened as `self`.
    pub fn pane_restore(&self, spec: &BlockSpec) -> PaneRestore {
        let mut pane = PaneRestore::from_spec(spec);
        pane.set_token(self.token.clone());
        pane.set_env_base(self.base.clone());
        pane.set_restore(self.resume.clone(), self.env.as_ref().map_or(0, |e| e.skipped));
        pane.set_pending_input_state(self.pending_input.clone(), self.restore_pending_input);
        pane.set_is_argv(self.is_argv);
        pane
    }

    /// Meta to persist right away: the new `term:job` (or its removal).
    pub fn initial_meta(&self, spec: &BlockSpec) -> Map<String, Value> {
        let mut meta = Map::new();
        let stored = spec.meta.get(META_JOB).and_then(Value::as_str);
        match self.job.as_deref() {
            Some(job) if stored != Some(job) => {
                meta.insert(META_JOB.into(), job.into());
            }
            None if stored.is_some() => {
                meta.insert(META_JOB.into(), Value::Null);
            }
            _ => {}
        }
        meta
    }

    /// The toast text for this restore (resume + skipped secret-like names), if any.
    pub fn notice(&self) -> Option<String> {
        compose_notice(self.resume.as_ref(), self.env.as_ref().map_or(0, |e| e.skipped))
    }
}

fn compose_notice(resume: Option<&ResumePlan>, skipped: u32) -> Option<String> {
    let skipped = match skipped {
        0 => None,
        1 => Some("1 secret-like variable not restored".to_owned()),
        n => Some(format!("{n} secret-like variables not restored")),
    };
    match (resume.map(ResumePlan::notice), skipped) {
        (Some(r), Some(s)) => Some(format!("{r} · {s}")),
        (Some(r), None) => Some(r),
        (None, Some(s)) => Some(format!("Restored shell environment · {s}")),
        (None, None) => None,
    }
}

/// The env delta stored in `spec`.
pub fn env_of(spec: &BlockSpec) -> Option<EnvDelta> {
    spec.meta.get(META_ENV).and_then(EnvDelta::from_json)
}

/// The agent stored in `spec`.
pub fn agent_of(spec: &BlockSpec) -> Option<AgentMeta> {
    spec.meta.get(META_AGENT).and_then(AgentMeta::from_json)
}

fn is_dir(p: &str) -> bool {
    Path::new(p).is_dir()
}

/// The spec to (re)spawn: cwd = `spec.cwd` if it still exists, else `hot_cwd` (never `~`
/// when either is usable); env = layered env followed by the captured delta.
pub fn respawn_spec(spec: &BlockSpec, hot_cwd: Option<&str>, env: Option<&EnvDelta>) -> BlockSpec {
    let mut s = spec.clone();
    if !s.cwd.as_deref().is_some_and(is_dir)
        && let Some(hot) = hot_cwd.filter(|h| is_dir(h))
    {
        s.cwd = Some(hot.to_owned());
    }
    if let Some(d) = env {
        s.env.extend(d.overrides());
    }
    s
}

/// Reattach the pane's live durable job, or (re)spawn it — see the module docs.
pub fn open(
    cfg: &RestoreConfig,
    spec: &BlockSpec,
    size: GridSize,
    hot_cwd: Option<&str>,
) -> io::Result<Opened> {
    if !spec.connection.is_local() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "crash restore applies to local panes only",
        ));
    }
    let argv = cfg.argv_of.as_ref().and_then(|f| f(spec));
    let is_argv = argv.is_some();
    let pending_input = pending_input_of(spec);
    let had_state = [META_JOB, META_ENV, META_AGENT, META_PENDING_INPUT]
        .iter()
        .any(|k| spec.meta.contains_key(*k));
    let durable = cfg.durable.as_ref().and_then(|d| match d.client() {
        Ok(_) => Some(d),
        Err(e) => {
            tracing::warn!(error = %e, "durable job holder unavailable; using an in-process PTY");
            None
        }
    });
    let existing_job = durable.and_then(|jobs| {
        let by_meta = spec
            .meta
            .get(META_JOB)
            .and_then(Value::as_str)
            .and_then(|job_id| jobs.live_job(job_id, &spec.block_id));
        if by_meta.is_some() {
            return by_meta;
        }
        // Fallback: if `term:job` was stale or missing (e.g. crash between spawn and SQLite
        // persistence), recover any live owned job already running for this block instead of
        // spawning a duplicate.
        let by_block = jobs.live_job_for_block(&spec.block_id);
        if let Some(ref recovered) = by_block {
            tracing::info!(
                block = %spec.block_id,
                job = %recovered.id,
                stored_job = ?spec.meta.get(META_JOB).and_then(serde_json::Value::as_str),
                "recovered live durable job by block_id"
            );
        }
        by_block
    });
    if let (Some(jobs), Some(job)) = (durable, existing_job) {
        let program = job.cmd.first().cloned().unwrap_or_default();
        let shell = zenterm_shell_integration::detect_shell(&program);
        const REATTACH_BACKOFFS: [Duration; 4] = [
            Duration::from_millis(0),
            Duration::from_millis(50),
            Duration::from_millis(150),
            Duration::from_millis(350),
        ];
        let mut last_err: Option<io::Error> = None;
        let mut still_alive = true;
        for (attempt, delay) in REATTACH_BACKOFFS.iter().enumerate() {
            if !delay.is_zero() {
                std::thread::sleep(*delay);
                if jobs.live_job(&job.id, &spec.block_id).is_none() {
                    still_alive = false;
                    break;
                }
            }
            match jobs.attach(&job, shell, size) {
                Ok((backend, replay)) => {
                    let restore_pending_input = pending_input
                        .as_ref()
                        .is_some_and(|p| p.injected_job.as_deref() != Some(job.id.as_str()));
                    return Ok(Opened {
                        token: job
                            .meta
                            .get(crate::durable::TOKEN_KEY)
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        backend: Box::new(backend),
                        replay,
                        job: Some(job.id),
                        outcome: Outcome::Reattached,
                        resume: None,
                        env: None,
                        base: job
                            .meta
                            .get(crate::durable::ENV_BASE_KEY)
                            .and_then(EnvDelta::from_json),
                        pending_input,
                        restore_pending_input,
                        is_argv,
                    });
                }
                Err(e) => {
                    let retryable = matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                            | io::ErrorKind::WouldBlock
                            | io::ErrorKind::BrokenPipe
                            | io::ErrorKind::ConnectionReset
                            | io::ErrorKind::ConnectionAborted
                            | io::ErrorKind::UnexpectedEof
                    );
                    tracing::warn!(
                        block = %spec.block_id,
                        job = %job.id,
                        attempt = attempt + 1,
                        retryable,
                        error = %e,
                        "reattach attempt failed"
                    );
                    last_err = Some(e);
                    if !retryable {
                        still_alive = jobs.live_job(&job.id, &spec.block_id).is_some();
                        break;
                    }
                }
            }
        }
        if let Some(e) = last_err {
            tracing::warn!(
                block = %spec.block_id,
                job = %job.id,
                still_alive,
                error = %e,
                "reattach failed; respawning"
            );
        }
        if still_alive {
            // Never spawn a replacement while the old job is still alive and holding locks.
            jobs.kill_and_remove_sync(&job.id);
        }
    }

    let env = env_of(spec).filter(|e| !e.is_empty() || e.skipped > 0);
    let rspec = respawn_spec(spec, hot_cwd, env.as_ref());
    let run_dir = zenterm_config::paths::runtime_dir();
    zenterm_config::paths::ensure_private_dir(&run_dir)?;
    let (program, args) = match &argv {
        Some(a) => {
            let (p, rest) = a.split_first().ok_or(io::ErrorKind::InvalidInput)?;
            (p.clone(), Some(rest.to_vec()))
        }
        None => (cfg.shell.clone().unwrap_or_else(user_shell), None),
    };
    let (mut spawn, shell) = spawn_spec(&rspec, size, &program, &run_dir)?;
    let token = match args {
        Some(a) => {
            spawn.args = a;
            None
        }
        None => {
            let t = new_token();
            spawn.env.push((ENV_REPORT_TOKEN.into(), t.clone()));
            Some(t)
        }
    };
    let resume = (cfg.resume_agents && argv.is_none())
        .then(|| agent_of(spec))
        .flatten()
        .and_then(|agent| {
            let command = resume_command(&agent)?;
            Some(ResumePlan { agent, command })
        });
    let outcome = if had_state {
        Outcome::Respawned
    } else {
        Outcome::Spawned
    };
    if let Some(jobs) = durable {
        let mut meta = Map::new();
        if let Some(t) = &token {
            meta.insert(crate::durable::TOKEN_KEY.into(), t.clone().into());
        }
        if let Some(e) = &env {
            meta.insert(crate::durable::ENV_BASE_KEY.into(), e.to_json());
        }
        match jobs
            .spawn(&spawn, &spec.block_id, meta)
            .and_then(|job| jobs.attach(&job, shell, size))
        {
            Ok((backend, replay)) => {
                let new_job_id = backend.job_id().to_owned();
                let restore_pending_input = pending_input
                    .as_ref()
                    .is_some_and(|p| p.injected_job.as_deref() != Some(new_job_id.as_str()));
                return Ok(Opened {
                    job: Some(new_job_id),
                    backend: Box::new(backend),
                    replay,
                    token,
                    outcome,
                    resume,
                    base: env.clone(),
                    env,
                    pending_input,
                    restore_pending_input,
                    is_argv,
                });
            }
            Err(e) => tracing::warn!(error = %e, "durable spawn failed; using an in-process PTY"),
        }
    }
    let restore_pending_input = pending_input.is_some();
    Ok(Opened {
        backend: Box::new(LocalPty::spawn(&spawn, shell)?),
        replay: Vec::new(),
        job: None,
        token,
        outcome,
        resume,
        base: env.clone(),
        env,
        pending_input,
        restore_pending_input,
        is_argv,
    })
}

/// Keep only the replayed signals that rebuild pane state (cwd, shell state, title, env
/// reports); side effects (clipboard writes, bells, `zt` requests, blocked-sequence toasts)
/// already happened before the GUI went away and are not repeated.
pub fn replay_state_signals(signals: Vec<TermSignal>) -> Vec<TermSignal> {
    signals
        .into_iter()
        .filter(|s| {
            matches!(
                s,
                TermSignal::Cwd { .. }
                    | TermSignal::Shell(_)
                    | TermSignal::ShellMeta(_)
                    | TermSignal::Prompt(_)
                    | TermSignal::Title(_)
            )
        })
        .collect()
}

// ── per-pane runtime state ────────────────────────────────────────────────────────────────

/// Persists meta changes for the host: `(block, updates)` with `null` removing a key. The
/// desktop wires it to `WindowShell::merge_block_meta` (MST-008); without one, updates go
/// through the zt handler as `{"verb":"meta.set","block":…,"meta":…}`, the route the desktop
/// already maps to `merge_block_meta`.
#[derive(Clone)]
pub struct MetaSink(pub Rc<MetaSinkFn>);

/// Signature of a [`MetaSink`].
pub type MetaSinkFn = dyn Fn(&BlockId, &Map<String, Value>, &mut Window, &mut App);

impl std::fmt::Debug for MetaSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MetaSink(..)")
    }
}

/// View-side restore state: the durable job (for a deliberate close) and the meta sink.
#[derive(Clone, Debug, Default)]
pub struct ViewRestore {
    /// The pane's durable job and its holder handle.
    pub durable: Option<(Arc<DurableJobs>, String)>,
    /// Where meta changes are persisted (else the zt handler `meta.set` route).
    pub meta_sink: Option<MetaSink>,
}

/// Everything [`crate::TermViewFactory::build`] hands the new view.
#[derive(Debug, Default)]
pub struct Installed {
    pub pane: PaneRestore,
    pub view: ViewRestore,
    /// Meta to persist right away (`term:job`).
    pub meta: Map<String, Value>,
    /// State signals parsed from the ring replay of a reattached job.
    pub replay_signals: Vec<TermSignal>,
}

/// Merge `updates` into `spec.meta` (`null` removes a key).
pub fn merge_meta(spec: &mut BlockSpec, updates: &Map<String, Value>) {
    for (k, v) in updates {
        if v.is_null() {
            spec.meta.remove(k);
        } else {
            spec.meta.insert(k.clone(), v.clone());
        }
    }
}

/// Session-side restore state of one pane (see the module docs).
#[derive(Debug, Default)]
pub struct PaneRestore {
    block: String,
    token: Option<String>,
    env: Option<EnvDelta>,
    /// The delta the running shell was spawned with; reports are composed onto it.
    base: Option<EnvDelta>,
    /// Variables the agent store lookup honours (`HOME`, `CLAUDE_CONFIG_DIR`, `CODEX_HOME`)
    /// from the layered env and the env delta.
    env_hint: BTreeMap<String, String>,
    /// `term:agent` currently present in the spec.
    agent_persisted: Option<Value>,
    prior_agent: Option<AgentMeta>,
    tracker: Option<AgentTracker>,
    pending_resume: Option<ResumePlan>,
    pending_notice: Option<String>,
    notice: Option<String>,
    /// Restore toasts and resume typing happened (first ready prompt).
    settled: bool,
    /// Unsubmitted injected input draft currently in the pane's input box (or awaiting restore).
    pending_input: Option<PendingInput>,
    /// Whether `pending_input` still needs to be re-injected into the current process.
    restore_pending_input: bool,
    /// True while a respawned shell is launching a resumed agent (`codex`/`opencode`/`zenpi`).
    awaiting_agent_resume: bool,
    /// True when this pane was spawned with an explicit `argv` command (e.g. agent launcher).
    is_argv: bool,
}

const HINT_VARS: [&str; 4] = ["HOME", "USERPROFILE", "CLAUDE_CONFIG_DIR", "CODEX_HOME"];

impl PaneRestore {
    /// State for `spec` (reads `term:env` / `term:agent`, layered env hints).
    pub fn from_spec(spec: &BlockSpec) -> Self {
        let mut env_hint = BTreeMap::new();
        for o in &spec.env {
            match o {
                EnvOverride::Set(k, v) if HINT_VARS.contains(&k.as_str()) => {
                    env_hint.insert(k.clone(), v.clone());
                }
                EnvOverride::Unset(k) => {
                    env_hint.remove(k);
                }
                _ => {}
            }
        }
        let env = env_of(spec);
        let mut r = Self {
            block: spec.block_id.to_string(),
            agent_persisted: spec.meta.get(META_AGENT).cloned(),
            prior_agent: agent_of(spec),
            pending_input: pending_input_of(spec),
            env_hint,
            ..Self::default()
        };
        if let Some(d) = &env {
            r.absorb_hints(d);
        }
        r.env = env;
        r
    }

    fn absorb_hints(&mut self, d: &EnvDelta) {
        for k in HINT_VARS {
            if let Some(v) = d.set.get(k) {
                self.env_hint.insert(k.to_owned(), v.clone());
            }
        }
    }

    /// The env report token of the running shell.
    pub fn set_token(&mut self, token: Option<String>) {
        self.token = token;
    }

    /// The env delta the running shell was spawned with (see [`Opened::base`]).
    pub fn set_env_base(&mut self, base: Option<EnvDelta>) {
        self.base = base;
    }

    /// Queue the resume command / restore notice for the first ready prompt.
    pub fn set_restore(&mut self, resume: Option<ResumePlan>, skipped: u32) {
        self.pending_notice = compose_notice(resume.as_ref(), skipped);
        self.awaiting_agent_resume = resume.is_some();
        self.pending_resume = resume;
    }

    /// Install the persisted pending injected input draft and whether this pane still needs to
    /// re-inject it into the newly started process.
    pub fn set_pending_input_state(&mut self, pending: Option<PendingInput>, needs_restore: bool) {
        self.pending_input = pending;
        self.restore_pending_input = needs_restore && self.pending_input.is_some();
    }

    /// Currently tracked unsubmitted injected input draft, if any.
    pub fn pending_input(&self) -> Option<&PendingInput> {
        self.pending_input.as_ref()
    }

    /// `true` when an unsubmitted injected draft is currently tracked for this pane.
    pub fn has_pending_input(&self) -> bool {
        self.pending_input.is_some()
    }

    /// `true` when the saved draft has not yet been re-injected into the current pane process.
    pub fn needs_pending_input_restore(&self) -> bool {
        self.restore_pending_input && self.pending_input.is_some()
    }

    /// `true` while a respawned shell pane is waiting for its resumed agent TUI to start.
    pub fn is_awaiting_agent_resume(&self) -> bool {
        self.awaiting_agent_resume
    }

    /// Record whether this pane runs an explicit `argv` command rather than a login shell.
    pub fn set_is_argv(&mut self, is_argv: bool) {
        self.is_argv = is_argv;
    }

    /// `true` when this pane runs an explicit `argv` command (e.g. a supervisor/agent wrapper).
    pub fn is_argv(&self) -> bool {
        self.is_argv
    }

    /// Record (or append to) an unsubmitted injected input draft and return the meta update to
    /// persist into the workspace store.
    pub fn record_injected(&mut self, text: &str, submit: bool, job: Option<&str>) -> Option<Effect> {
        let piece = sanitize_pending_text(text)?;
        let merged = match self.pending_input.take() {
            Some(mut prev) => {
                prev.text.push_str(&piece);
                let text = sanitize_pending_text(&prev.text)?;
                PendingInput {
                    text,
                    submit: submit || prev.submit,
                    injected_job: job.map(str::to_owned).or(prev.injected_job),
                }
            }
            None => PendingInput {
                text: piece,
                submit,
                injected_job: job.map(str::to_owned),
            },
        };
        let encoded = merged.to_json();
        self.pending_input = Some(merged);
        self.restore_pending_input = false;
        Some(Self::meta(META_PENDING_INPUT, encoded))
    }

    /// Mark a pending draft as delivered to `job`: clears it if it was submitted (`Enter` sent),
    /// otherwise records `injected_job` so subsequent crash reattaches will not double-paste it
    /// while a later restart/respawn still restores it.
    pub fn mark_pending_input_delivered(&mut self, job: Option<&str>, submitted: bool) -> Option<Effect> {
        self.restore_pending_input = false;
        if submitted {
            return self.clear_pending_input();
        }
        let draft = self.pending_input.as_mut()?;
        let new_job = job.map(str::to_owned);
        if draft.injected_job == new_job && !draft.submit {
            return None;
        }
        draft.injected_job = new_job;
        draft.submit = false;
        Some(Self::meta(META_PENDING_INPUT, draft.to_json()))
    }

    /// Clear any tracked pending injected draft and return the `null` meta removal effect.
    pub fn clear_pending_input(&mut self) -> Option<Effect> {
        self.restore_pending_input = false;
        self.pending_input
            .take()
            .map(|_| Self::meta(META_PENDING_INPUT, Value::Null))
    }

    /// Observe outgoing user-typed/pasted bytes while a pending injected draft is active:
    /// - plain Enter (`\r`, kitty unmodified Enter) or line cancel (`Ctrl+C`, `Ctrl+D`, `Ctrl+U`)
    ///   clears the persisted draft so an already-submitted/cancelled prompt is never re-injected;
    /// - Shift+Enter (`\n` / `\x1b[13;2u`) appends a newline;
    /// - Backspace (`0x7f`/`0x08`) pops the last character (clearing if now empty);
    /// - plain printable UTF-8 or bracketed paste (without `\r`) appends to the persisted draft.
    ///
    /// Does nothing when no pending injected draft is active (never records normal interactive
    /// keystrokes or password prompts).
    pub fn on_user_input_bytes(&mut self, bytes: &[u8], job: Option<&str>) -> Option<Effect> {
        if self.pending_input.is_none() || bytes.is_empty() {
            return None;
        }
        // Strip bracketed-paste framing if present so edits/pastes merge cleanly.
        let inner = bytes
            .strip_prefix(b"\x1b[200~")
            .and_then(|b| b.strip_suffix(b"\x1b[201~"))
            .unwrap_or(bytes);
        let is_bracketed = inner.len() != bytes.len();

        // Modified Shift+Enter inserts a newline inside agent composers instead of submitting.
        if !is_bracketed && (inner == b"\n" || inner == b"\x1b[13;2u") {
            return self.record_injected("\n", false, job);
        }
        // Plain Enter or cancel/kill-line clears the pending draft.
        if !is_bracketed
            && (inner == b"\x1b[13;1u" || inner.iter().any(|&b| matches!(b, b'\r' | 0x03 | 0x04 | 0x15)))
        {
            return self.clear_pending_input();
        }
        // Single Backspace / DEL removes the last character from the draft.
        if !is_bracketed && inner.iter().all(|&b| b == 0x7f || b == 0x08) {
            let draft = self.pending_input.as_mut()?;
            for _ in 0..inner.len() {
                draft.text.pop();
            }
            if draft.text.is_empty() {
                return self.clear_pending_input();
            }
            draft.injected_job = job.map(str::to_owned).or(draft.injected_job.take());
            return Some(Self::meta(META_PENDING_INPUT, draft.to_json()));
        }
        // Ignore arbitrary escape / control sequences (arrows, home/end, function keys).
        if inner.contains(&0x1b) {
            return None;
        }
        if let Ok(text) = std::str::from_utf8(inner) {
            let safe_text = text
                .chars()
                .all(|c| !c.is_control() || c == '\t' || (is_bracketed && (c == '\n' || c == '\r')));
            if safe_text && !text.is_empty() {
                let normalized = if is_bracketed {
                    text.replace("\r\n", "\n").replace('\r', "\n")
                } else {
                    text.to_owned()
                };
                return self.record_injected(&normalized, false, job);
            }
        }
        None
    }

    /// The last restore notice shown (`Resumed claude session 0b7c2a3e …`).
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// The current env delta.
    pub fn env(&self) -> Option<&EnvDelta> {
        self.env.as_ref()
    }

    /// The tracked agent, if one is running.
    pub fn agent(&self) -> Option<&AgentMeta> {
        self.tracker.as_ref().map(AgentTracker::meta)
    }

    fn lookup(&self, k: &str) -> Option<String> {
        self.env_hint.get(k).cloned().or_else(|| std::env::var(k).ok())
    }

    fn meta(key: &str, value: Value) -> Effect {
        let mut m = Map::new();
        m.insert(key.to_owned(), value);
        Effect::Meta(m)
    }

    fn publish_agent(&mut self) -> Vec<Effect> {
        let Some(v) = self.tracker.as_ref().map(|t| t.meta().to_json()) else {
            return Vec::new();
        };
        if self.agent_persisted.as_ref() == Some(&v) {
            return Vec::new();
        }
        self.agent_persisted = Some(v.clone());
        vec![Self::meta(META_AGENT, v)]
    }

    /// `OSC 16162;E` report (`{"token","data"}` from the VT core).
    pub fn on_env_report(&mut self, report: &Value) -> Vec<Effect> {
        let token = report.get("token").and_then(Value::as_str).unwrap_or("");
        let data = report.get("data").and_then(Value::as_str).unwrap_or("");
        match parse_env_report(self.token.as_deref(), token, data) {
            Ok(r) => {
                let d = compose(self.base.as_ref(), r);
                if self.env.as_ref() == Some(&d) {
                    return Vec::new();
                }
                self.absorb_hints(&d);
                let v = if d.is_empty() && d.skipped == 0 {
                    Value::Null
                } else {
                    d.to_json()
                };
                self.env = Some(d);
                vec![Self::meta(META_ENV, v)]
            }
            Err(e) => {
                tracing::debug!(reason = ?e, "env report dropped");
                Vec::new()
            }
        }
    }

    /// The shell accepted `cmd` in `cwd`.
    pub fn on_running(&mut self, cmd: &str, cwd: Option<&str>) -> Vec<Effect> {
        // Drop the previous tracker (and its claims) before claiming for the new one.
        self.tracker = None;
        let Some(meta) = parse_command(cmd) else {
            return Vec::new();
        };
        let mut t = AgentTracker::new(&self.block, cwd.map(str::to_owned), meta, SystemTime::now());
        if let Some(prior) = &self.prior_agent {
            t.adopt(prior);
        }
        let env = |k: &str| self.lookup(k);
        t.check(Instant::now(), true, &env);
        self.tracker = Some(t);
        self.publish_agent()
    }

    /// The shell is back at its prompt: type the queued resume command once (first prompt
    /// after a respawn), else forget the agent (it exited).
    pub fn on_ready(&mut self) -> Vec<Effect> {
        let mut out = Vec::new();
        if !self.settled {
            self.settled = true;
            if let Some(plan) = self.pending_resume.take() {
                let mut bytes = plan.command.into_bytes();
                bytes.push(b'\r');
                out.push(Effect::Write(bytes));
            }
            if let Some(n) = self.pending_notice.take() {
                self.notice = Some(n.clone());
                out.push(Effect::Toast(Toast {
                    kind: ToastKind::Info,
                    message: n,
                }));
            }
            if !out.is_empty() {
                // The resumed agent re-publishes term:agent when it starts.
                return out;
            }
        }
        self.awaiting_agent_resume = false;
        self.tracker = None;
        self.prior_agent = None;
        if self.agent_persisted.take().is_some() {
            out.push(Self::meta(META_AGENT, Value::Null));
        }
        out
    }

    /// Periodic re-check of the running agent's session id ([`crate::agent_session::RECHECK`]).
    pub fn tick(&mut self, now: Instant) -> Vec<Effect> {
        let Some(mut t) = self.tracker.take() else {
            return Vec::new();
        };
        let env = |k: &str| self.lookup(k);
        let changed = t.check(now, false, &env);
        self.tracker = Some(t);
        if changed { self.publish_agent() } else { Vec::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(v: &Value) -> String {
        base64::engine::general_purpose::STANDARD.encode(v.to_string())
    }

    #[test]
    fn reports_need_the_token() {
        let data = b64(&json!({"set": {"A": "1"}, "unset": [], "skipped": 0}));
        assert_eq!(parse_env_report(Some("tok"), "", &data), Err(ReportError::Token));
        assert_eq!(
            parse_env_report(Some("tok"), "bad", &data),
            Err(ReportError::Token)
        );
        assert_eq!(parse_env_report(None, "tok", &data), Err(ReportError::Token));
        assert_eq!(parse_env_report(Some(""), "", &data), Err(ReportError::Token));
        let d = parse_env_report(Some("tok"), "tok", &data).expect("ok");
        assert_eq!(d.set.get("A").map(String::as_str), Some("1"));
        assert_eq!(
            parse_env_report(Some("tok"), "tok", "!!"),
            Err(ReportError::Malformed)
        );
    }

    #[test]
    fn filters_and_counts() {
        let v = json!({"set": {
            "KEEP": "1", "GITHUB_TOKEN": "x", "db_password": "y", "AWS_SECRET_ACCESS_KEY": "z",
            "OPENAI_API_KEY": "k", "TERM": "dumb", "TERMINFO": "/t", "PWD": "/", "SHLVL": "3",
            "DYLD_INSERT_LIBRARIES": "/evil", "LD_PRELOAD": "/evil", "ZENTERM_X": "1",
            "BAD-NAME": "1", "NUL": "a\u{0}b", "MY_PRIVATE_KEY_PATH": "p", "_": "/bin/ls",
        }, "unset": ["GONE", "MY_CREDENTIALS", "PWD"], "skipped": 2});
        let d = EnvDelta::from_json(&v).expect("delta");
        assert_eq!(d.set.keys().collect::<Vec<_>>(), ["KEEP"]);
        assert_eq!(d.unset.iter().collect::<Vec<_>>(), ["GONE"]);
        assert_eq!(d.skipped, 2 + 6, "shell-side count plus 6 secret-like names");
        assert!(!format!("{d:?}").contains("\"1\""), "debug shows names only");
    }

    #[test]
    fn oversized_delta_dropped() {
        let big = "v".repeat(MAX_ENV_DELTA);
        let data = b64(&json!({"set": {"BIG": big}}));
        assert_eq!(
            parse_env_report(Some("t"), "t", &data),
            Err(ReportError::TooLarge)
        );
    }

    #[test]
    fn reports_compose_onto_the_respawn_base() {
        let base = EnvDelta {
            set: BTreeMap::from([("A".into(), "1".into()), ("B".into(), "2".into())]),
            unset: BTreeSet::from(["C".into()]),
            skipped: 4,
        };
        let report = EnvDelta {
            set: BTreeMap::from([("C".into(), "3".into()), ("D".into(), "4".into())]),
            unset: BTreeSet::from(["B".into()]),
            skipped: 1,
        };
        let m = compose(Some(&base), report.clone());
        assert_eq!(
            m.set,
            BTreeMap::from([
                ("A".into(), "1".into()),
                ("C".into(), "3".into()),
                ("D".into(), "4".into())
            ])
        );
        assert_eq!(m.unset, BTreeSet::from(["B".into()]));
        assert_eq!(m.skipped, 1);
        assert_eq!(compose(None, report.clone()), report);
    }

    #[test]
    fn tokens_are_random_hex() {
        let (a, b) = (new_token(), new_token());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn respawn_cwd_never_home() {
        let hot = tempfile::tempdir().expect("tmp");
        let hot_s = hot.path().to_string_lossy().into_owned();
        let spec = BlockSpec::new("blk-r".into(), "term").with_cwd("/definitely/gone");
        assert_eq!(
            respawn_spec(&spec, Some(&hot_s), None).cwd.as_deref(),
            Some(hot_s.as_str())
        );
        let d = EnvDelta {
            set: BTreeMap::from([("A".into(), "1".into())]),
            unset: BTreeSet::from(["B".into()]),
            skipped: 0,
        };
        let s = respawn_spec(
            &spec.with_env(vec![EnvOverride::Set("A".into(), "0".into())]),
            None,
            Some(&d),
        );
        assert_eq!(s.env.last(), Some(&EnvOverride::Set("A".into(), "1".into())));
    }

    #[test]
    fn resume_typed_once_then_agent_cleared() {
        let mut spec = BlockSpec::new("blk-p".into(), "term");
        spec.meta.insert(
            META_AGENT.into(),
            json!({"kind": "codex", "session": "deadbeef-0001", "flags": []}),
        );
        let mut r = PaneRestore::from_spec(&spec);
        let agent = agent_of(&spec).expect("agent");
        let command = resume_command(&agent).expect("cmd");
        r.set_restore(Some(ResumePlan { agent, command }), 2);
        let fx = r.on_ready();
        assert_eq!(fx[0], Effect::Write(b"codex resume deadbeef-0001\r".to_vec()));
        assert!(
            matches!(&fx[1], Effect::Toast(t) if t.message == "Resumed codex session deadbeef · 2 secret-like variables not restored")
        );
        assert_eq!(r.on_ready(), vec![PaneRestore::meta(META_AGENT, Value::Null)]);
        assert!(r.on_ready().is_empty(), "nothing more to clear or type");
    }

    #[test]
    fn pending_input_roundtrip_edits_and_job_idempotency() {
        let mut spec = BlockSpec::new("blk-draft".into(), "term");
        let mut r = PaneRestore::from_spec(&spec);
        // Normal typing when no draft is active is never recorded (protects password prompts).
        assert!(r.on_user_input_bytes(b"hunter2", Some("job-1")).is_none());
        assert!(!r.has_pending_input());

        // Inject without Enter -> persisted with injected_job.
        let fx = r
            .record_injected("round 1\x1b[201~ fix", false, Some("job-1"))
            .expect("meta");
        let Effect::Meta(map) = fx else {
            panic!("expected Meta")
        };
        merge_meta(&mut spec, &map);
        let decoded = pending_input_of(&spec).expect("persisted draft");
        assert_eq!(decoded.text, "round 1 fix");
        assert!(!decoded.submit);
        assert_eq!(decoded.injected_job.as_deref(), Some("job-1"));

        // User edits: Shift+Enter adds newline, typing appends, Backspace removes last char.
        assert!(r.on_user_input_bytes(b"\n", Some("job-1")).is_some());
        assert!(r.on_user_input_bytes(b"ok!", Some("job-1")).is_some());
        let fx_bs = r.on_user_input_bytes(b"\x7f", Some("job-1")).expect("bs");
        let Effect::Meta(map2) = fx_bs else {
            panic!("expected Meta")
        };
        merge_meta(&mut spec, &map2);
        assert_eq!(pending_input_of(&spec).unwrap().text, "round 1 fix\nok");

        // Enter clears draft so an already-submitted prompt is never re-injected.
        let fx_cr = r.on_user_input_bytes(b"\r", Some("job-1")).expect("clear");
        let Effect::Meta(map3) = fx_cr else {
            panic!("expected Meta")
        };
        assert_eq!(map3.get(META_PENDING_INPUT), Some(&Value::Null));
        assert!(!r.has_pending_input());

        // Ctrl+C / Ctrl+U also clear.
        r.record_injected("draft2", false, Some("job-1"));
        assert!(r.on_user_input_bytes(b"\x03", Some("job-1")).is_some());
        assert!(!r.has_pending_input());
        r.record_injected("draft3", false, Some("job-1"));
        assert!(r.on_user_input_bytes(b"\x15", Some("job-1")).is_some());
        assert!(!r.has_pending_input());
    }

    #[cfg(unix)]
    #[test]
    fn open_recovers_live_job_by_block_id_when_meta_job_stale_or_missing() {
        use zenterm_durable_job::{JobServer, JobServerConfig};

        let dir = tempfile::tempdir().expect("tmp");
        let sock = dir.path().join("jobs.sock");
        let _srv = JobServer::bind(JobServerConfig::new(&sock))
            .expect("bind")
            .start()
            .expect("start");
        let jobs = crate::durable::DurableJobs::new(&sock);
        let cfg = RestoreConfig {
            durable: Some(Arc::clone(&jobs)),
            shell: Some("/bin/sh".into()),
            argv_of: Some(Arc::new(|_| {
                Some(vec!["/bin/sh".into(), "-c".into(), "exec sleep 30".into()])
            })),
            resume_agents: false,
        };
        let mut spec = BlockSpec::new("blk-stale".into(), "term").with_cwd(dir.path().to_string_lossy());
        let first = open(&cfg, &spec, GridSize::default(), None).expect("first open");
        let first_job = first.job.clone().expect("job id");
        assert_eq!(first.outcome, Outcome::Spawned);
        // Simulate view hibernation while `spec.meta["term:job"]` was NEVER updated (stale/missing).
        drop(first);
        spec.meta
            .insert(META_JOB.into(), Value::String("job-old-dead".into()));
        let second = open(&cfg, &spec, GridSize::default(), None).expect("second open");
        assert_eq!(
            second.outcome,
            Outcome::Reattached,
            "must recover live job by block_id"
        );
        assert_eq!(second.job.as_deref(), Some(first_job.as_str()));
        // Initial meta must heal the stale `term:job` back to `first_job`.
        assert_eq!(
            second.initial_meta(&spec).get(META_JOB),
            Some(&Value::String(first_job.clone()))
        );
        drop(second);
        jobs.close_all();
    }

    #[cfg(unix)]
    #[test]
    fn open_sets_restore_pending_input_only_when_job_changed() {
        use zenterm_durable_job::{JobServer, JobServerConfig};

        let dir = tempfile::tempdir().expect("tmp");
        let sock = dir.path().join("jobs.sock");
        let _srv = JobServer::bind(JobServerConfig::new(&sock))
            .expect("bind")
            .start()
            .expect("start");
        let jobs = crate::durable::DurableJobs::new(&sock);
        let cfg = RestoreConfig {
            durable: Some(Arc::clone(&jobs)),
            shell: Some("/bin/sh".into()),
            argv_of: Some(Arc::new(|_| {
                Some(vec!["/bin/sh".into(), "-c".into(), "exec sleep 30".into()])
            })),
            resume_agents: false,
        };
        let mut spec = BlockSpec::new("blk-pend".into(), "term").with_cwd(dir.path().to_string_lossy());
        let first = open(&cfg, &spec, GridSize::default(), None).expect("spawn");
        let job1 = first.job.clone().expect("job1");
        spec.meta.insert(META_JOB.into(), Value::String(job1.clone()));
        spec.meta.insert(
            META_PENDING_INPUT.into(),
            PendingInput {
                text: "keep this prompt".into(),
                submit: false,
                injected_job: Some(job1.clone()),
            }
            .to_json(),
        );
        drop(first);

        // Crash & reattach to same live job -> draft already live in input box, do NOT re-inject.
        let reattached = open(&cfg, &spec, GridSize::default(), None).expect("reattach");
        assert_eq!(reattached.outcome, Outcome::Reattached);
        assert!(!reattached.restore_pending_input);
        assert_eq!(
            reattached.pending_input.as_ref().map(|p| p.text.as_str()),
            Some("keep this prompt")
        );
        drop(reattached);

        // Normal quit (all jobs closed) + restart -> new job spawned -> MUST re-inject draft.
        jobs.close_all();
        let respawned = open(&cfg, &spec, GridSize::default(), None).expect("respawn");
        assert_eq!(respawned.outcome, Outcome::Respawned);
        assert_ne!(respawned.job.as_deref(), Some(job1.as_str()));
        assert!(respawned.restore_pending_input);
        assert_eq!(
            respawned.pending_input.as_ref().map(|p| p.text.as_str()),
            Some("keep this prompt")
        );
        drop(respawned);
        jobs.close_all();
    }
}
