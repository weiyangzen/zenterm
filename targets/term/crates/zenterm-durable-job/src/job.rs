//! [`LiveJob`]: one process held on a PTY by the job server.
//!
//! Two threads serve each job:
//! * the **pump** reads PTY output, appends it to the [`OutputRing`] and fans
//!   it out to every attached connection's [`Outbox`];
//! * the **reaper** blocks on the exit, then records `Exited { code }`.
//!
//! Attach snapshots the ring and registers the subscriber under the same lock
//! the pump appends under, so replay and live output join without gaps or
//! duplicates.

use crate::outbox::Outbox;
use crate::ring::OutputRing;
use crate::wire::{CHUNK_BYTES, Frame, Kind, Response};
use parking_lot::{Condvar, Mutex};
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zenterm_core::{Job, JobStatus};
use zenterm_pty::{ExitWatcher, Pty, PtySize, SpawnSpec};
use zenterm_store::Store;

/// After the process exits, how long the reaper waits for the pump to hit
/// end-of-output before announcing the exit anyway (a background grandchild
/// may keep the terminal open indefinitely).
const OUTPUT_DRAIN_WAIT: Duration = Duration::from_secs(1);

/// An attached connection.
struct Subscriber {
    conn_id: u64,
    outbox: Arc<Outbox>,
}

struct State {
    ring: OutputRing,
    subscribers: Vec<Subscriber>,
    exit: Option<i32>,
    output_done: bool,
    record: Job,
}

/// A job whose process this server holds.
pub(crate) struct LiveJob {
    pty: Mutex<Pty>,
    writer: Mutex<Box<dyn Write + Send>>,
    state: Mutex<State>,
    output_done: Condvar,
    /// Serializes store writes so the last write always carries the newest state.
    persist_lock: Mutex<()>,
    store: Arc<Store>,
}

impl LiveJob {
    /// Spawns `spec` on a new PTY, persists `record` and starts the pump and
    /// reaper threads. `record.status` should be `Detached` (nobody attached yet).
    pub fn start(
        spec: &SpawnSpec,
        mut record: Job,
        ring_bytes: usize,
        store: Arc<Store>,
    ) -> io::Result<Arc<LiveJob>> {
        let mut pty = Pty::spawn(spec)?;
        let (Some(reader), Some(writer), Some(watcher)) =
            (pty.take_reader(), pty.take_writer(), pty.take_exit_watcher())
        else {
            return Err(io::Error::other("pty streams already taken"));
        };
        record.meta.insert("pid".into(), pty.pid().into());
        let job = Arc::new(LiveJob {
            pty: Mutex::new(pty),
            writer: Mutex::new(writer),
            state: Mutex::new(State {
                ring: OutputRing::new(ring_bytes),
                subscribers: Vec::new(),
                exit: None,
                output_done: false,
                record,
            }),
            output_done: Condvar::new(),
            persist_lock: Mutex::new(()),
            store,
        });
        job.persist();
        let id = job.id();
        let pump = Arc::clone(&job);
        std::thread::Builder::new()
            .name(format!("zt-job-pump-{id}"))
            .spawn(move || pump.pump(reader))?;
        let reaper = Arc::clone(&job);
        std::thread::Builder::new()
            .name(format!("zt-job-reap-{id}"))
            .spawn(move || reaper.reap(watcher))?;
        Ok(job)
    }

    /// The job id.
    pub fn id(&self) -> String {
        self.state.lock().record.id.clone()
    }

    /// A copy of the current record.
    pub fn record(&self) -> Job {
        self.state.lock().record.clone()
    }

    /// `Some(code)` once the process has exited.
    pub fn exit_code(&self) -> Option<i32> {
        self.state.lock().exit
    }

