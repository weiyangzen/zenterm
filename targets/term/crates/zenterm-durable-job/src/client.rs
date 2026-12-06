//! [`JobClient`] and [`JobStream`]: blocking clients of a [`JobServer`](crate::JobServer).

use crate::error::{JobError, Result};
use crate::sockfile::current_uid;
use crate::wire::{Frame, FrameReader, Kind, ProcInfo, Request, Response, SpawnWire};
use parking_lot::Mutex;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use zenterm_core::{Job, MetaMap};
use zenterm_pty::PtySize;

/// Default time to wait for a reply from the server.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

/// Everything needed to start a job.
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnRequest {
    /// argv; `cmd[0]` is the program (absolute, or resolved through `PATH`).
    pub cmd: Vec<String>,
    /// Working directory.
    pub cwd: PathBuf,
    /// Variables removed from the job's environment before [`env`](Self::env) is applied
    /// (layered `unset` entries, see [`with_overrides`](Self::with_overrides)).
    pub env_remove: Vec<String>,
    /// Extra environment, applied last and in order.
    pub env: Vec<(String, String)>,
    /// Initial terminal size.
    pub size: PtySize,
    /// The block the job belongs to, if any.
    pub block_id: Option<String>,
    /// Free-form metadata stored with the job.
    pub meta: MetaMap,
}

impl SpawnRequest {
    /// A request running `cmd` in `cwd` at 80×24 with no extra environment.
    pub fn new(cmd: Vec<String>, cwd: impl Into<PathBuf>) -> Self {
        Self {
            cmd,
            cwd: cwd.into(),
            env_remove: Vec::new(),
            env: Vec::new(),
            size: PtySize::default(),
            block_id: None,
            meta: MetaMap::new(),
        }
    }

    /// Applies a block's layered environment (already filtered for the spawn, e.g. by the
    /// terminal's `layered_env`), given as `(name, Some(value))` for a set and
    /// `(name, None)` for an unset: unsets go to [`env_remove`](Self::env_remove), sets are
    /// placed *before* the existing [`env`](Self::env) entries so the caller's own variables
    /// still win. The last entry per name wins.
    pub fn with_overrides<I>(mut self, overrides: I) -> Self
    where
        I: IntoIterator<Item = (String, Option<String>)>,
    {
        let mut sets: Vec<(String, String)> = Vec::new();
        for (name, value) in overrides {
            self.env_remove.retain(|k| *k != name);
            sets.retain(|(k, _)| *k != name);
            match value {
                Some(v) => sets.push((name, v)),
                None => self.env_remove.push(name),
            }
        }
        sets.append(&mut self.env);
        self.env = sets;
        self
    }
}

struct Conn {
    stream: UnixStream,
    reader: FrameReader,
}

impl Conn {
    fn open(path: &Path) -> Result<Conn> {
        let stream = UnixStream::connect(path)?;
        crate::sockfile::tune_buffers(&stream);
        let peer = zenterm_rpc::peer_cred(&stream)?;
        let me = current_uid();
        if peer.uid != me {
            return Err(JobError::PeerUid {
                found: peer.uid,
                expected: me,
            });
        }
        Ok(Conn {
            stream,
            reader: FrameReader::default(),
        })
    }

    fn send(&mut self, f: &Frame) -> Result<()> {
        f.write_to(&mut self.stream).map_err(JobError::from_io)
    }

    /// Next frame before `deadline`.
    fn recv(&mut self, deadline: Instant) -> Result<Frame> {
        match self.reader.next(&mut self.stream, deadline) {
            Ok(Some(f)) => Ok(f),
            Ok(None) => Err(JobError::Timeout),
            Err(e) => Err(JobError::from_io(e)),
        }
    }

    /// Next `Response` frame before `deadline`, decoded.
    fn recv_response(&mut self, deadline: Instant) -> Result<Response> {
        loop {
            let f = self.recv(deadline)?;
            if f.kind == Kind::Response {
                return f.decode().map_err(|e| JobError::Protocol(e.to_string()));
            }
        }
    }
}

/// A blocking client of a job server.
///
/// Control calls share one persistent connection (re-established after a
/// failure); [`attach`](Self::attach) opens a dedicated streaming connection.
pub struct JobClient {
    path: PathBuf,
    timeout: Duration,
    ctl: Mutex<Option<Conn>>,
}

