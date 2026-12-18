//! Headless agent process supervisor (`TRM-016`, `C-ZT-V180-ZENPI-SYNERGY-SPEC` §3.3).
//!
//! Launches and supervises headless agent processes (such as `zenpi --mode headless`
//! speaking strict LF-delimited JSONL over stdio pipes, or detached CLI agents)
//! with **zero VT grid allocation** while detached.
//!
//! Guarantees:
//! * Bounded event ring buffer (strict byte cap, never unbounded growth).
//! * Bounded line reader (overlong stdout/stderr lines are truncated rather than OOMing).
//! * Heartbeat timestamp tracking and approval/attention badge extraction (`waiting_approval`).
//! * Strict single-line valid-JSON validation on [`HeadlessAgentHandle::send_jsonl`].
//! * Graceful shutdown (`shutdown` JSONL + stdin EOF + bounded wait + kill) and child reaping
//!   on [`Drop`], with zero zombie processes.
#![forbid(unsafe_code)]

use crate::error::{JobError, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Default byte cap for a headless agent's retained event ring (128 KiB).
pub const DEFAULT_EVENT_RING_BYTES: usize = 128 * 1024;
/// Default maximum single JSONL line size accepted from or sent to a headless agent (64 KiB).
pub const MAX_EVENT_LINE_BYTES: usize = 64 * 1024;
/// Maximum characters retained in the human-readable status summary.
pub const MAX_SUMMARY_CHARS: usize = 240;
/// Maximum pending approval items tracked per agent.
pub const MAX_PENDING_APPROVALS: usize = 64;
/// Grace window after sending `shutdown` and closing stdin before sending kill.
const SHUTDOWN_WAIT: Duration = Duration::from_millis(500);
/// Poll interval while waiting for graceful shutdown.
const SHUTDOWN_POLL: Duration = Duration::from_millis(15);

/// Operational status of a supervised headless agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeadlessAgentStatus {
    #[default]
    Starting,
    Running,
    WaitingApproval,
    Idle,
    Green,
    Red,
    Exited {
        code: Option<i32>,
    },
}

impl HeadlessAgentStatus {
    /// Canonical lowercase status name aligned with `AgentGraphSnapshot`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "running",
            Self::Running => "running",
            Self::WaitingApproval => "waiting_approval",
            Self::Idle => "idle",
            Self::Green => "green",
            Self::Red => "red",
            Self::Exited { code: Some(0) } => "green",
            Self::Exited { code: Some(_) } => "red",
            Self::Exited { code: None } => "disconnected",
        }
    }

    /// Whether the process has reached a terminal state.
    pub const fn is_exited(self) -> bool {
        matches!(self, Self::Exited { .. })
    }
}

/// Launch configuration for a headless agent process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadlessAgentConfig {
    /// Stable agent identifier.
    pub id: String,
    /// Executable program name or path.
    pub program: String,
    /// Command-line arguments.
    pub args: Vec<String>,
    /// Optional working directory.
    pub cwd: Option<PathBuf>,
    /// Additional environment variables.
    pub env: Vec<(String, String)>,
    /// Maximum bytes retained in the event ring (clamped to >= 1).
    pub event_ring_bytes: usize,
    /// Maximum bytes retained per single line (clamped to >= 64).
    pub max_line_bytes: usize,
}

impl HeadlessAgentConfig {
    /// Builds a config for any detached CLI or JSONL agent process.
    pub fn new(id: impl Into<String>, program: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            program: program.into(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            event_ring_bytes: DEFAULT_EVENT_RING_BYTES,
            max_line_bytes: MAX_EVENT_LINE_BYTES,
        }
    }

    /// Convenience config for `zenpi --mode headless --session <session_path>`.
    pub fn zenpi_headless(id: impl Into<String>, session_path: impl AsRef<Path>) -> Self {
        let mut cfg = Self::new(id, "zenpi");
        cfg.args = vec![
            "--mode".into(),
            "headless".into(),
            "--session".into(),
            session_path.as_ref().to_string_lossy().into_owned(),
        ];
        cfg
    }
}

