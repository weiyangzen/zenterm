//! Durable local panes (`V12_FIXES_SPEC.md` §4.1): the pane's shell runs as a job of the
//! `zenterm-jobd` holder ([`zenterm_durable_job`]), a separate process, so a GUI crash leaves
//! the shell, its children (agents included), its cwd and its exported environment running.
//!
//! * [`DurableJobs`] — the shared handle (one per app): lazily connected [`JobClient`],
//!   spawn / attach, and the lifecycle calls the desktop makes: [`DurableJobs::close_block`]
//!   (pane closed: kill + remove), [`DurableJobs::close_all`] (normal quit) and
//!   [`DurableJobs::reap_orphans`] (startup: jobs whose pane no longer exists).
//! * [`DurableBackend`] — a [`PtyBackend`] over one job. Dropping it, or
//!   [`PtyBackend::kill`] (which the pane calls when its view is dropped), only **detaches**:
//!   a view going away is indistinguishable from teardown, and a crash runs no code at all,
//!   so the job is only ever killed by an explicit close.
//!
//! Jobs carry `meta.owner = "zenterm-term-view"`, the pane's block id, and the pane's env
//! report token (`meta["term:report_token"]`, in the holder's private store, never in the
//! workspace store) so a reattached pane keeps accepting the shell's env reports.
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use zenterm_durable_job::{
    Job, JobClient, JobError, JobStatus, JobStream, ProcInfo, PtySize, SpawnRequest, StreamCloser,
    StreamEvent,
};
use zenterm_pty::SpawnSpec;
use zenterm_view_api::BlockId;

use crate::backend::{GridSize, PtyBackend};
use crate::shell::ShellKind;

/// Job meta key naming the app that owns a job.
pub const OWNER_KEY: &str = "owner";
/// Owner tag of panes started by this crate.
pub const OWNER: &str = "zenterm-term-view";
/// Job meta key holding the pane's env report token.
pub const TOKEN_KEY: &str = "term:report_token";
/// Job meta key holding the env delta the job was respawned with (the shell reports changes
/// relative to its own spawn env, so the pane composes them with this base).
pub const ENV_BASE_KEY: &str = "term:env_base";
/// Reply timeout of the input connection: a full PTY input queue blocks the holder's write,
/// and keystrokes must wait for it rather than fail.
const WRITE_TIMEOUT: Duration = Duration::from_secs(24 * 3600);
/// Largest input frame sent at once.
const WRITE_CHUNK: usize = 64 * 1024;
/// How long one foreground/cwd answer is reused (the pane asks for both per poll).
const PROC_CACHE: Duration = Duration::from_millis(250);
/// How long a close waits for the killed job to exit before removing its record.
const CLOSE_WAIT: Duration = Duration::from_secs(5);

fn to_io(e: JobError) -> io::Error {
    match e {
        JobError::Io(e) => e,
        JobError::NotFound(id) => io::Error::new(io::ErrorKind::NotFound, format!("no such job: {id}")),
        JobError::Timeout => io::Error::new(io::ErrorKind::TimedOut, "job server timed out"),
        JobError::Disconnected => io::Error::new(io::ErrorKind::BrokenPipe, "job server disconnected"),
        e => io::Error::other(e.to_string()),
    }
}