impl std::fmt::Debug for JobClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobClient")
            .field("socket", &self.path)
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl JobClient {
    /// Connects to the server at `socket_path` and checks it is alive and
    /// runs as the current user.
    pub fn connect(socket_path: impl AsRef<Path>) -> Result<JobClient> {
        let client = JobClient {
            path: socket_path.as_ref().to_path_buf(),
            timeout: DEFAULT_TIMEOUT,
            ctl: Mutex::new(None),
        };
        client.ping()?;
        Ok(client)
    }

    /// Changes the reply timeout of subsequent calls.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// The server socket path.
    pub fn socket_path(&self) -> &Path {
        &self.path
    }

    /// Round-trips a ping; returns the server's process id.
    pub fn ping(&self) -> Result<u32> {
        match self.call(Frame::json(Kind::Request, &Request::Ping)?)? {
            Response::Pong { pid, .. } => Ok(pid),
            other => Err(unexpected(&other)),
        }
    }

    /// Starts a job; it runs detached until someone attaches.
    pub fn spawn(&self, req: &SpawnRequest) -> Result<Job> {
        let wire = SpawnWire {
            cmd: req.cmd.clone(),
            cwd: req.cwd.to_string_lossy().into_owned(),
            env_remove: req.env_remove.clone(),
            env: req.env.clone(),
            size: req.size.into(),
            block_id: req.block_id.clone(),
            meta: req.meta.clone(),
        };
        self.expect_job(Request::Spawn(wire))
    }

    /// Every job in the server's store, oldest first.
    pub fn list_jobs(&self) -> Result<Vec<Job>> {
        match self.call(Frame::json(Kind::Request, &Request::List)?)? {
            Response::Jobs { jobs } => Ok(jobs),
            other => Err(unexpected(&other)),
        }
    }

    /// The current record of one job.
    pub fn job(&self, job_id: &str) -> Result<Job> {
        self.expect_job(Request::Get {
            job_id: job_id.into(),
        })
    }

    /// Attaches to a job held by the server: returns the buffered output
    /// (up to the ring capacity) and a stream of everything after it.
    /// Dropping the stream detaches; the job keeps running and buffering.
    pub fn attach(&self, job_id: &str) -> Result<(Vec<u8>, JobStream)> {
        let mut conn = Conn::open(&self.path).map_err(|e| self.fresh_error(e))?;
        conn.send(&Frame::json(
            Kind::Request,
            &Request::Attach {
                job_id: job_id.into(),
            },
        )?)?;
        let deadline = Instant::now() + self.timeout;
        let (job, replay_len) = match conn.recv_response(deadline)? {
            Response::Attached { job, replay_len } => (*job, replay_len),
            Response::Error { code, message } => return Err(JobError::from_server(code, message)),
            other => return Err(unexpected(&other)),
        };
        let replay_len =
            usize::try_from(replay_len).map_err(|_| JobError::Protocol("replay too large".into()))?;
        let mut replay = Vec::with_capacity(replay_len);
        while replay.len() < replay_len {
            let f = conn.recv(deadline)?;
            if f.kind != Kind::Output {
                return Err(JobError::Protocol(format!(
                    "unexpected {:?} frame in replay",
                    f.kind
                )));
            }
            replay.extend_from_slice(&f.payload);
        }
        if replay.len() != replay_len {
            return Err(JobError::Protocol("replay overran its declared length".into()));
        }
        Ok((
            replay,
            JobStream {
                conn,
                job,
                exit: None,
            },
        ))
    }

    /// Sends input to a job.
    pub fn write(&self, job_id: &str, data: &[u8]) -> Result<()> {
        self.expect_ok(Frame::input(job_id, data)?)
    }

    /// Resizes a job's terminal.
    pub fn resize(&self, job_id: &str, size: PtySize) -> Result<()> {
        self.expect_ok(Frame::json(
            Kind::Request,
            &Request::Resize {
                job_id: job_id.into(),
                size: size.into(),
            },
        )?)
    }

    /// Terminates a job (`SIGHUP`, then `SIGKILL`). Succeeds if it already exited.
    pub fn kill(&self, job_id: &str) -> Result<()> {
        self.expect_ok(Frame::json(
            Kind::Request,
            &Request::Kill {
                job_id: job_id.into(),
            },
        )?)
    }

    /// Deletes an exited job from the server and its store.
    pub fn remove(&self, job_id: &str) -> Result<()> {
        self.expect_ok(Frame::json(
            Kind::Request,
            &Request::Remove {
                job_id: job_id.into(),
            },
        )?)
    }

    /// The live job's session leader pid, foreground process and working directory
    /// (`NotFound` for unknown jobs, a server `Io` error once it exited).
    pub fn proc_info(&self, job_id: &str) -> Result<ProcInfo> {
        match self.call(Frame::json(
            Kind::Request,
            &Request::Proc {
                job_id: job_id.into(),
            },
        )?)? {
            Response::Proc { info } => Ok(info),
            other => Err(unexpected(&other)),
        }
    }

    fn expect_ok(&self, f: Frame) -> Result<()> {
        match self.call(f)? {
            Response::Ok => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn expect_job(&self, req: Request) -> Result<Job> {
        match self.call(Frame::json(Kind::Request, &req)?)? {
            Response::Job { job } => Ok(*job),
            other => Err(unexpected(&other)),
        }
    }

    /// One request/response on the control connection. Server errors become
    /// `Err`; a broken connection is dropped so the next call reconnects.
    fn call(&self, f: Frame) -> Result<Response> {
        let mut guard = self.ctl.lock();
        if guard.is_none() {
            *guard = Some(Conn::open(&self.path).map_err(|e| self.fresh_error(e))?);
        }
        let Some(conn) = guard.as_mut() else {
            return Err(JobError::Disconnected);
        };
        let deadline = Instant::now() + self.timeout;
        let r = conn.send(&f).and_then(|()| conn.recv_response(deadline));
        match r {
            Ok(Response::Error { code, message }) => Err(JobError::from_server(code, message)),
            Ok(resp) => Ok(resp),
            Err(e) => {
                // Unknown stream position (timeout) or dead peer: start over.
                *guard = None;
                Err(e)
            }
        }
    }

    fn fresh_error(&self, e: JobError) -> JobError {
        match e {
            JobError::Io(io)
                if matches!(
                    io.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                ) =>
            {
                JobError::Io(std::io::Error::new(
                    io.kind(),
                    format!("no job server at {}: {io}", self.path.display()),
                ))
            }
            other => other,
        }
    }
}

fn unexpected(r: &Response) -> JobError {
    JobError::Protocol(format!("unexpected reply {r:?}"))
}

/// Something that happened on an attached job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamEvent {
    /// Live output.
    Output(Vec<u8>),
    /// The process exited with this code (`128 + N` for signal `N`).
    Exited(i32),
}

/// The live side of an attachment: output after the replay, then the exit.
/// Dropping it detaches.
pub struct JobStream {
    conn: Conn,
    job: Job,
    exit: Option<i32>,
}

impl std::fmt::Debug for JobStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobStream")
            .field("job", &self.job.id)
            .field("exit", &self.exit)
            .finish()
    }
}

