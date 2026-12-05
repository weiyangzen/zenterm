//! The Unix-domain-socket RPC server.

use std::collections::HashMap;
use std::io::{self, Write};
use std::net::Shutdown;
use std::os::fd::AsFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

use nix::errno::Errno;
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
use parking_lot::Mutex;

use crate::conn;
use crate::frame::Frame;
use crate::peer::{current_uid, peer_cred};
use crate::router::Router;
use crate::sockfile::{self, FileIdent};

/// Maximum simultaneously served connections; extra connections are closed.
pub(crate) const MAX_CONNECTIONS: usize = 256;
/// Per-connection outbound queue depth. Events beyond it are dropped (counted).
pub(crate) const OUTBOUND_QUEUE: usize = 1024;
/// Pause after an unexpected accept/poll error to avoid a hot loop.
const ERROR_BACKOFF: Duration = Duration::from_millis(50);

/// One live, authenticated connection as seen by the registry.
pub(crate) struct ConnEntry {
    pub(crate) tx: crossbeam_channel::Sender<Frame>,
    pub(crate) patterns: Vec<String>,
    /// Clone of the socket, used only to force-close on shutdown.
    pub(crate) stream: UnixStream,
}

/// State shared by the accept thread, connection threads and [`EventSink`]s.
pub(crate) struct Shared {
    pub(crate) conns: Mutex<HashMap<u64, ConnEntry>>,
    pub(crate) router: Router,
    pub(crate) expected_uid: u32,
    pub(crate) rejected: AtomicU64,
    pub(crate) dropped_events: AtomicU64,
    pub(crate) next_conn_id: AtomicU64,
    pub(crate) stop: AtomicBool,
}

/// A bound, serving RPC endpoint. Dropping it is equivalent to [`RpcServer::shutdown`].
pub struct RpcServer {
    path: PathBuf,
    ident: FileIdent,
    shared: Arc<Shared>,
    wake: UnixStream,
    accept: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for RpcServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RpcServer")
            .field("path", &self.path)
            .field("expected_uid", &self.shared.expected_uid)
            .field("rejected", &self.rejected_connections())
            .finish()
    }
}

impl RpcServer {
    /// Binds `path`, serving only peers running as the current effective UID.
    ///
    /// The parent directory is created and forced to `0700`; an existing
    /// non-socket file is never replaced; a stale (dead) socket is removed; the
    /// socket file is `0600`.
    pub fn bind(path: &Path, router: Router) -> io::Result<RpcServer> {
        Self::bind_with_expected_uid(path, router, current_uid())
    }

    /// Like [`RpcServer::bind`] but only serves peers whose UID is `expected_uid`
    /// (test hook for exercising the rejection path).
    pub fn bind_with_expected_uid(path: &Path, router: Router, expected_uid: u32) -> io::Result<RpcServer> {
        let parent = path.parent().unwrap_or_else(|| Path::new(""));
        sockfile::prepare_private_dir(parent)?;
        sockfile::clear_stale_socket(path)?;

        let listener = UnixListener::bind(path)?;
        let ident = FileIdent::of(path)?;
        let setup = || -> io::Result<_> {
            sockfile::restrict_socket(path)?;
            listener.set_nonblocking(true)?;
            UnixStream::pair()
        };
        let (wake, wake_rx) = match setup() {
            Ok(pair) => pair,
            Err(e) => {
                sockfile::remove_if_ours(path, ident);
                return Err(e);
            }
        };

        let shared = Arc::new(Shared {
            conns: Mutex::new(HashMap::new()),
            router,
            expected_uid,
            rejected: AtomicU64::new(0),
            dropped_events: AtomicU64::new(0),
            next_conn_id: AtomicU64::new(1),
            stop: AtomicBool::new(false),
        });
        let thread_shared = Arc::clone(&shared);
        let accept = std::thread::Builder::new()
            .name("zt-rpc-accept".into())
            .spawn(move || accept_loop(listener, wake_rx, thread_shared));
        let accept = match accept {
            Ok(h) => h,
            Err(e) => {
                sockfile::remove_if_ours(path, ident);
                return Err(e);
            }
        };
        tracing::info!(path = %path.display(), expected_uid, "rpc server listening");
        Ok(RpcServer {
            path: path.to_path_buf(),
            ident,
            shared,
            wake,
            accept: Some(accept),
        })
    }

    /// Path of the bound socket.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Connections closed because the peer UID did not match (or could not be read).
    pub fn rejected_connections(&self) -> u64 {
        self.shared.rejected.load(Ordering::Relaxed)
    }

