//! [`JobServer`]: the job holder. Owns every job's PTY and serves clients on
//! a private Unix socket, one thread per connection (no async runtime).

use crate::error::{JobError, Result};
use crate::job::LiveJob;
use crate::outbox::Outbox;
use crate::ring::DEFAULT_RING_BYTES;
use crate::sockfile::{self, FileIdent, current_uid};
use crate::wire::{ErrorCode, Frame, Kind, Request, Response, SpawnWire, WRITE_BATCH_BYTES};
use nix::errno::Errno;
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::io::{BufReader, Write};
use std::net::Shutdown;
use std::os::fd::AsFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use zenterm_core::{BlockId, ConnectionRef, Job, JobStatus, new_id, now_ms};
use zenterm_pty::SpawnSpec;
use zenterm_store::{Store, StoreError};

/// Exit code recorded for jobs whose holder process vanished without
/// observing their exit (e.g. the holder was killed).
pub const LOST_EXIT_CODE: i32 = -1;
/// How long shutdown waits for each killed job's exit to be recorded.
const SHUTDOWN_EXIT_WAIT: Duration = Duration::from_secs(3);
const IDLE_POLL: Duration = Duration::from_millis(200);
const ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(50);

/// The socket path used when none is configured: `$ZENTERM_JOBS_SOCK`, else
/// `<temp dir>/zenterm-<uid>/jobs.sock`.
pub fn default_socket_path() -> PathBuf {
    match std::env::var_os("ZENTERM_JOBS_SOCK") {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => std::env::temp_dir()
            .join(format!("zenterm-{}", current_uid()))
            .join("jobs.sock"),
    }
}

/// How a [`JobServer`] is set up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobServerConfig {
    /// Unix socket to serve on (parent forced to `0700`, socket `0600`).
    pub socket_path: PathBuf,
    /// Job database; `None` keeps records in memory only.
    pub db_path: Option<PathBuf>,
    /// Output ring capacity per job.
    pub ring_bytes: usize,
    /// Exit [`JobServer::run`] after this long with no running job and no
    /// connected client. `None` serves until shut down.
    pub idle_exit: Option<Duration>,
}

impl JobServerConfig {
    /// Defaults: in-memory store, 2 MiB rings, no idle exit.
    pub fn new(socket_path: impl Into<PathBuf>) -> Self {
        Self {
            socket_path: socket_path.into(),
            db_path: None,
            ring_bytes: DEFAULT_RING_BYTES,
            idle_exit: None,
        }
    }
}

struct Inner {
    socket_path: PathBuf,
    store: Arc<Store>,
    ring_bytes: usize,
    jobs: Mutex<HashMap<String, Arc<LiveJob>>>,
    conns: Mutex<HashMap<u64, Arc<Outbox>>>,
    next_conn: AtomicU64,
    rejected: AtomicU64,
    stop: AtomicBool,
    /// Write end of the wake-up pair that interrupts the accept loop's poll.
    wake: UnixStream,
    expected_uid: u32,
}

/// Stops a serving [`JobServer`] from any thread.
#[derive(Clone)]
pub struct ShutdownHandle {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for ShutdownHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShutdownHandle")
            .field("socket", &self.inner.socket_path)
            .finish()
    }
}

impl ShutdownHandle {
    /// Asks the server to stop: [`JobServer::run`] kills the remaining jobs,
    /// records their exits, closes all connections and returns.
    pub fn shutdown(&self) {
        if !self.inner.stop.swap(true, Ordering::SeqCst)
            && let Err(e) = (&self.inner.wake).write_all(&[1])
        {
            tracing::warn!(error = %e, "could not wake the job server");
        }
    }
}

/// The durable job holder.
///
/// ```no_run
/// use zenterm_durable_job::{JobServer, JobServerConfig, default_socket_path};
/// let server = JobServer::bind(JobServerConfig::new(default_socket_path()))?;
/// server.run()?; // blocks; `zenterm-sh jobmanager` and `zenterm-jobd` do exactly this
/// # Ok::<(), zenterm_durable_job::JobError>(())
/// ```
pub struct JobServer {
    inner: Arc<Inner>,
    listener: UnixListener,
    /// Read end of the shutdown wake-up pair, polled next to the listener.
    wake_rx: UnixStream,
    ident: FileIdent,
    idle_exit: Option<Duration>,
}

