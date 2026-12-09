//! Bounded-concurrency Multi-Host Parallel Snippet Runner (`V15` §3.1).
use crate::session::SshConnection;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

/// Default maximum parallel SSH executions in a single batch run.
pub const DEFAULT_BATCH_CONCURRENCY: usize = 8;
/// Per-host output truncation cap for batch reports (256 KiB per stream).
pub const MAX_BATCH_STREAM_BYTES: usize = 256 * 1024;

/// Structured per-host result of a parallel snippet execution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchHostResult {
    pub host_id: String,
    pub host_label: String,
    pub exit_code: Option<u32>,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
    pub error: Option<String>,
}

/// Input target for [`run_parallel_exec`].
pub struct BatchTarget {
    pub host_id: String,
    pub host_label: String,
    pub conn: Arc<SshConnection>,
}

fn truncate_utf8(bytes: &[u8]) -> String {
    let slice = &bytes[..bytes.len().min(MAX_BATCH_STREAM_BYTES)];
    String::from_utf8_lossy(slice).into_owned()
}

/// Execute `command` across `targets` with at most `max_parallel` concurrent SSH `exec`
/// channels and a per-host `timeout`. Preserves input ordering in the returned report.
pub async fn run_parallel_exec(
    targets: Vec<BatchTarget>,
    command: String,
    max_parallel: usize,
    timeout: Duration,
) -> Vec<BatchHostResult> {
    let sem = Arc::new(Semaphore::new(max_parallel.max(1)));
    let mut handles = Vec::with_capacity(targets.len());

    for target in targets {
        let sem = Arc::clone(&sem);
        let cmd = command.clone();
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await;
            let t0 = Instant::now();
            match tokio::time::timeout(timeout, target.conn.exec(&cmd)).await {
                Ok(Ok(out)) => BatchHostResult {
                    host_id: target.host_id,
                    host_label: target.host_label,
                    exit_code: out.exit_status,
                    stdout: truncate_utf8(&out.stdout),
                    stderr: truncate_utf8(&out.stderr),
                    duration_ms: u64::try_from(t0.elapsed().as_millis()).unwrap_or(u64::MAX),
                    error: None,
                },
                Ok(Err(e)) => BatchHostResult {
                    host_id: target.host_id,
                    host_label: target.host_label,
                    exit_code: None,
                    stdout: String::new(),
                    stderr: String::new(),
                    duration_ms: u64::try_from(t0.elapsed().as_millis()).unwrap_or(u64::MAX),
                    error: Some(e.to_string()),
                },
                Err(_) => BatchHostResult {
                    host_id: target.host_id,
                    host_label: target.host_label,
                    exit_code: None,
                    stdout: String::new(),
                    stderr: String::new(),
                    duration_ms: u64::try_from(t0.elapsed().as_millis()).unwrap_or(u64::MAX),
                    error: Some("command timed out".into()),
                },
            }
        }));
    }

    let mut results = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(r) = h.await {
            results.push(r);
        }
    }
    results
}