/// The block a job belongs to (`block_id`, or `meta.block_id` when the holder's store does
/// not know the block).
pub fn job_block(job: &Job) -> Option<String> {
    job.block_id.as_ref().map(|b| b.to_string()).or_else(|| {
        job.meta
            .get("block_id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    })
}

/// `true` for jobs started by this crate.
pub fn is_owned(job: &Job) -> bool {
    job.meta.get(OWNER_KEY).and_then(serde_json::Value::as_str) == Some(OWNER)
}

/// Shared handle on the durable job holder (see the module docs).
/// Lookup callback returning each existing block's authoritative `term:job` id, if any.
pub type ActiveBlockJobsLookup<'a> =
    &'a dyn Fn(&[BlockId]) -> anyhow::Result<HashMap<BlockId, Option<String>>>;

pub struct DurableJobs {
    socket: PathBuf,
    client: Mutex<Option<Arc<JobClient>>>,
    /// block → job of the panes attached in this process.
    panes: Mutex<HashMap<String, String>>,
}

impl std::fmt::Debug for DurableJobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DurableJobs")
            .field("socket", &self.socket)
            .finish()
    }
}

impl DurableJobs {
    /// A handle on the holder serving `socket` (`zenterm_durable_job::default_socket_path()`
    /// in production). Nothing connects until the first pane is built.
    pub fn new(socket: impl Into<PathBuf>) -> Arc<Self> {
        Arc::new(Self {
            socket: socket.into(),
            client: Mutex::new(None),
            panes: Mutex::new(HashMap::new()),
        })
    }

    /// The holder socket.
    pub fn socket_path(&self) -> &Path {
        &self.socket
    }

    /// The control client (connects, or reconnects after the holder restarted).
    pub fn client(&self) -> io::Result<Arc<JobClient>> {
        let mut c = self.client.lock();
        if let Some(cl) = c.as_ref() {
            if cl.ping().is_ok() {
                return Ok(Arc::clone(cl));
            }
            *c = None;
        }
        let cl = Arc::new(JobClient::connect(&self.socket).map_err(to_io)?);
        *c = Some(Arc::clone(&cl));
        Ok(cl)
    }

    /// The job `job_id` if it is alive, owned by this crate and belongs to `block`.
    pub fn live_job(&self, job_id: &str, block: &BlockId) -> Option<Job> {
        let job = self.client().ok()?.job(job_id).ok()?;
        let alive = matches!(job.status, JobStatus::Running | JobStatus::Detached);
        (alive && is_owned(&job) && job_block(&job).as_deref() == Some(block.as_str())).then_some(job)
    }

    /// Fallback lookup: find the newest live owned job currently held for `block` in the job
    /// holder, even if `spec.meta["term:job"]` was stale or missing (e.g. after a crash right
    /// between `spawn` and persisting `term:job`).
    pub fn live_job_for_block(&self, block: &BlockId) -> Option<Job> {
        let jobs = self.client().ok()?.list_jobs().ok()?;
        jobs.into_iter()
            .filter(|job| {
                matches!(job.status, JobStatus::Running | JobStatus::Detached)
                    && is_owned(job)
                    && job_block(job).as_deref() == Some(block.as_str())
            })
            .max_by(|a, b| a.created_ms.cmp(&b.created_ms).then_with(|| a.id.cmp(&b.id)))
    }

    /// Synchronously kill `job_id` and wait (bounded) to remove its record from the holder.
    /// Used before a fallback respawn so an unattachable job can never linger as an orphan
    /// holding child process locks.
    pub fn kill_and_remove_sync(&self, job_id: &str) {
        if let Ok(c) = self.client() {
            kill_and_remove(&c, job_id, CLOSE_WAIT);
        }
    }

    /// Start `spawn` as a job for `block` (detached until attached); `meta` is stored with
    /// the job in the holder (the env report token, the restored env base).
    pub fn spawn(
        &self,
        spawn: &SpawnSpec,
        block: &BlockId,
        meta: serde_json::Map<String, serde_json::Value>,
    ) -> io::Result<Job> {
        let mut req = SpawnRequest::new(
            std::iter::once(spawn.program.clone())
                .chain(spawn.args.iter().cloned())
                .collect(),
            spawn.cwd.clone(),
        );
        req.env_remove = spawn.env_remove.clone();
        req.env = spawn.env.clone();
        req.size = spawn.size;
        req.block_id = Some(block.to_string());
        req.meta.extend(meta);
        req.meta.insert(OWNER_KEY.into(), OWNER.into());
        self.client()?.spawn(&req).map_err(to_io)
    }

    /// Attach to `job`: returns the backend and the ring replay. A resize away from and back
    /// to `size` follows, so full-screen programs redraw.
    pub fn attach(
        self: &Arc<Self>,
        job: &Job,
        shell: ShellKind,
        size: GridSize,
    ) -> io::Result<(DurableBackend, Vec<u8>)> {
        let client = self.client()?;
        let (replay, stream) = client.attach(&job.id).map_err(to_io)?;
        let closer = stream.closer().map_err(to_io)?;
        let writer = JobClient::connect(&self.socket)
            .map_err(to_io)?
            .with_timeout(WRITE_TIMEOUT);
        let size: PtySize = size.into();
        let bump = PtySize {
            cols: size.cols.saturating_add(1),
            ..size
        };
        for s in [bump, size] {
            if let Err(e) = client.resize(&job.id, s) {
                tracing::debug!(job = %job.id, error = %e, "redraw resize failed");
            }
        }
        let block = job_block(job).unwrap_or_default();
        self.panes.lock().insert(block.clone(), job.id.clone());
        Ok((
            DurableBackend {
                jobs: Arc::clone(self),
                client,
                writer: Some(writer),
                job_id: job.id.clone(),
                block,
                shell,
                stream: Some(stream),
                closer: Some(closer),
                state: Arc::default(),
                proc: Mutex::new(None),
            },
            replay,
        ))
    }

    /// The job of a pane attached in this process.
    pub fn job_of(&self, block: &BlockId) -> Option<String> {
        self.panes.lock().get(block.as_str()).cloned()
    }

    fn forget(&self, block: &str, job_id: &str) {
        let mut p = self.panes.lock();
        if p.get(block).is_some_and(|j| j == job_id) {
            p.remove(block);
        }
    }

    /// The pane `block` was closed: kill its job and remove the record (in the background;
    /// returns at once). Returns `false` when no job of this process belongs to `block`.
    pub fn close_block(self: &Arc<Self>, block: &BlockId) -> bool {
        let Some(job_id) = self.panes.lock().remove(block.as_str()) else {
            return false;
        };
        self.close_job(job_id);
        true
    }

    /// Kill `job_id` and remove its record in the background.
    pub fn close_job(self: &Arc<Self>, job_id: String) {
        let jobs = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("zenterm-job-close".into())
            .spawn(move || {
                if let Ok(c) = jobs.client() {
                    kill_and_remove(&c, &job_id, CLOSE_WAIT);
                }
            });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "could not start the job close thread");
        }
    }

    /// Normal quit: kill and remove every job this app owns (blocking, bounded by a few
    /// seconds per job). Returns how many jobs were closed.
    pub fn close_all(&self) -> usize {
        self.panes.lock().clear();
        self.reap(&|_| false)
    }

    /// Kill and remove owned jobs whose block `keep` rejects (and records of owned jobs that
    /// already exited). Call once the workspace is restored, with "is this block still in the
    /// store". Returns how many jobs were removed.
    pub fn reap_orphans(&self, keep: &dyn Fn(&BlockId) -> bool) -> usize {
        self.reap(&|job: &Job| job_block(job).is_some_and(|b| keep(&BlockId::new(b))))
    }

    /// Batched orphan reaper that also cleans up superseded detached jobs:
    /// - any owned job whose block no longer exists in `active`;
    /// - any owned exited job;
    /// - any owned `Detached` job whose block DOES exist AND whose authoritative `term:job` in
    ///   `active` points to a *different* job that is currently live in the holder and at least
    ///   as new (`job.created_ms <= active_job.created_ms`).
    ///
    /// If `active` returns `Err`, no live job is reaped.
    pub fn reap_orphans_with_active(&self, active: ActiveBlockJobsLookup<'_>) -> usize {
        let Ok(c) = self.client() else { return 0 };
        let Ok(jobs) = c.list_jobs() else { return 0 };
        let owned: Vec<&Job> = jobs.iter().filter(|j| is_owned(j)).collect();
        if owned.is_empty() {
            return 0;
        }
        let mut live_created: HashMap<&str, i64> = HashMap::new();
        let mut live_blocks: Vec<BlockId> = Vec::new();
        for job in &owned {
            if !matches!(job.status, JobStatus::Exited { .. }) {
                live_created.insert(job.id.as_str(), job.created_ms);
                if let Some(b) = job_block(job) {
                    live_blocks.push(BlockId::new(b));
                }
            }
        }
        let present = if live_blocks.is_empty() {
            Some(HashMap::new())
        } else {
            active(&live_blocks).ok()
        };
        let mut n = 0;
        for job in owned {
            let exited = matches!(job.status, JobStatus::Exited { .. });
            let (orphan, superseded) = match &present {
                Some(map) => match job_block(job).map(BlockId::new) {
                    None => (true, false),
                    Some(bid) => match map.get(&bid) {
                        None => (true, false),
                        Some(Some(auth_id))
                            if auth_id != &job.id
                                && matches!(job.status, JobStatus::Detached)
                                && live_created
                                    .get(auth_id.as_str())
                                    .is_some_and(|&auth_ms| job.created_ms <= auth_ms) =>
                        {
                            tracing::warn!(
                                job = %job.id,
                                active_job = %auth_id,
                                block = %bid,
                                "reaping superseded detached orphan job"
                            );
                            (false, true)
                        }
                        Some(_) => (false, false),
                    },
                },
                // When unsure (SQLite busy), keep live jobs: reaping is destructive.
                None => (false, false),
            };
            if exited || orphan || superseded {
                kill_and_remove(&c, &job.id, CLOSE_WAIT);
                n += 1;
            }
        }
        n
    }

    /// Batched variant of [`Self::reap_orphans`] (`MST-018`): passes all owned live job
    /// block ids to `existing` in a single slice (allowing 1 batched SQLite query per tick
    /// instead of N round-trips). If `existing` returns `Err`, no live job is reaped.
    pub fn reap_orphans_batch(
        &self,
        existing: &dyn Fn(&[BlockId]) -> anyhow::Result<std::collections::HashSet<BlockId>>,
    ) -> usize {
        let Ok(c) = self.client() else { return 0 };
        let Ok(jobs) = c.list_jobs() else { return 0 };
        let owned: Vec<&Job> = jobs.iter().filter(|j| is_owned(j)).collect();
        if owned.is_empty() {
            return 0;
        }
        let live_blocks: Vec<BlockId> = owned
            .iter()
            .filter(|j| !matches!(j.status, JobStatus::Exited { .. }))
            .filter_map(|j| job_block(j).map(BlockId::new))
            .collect();
        let present = if live_blocks.is_empty() {
            Some(std::collections::HashSet::new())
        } else {
            existing(&live_blocks).ok()
        };
        let mut n = 0;
        for job in owned {
            let exited = matches!(job.status, JobStatus::Exited { .. });
            let orphan = match &present {
                Some(set) => job_block(job).is_none_or(|b| !set.contains(&BlockId::new(b))),
                // When unsure (SQLite busy), keep live jobs: reaping is destructive.
                None => false,
            };
            if exited || orphan {
                kill_and_remove(&c, &job.id, CLOSE_WAIT);
                n += 1;
            }
        }
        n
    }

    fn reap(&self, keep: &dyn Fn(&Job) -> bool) -> usize {
        let Ok(c) = self.client() else { return 0 };
        let Ok(jobs) = c.list_jobs() else { return 0 };
        let mut n = 0;
        for job in jobs.iter().filter(|j| is_owned(j)) {
            let exited = matches!(job.status, JobStatus::Exited { .. });
            if exited || !keep(job) {
                kill_and_remove(&c, &job.id, CLOSE_WAIT);
                n += 1;
            }
        }
        n
    }
}

