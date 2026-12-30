//! `HeadlessAgentBridge` v1/v2 (`C-ZT-V180-ZENPI-SYNERGY-SPEC` §3.3, `MST-020`, `MST-021`).
//!
//! Spawns and supervises local (or SSH-piped) `zenpi --mode headless --session <path>`
//! workers using `zenterm_durable_job::headless_agent::HeadlessAgentHandle`, mirroring
//! live heartbeat, status, sequence watermarks, and approval badges into
//! [`zenterm_srv::SynergyRegistry`] with zero TCP sockets and zero VT grid allocation.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use parking_lot::Mutex;
use zenterm_durable_job::headless_agent::{
    HeadlessAgentConfig, HeadlessAgentHandle, HeadlessAgentSnapshot, HeadlessAgentStatus,
    HeadlessResponseOutcome,
};
use zenterm_srv::SynergyRegistry;
use zenterm_view_api::{AgentKind, AgentNodeDto, AgentRuntimeMode, AgentStatus};

/// Active headless `zenpi` worker record.
pub struct ZenpiWorker {
    pub id: String,
    pub label: String,
    pub cwd: PathBuf,
    pub session_path: PathBuf,
    pub remote_host: Option<String>,
    pub handle: Arc<HeadlessAgentHandle>,
}

/// Manages headless `zenpi` sessions attached to the desktop host.
#[derive(Clone)]
pub struct ZenpiBridge {
    registry: SynergyRegistry,
    workers: Arc<Mutex<BTreeMap<String, ZenpiWorker>>>,
    zenpi_bin: PathBuf,
}

impl ZenpiBridge {
    /// Create a bridge publishing worker states into `registry`.
    pub fn new(registry: SynergyRegistry, zenpi_bin: Option<PathBuf>) -> Self {
        let bin = zenpi_bin
            .or_else(|| std::env::var_os("ZENPI_BIN").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("zenpi"));
        Self { registry, workers: Arc::new(Mutex::new(BTreeMap::new())), zenpi_bin: bin }
    }

    /// Spawn a local `zenpi --mode headless --session <session_path>` worker.
    pub fn spawn_local(
        &self, id: String, label: String, cwd: PathBuf, session_path: PathBuf,
    ) -> Result<AgentNodeDto> {
        self.spawn_local_with_env(id, label, cwd, session_path, Vec::new())
    }

    /// Spawn a local `zenpi --mode headless --session <session_path>` worker with explicit
    /// per-worker environment variables (`MST-021`, `TRM-017`). Secret-like env values are
    /// automatically redacted before anything enters the retained event ring or summary.
    pub fn spawn_local_with_env(
        &self, id: String, label: String, cwd: PathBuf, session_path: PathBuf, env: Vec<(String, String)>,
    ) -> Result<AgentNodeDto> {
        let mut cfg = HeadlessAgentConfig::zenpi_headless(&id, &session_path);
        cfg.program = self.zenpi_bin.to_string_lossy().into_owned();
        cfg.cwd = Some(cwd.clone());
        cfg.env = env;
        let handle = Arc::new(HeadlessAgentHandle::spawn(cfg).context("spawn zenpi headless worker")?);
        let snap = handle.snapshot();
        let dto = snapshot_to_dto(&id, &label, &cwd, &session_path, None, &snap);
        let worker = ZenpiWorker { id: id.clone(), label, cwd, session_path, remote_host: None, handle };
        self.workers.lock().insert(id, worker);
        let _ = self.registry.upsert(dto.clone(), Vec::new());
        Ok(dto)
    }

    /// Send a prompt turn to worker `id`.
    pub fn send_prompt(&self, id: &str, text: &str) -> Result<()> {
        let workers = self.workers.lock();
        let w = workers.get(id).with_context(|| format!("unknown zenpi worker {id}"))?;
        w.handle.send_prompt(text).context("send prompt")
    }

    /// Send a prompt turn tagged with an explicit `request_id` (`MST-021`).
    pub fn send_prompt_with_id(&self, id: &str, request_id: &str, text: &str) -> Result<()> {
        let workers = self.workers.lock();
        let w = workers.get(id).with_context(|| format!("unknown zenpi worker {id}"))?;
        w.handle.send_prompt_with_id(request_id, text).context("send prompt with id")
    }

    /// Wait up to `timeout` for worker `id`'s terminal response matching `request_id` without
    /// holding the worker registry lock (`MST-021`).
    pub fn wait_for_response(
        &self, id: &str, request_id: &str, timeout: Duration,
    ) -> Result<HeadlessResponseOutcome> {
        let handle = {
            let workers = self.workers.lock();
            let w = workers.get(id).with_context(|| format!("unknown zenpi worker {id}"))?;
            Arc::clone(&w.handle)
        };
        handle
            .wait_for_response(request_id, timeout)
            .with_context(|| format!("timed out waiting for response `{request_id}` from worker {id}"))
    }