impl JobStream {
    /// The job record as of the attach.
    pub fn job(&self) -> &Job {
        &self.job
    }

    /// The exit code, once a [`StreamEvent::Exited`] has been received.
    pub fn exit_code(&self) -> Option<i32> {
        self.exit
    }

    /// Waits up to `timeout` for the next event; `Ok(None)` on timeout.
    /// `Err(JobError::Disconnected)` once the server closed the stream.
    pub fn next_event(&mut self, timeout: Duration) -> Result<Option<StreamEvent>> {
        let deadline = Instant::now() + timeout;
        loop {
            let f = match self.conn.recv(deadline) {
                Ok(f) => f,
                Err(JobError::Timeout) => return Ok(None),
                Err(e) => return Err(e),
            };
            match f.kind {
                Kind::Output => return Ok(Some(StreamEvent::Output(f.payload))),
                Kind::Exit => {
                    let code = f.exit_code().map_err(|e| JobError::Protocol(e.to_string()))?;
                    self.exit = Some(code);
                    return Ok(Some(StreamEvent::Exited(code)));
                }
                _ => {} // stray replies are not part of the stream
            }
        }
    }

    /// Collects output until `needle` appears, the job exits, or `timeout`
    /// elapses; returns everything read.
    pub fn read_until(&mut self, needle: &[u8], timeout: Duration) -> Result<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        let mut acc = Vec::new();
        while !contains(&acc, needle) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            match self.next_event(left)? {
                Some(StreamEvent::Output(b)) => acc.extend_from_slice(&b),
                Some(StreamEvent::Exited(_)) | None => break,
            }
        }
        Ok(acc)
    }

    /// A handle that ends this stream from another thread: a reader blocked in
    /// [`next_event`](Self::next_event) then sees `Err(Disconnected)` at once and the
    /// server detaches the connection (the job keeps running).
    pub fn closer(&self) -> Result<StreamCloser> {
        Ok(StreamCloser(self.conn.stream.try_clone()?))
    }

    /// Detaches explicitly (same as dropping).
    pub fn detach(self) {}
}

/// Ends a [`JobStream`] from another thread (see [`JobStream::closer`]).
#[derive(Debug)]
pub struct StreamCloser(UnixStream);

impl StreamCloser {
    /// Shuts the stream's connection down (idempotent). The job keeps running.
    pub fn close(&self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    needle.is_empty() || hay.windows(needle.len()).any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needle_search() {
        assert!(contains(b"abcdef", b"cde"));
        assert!(!contains(b"abc", b"abcd"));
        assert!(contains(b"", b""));
    }

    #[test]
    fn connect_to_missing_socket_names_the_path() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("nope.sock");
        let e = JobClient::connect(&p).unwrap_err();
        assert!(e.to_string().contains("nope.sock"), "{e}");
    }

    #[test]
    fn spawn_request_defaults() {
        let r = SpawnRequest::new(vec!["/bin/sh".into()], "/");
        assert_eq!(r.size, PtySize::cells(24, 80));
        assert!(r.env.is_empty() && r.env_remove.is_empty() && r.block_id.is_none() && r.meta.is_empty());
    }

    #[test]
    fn overrides_go_before_own_env() {
        let mut r = SpawnRequest::new(vec!["/bin/sh".into()], "/");
        r.env.push(("OWN".into(), "1".into()));
        let r = r.with_overrides([
            ("A".to_owned(), Some("x".to_owned())),
            ("HOME".to_owned(), None),
            ("B".to_owned(), None),
            ("B".to_owned(), Some("y".to_owned())),
        ]);
        assert_eq!(r.env_remove, vec!["HOME".to_owned()]);
        let env: Vec<_> = r.env.iter().map(|(k, v)| format!("{k}={v}")).collect();
        assert_eq!(env, ["A=x", "B=y", "OWN=1"]);
    }
}