/// `kill`, wait (bounded) for the exit to be recorded, then `remove`.
fn kill_and_remove(c: &JobClient, job_id: &str, wait: Duration) {
    if let Err(e) = c.kill(job_id) {
        tracing::debug!(job = %job_id, error = %e, "job kill");
    }
    remove_when_exited(c, job_id, wait);
}

/// `remove`, retried (bounded by `wait`) while the holder still records the job as running.
fn remove_when_exited(c: &JobClient, job_id: &str, wait: Duration) {
    let deadline = Instant::now() + wait;
    loop {
        match c.remove(job_id) {
            Ok(()) | Err(JobError::NotFound(_)) => return,
            Err(JobError::StillRunning(_)) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                tracing::debug!(job = %job_id, error = %e, "job remove");
                return;
            }
        }
    }
}

#[derive(Default)]
struct StreamState {
    exit: Mutex<Option<i32>>,
    detached: AtomicBool,
}

/// A pane backend over one durable job (see the module docs).
pub struct DurableBackend {
    jobs: Arc<DurableJobs>,
    client: Arc<JobClient>,
    writer: Option<JobClient>,
    job_id: String,
    block: String,
    shell: ShellKind,
    stream: Option<JobStream>,
    closer: Option<StreamCloser>,
    state: Arc<StreamState>,
    proc: Mutex<Option<(Instant, Option<ProcInfo>)>>,
}