impl std::fmt::Debug for JobServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobServer")
            .field("socket", &self.inner.socket_path)
            .field("ring_bytes", &self.inner.ring_bytes)
            .finish()
    }
}

impl JobServer {
    /// Opens the store (`config.db_path`, or in-memory) and binds the socket.
    ///
    /// # Errors
    /// Store failures, or socket errors (`AddrInUse` if another server is live).
    pub fn bind(config: JobServerConfig) -> Result<JobServer> {
        let store = match &config.db_path {
            Some(p) => Store::open(p)?,
            None => Store::open_in_memory()?,
        };
        Self::bind_with_store(config, Arc::new(store))
    }

    /// Binds the socket using an already-open store.
    ///
    /// Jobs the store lists as running or detached whose holder process is
    /// gone are marked `Exited { code: LOST_EXIT_CODE }` with `meta.lost = true`.
    pub fn bind_with_store(config: JobServerConfig, store: Arc<Store>) -> Result<JobServer> {
        reconcile_orphans(&store)?;
        let (listener, ident) = sockfile::bind_private(&config.socket_path)?;
        let setup = || -> std::io::Result<_> {
            listener.set_nonblocking(true)?;
            UnixStream::pair()
        };
        let (wake, wake_rx) = match setup() {
            Ok(pair) => pair,
            Err(e) => {
                sockfile::remove_if_ours(&config.socket_path, ident);
                return Err(e.into());
            }
        };
        tracing::info!(socket = %config.socket_path.display(), "job server listening");
        Ok(JobServer {
            wake_rx,
            inner: Arc::new(Inner {
                wake,
                socket_path: config.socket_path,
                store,
                ring_bytes: config.ring_bytes,
                jobs: Mutex::new(HashMap::new()),
                conns: Mutex::new(HashMap::new()),
                next_conn: AtomicU64::new(1),
                rejected: AtomicU64::new(0),
                stop: AtomicBool::new(false),
                expected_uid: current_uid(),
            }),
            listener,
            ident,
            idle_exit: config.idle_exit,
        })
    }

    /// The bound socket path.
    pub fn socket_path(&self) -> &Path {
        &self.inner.socket_path
    }

    /// The job store.
    pub fn store(&self) -> Arc<Store> {
        Arc::clone(&self.inner.store)
    }

    /// A handle that stops [`run`](Self::run) from another thread.
    pub fn shutdown_handle(&self) -> ShutdownHandle {
        ShutdownHandle {
            inner: Arc::clone(&self.inner),
        }
    }

    /// Connections refused because the peer ran as another user.
    pub fn rejected_connections(&self) -> u64 {
        self.inner.rejected.load(Ordering::Relaxed)
    }

    /// Serves until shut down (or idle, see [`JobServerConfig::idle_exit`]),
    /// then kills remaining jobs, closes connections and removes the socket.
    pub fn run(self) -> Result<()> {
        if let Some(idle) = self.idle_exit {
            let handle = self.shutdown_handle();
            std::thread::Builder::new()
                .name("zt-jobs-idle".into())
                .spawn(move || idle_monitor(handle, idle))?;
        }
        let flags = PollFlags::POLLIN;
        while !self.inner.stop.load(Ordering::SeqCst) {
            let mut fds = [
                PollFd::new(self.listener.as_fd(), flags),
                PollFd::new(self.wake_rx.as_fd(), flags),
            ];
            match poll(&mut fds, PollTimeout::NONE) {
                Ok(_) | Err(Errno::EINTR) => {}
                Err(e) => {
                    tracing::warn!(error = %e, "job server poll failed");
                    std::thread::sleep(ACCEPT_ERROR_BACKOFF);
                    continue;
                }
            }
            if self.inner.stop.load(Ordering::SeqCst) {
                break;
            }
            self.accept_pending();
        }
        self.finish();
        Ok(())
    }