/// One unresolved approval request extracted from the agent's event stream.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingApproval {
    pub id: Option<String>,
    pub summary: String,
    pub sequence: Option<u64>,
    pub timestamp_ms: u64,
}

/// Fixed-byte-budget FIFO ring of recent event lines.
///
/// Pushing past `cap_bytes` evicts the oldest lines first; an individual line
/// larger than `cap_bytes` is safely truncated on a UTF-8 char boundary.
#[derive(Clone, Debug)]
pub struct HeadlessEventRing {
    lines: VecDeque<String>,
    bytes: usize,
    cap_bytes: usize,
    total_lines: u64,
    dropped_lines: u64,
}

impl HeadlessEventRing {
    /// Creates an empty ring capped at `cap_bytes` (clamped to >= 1).
    pub fn new(cap_bytes: usize) -> Self {
        Self {
            lines: VecDeque::new(),
            bytes: 0,
            cap_bytes: cap_bytes.max(1),
            total_lines: 0,
            dropped_lines: 0,
        }
    }

    /// Appends one line, evicting oldest entries so retained bytes never exceed `cap_bytes`.
    pub fn push(&mut self, line: String) {
        self.total_lines = self.total_lines.saturating_add(1);
        let entry = truncate_utf8_bytes(line, self.cap_bytes);
        while !self.lines.is_empty() && self.bytes + entry.len() > self.cap_bytes {
            if let Some(old) = self.lines.pop_front() {
                self.bytes = self.bytes.saturating_sub(old.len());
                self.dropped_lines = self.dropped_lines.saturating_add(1);
            }
        }
        self.bytes += entry.len();
        self.lines.push_back(entry);
    }

    /// Retained lines in chronological order (oldest first).
    pub fn lines(&self) -> Vec<String> {
        self.lines.iter().cloned().collect()
    }

    /// Number of retained lines.
    pub fn len_lines(&self) -> usize {
        self.lines.len()
    }

    /// Total UTF-8 bytes currently retained.
    pub fn len_bytes(&self) -> usize {
        self.bytes
    }

    /// Maximum retained byte budget.
    pub fn capacity_bytes(&self) -> usize {
        self.cap_bytes
    }

    /// Total lines ever pushed (retained + evicted).
    pub fn total_lines(&self) -> u64 {
        self.total_lines
    }

    /// Lines evicted due to byte-budget pressure.
    pub fn dropped_lines(&self) -> u64 {
        self.dropped_lines
    }

    /// Whether no lines are currently retained.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// Point-in-time snapshot of a supervised headless agent (zero VT grid allocated).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadlessAgentSnapshot {
    pub id: String,
    pub pid: u32,
    pub status: HeadlessAgentStatus,
    pub summary: String,
    pub attention: u32,
    pub waiting_approval: bool,
    pub last_sequence: Option<u64>,
    pub heartbeat_ms: u64,
    pub events_total: u64,
    pub events_dropped: u64,
    pub event_ring_bytes: usize,
    pub pending_approvals: Vec<PendingApproval>,
    pub exit_code: Option<i32>,
    /// Always `false` for headless agents — no terminal VT grid is allocated.
    pub vt_allocated: bool,
}

struct SharedState {
    status: HeadlessAgentStatus,
    summary: String,
    heartbeat_ms: u64,
    last_sequence: Option<u64>,
    pending_approvals: VecDeque<PendingApproval>,
    ring: HeadlessEventRing,
    exit_code: Option<i32>,
    exited: bool,
}

impl SharedState {
    fn new(ring_bytes: usize) -> Self {
        Self {
            status: HeadlessAgentStatus::Starting,
            summary: String::new(),
            heartbeat_ms: now_ms(),
            last_sequence: None,
            pending_approvals: VecDeque::new(),
            ring: HeadlessEventRing::new(ring_bytes),
            exit_code: None,
            exited: false,
        }
    }