    /// Attaches connection `conn_id`: queues the `Attached` reply, the ring
    /// replay and (for a finished job) the exit, then streams live output.
    pub fn attach(&self, conn_id: u64, outbox: &Arc<Outbox>) {
        let became_attached = {
            let mut st = self.state.lock();
            let first = st.subscribers.is_empty() && st.exit.is_none();
            if first {
                st.record.status = JobStatus::Running;
            }
            let replay = st.ring.contents();
            outbox.push(Frame::response(&Response::Attached {
                job: Box::new(st.record.clone()),
                replay_len: replay.len() as u64,
            }));
            for chunk in replay.chunks(CHUNK_BYTES) {
                outbox.push(output_frame(chunk));
            }
            if let Some(code) = st.exit {
                outbox.push(Frame::exit(code));
            }
            st.subscribers.push(Subscriber {
                conn_id,
                outbox: Arc::clone(outbox),
            });
            first
        };
        if became_attached {
            self.persist();
        }
    }

    /// Detaches connection `conn_id` (idempotent). The job keeps running and
    /// buffering; its status becomes `Detached` when the last client leaves.
    pub fn detach(&self, conn_id: u64) {
        let became_detached = {
            let mut st = self.state.lock();
            let before = st.subscribers.len();
            st.subscribers.retain(|s| s.conn_id != conn_id);
            let last_left = before > 0 && st.subscribers.is_empty() && st.exit.is_none();
            if last_left {
                st.record.status = JobStatus::Detached;
            }
            last_left
        };
        if became_detached {
            self.persist();
        }
    }

    /// Sends input to the process.
    pub fn write(&self, data: &[u8]) -> io::Result<()> {
        let mut w = self.writer.lock();
        w.write_all(data)?;
        w.flush()
    }

    /// Resizes the terminal.
    pub fn resize(&self, size: PtySize) -> io::Result<()> {
        self.pty.lock().resize(size)
    }

    /// Terminates the process (`SIGHUP`, then `SIGKILL`). The exit is recorded
    /// by the reaper thread.
    pub fn kill(&self) -> io::Result<()> {
        self.pty.lock().kill()
    }

    /// Waits up to `limit` for the exit to be recorded.
    pub fn wait_exit(&self, limit: Duration) -> Option<i32> {
        let deadline = Instant::now() + limit;
        loop {
            if let Some(code) = self.exit_code() {
                return Some(code);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn pump(&self, mut reader: Box<dyn Read + Send>) {
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                // EIO is how a PTY master reports hang-up on Linux.
                Err(_) => break,
            };
            let chunk = &buf[..n];
            let mut st = self.state.lock();
            st.ring.push(chunk);
            let mut lagging = Vec::new();
            for s in &st.subscribers {
                if !s.outbox.push_live(output_frame(chunk)) {
                    lagging.push(s.conn_id);
                }
            }
            if !lagging.is_empty() {
                st.subscribers.retain(|s| {
                    let keep = !lagging.contains(&s.conn_id);
                    if !keep {
                        tracing::warn!(conn = s.conn_id, "dropping lagging job client");
                        s.outbox.abort();
                    }
                    keep
                });
                // The connection's reader loop notices the abort and detaches,
                // which also updates the persisted status.
            }
        }
        self.state.lock().output_done = true;
        self.output_done.notify_all();
    }

    fn reap(&self, watcher: ExitWatcher) {
        let code = match watcher.wait() {
            Ok(code) => code,
            Err(e) => {
                tracing::warn!(error = %e, "waiting for job process failed");
                -1
            }
        };
        {
            let mut st = self.state.lock();
            let deadline = Instant::now() + OUTPUT_DRAIN_WAIT;
            while !st.output_done && !self.output_done.wait_until(&mut st, deadline).timed_out() {}
            st.exit = Some(code);
            st.record.status = JobStatus::Exited { code };
            for s in &st.subscribers {
                s.outbox.push(Frame::exit(code));
            }
        }
        tracing::debug!(code, "job exited");
        self.persist();
    }

    /// Writes the current record to the store (failures are logged).
    pub fn persist(&self) {
        let _serial = self.persist_lock.lock();
        let record = self.record();
        if let Err(e) = crate::server::put_job(&self.store, &record) {
            tracing::warn!(job = %record.id, error = %e, "could not persist job");
        }
    }
}

impl Drop for LiveJob {
    fn drop(&mut self) {
        for s in self.state.get_mut().subscribers.drain(..) {
            s.outbox.close();
        }
    }
}

fn output_frame(chunk: &[u8]) -> Frame {
    Frame {
        kind: Kind::Output,
        payload: chunk.to_vec(),
    }
}