    /// Send a prompt tagged with `request_id` and wait up to `timeout` for its terminal response.
    pub fn send_prompt_and_wait(
        &self, id: &str, request_id: &str, text: &str, timeout: Duration,
    ) -> Result<HeadlessResponseOutcome> {
        self.send_prompt_with_id(id, request_id, text)?;
        self.wait_for_response(id, request_id, timeout)
    }

    /// Point-in-time low-level snapshot of worker `id`.
    pub fn worker_snapshot(&self, id: &str) -> Option<HeadlessAgentSnapshot> {
        self.workers.lock().get(id).map(|w| w.handle.snapshot())
    }

    /// Retained secret-redacted JSONL event ring for worker `id`.
    pub fn recent_events(&self, id: &str) -> Vec<String> {
        self.workers.lock().get(id).map(|w| w.handle.recent_events()).unwrap_or_default()
    }

    /// Resume a disconnected headless session idempotently with inclusive replay
    /// (`>= from_sequence`; pass the first unseen sequence, `last_seen.saturating_add(1)`).
    pub fn resume_from(&self, id: &str, from_sequence: u64) -> Result<()> {
        let workers = self.workers.lock();
        let w = workers.get(id).with_context(|| format!("unknown zenpi worker {id}"))?;
        w.handle.send_resume(from_sequence).context("send resume sequence")
    }

    /// Approve or deny a pending approval request by ID.
    pub fn resolve_approval(&self, id: &str, approval_id: &str, approved: bool) -> Result<()> {
        let workers = self.workers.lock();
        let w = workers.get(id).with_context(|| format!("unknown zenpi worker {id}"))?;
        w.handle.send_approve(Some(approval_id), approved).context("send approve")
    }

    /// Cancel the running turn of worker `id`.
    pub fn cancel(&self, id: &str) -> Result<()> {
        let workers = self.workers.lock();
        let w = workers.get(id).with_context(|| format!("unknown zenpi worker {id}"))?;
        w.handle.send_cancel().context("send cancel")
    }

    /// Refresh all worker snapshots into [`SynergyRegistry`] and return them.
    pub fn sync_registry(&self) -> Vec<AgentNodeDto> {
        let workers = self.workers.lock();
        let mut out = Vec::with_capacity(workers.len());
        for w in workers.values() {
            let snap = w.handle.snapshot();
            let dto =
                snapshot_to_dto(&w.id, &w.label, &w.cwd, &w.session_path, w.remote_host.as_deref(), &snap);
            let _ = self.registry.upsert(dto.clone(), Vec::new());
            out.push(dto);
        }
        out
    }

    /// Return the latest `last_sequence` watermark observed from worker `id`.
    pub fn last_sequence(&self, id: &str) -> Option<u64> {
        self.workers.lock().get(id).and_then(|w| w.handle.snapshot().last_sequence)
    }

    /// Gracefully shut down and remove worker `id`.
    pub fn shutdown_worker(&self, id: &str) {
        if let Some(w) = self.workers.lock().remove(id) {
            let _ = w.handle.shutdown();
            self.registry.remove(id);
        }
    }

    /// Gracefully shut down every managed headless worker.
    pub fn shutdown_all(&self) {
        let all: Vec<ZenpiWorker> = {
            let mut guard = self.workers.lock();
            std::mem::take(&mut *guard).into_values().collect()
        };
        for w in all {
            let _ = w.handle.shutdown();
            self.registry.remove(&w.id);
        }
    }
}

fn snapshot_to_dto(
    id: &str, label: &str, cwd: &Path, session_path: &Path, remote_host: Option<&str>,
    snap: &HeadlessAgentSnapshot,
) -> AgentNodeDto {
    let status = match snap.status {
        HeadlessAgentStatus::Starting | HeadlessAgentStatus::Running => AgentStatus::Running,
        HeadlessAgentStatus::WaitingApproval => AgentStatus::WaitingApproval,
        HeadlessAgentStatus::Idle => AgentStatus::Idle,
        HeadlessAgentStatus::Green | HeadlessAgentStatus::Exited { code: Some(0) } => AgentStatus::Green,
        HeadlessAgentStatus::Red | HeadlessAgentStatus::Exited { code: Some(_) } => AgentStatus::Red,
        HeadlessAgentStatus::Exited { code: None } => AgentStatus::Disconnected,
    };
    AgentNodeDto {
        id: id.to_owned(),
        label: label.to_owned(),
        kind: AgentKind::ZenpiHeadless,
        runtime_mode: if remote_host.is_some() {
            AgentRuntimeMode::RemoteSsh
        } else {
            AgentRuntimeMode::Headless
        },
        host: remote_host.unwrap_or("local").to_owned(),
        cwd: cwd.display().to_string(),
        worktree: "main".to_owned(),
        status,
        summary: snap.summary.clone(),
        attention: snap.pending_approvals.len() as u32,
        heartbeat_ms: snap.heartbeat_ms,
        session_ref: Some(session_path.display().to_string()),
        block_id: None,
    }
}