impl DurableBackend {
    /// The job id.
    pub fn job_id(&self) -> &str {
        &self.job_id
    }

    fn proc_info(&self) -> Option<ProcInfo> {
        let mut cache = self.proc.lock();
        if let Some((at, info)) = cache.as_ref()
            && at.elapsed() < PROC_CACHE
        {
            return info.clone();
        }
        let info = self.client.proc_info(&self.job_id).ok();
        *cache = Some((Instant::now(), info.clone()));
        info
    }

    /// Deliberate close: kill the job and remove its record (in the background).
    pub fn close(&mut self) {
        self.detach();
        self.jobs.forget(&self.block, &self.job_id);
        self.jobs.close_job(self.job_id.clone());
    }

    fn detach(&mut self) {
        self.state.detached.store(true, Ordering::SeqCst);
        if let Some(c) = self.closer.take() {
            c.close();
        }
    }
}

impl Drop for DurableBackend {
    fn drop(&mut self) {
        self.detach();
    }
}

impl PtyBackend for DurableBackend {
    fn take_reader(&mut self) -> Option<Box<dyn Read + Send>> {
        let stream = self.stream.take()?;
        Some(Box::new(DurableReader {
            stream,
            pending: Vec::new(),
            pos: 0,
            state: Arc::clone(&self.state),
            on_exit: Some({
                let jobs = Arc::clone(&self.jobs);
                let (block, job) = (self.block.clone(), self.job_id.clone());
                Box::new(move || {
                    // The shell exited: its record is no longer needed (the holder persists
                    // the exit just after announcing it, so removal may need a retry).
                    jobs.forget(&block, &job);
                    let spawned = std::thread::Builder::new()
                        .name("zenterm-job-remove".into())
                        .spawn(move || {
                            if let Ok(c) = jobs.client() {
                                remove_when_exited(&c, &job, CLOSE_WAIT);
                            }
                        });
                    if let Err(e) = spawned {
                        tracing::debug!(error = %e, "could not start the job remove thread");
                    }
                })
            }),
        }))
    }
    fn take_writer(&mut self) -> Option<Box<dyn Write + Send>> {
        let client = self.writer.take()?;
        Some(Box::new(DurableWriter {
            client,
            job_id: self.job_id.clone(),
        }))
    }
    fn resize(&self, size: GridSize) -> io::Result<()> {
        self.client.resize(&self.job_id, size.into()).map_err(to_io)
    }
    fn shell(&self) -> ShellKind {
        self.shell
    }
    fn foreground_name(&self) -> Option<String> {
        self.proc_info()?.foreground
    }
    fn process_cwd(&self) -> Option<PathBuf> {
        self.proc_info()?.cwd.map(PathBuf::from)
    }
    fn try_wait(&mut self) -> Option<i32> {
        *self.state.exit.lock()
    }
    /// Detach only — called when the pane's view goes away, which may be a crash-like
    /// teardown; [`DurableBackend::close`] / [`DurableJobs::close_block`] kill the job.
    fn kill(&mut self) {
        self.detach();
    }
}