    /// Accepts every queued connection on the non-blocking listener.
    fn accept_pending(&self) {
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    // Accepted sockets may inherit O_NONBLOCK (BSD semantics).
                    if let Err(e) = stream.set_nonblocking(false) {
                        tracing::warn!(error = %e, "could not configure job connection");
                        continue;
                    }
                    crate::sockfile::tune_buffers(&stream);
                    self.admit(stream);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => {
                    tracing::warn!(error = %e, "job server accept failed");
                    std::thread::sleep(ACCEPT_ERROR_BACKOFF);
                    return;
                }
            }
        }
    }

    /// Runs [`run`](Self::run) on a background thread.
    pub fn start(self) -> Result<RunningJobServer> {
        let handle = self.shutdown_handle();
        let socket_path = self.inner.socket_path.clone();
        let thread = std::thread::Builder::new()
            .name("zt-jobs-accept".into())
            .spawn(move || self.run())?;
        Ok(RunningJobServer {
            handle,
            socket_path,
            thread: Some(thread),
        })
    }

    fn admit(&self, stream: UnixStream) {
        match zenterm_rpc::peer_cred(&stream) {
            Ok(c) if c.uid == self.inner.expected_uid => {}
            Ok(c) => {
                self.inner.rejected.fetch_add(1, Ordering::Relaxed);
                tracing::warn!(uid = c.uid, pid = ?c.pid, "rejected job client from another user");
                return;
            }
            Err(e) => {
                self.inner.rejected.fetch_add(1, Ordering::Relaxed);
                tracing::warn!(error = %e, "could not read job client credentials");
                return;
            }
        }
        let conn_id = self.inner.next_conn.fetch_add(1, Ordering::Relaxed);
        let inner = Arc::clone(&self.inner);
        let spawned = std::thread::Builder::new()
            .name(format!("zt-jobs-conn-{conn_id}"))
            .spawn(move || serve_connection(&inner, stream, conn_id));
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "could not spawn job connection thread");
        }
    }

    fn finish(&self) {
        let live: Vec<Arc<LiveJob>> = self.inner.jobs.lock().values().cloned().collect();
        for job in &live {
            if job.exit_code().is_none() {
                if let Err(e) = job.kill() {
                    tracing::warn!(error = %e, "could not kill job at shutdown");
                }
                job.wait_exit(SHUTDOWN_EXIT_WAIT);
            }
        }
        for (_, outbox) in self.inner.conns.lock().drain() {
            outbox.abort();
        }
        sockfile::remove_if_ours(&self.inner.socket_path, self.ident);
        tracing::info!(socket = %self.inner.socket_path.display(), "job server stopped");
    }
}

/// A [`JobServer`] serving on a background thread; shut down on drop.
pub struct RunningJobServer {
    handle: ShutdownHandle,
    socket_path: PathBuf,
    thread: Option<JoinHandle<Result<()>>>,
}

impl std::fmt::Debug for RunningJobServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunningJobServer")
            .field("socket", &self.socket_path)
            .finish()
    }
}

impl RunningJobServer {
    /// The bound socket path.
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// A handle that stops the server.
    pub fn shutdown_handle(&self) -> ShutdownHandle {
        self.handle.clone()
    }

    /// Stops the server and waits for it to finish.
    pub fn shutdown(mut self) -> Result<()> {
        self.stop()
    }

    fn stop(&mut self) -> Result<()> {
        self.handle.shutdown();
        match self.thread.take().map(JoinHandle::join) {
            Some(Ok(r)) => r,
            Some(Err(_)) => Err(JobError::Protocol("job server thread panicked".into())),
            None => Ok(()),
        }
    }
}

impl Drop for RunningJobServer {
    fn drop(&mut self) {
        if let Err(e) = self.stop() {
            tracing::warn!(error = %e, "job server shutdown failed");
        }
    }
}