    /// Events discarded because a subscriber's outbound queue was full.
    pub fn dropped_events(&self) -> u64 {
        self.shared.dropped_events.load(Ordering::Relaxed)
    }

    /// Number of currently served connections.
    pub fn connection_count(&self) -> usize {
        self.shared.conns.lock().len()
    }

    /// Handle for pushing [`Frame::Event`]s to subscribed connections.
    pub fn events(&self) -> EventSink {
        EventSink {
            shared: Arc::downgrade(&self.shared),
        }
    }

    /// Stops accepting, closes every connection and removes the socket file.
    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        let Some(accept) = self.accept.take() else {
            return;
        };
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Err(e) = (&self.wake).write_all(&[1]) {
            tracing::warn!(error = %e, "failed to wake rpc accept loop");
        }
        if accept.join().is_err() {
            tracing::error!("rpc accept thread panicked");
        }
        for (_, c) in self.shared.conns.lock().drain() {
            let _ = c.stream.shutdown(Shutdown::Both);
        }
        sockfile::remove_if_ours(&self.path, self.ident);
        tracing::info!(path = %self.path.display(), "rpc server stopped");
    }
}

impl Drop for RpcServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Pushes events to every connection that called `rpc.subscribe` with a
/// matching pattern. Cheap to clone; becomes a no-op once the server stops.
#[derive(Clone)]
pub struct EventSink {
    shared: Weak<Shared>,
}

impl std::fmt::Debug for EventSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventSink")
            .field("live", &(self.shared.strong_count() > 0))
            .finish()
    }
}

impl EventSink {
    /// Queues `Frame::Event { topic, data }` for each matching subscriber.
    /// Never blocks: a subscriber whose queue is full misses the event.
    pub fn publish(&self, topic: &str, data: serde_json::Value) {
        let Some(shared) = self.shared.upgrade() else {
            return;
        };
        let conns = shared.conns.lock();
        for entry in conns.values() {
            if !entry
                .patterns
                .iter()
                .any(|p| zenterm_wps::topic_matches(p, topic))
            {
                continue;
            }
            let frame = Frame::Event {
                topic: topic.to_owned(),
                data: data.clone(),
            };
            if let Err(crossbeam_channel::TrySendError::Full(_)) = entry.tx.try_send(frame) {
                shared.dropped_events.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

fn accept_loop(listener: UnixListener, wake_rx: UnixStream, shared: Arc<Shared>) {
    let flags = PollFlags::POLLIN;
    while !shared.stop.load(Ordering::SeqCst) {
        let mut fds = [
            PollFd::new(listener.as_fd(), flags),
            PollFd::new(wake_rx.as_fd(), flags),
        ];
        match poll(&mut fds, PollTimeout::NONE) {
            Ok(_) => {}
            Err(Errno::EINTR) => continue,
            Err(e) => {
                tracing::warn!(error = %e, "rpc poll failed");
                std::thread::sleep(ERROR_BACKOFF);
                continue;
            }
        }
        if shared.stop.load(Ordering::SeqCst) {
            break;
        }
        loop {
            match listener.accept() {
                Ok((stream, _)) => admit(stream, &shared),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    tracing::warn!(error = %e, "rpc accept failed");
                    std::thread::sleep(ERROR_BACKOFF);
                    break;
                }
            }
        }
    }
}

/// Authenticates a freshly accepted stream and hands it to a connection thread.
fn admit(stream: UnixStream, shared: &Arc<Shared>) {
    match peer_cred(&stream) {
        Ok(cred) if cred.uid == shared.expected_uid => {
            if shared.conns.lock().len() >= MAX_CONNECTIONS {
                tracing::warn!(max = MAX_CONNECTIONS, "rpc connection limit reached; closing");
                return;
            }
            let conn_id = shared.next_conn_id.fetch_add(1, Ordering::Relaxed);
            if let Err(e) = conn::spawn(stream, cred, conn_id, shared) {
                tracing::warn!(conn_id, error = %e, "failed to start rpc connection");
            }
        }
        Ok(cred) => {
            shared.rejected.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(
                peer_uid = cred.uid,
                peer_pid = ?cred.pid,
                expected_uid = shared.expected_uid,
                "rejected rpc connection from foreign uid"
            );
        }
        Err(e) => {
            shared.rejected.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(error = %e, "rejected rpc connection: peer credentials unavailable");
        }
    }
    // Rejected streams are dropped (closed) here.
}