    fn attention(&self) -> u32 {
        let approvals = self.pending_approvals.len() as u32;
        if approvals > 0 {
            approvals
        } else {
            u32::from(matches!(
                self.status,
                HeadlessAgentStatus::WaitingApproval | HeadlessAgentStatus::Red
            ))
        }
    }

    fn waiting_approval(&self) -> bool {
        !self.pending_approvals.is_empty() || matches!(self.status, HeadlessAgentStatus::WaitingApproval)
    }

    fn record_exit(&mut self, code: Option<i32>) {
        if !self.exited {
            self.exited = true;
            self.exit_code = code;
            self.status = HeadlessAgentStatus::Exited { code };
            self.heartbeat_ms = now_ms();
        }
    }

    fn apply_stdout_line(&mut self, line: &str) {
        let ts = now_ms();
        self.heartbeat_ms = ts;
        self.ring.push(line.to_owned());

        let Ok(val) = serde_json::from_str::<Value>(line) else {
            let clean = clean_summary(line);
            if !clean.is_empty() {
                self.summary = clean;
            }
            if !self.exited
                && !self.waiting_approval()
                && matches!(self.status, HeadlessAgentStatus::Starting)
            {
                self.status = HeadlessAgentStatus::Running;
            }
            return;
        };

        let Some(obj) = val.as_object() else {
            return;
        };

        let seq = obj
            .get("sequence")
            .or_else(|| obj.get("seq"))
            .and_then(Value::as_u64);
        if let Some(s) = seq {
            self.last_sequence = Some(self.last_sequence.map_or(s, |prev| prev.max(s)));
        }

        if let Some(explicit_ts) = obj
            .get("heartbeat_ms")
            .or_else(|| obj.get("timestamp_ms"))
            .and_then(Value::as_u64)
            .filter(|&v| v > 0)
        {
            self.heartbeat_ms = explicit_ts;
        }

        let event_kind = obj
            .get("type")
            .or_else(|| obj.get("event"))
            .or_else(|| obj.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let status_field = obj
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let requires_approval = obj
            .get("requires_approval")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || obj
                .get("waiting_approval")
                .and_then(Value::as_bool)
                .unwrap_or(false);

        let extracted_summary = obj
            .get("summary")
            .or_else(|| obj.get("message"))
            .or_else(|| obj.get("title"))
            .or_else(|| obj.get("text"))
            .or_else(|| obj.get("error"))
            .and_then(Value::as_str)
            .map(clean_summary)
            .filter(|s| !s.is_empty());

        if let Some(ref s) = extracted_summary {
            self.summary = s.clone();
        }

        let is_approval_request = requires_approval
            || matches!(
                event_kind.as_str(),
                "approval_required" | "approval_request" | "waiting_approval" | "permission_request"
            )
            || status_field == "waiting_approval";

        let is_approval_resolved = matches!(
            event_kind.as_str(),
            "approval_resolved" | "approved" | "denied" | "approval_cleared"
        );

        if is_approval_request {
            let approval_id = obj
                .get("approval_id")
                .or_else(|| obj.get("request_id"))
                .or_else(|| obj.get("id"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let summary = extracted_summary
                .or_else(|| obj.get("tool").and_then(Value::as_str).map(clean_summary))
                .unwrap_or_else(|| "approval required".into());
            // Replace existing entry with same approval id, else enqueue capped.
            if let Some(ref aid) = approval_id {
                self.pending_approvals
                    .retain(|p| p.id.as_deref() != Some(aid.as_str()));
            }
            if self.pending_approvals.len() >= MAX_PENDING_APPROVALS {
                self.pending_approvals.pop_front();
            }
            self.pending_approvals.push_back(PendingApproval {
                id: approval_id,
                summary,
                sequence: seq,
                timestamp_ms: self.heartbeat_ms,
            });
            if !self.exited {
                self.status = HeadlessAgentStatus::WaitingApproval;
            }
            return;
        }

        if is_approval_resolved {
            let resolved_id = obj
                .get("approval_id")
                .or_else(|| obj.get("request_id"))
                .or_else(|| obj.get("id"))
                .and_then(Value::as_str);
            if let Some(rid) = resolved_id {
                self.pending_approvals.retain(|p| p.id.as_deref() != Some(rid));
            } else {
                self.pending_approvals.pop_front();
            }
            if !self.exited && self.pending_approvals.is_empty() {
                self.status = HeadlessAgentStatus::Running;
            }
            return;
        }

        if self.exited {
            return;
        }

        match (event_kind.as_str(), status_field.as_str()) {
            (_, "green") | ("done" | "completed" | "green", _) if self.pending_approvals.is_empty() => {
                self.status = HeadlessAgentStatus::Green;
            }
            (_, "red") | ("error" | "failed" | "red", _) => {
                self.status = HeadlessAgentStatus::Red;
            }
            (_, "idle") | ("idle", _) if self.pending_approvals.is_empty() => {
                self.status = HeadlessAgentStatus::Idle;
            }
            (_, "running") => {
                if self.pending_approvals.is_empty() {
                    self.status = HeadlessAgentStatus::Running;
                }
            }
            ("heartbeat" | "ping", _) => {
                if matches!(self.status, HeadlessAgentStatus::Starting) && self.pending_approvals.is_empty() {
                    self.status = HeadlessAgentStatus::Running;
                }
            }
            _ => {
                if matches!(
                    self.status,
                    HeadlessAgentStatus::Starting | HeadlessAgentStatus::Idle
                ) && self.pending_approvals.is_empty()
                {
                    self.status = HeadlessAgentStatus::Running;
                }
            }
        }
    }

    fn apply_stderr_line(&mut self, line: &str) {
        self.heartbeat_ms = now_ms();
        let clean = clean_summary(line);
        if clean.is_empty() {
            return;
        }
        self.ring.push(format!("[stderr] {clean}"));
        if self.summary.is_empty() {
            self.summary = clean;
        }
    }

    fn snapshot(&self, id: &str, pid: u32) -> HeadlessAgentSnapshot {
        HeadlessAgentSnapshot {
            id: id.to_owned(),
            pid,
            status: self.status,
            summary: self.summary.clone(),
            attention: self.attention(),
            waiting_approval: self.waiting_approval(),
            last_sequence: self.last_sequence,
            heartbeat_ms: self.heartbeat_ms,
            events_total: self.ring.total_lines(),
            events_dropped: self.ring.dropped_lines(),
            event_ring_bytes: self.ring.len_bytes(),
            pending_approvals: self.pending_approvals.iter().cloned().collect(),
            exit_code: self.exit_code,
            vt_allocated: false,
        }
    }
}

/// Handle supervising a running headless agent process (zero VT grid allocation).
///
/// Dropping the handle gracefully shuts down and reaps the child process.
pub struct HeadlessAgentHandle {
    id: String,
    pid: u32,
    max_line_bytes: usize,
    stdin: Mutex<Option<ChildStdin>>,
    child: Arc<Mutex<Option<Child>>>,
    state: Arc<Mutex<SharedState>>,
    reader_thread: Mutex<Option<JoinHandle<()>>>,
    stderr_thread: Mutex<Option<JoinHandle<()>>>,
}

impl HeadlessAgentHandle {
    /// Launches a headless agent process with piped stdio and zero VT allocation.
    pub fn spawn(cfg: HeadlessAgentConfig) -> Result<Self> {
        if cfg.id.trim().is_empty() || cfg.id.chars().any(char::is_control) {
            return Err(JobError::Protocol("headless agent id must be non-empty".into()));
        }
        if cfg.program.trim().is_empty() {
            return Err(JobError::Protocol(
                "headless agent program must be non-empty".into(),
            ));
        }

        let mut cmd = Command::new(&cfg.program);
        cmd.args(&cfg.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(cwd) = &cfg.cwd {
            cmd.current_dir(cwd);
        }
        for (k, v) in &cfg.env {
            cmd.env(k, v);
        }

        let mut child = cmd.spawn()?;
        let pid = child.id();
        let stdin = child.stdin.take();
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("headless agent stdout pipe unavailable"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| io::Error::other("headless agent stderr pipe unavailable"))?;

        let max_line_bytes = cfg.max_line_bytes.max(64);
        let state = Arc::new(Mutex::new(SharedState::new(cfg.event_ring_bytes)));
        let child_arc = Arc::new(Mutex::new(Some(child)));

        let out_state = Arc::clone(&state);
        let out_child = Arc::clone(&child_arc);
        let out_id = cfg.id.clone();
        let reader_thread = std::thread::Builder::new()
            .name(format!("zt-hl-out-{out_id}"))
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                while let Ok(Some(line)) = read_bounded_line(&mut reader, max_line_bytes) {
                    if !line.is_empty() {
                        out_state.lock().apply_stdout_line(&line);
                    }
                }
                // Non-blocking reap check if the child has already exited on EOF.
                // Never block here: if stdout closed early while the child stayed alive,
                // leave `Child` in place so `shutdown()` / `Drop` can kill and reap it.
                let exited_code = {
                    let mut guard = out_child.lock();
                    if let Some(ch) = guard.as_mut() {
                        match ch.try_wait() {
                            Ok(Some(status)) => {
                                guard.take();
                                Some(status.code())
                            }
                            _ => None,
                        }
                    } else {
                        None
                    }
                };
                if let Some(code) = exited_code {
                    out_state.lock().record_exit(code);
                }
            })?;

        let err_state = Arc::clone(&state);
        let err_id = cfg.id.clone();
        let stderr_thread = std::thread::Builder::new()
            .name(format!("zt-hl-err-{err_id}"))
            .spawn(move || {
                let mut reader = BufReader::new(stderr);
                while let Ok(Some(line)) = read_bounded_line(&mut reader, max_line_bytes) {
                    if !line.is_empty() {
                        err_state.lock().apply_stderr_line(&line);
                    }
                }
            })?;

        Ok(Self {
            id: cfg.id,
            pid,
            max_line_bytes,
            stdin: Mutex::new(stdin),
            child: child_arc,
            state,
            reader_thread: Mutex::new(Some(reader_thread)),
            stderr_thread: Mutex::new(Some(stderr_thread)),
        })
    }

    /// Agent identifier.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Child process ID.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Sends one strict LF-delimited JSONL command line (e.g. `prompt`, `steer`, `cancel`,
    /// `approve`, `resume` with `from_sequence`, `shutdown`) to the agent's stdin.
    pub fn send_jsonl(&self, line: &str) -> Result<()> {
        let trimmed = line.strip_suffix('\n').unwrap_or(line);
        if trimmed.is_empty() {
            return Err(JobError::Protocol("empty JSONL line".into()));
        }
        if trimmed.contains('\n') || trimmed.contains('\r') {
            return Err(JobError::Protocol(
                "JSONL line must not contain embedded CR/LF".into(),
            ));
        }
        if trimmed.len() > self.max_line_bytes {
            return Err(JobError::Protocol(format!(
                "JSONL line exceeds limit ({} > {} bytes)",
                trimmed.len(),
                self.max_line_bytes
            )));
        }
        serde_json::from_str::<Value>(trimmed)
            .map_err(|e| JobError::Protocol(format!("invalid JSONL payload: {e}")))?;

        let mut guard = self.stdin.lock();
        let stdin = guard.as_mut().ok_or(JobError::Disconnected)?;
        stdin.write_all(trimmed.as_bytes()).map_err(JobError::from_io)?;
        stdin.write_all(b"\n").map_err(JobError::from_io)?;
        stdin.flush().map_err(JobError::from_io)?;
        Ok(())
    }

    /// Serializes `value` as compact JSON and sends it via [`Self::send_jsonl`].
    pub fn send_json(&self, value: &Value) -> Result<()> {
        let line = serde_json::to_string(value)
            .map_err(|e| JobError::Protocol(format!("serialize JSONL failed: {e}")))?;
        self.send_jsonl(&line)
    }

    /// Sends a `prompt` control message.
    pub fn send_prompt(&self, text: &str) -> Result<()> {
        self.send_json(&json!({ "type": "prompt", "text": text }))
    }

    /// Sends a `steer` control message.
    pub fn send_steer(&self, text: &str) -> Result<()> {
        self.send_json(&json!({ "type": "steer", "text": text }))
    }

    /// Sends a `cancel` control message.
    pub fn send_cancel(&self) -> Result<()> {
        self.send_json(&json!({ "type": "cancel" }))
    }

    /// Sends an `approve` control message for a pending approval request.
    pub fn send_approve(&self, approval_id: Option<&str>, approved: bool) -> Result<()> {
        let mut msg = json!({ "type": "approve", "approved": approved });
        if let Some(id) = approval_id {
            msg["approval_id"] = Value::String(id.to_owned());
        }
        self.send_json(&msg)
    }

    /// Sends a `resume` control message requesting inclusive replay starting at
    /// `from_sequence` (i.e. all events with sequence `>= from_sequence`, so callers
    /// should pass the first unseen sequence: `last_seen.saturating_add(1)`).
    pub fn send_resume(&self, from_sequence: u64) -> Result<()> {
        self.send_json(&json!({ "type": "resume", "from_sequence": from_sequence }))
    }

    /// Non-blocking exit status poll.
    pub fn poll_exit(&self) -> Option<i32> {
        let exited = {
            let mut guard = self.child.lock();
            if let Some(ch) = guard.as_mut() {
                match ch.try_wait() {
                    Ok(Some(status)) => {
                        guard.take();
                        Some(status.code())
                    }
                    _ => None,
                }
            } else {
                None
            }
        };
        if let Some(code) = exited {
            self.state.lock().record_exit(code);
        }
        self.state.lock().exit_code
    }

    /// Returns a current point-in-time snapshot after a non-blocking exit poll.
    pub fn snapshot(&self) -> HeadlessAgentSnapshot {
        let _ = self.poll_exit();
        self.state.lock().snapshot(&self.id, self.pid)
    }

    /// Retained event lines (bounded by `event_ring_bytes`), oldest first.
    pub fn recent_events(&self) -> Vec<String> {
        self.state.lock().ring.lines()
    }

    /// Last observed heartbeat timestamp (Unix milliseconds).
    pub fn heartbeat_ms(&self) -> u64 {
        self.state.lock().heartbeat_ms
    }

    /// Whether the agent currently awaits approval.
    pub fn is_waiting_approval(&self) -> bool {
        let _ = self.poll_exit();
        self.state.lock().waiting_approval()
    }

    /// Number of attention/approval badges currently active.
    pub fn attention_count(&self) -> u32 {
        let _ = self.poll_exit();
        self.state.lock().attention()
    }

    /// Gracefully stops the agent (`shutdown` JSONL + stdin EOF + bounded wait + kill),
    /// reaps the child process, joins reader threads, and returns the exit code if known.
    pub fn shutdown(&self) -> Option<i32> {
        // Best-effort graceful shutdown notification, then close stdin.
        let _ = self.send_jsonl(r#"{"type":"shutdown"}"#);
        drop(self.stdin.lock().take());

        // Take ownership of `Child` (if reader didn't already reap it on EOF).
        let maybe_child = self.child.lock().take();
        if let Some(mut ch) = maybe_child {
            let deadline = Instant::now() + SHUTDOWN_WAIT;
            let mut exit_code = None;
            let mut finished = false;
            while Instant::now() < deadline {
                match ch.try_wait() {
                    Ok(Some(status)) => {
                        exit_code = status.code();
                        finished = true;
                        break;
                    }
                    Ok(None) => std::thread::sleep(SHUTDOWN_POLL),
                    Err(_) => {
                        finished = true;
                        break;
                    }
                }
            }
            if !finished {
                let _ = ch.kill();
                if let Ok(status) = ch.wait() {
                    exit_code = status.code();
                }
            }
            self.state.lock().record_exit(exit_code);
        }

        if let Some(t) = self.reader_thread.lock().take() {
            let _ = t.join();
        }
        if let Some(t) = self.stderr_thread.lock().take() {
            let _ = t.join();
        }

        self.state.lock().exit_code
    }
}

impl Drop for HeadlessAgentHandle {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

/// Reads one LF-delimited line while retaining at most `max_bytes` bytes.
/// Any excess bytes before the next `\n` are discarded without allocating.
fn read_bounded_line<R: BufRead>(reader: &mut R, max_bytes: usize) -> io::Result<Option<String>> {
    let mut kept = Vec::new();
    let mut saw_any = false;
    loop {
        let buf = match reader.fill_buf() {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if buf.is_empty() {
            break;
        }
        saw_any = true;
        let (consume, done) = match buf.iter().position(|&b| b == b'\n') {
            Some(pos) => (pos + 1, true),
            None => (buf.len(), false),
        };
        let content_len = if done { consume - 1 } else { consume };
        if kept.len() < max_bytes {
            let take = (max_bytes - kept.len()).min(content_len);
            kept.extend_from_slice(&buf[..take]);
        }
        reader.consume(consume);
        if done {
            break;
        }
    }
    if !saw_any {
        return Ok(None);
    }
    if kept.last() == Some(&b'\r') {
        kept.pop();
    }
    Ok(Some(String::from_utf8_lossy(&kept).into_owned()))
}

fn truncate_utf8_bytes(s: String, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

fn clean_summary(s: &str) -> String {
    let mut out = String::new();
    let mut prev_space = false;
    for c in s.chars() {
        if out.chars().count() >= MAX_SUMMARY_CHARS {
            break;
        }
        if c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
            continue;
        }
        if c.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    out.trim_end().to_owned()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_ring_enforces_strict_byte_cap() {
        let mut ring = HeadlessEventRing::new(20);
        ring.push("1234567890".into()); // 10
        ring.push("abcdefghij".into()); // 20
        assert_eq!(ring.len_lines(), 2);
        assert_eq!(ring.len_bytes(), 20);
        assert_eq!(ring.dropped_lines(), 0);

        ring.push("XXXXX".into()); // evicts first line
        assert_eq!(ring.len_lines(), 2);
        assert!(ring.len_bytes() <= 20);
        assert_eq!(ring.dropped_lines(), 1);
        assert_eq!(ring.total_lines(), 3);
        assert_eq!(ring.lines(), vec!["abcdefghij", "XXXXX"]);

        // Oversized UTF-8 line truncates cleanly on a char boundary.
        ring.push("你好世界你好世界你好世界".into());
        assert_eq!(ring.len_lines(), 1);
        assert!(ring.len_bytes() <= 20);
    }

    #[test]
    fn bounded_line_reader_truncates_without_unbounded_growth() {
        let mut input = b"abcdef0123456789\nshort\r\n".as_slice();
        let l1 = read_bounded_line(&mut input, 6).unwrap().unwrap();
        let l2 = read_bounded_line(&mut input, 6).unwrap().unwrap();
        let l3 = read_bounded_line(&mut input, 6).unwrap();
        assert_eq!(l1, "abcdef");
        assert_eq!(l2, "short");
        assert_eq!(l3, None);
    }

    #[cfg(unix)]
    #[test]
    fn supervises_jsonl_agent_tracks_heartbeat_approvals_resume_and_reaps() {
        let script = r#"
while IFS= read -r line; do
  case "$line" in
    *'"type":"resume"'*)
      printf '{"type":"status","status":"running","sequence":10,"summary":"resumed from checkpoint"}\n'
      ;;
    *'"type":"prompt"'*)
      printf '{"type":"approval_required","approval_id":"ap-1","sequence":11,"summary":"rm temp file"}\n'
      ;;
    *'"type":"approve"'*)
      printf '{"type":"approval_resolved","approval_id":"ap-1","sequence":12,"summary":"approved"}\n'
      printf '{"type":"done","sequence":13,"summary":"all clear"}\n'
      ;;
    *'"type":"shutdown"'*)
      exit 0
      ;;
  esac
done
"#;
        let mut cfg = HeadlessAgentConfig::new("ag-test", "/bin/sh");
        cfg.args = vec!["-c".into(), script.into()];
        cfg.event_ring_bytes = 4096;

        let handle = HeadlessAgentHandle::spawn(cfg).expect("spawn headless");
        assert_eq!(handle.id(), "ag-test");
        assert!(!handle.snapshot().vt_allocated);

        // Strict LF-JSONL validation rejects malformed or multiline input.
        assert!(handle.send_jsonl("not json").is_err());
        assert!(handle.send_jsonl("{\"a\":1}\n{\"b\":2}").is_err());

        handle.send_resume(9).expect("send resume");
        let wait_for = |pred: &dyn Fn(&HeadlessAgentSnapshot) -> bool| -> HeadlessAgentSnapshot {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let s = handle.snapshot();
                if pred(&s) {
                    return s;
                }
                assert!(Instant::now() < deadline, "timed out; snapshot = {s:?}");
                std::thread::sleep(Duration::from_millis(15));
            }
        };

        let s1 = wait_for(&|s| s.last_sequence == Some(10));
        assert_eq!(s1.status, HeadlessAgentStatus::Running);
        assert!(s1.heartbeat_ms > 0);
        assert!(!s1.vt_allocated);

        handle.send_prompt("clean up").expect("send prompt");
        let s2 = wait_for(&|s| s.waiting_approval);
        assert_eq!(s2.status, HeadlessAgentStatus::WaitingApproval);
        assert_eq!(s2.attention, 1);
        assert_eq!(s2.pending_approvals[0].id.as_deref(), Some("ap-1"));
        assert!(handle.is_waiting_approval());

        handle.send_approve(Some("ap-1"), true).expect("send approve");
        let s3 = wait_for(&|s| s.last_sequence == Some(13));
        assert!(!s3.waiting_approval);
        assert_eq!(s3.attention, 0);
        assert_eq!(s3.status, HeadlessAgentStatus::Green);
        assert_eq!(s3.summary, "all clear");

        let code = handle.shutdown();
        assert_eq!(code, Some(0));
        let s4 = handle.snapshot();
        assert!(s4.status.is_exited());
        assert_eq!(s4.exit_code, Some(0));
        assert!(!handle.recent_events().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn drop_kills_and_reaps_stubborn_child() {
        let mut cfg = HeadlessAgentConfig::new("ag-sleep", "/bin/sh");
        cfg.args = vec!["-c".into(), "exec sleep 60".into()];
        let handle = HeadlessAgentHandle::spawn(cfg).expect("spawn sleep");
        assert!(handle.pid() > 0);
        let code = handle.shutdown();
        // SIGKILL on Unix reports None from ExitStatus::code().
        assert!(code.is_none() || code == Some(0));
        assert!(handle.snapshot().status.is_exited());
    }

    #[test]
    fn zenpi_headless_config_uses_expected_flags() {
        let cfg = HeadlessAgentConfig::zenpi_headless("z-1", "/tmp/sess.jsonl");
        assert_eq!(cfg.program, "zenpi");
        assert_eq!(cfg.args, ["--mode", "headless", "--session", "/tmp/sess.jsonl"]);
        assert_eq!(cfg.event_ring_bytes, DEFAULT_EVENT_RING_BYTES);
    }
}