fn idle_monitor(handle: ShutdownHandle, idle: Duration) {
    let mut last_busy = Instant::now();
    while !handle.inner.stop.load(Ordering::SeqCst) {
        let busy = !handle.inner.conns.lock().is_empty()
            || handle.inner.jobs.lock().values().any(|j| j.exit_code().is_none());
        if busy {
            last_busy = Instant::now();
        } else if last_busy.elapsed() >= idle {
            tracing::info!("job server idle; exiting");
            handle.shutdown();
            return;
        }
        std::thread::sleep(IDLE_POLL);
    }
}

/// Serves one authenticated connection until it closes.
fn serve_connection(inner: &Arc<Inner>, stream: UnixStream, conn_id: u64) {
    crate::job::raise_thread_priority();
    let (outbox, mut write_half) = match (stream.try_clone(), stream.try_clone()) {
        (Ok(a), Ok(b)) => (Arc::new(Outbox::new(a)), b),
        _ => return,
    };
    inner.conns.lock().insert(conn_id, Arc::clone(&outbox));
    let writer_outbox = Arc::clone(&outbox);
    let writer = std::thread::Builder::new()
        .name(format!("zt-jobs-write-{conn_id}"))
        .spawn(move || {
            crate::job::raise_thread_priority();
            let mut out = Vec::new();
            while let Some(batch) = writer_outbox.pop_batch(WRITE_BATCH_BYTES) {
                out.clear();
                let encoded = batch.iter().try_for_each(|f| f.encode_into(&mut out));
                if encoded.is_err() || write_half.write_all(&out).is_err() {
                    writer_outbox.abort();
                    break;
                }
            }
        });
    let mut attached: Vec<Arc<LiveJob>> = Vec::new();
    let mut reader = BufReader::new(&stream);
    while let Ok(frame) = Frame::read_from(&mut reader) {
        let reply = match frame.kind {
            Kind::Request => match frame.decode::<Request>() {
                Ok(req) => handle_request(inner, req, conn_id, &outbox, &mut attached),
                Err(e) => Some(Response::error(ErrorCode::InvalidRequest, e.to_string())),
            },
            Kind::Input => Some(handle_input(inner, &frame)),
            other => Some(Response::error(
                ErrorCode::InvalidRequest,
                format!("unexpected frame {other:?}"),
            )),
        };
        if let Some(r) = reply
            && !outbox.push(Frame::response(&r))
        {
            break;
        }
    }
    for job in attached {
        job.detach(conn_id);
    }
    inner.conns.lock().remove(&conn_id);
    outbox.close();
    if let Ok(w) = writer {
        let _ = w.join();
    }
    let _ = stream.shutdown(Shutdown::Both);
}

fn handle_request(
    inner: &Inner,
    req: Request,
    conn_id: u64,
    outbox: &Arc<Outbox>,
    attached: &mut Vec<Arc<LiveJob>>,
) -> Option<Response> {
    let live = |id: &str| inner.jobs.lock().get(id).cloned();
    Some(match req {
        Request::Ping => Response::Pong {
            pid: std::process::id(),
            version: env!("CARGO_PKG_VERSION").into(),
        },
        Request::Spawn(w) => spawn_job(inner, w),
        Request::List => match inner.store.list_jobs() {
            Ok(jobs) => Response::Jobs { jobs },
            Err(e) => Response::error(ErrorCode::Store, e.to_string()),
        },
        Request::Get { job_id } => match live(&job_id) {
            Some(j) => Response::Job {
                job: Box::new(j.record()),
            },
            None => match inner.store.get_job(&job_id) {
                Ok(Some(job)) => Response::Job { job: Box::new(job) },
                Ok(None) => not_found(&job_id),
                Err(e) => Response::error(ErrorCode::Store, e.to_string()),
            },
        },
        Request::Attach { job_id } => {
            let Some(job) = live(&job_id) else {
                return Some(not_found(&job_id));
            };
            if !attached.iter().any(|j| Arc::ptr_eq(j, &job)) {
                attached.push(Arc::clone(&job));
            }
            job.attach(conn_id, outbox);
            return None; // attach queued its own reply, replay and stream
        }
        Request::Resize { job_id, size } => match live(&job_id) {
            Some(j) => io_reply(j.resize(size.into())),
            None => not_found(&job_id),
        },
        Request::Kill { job_id } => match live(&job_id) {
            Some(j) => io_reply(j.kill()),
            None => match inner.store.get_job(&job_id) {
                Ok(Some(job)) if matches!(job.status, JobStatus::Exited { .. }) => Response::Ok,
                Ok(_) => not_found(&job_id),
                Err(e) => Response::error(ErrorCode::Store, e.to_string()),
            },
        },
        Request::Remove { job_id } => remove_job(inner, &job_id),
        Request::Proc { job_id } => match live(&job_id) {
            Some(j) if j.exit_code().is_none() => Response::Proc { info: j.proc_info() },
            Some(_) => Response::error(ErrorCode::Io, format!("job {job_id} has exited")),
            None => not_found(&job_id),
        },
    })
}