type ExitHook = Box<dyn FnOnce() + Send>;

/// Live output of the job; EOF when it exits or the stream is detached.
struct DurableReader {
    stream: JobStream,
    pending: Vec<u8>,
    pos: usize,
    state: Arc<StreamState>,
    on_exit: Option<ExitHook>,
}

impl Read for DurableReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.pos < self.pending.len() {
                let n = buf.len().min(self.pending.len() - self.pos);
                buf[..n].copy_from_slice(&self.pending[self.pos..self.pos + n]);
                self.pos += n;
                return Ok(n);
            }
            if self.state.detached.load(Ordering::SeqCst) {
                return Ok(0);
            }
            match self.stream.next_event(Duration::from_secs(3600)) {
                Ok(Some(StreamEvent::Output(b))) => {
                    self.pending = b;
                    self.pos = 0;
                }
                Ok(Some(StreamEvent::Exited(code))) => {
                    *self.state.exit.lock() = Some(code);
                    if let Some(hook) = self.on_exit.take() {
                        hook();
                    }
                    return Ok(0);
                }
                Ok(None) => {}
                Err(e) => {
                    if !self.state.detached.load(Ordering::SeqCst) {
                        // The holder went away under a live pane.
                        tracing::warn!(error = %e, "durable job stream ended");
                        self.state
                            .exit
                            .lock()
                            .get_or_insert(zenterm_durable_job::LOST_EXIT_CODE);
                    }
                    return Ok(0);
                }
            }
        }
    }
}

/// Keystrokes and pastes for the job (its own connection, so input never queues behind
/// foreground polls).
struct DurableWriter {
    client: JobClient,
    job_id: String,
}

impl Write for DurableWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = buf.len().min(WRITE_CHUNK);
        self.client.write(&self.job_id, &buf[..n]).map_err(to_io)?;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(all(unix, test))]
mod tests {
    use super::*;
    use zenterm_durable_job::{JobServer, JobServerConfig};

    fn server() -> (
        tempfile::TempDir,
        zenterm_durable_job::RunningJobServer,
        Arc<DurableJobs>,
    ) {
        let d = tempfile::tempdir().expect("tmp");
        let sock = d.path().join("run/jobs.sock");
        let s = JobServer::bind(JobServerConfig::new(&sock))
            .expect("bind")
            .start()
            .expect("start");
        (d, s, DurableJobs::new(sock))
    }

    fn sh(dir: &Path, script: &str) -> SpawnSpec {
        SpawnSpec {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
            cwd: dir.to_path_buf(),
            env_remove: vec![],
            env: vec![("ZT_DURABLE_T".into(), "v1".into())],
            size: PtySize::cells(24, 80),
        }
    }

    fn read_until(r: &mut dyn Read, needle: &str) -> String {
        let (mut out, mut buf) = (Vec::new(), [0u8; 4096]);
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline && !String::from_utf8_lossy(&out).contains(needle) {
            match r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => out.extend_from_slice(&buf[..n]),
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    #[test]
    fn round_trip_detach_reattach_close() {
        let (d, _srv, jobs) = server();
        let block = BlockId::new("blk-dur");
        let job = jobs
            .spawn(
                &sh(
                    d.path(),
                    "echo env=$ZT_DURABLE_T; while read l; do echo got-$l; done",
                ),
                &block,
                serde_json::Map::from_iter([(TOKEN_KEY.to_owned(), "tok".into())]),
            )
            .expect("spawn");
        assert_eq!(job.meta.get(TOKEN_KEY).and_then(|v| v.as_str()), Some("tok"));
        let (mut b, replay) = jobs
            .attach(&job, ShellKind::Bash, GridSize::default())
            .expect("attach");
        let mut r = b.take_reader().expect("reader");
        let mut w = b.take_writer().expect("writer");
        // The echo may land before the attach (then it is in the replay ring and no live
        // output follows): only wait on the stream when the replay lacks it.
        let mut first = String::from_utf8_lossy(&replay).into_owned();
        if !first.contains("env=v1") {
            first.push_str(&read_until(&mut *r, "env=v1"));
        }
        assert!(first.contains("env=v1"), "{first:?}");
        w.write_all(b"ping\n").expect("write");
        assert!(read_until(&mut *r, "got-ping").contains("got-ping"));
        assert!(b.foreground_name().is_some());
        assert!(b.process_cwd().is_some());
        // Drop without close: detached, the job lives on.
        drop((r, w, b));
        assert!(
            jobs.live_job(&job.id, &block).is_some(),
            "job survives a dropped pane"
        );
        assert!(jobs.live_job(&job.id, &BlockId::new("blk-other")).is_none());
        let (mut b, replay) = jobs
            .attach(&job, ShellKind::Bash, GridSize::default())
            .expect("reattach");
        assert!(String::from_utf8_lossy(&replay).contains("got-ping"));
        assert_eq!(jobs.job_of(&block).as_deref(), Some(job.id.as_str()));
        b.close();
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline && jobs.client().expect("c").job(&job.id).is_ok() {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            jobs.client().expect("c").job(&job.id).is_err(),
            "closed job removed"
        );
    }

    #[test]
    fn exit_is_reported_and_record_removed() {
        let (d, _srv, jobs) = server();
        let block = BlockId::new("blk-exit");
        let job = jobs
            .spawn(&sh(d.path(), "echo bye; exit 3"), &block, Default::default())
            .expect("spawn");
        let (mut b, _) = jobs
            .attach(&job, ShellKind::Bash, GridSize::default())
            .expect("attach");
        let mut r = b.take_reader().expect("reader");
        let mut sink = Vec::new();
        r.read_to_end(&mut sink).expect("eof");
        assert_eq!(b.try_wait(), Some(3));
        let c = jobs.client().expect("c");
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline && c.job(&job.id).is_ok() {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(c.job(&job.id).is_err(), "exited job removed");
    }

    #[test]
    fn quit_and_orphan_reaping() {
        let (d, _srv, jobs) = server();
        let keep = BlockId::new("blk-keep");
        let gone = BlockId::new("blk-gone");
        let a = jobs
            .spawn(&sh(d.path(), "sleep 30"), &keep, Default::default())
            .expect("a");
        let b = jobs
            .spawn(&sh(d.path(), "sleep 30"), &gone, Default::default())
            .expect("b");
        assert_eq!(jobs.reap_orphans(&|blk| blk == &keep), 1);
        let c = jobs.client().expect("c");
        assert!(c.job(&b.id).is_err() && c.job(&a.id).is_ok());
        assert_eq!(jobs.close_all(), 1);
        assert!(c.job(&a.id).is_err());
    }

    #[test]
    fn live_job_for_block_and_kill_and_remove_sync() {
        let (d, _srv, jobs) = server();
        let blk = BlockId::new("blk-recover");
        let a = jobs
            .spawn(&sh(d.path(), "sleep 30"), &blk, Default::default())
            .expect("spawn");
        let found = jobs.live_job_for_block(&blk).expect("found by block");
        assert_eq!(found.id, a.id);
        assert!(jobs.live_job_for_block(&BlockId::new("blk-other")).is_none());
        jobs.kill_and_remove_sync(&a.id);
        assert!(jobs.live_job_for_block(&blk).is_none());
    }

    #[test]
    fn reap_orphans_with_active_reaps_deleted_and_superseded_detached_jobs() {
        let (d, _srv, jobs) = server();
        let blk_keep = BlockId::new("blk-keep");
        let blk_drop = BlockId::new("blk-drop");
        let blk_sup = BlockId::new("blk-superseded");

        let keep = jobs
            .spawn(&sh(d.path(), "sleep 30"), &blk_keep, Default::default())
            .expect("spawn keep");
        let drop_job = jobs
            .spawn(&sh(d.path(), "sleep 30"), &blk_drop, Default::default())
            .expect("spawn drop");
        let old_sup = jobs
            .spawn(&sh(d.path(), "sleep 30"), &blk_sup, Default::default())
            .expect("spawn old_sup");
        std::thread::sleep(Duration::from_millis(5));
        let newer = jobs
            .spawn(
                &sh(d.path(), "sleep 30"),
                &BlockId::new("blk-newer"),
                Default::default(),
            )
            .expect("spawn newer");

        let reaped = jobs.reap_orphans_with_active(&|_| {
            let mut m = HashMap::new();
            m.insert(blk_keep.clone(), Some(keep.id.clone()));
            m.insert(blk_sup.clone(), Some(newer.id.clone()));
            m.insert(BlockId::new("blk-newer"), Some(newer.id.clone()));
            Ok(m)
        });
        assert_eq!(
            reaped, 2,
            "must reap both deleted-block and superseded-detached jobs"
        );
        let c = jobs.client().expect("client");
        assert!(c.job(&keep.id).is_ok(), "active block job must stay alive");
        assert!(
            c.job(&newer.id).is_ok(),
            "newer authoritative job must stay alive"
        );
        assert!(c.job(&drop_job.id).is_err(), "deleted block job must be reaped");
        assert!(
            c.job(&old_sup.id).is_err(),
            "superseded detached job must be reaped"
        );
        assert_eq!(jobs.close_all(), 2);
    }
}