fn handle_input(inner: &Inner, frame: &Frame) -> Response {
    let (job_id, data) = match frame.split_input() {
        Ok(v) => v,
        Err(e) => return Response::error(ErrorCode::InvalidRequest, e.to_string()),
    };
    let Some(job) = inner.jobs.lock().get(job_id).cloned() else {
        return not_found(job_id);
    };
    if job.exit_code().is_some() {
        return Response::error(ErrorCode::Io, format!("job {job_id} has exited"));
    }
    io_reply(job.write(data))
}

fn spawn_job(inner: &Inner, w: SpawnWire) -> Response {
    let Some((program, args)) = w.cmd.split_first() else {
        return Response::error(ErrorCode::InvalidRequest, "empty command");
    };
    let spec = SpawnSpec {
        program: program.clone(),
        args: args.to_vec(),
        cwd: PathBuf::from(&w.cwd),
        env_remove: w.env_remove,
        env: w.env,
        size: w.size.into(),
    };
    let mut meta = w.meta;
    meta.insert("holder_pid".into(), std::process::id().into());
    let record = Job {
        id: new_id("job"),
        block_id: w.block_id.map(BlockId::new),
        cmd: w.cmd.clone(),
        cwd: w.cwd,
        connection: ConnectionRef::Local,
        status: JobStatus::Detached,
        created_ms: now_ms(),
        meta,
        version: 0,
    };
    match LiveJob::start(&spec, record, inner.ring_bytes, Arc::clone(&inner.store)) {
        Ok(job) => {
            let record = job.record();
            tracing::info!(job = %record.id, cmd = ?record.cmd, "job started");
            inner.jobs.lock().insert(record.id.clone(), job);
            Response::Job {
                job: Box::new(record),
            }
        }
        Err(e) => Response::error(ErrorCode::Spawn, e.to_string()),
    }
}

fn remove_job(inner: &Inner, job_id: &str) -> Response {
    let mut jobs = inner.jobs.lock();
    if let Some(job) = jobs.get(job_id) {
        if job.exit_code().is_none() {
            return Response::error(ErrorCode::StillRunning, job_id);
        }
        jobs.remove(job_id);
    }
    drop(jobs);
    match inner.store.get_job(job_id) {
        Ok(Some(job)) if !matches!(job.status, JobStatus::Exited { .. }) => {
            Response::error(ErrorCode::StillRunning, job_id)
        }
        Ok(Some(_)) => match inner.store.delete_job(job_id) {
            Ok(()) => Response::Ok,
            Err(e) => Response::error(ErrorCode::Store, e.to_string()),
        },
        Ok(None) => not_found(job_id),
        Err(e) => Response::error(ErrorCode::Store, e.to_string()),
    }
}

fn not_found(job_id: &str) -> Response {
    Response::error(ErrorCode::NotFound, job_id)
}

fn io_reply(r: std::io::Result<()>) -> Response {
    match r {
        Ok(()) => Response::Ok,
        Err(e) => Response::error(ErrorCode::Io, e.to_string()),
    }
}

/// Persists `job`; a `block_id` unknown to this store (the holder may use its
/// own database) is moved into `meta.block_id` instead of failing.
pub(crate) fn put_job(store: &Store, job: &Job) -> zenterm_store::Result<()> {
    match store.put_job(job) {
        Err(StoreError::MissingParent) if job.block_id.is_some() => {
            let mut j = job.clone();
            if let Some(b) = j.block_id.take() {
                j.meta.insert("block_id".into(), b.as_str().into());
            }
            store.put_job(&j)
        }
        r => r,
    }
}

/// Marks jobs whose holder process no longer exists as lost.
fn reconcile_orphans(store: &Store) -> Result<()> {
    let me = std::process::id();
    for mut job in store.list_jobs()? {
        if matches!(job.status, JobStatus::Exited { .. }) {
            continue;
        }
        let holder = job
            .meta
            .get("holder_pid")
            .and_then(serde_json::Value::as_u64)
            .and_then(|p| u32::try_from(p).ok());
        let alive = holder.is_some_and(|p| p != me && process_exists(p));
        if !alive {
            job.status = JobStatus::Exited { code: LOST_EXIT_CODE };
            job.meta.insert("lost".into(), true.into());
            put_job(store, &job)?;
            tracing::info!(job = %job.id, "marked orphaned job as lost");
        }
    }
    Ok(())
}

fn process_exists(pid: u32) -> bool {
    let Ok(raw) = i32::try_from(pid) else {
        return false;
    };
    !matches!(
        nix::sys::signal::kill(nix::unistd::Pid::from_raw(raw), None),
        Err(nix::errno::Errno::ESRCH)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_core::MetaMap;

    fn job(status: JobStatus, holder: Option<u32>) -> Job {
        let mut meta = MetaMap::new();
        if let Some(h) = holder {
            meta.insert("holder_pid".into(), h.into());
        }
        Job {
            id: new_id("job"),
            block_id: None,
            cmd: vec!["sh".into()],
            cwd: "/".into(),
            connection: ConnectionRef::Local,
            status,
            created_ms: now_ms(),
            meta,
            version: 0,
        }
    }

    #[test]
    fn orphans_are_marked_lost_but_live_holders_are_kept() {
        let store = Store::open_in_memory().unwrap();
        let mut parent = std::process::Command::new("sleep").arg("5").spawn().unwrap();
        let orphan = job(JobStatus::Detached, Some(0x3fff_fff0));
        let missing = job(JobStatus::Running, None);
        let held = job(JobStatus::Running, Some(parent.id()));
        let done = job(JobStatus::Exited { code: 3 }, None);
        for j in [&orphan, &missing, &held, &done] {
            store.put_job(j).unwrap();
        }
        reconcile_orphans(&store).unwrap();
        let get = |j: &Job| store.get_job(&j.id).unwrap().unwrap();
        assert_eq!(get(&orphan).status, JobStatus::Exited { code: LOST_EXIT_CODE });
        assert_eq!(
            get(&orphan).meta.get("lost"),
            Some(&serde_json::Value::Bool(true))
        );
        assert_eq!(get(&missing).status, JobStatus::Exited { code: LOST_EXIT_CODE });
        assert_eq!(get(&held).status, JobStatus::Running);
        assert_eq!(get(&done).status, JobStatus::Exited { code: 3 });
        parent.kill().unwrap();
        parent.wait().unwrap();
    }

    #[test]
    fn unknown_block_falls_back_to_meta() {
        let store = Store::open_in_memory().unwrap();
        let mut j = job(JobStatus::Detached, None);
        j.block_id = Some(BlockId::new("blk-elsewhere"));
        put_job(&store, &j).unwrap();
        let got = store.get_job(&j.id).unwrap().unwrap();
        assert_eq!(got.block_id, None);
        assert_eq!(
            got.meta.get("block_id"),
            Some(&serde_json::Value::from("blk-elsewhere"))
        );
    }

    #[test]
    fn default_socket_path_is_per_user() {
        let p = default_socket_path();
        if std::env::var_os("ZENTERM_JOBS_SOCK").is_none() {
            assert!(
                p.to_string_lossy()
                    .contains(&format!("zenterm-{}", current_uid()))
            );
            assert!(p.ends_with("jobs.sock"));
        }
    }
}
