//! Server-side PTYs over a multiplexed SSH connection.
//!
//! One [`zenterm_conn::SshConnection`] carries any number of
//! [`RemoteSession`]s, each on its own SSH channel. A session runs a small
//! tokio task that owns the channel and bridges it to the same blocking
//! `Read`/`Write` surface a local [`crate::Pty`] offers, so terminal views use
//! one code path for both.
//!
//! Output flows through a bounded channel: a slow reader applies back-pressure
//! to the SSH window instead of growing memory without bound.

use crate::PtySize;
use crate::backend::TerminalProcess;
use std::future::Future;
use std::io::{self, Read, Write};
use std::sync::{Arc, OnceLock};
use tokio::sync::mpsc;
use zenterm_conn::{PtyEvent, RemotePty, SshConnection};

/// Output chunks buffered between the channel task and the reader.
const OUTPUT_QUEUE: usize = 256;
/// Exit code reported when the channel closes without an exit status (the
/// remote process died from a signal or the connection dropped), matching
/// OpenSSH's client convention.
pub const NO_EXIT_STATUS: i32 = 255;

/// The operations a [`RemoteSession`] needs from an interactive channel.
/// Implemented for [`zenterm_conn::RemotePty`]; tests substitute fakes.
pub trait RemoteChannel: Send + 'static {
    /// Sends keyboard input.
    fn send(&mut self, data: Vec<u8>) -> impl Future<Output = io::Result<()>> + Send;
    /// Reports a new window size.
    fn window_change(&mut self, size: PtySize) -> impl Future<Output = io::Result<()>> + Send;
    /// Next output or exit event; `None` once the channel is closed.
    /// Must be cancel-safe (it is polled inside `select!`).
    fn next_event(&mut self) -> impl Future<Output = Option<PtyEvent>> + Send;
    /// Closes the channel, hanging up the remote shell.
    fn hang_up(&mut self) -> impl Future<Output = io::Result<()>> + Send;
}

impl RemoteChannel for RemotePty {
    async fn send(&mut self, data: Vec<u8>) -> io::Result<()> {
        self.write(&data).await.map_err(conn_err)
    }
    async fn window_change(&mut self, size: PtySize) -> io::Result<()> {
        self.resize(size.cols, size.rows).await.map_err(conn_err)
    }
    async fn next_event(&mut self) -> Option<PtyEvent> {
        RemotePty::next_event(self).await
    }
    async fn hang_up(&mut self) -> io::Result<()> {
        self.close().await.map_err(conn_err)
    }
}

fn conn_err(e: zenterm_conn::ConnError) -> io::Error {
    io::Error::other(e.to_string())
}

enum Cmd {
    Data(Vec<u8>),
    Resize(PtySize),
    HangUp,
}

/// An interactive shell on a server-side PTY, bridged to blocking I/O.
///
/// The reader returned by [`take_reader`](RemoteSession::take_reader) blocks
/// the calling thread and therefore must not be used from inside an async
/// task; give it a dedicated thread as you would a local PTY reader.
pub struct RemoteSession {
    cmds: mpsc::UnboundedSender<Cmd>,
    reader: Option<Box<dyn Read + Send>>,
    writer: Option<Box<dyn Write + Send>>,
    status: Arc<OnceLock<i32>>,
    task: tokio::task::JoinHandle<()>,
}

impl std::fmt::Debug for RemoteSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteSession")
            .field("status", &self.status.get())
            .finish()
    }
}

impl RemoteSession {
    /// Opens a login shell on a new channel of `conn` (`env` is sent as SSH
    /// `env` requests, subject to the server's `AcceptEnv`). Must be awaited
    /// on a tokio runtime; the bridging task is spawned onto it.
    ///
    /// # Errors
    /// The SSH error from opening the channel or requesting the PTY/shell.
    pub async fn open(conn: &SshConnection, size: PtySize, env: &[(String, String)]) -> io::Result<Self> {
        let pty = conn
            .open_shell(size.cols, size.rows, env)
            .await
            .map_err(conn_err)?;
        Ok(Self::from_channel(&tokio::runtime::Handle::current(), pty))
    }

    /// Bridges an already-open channel, spawning its task on `rt`.
    pub fn from_channel<C: RemoteChannel>(rt: &tokio::runtime::Handle, channel: C) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (out_tx, out_rx) = mpsc::channel(OUTPUT_QUEUE);
        let status = Arc::new(OnceLock::new());
        let task = rt.spawn(drive(channel, cmd_rx, out_tx, Arc::clone(&status)));
        Self {
            reader: Some(Box::new(ChannelReader {
                rx: out_rx,
                pending: Vec::new(),
                pos: 0,
            })),
            writer: Some(Box::new(ChannelWriter { tx: cmd_tx.clone() })),
            cmds: cmd_tx,
            status,
            task,
        }
    }

    /// Takes the output reader (once). Reads return `Ok(0)` once the channel
    /// has closed and all buffered output was consumed.
    pub fn take_reader(&mut self) -> Option<Box<dyn Read + Send>> {
        self.reader.take()
    }

    /// Takes the input writer (once).
    pub fn take_writer(&mut self) -> Option<Box<dyn Write + Send>> {
        self.writer.take()
    }

    /// Sends a window-change request.
    pub fn resize(&self, size: PtySize) -> io::Result<()> {
        self.cmds.send(Cmd::Resize(size)).map_err(|_| closed())
    }

    /// `Some(code)` once the remote process exited or the channel closed
    /// ([`NO_EXIT_STATUS`] when no status was reported).
    pub fn try_wait(&mut self) -> io::Result<Option<i32>> {
        if let Some(code) = self.status.get() {
            return Ok(Some(*code));
        }
        Ok(self
            .task
            .is_finished()
            .then(|| *self.status.get_or_init(|| NO_EXIT_STATUS)))
    }

    /// Closes the channel. Succeeds if it is already closed.
    pub fn kill(&mut self) -> io::Result<()> {
        let _ = self.cmds.send(Cmd::HangUp);
        Ok(())
    }
}

impl Drop for RemoteSession {
    fn drop(&mut self) {
        let _ = self.cmds.send(Cmd::HangUp);
    }
}

impl TerminalProcess for RemoteSession {
    fn take_reader(&mut self) -> Option<Box<dyn Read + Send>> {
        RemoteSession::take_reader(self)
    }
    fn take_writer(&mut self) -> Option<Box<dyn Write + Send>> {
        RemoteSession::take_writer(self)
    }
    fn resize(&self, size: PtySize) -> io::Result<()> {
        RemoteSession::resize(self, size)
    }
    fn try_wait(&mut self) -> io::Result<Option<i32>> {
        RemoteSession::try_wait(self)
    }
    fn kill(&mut self) -> io::Result<()> {
        RemoteSession::kill(self)
    }
}

/// The per-session task: forwards commands to the channel and channel output
/// to the reader until the channel closes or the session hangs up.
async fn drive<C: RemoteChannel>(
    mut ch: C,
    mut cmds: mpsc::UnboundedReceiver<Cmd>,
    out: mpsc::Sender<Vec<u8>>,
    status: Arc<OnceLock<i32>>,
) {
    let mut out = Some(out);
    loop {
        tokio::select! {
            ev = ch.next_event() => match ev {
                Some(PtyEvent::Data(d)) => {
                    // A dropped reader just discards output; keep serving input.
                    if let Some(tx) = &out && tx.send(d).await.is_err() {
                        out = None;
                    }
                }
                Some(PtyEvent::Exit(code)) => {
                    let _ = status.set(i32::try_from(code).unwrap_or(NO_EXIT_STATUS));
                }
                Some(PtyEvent::Eof) => {}
                None => break,
            },
            cmd = cmds.recv() => {
                let r = match cmd {
                    Some(Cmd::Data(d)) => ch.send(d).await,
                    Some(Cmd::Resize(s)) => ch.window_change(s).await,
                    Some(Cmd::HangUp) | None => {
                        let _ = ch.hang_up().await;
                        break;
                    }
                };
                if let Err(e) = r {
                    tracing::debug!(error = %e, "remote pty channel failed");
                    break;
                }
            }
        }
    }
    let _ = status.set(NO_EXIT_STATUS);
}

fn closed() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "remote pty closed")
}

struct ChannelReader {
    rx: mpsc::Receiver<Vec<u8>>,
    pending: Vec<u8>,
    pos: usize,
}

impl Read for ChannelReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.pos >= self.pending.len() {
            match self.rx.blocking_recv() {
                Some(chunk) => {
                    self.pending = chunk;
                    self.pos = 0;
                }
                None => return Ok(0),
            }
        }
        let n = buf.len().min(self.pending.len() - self.pos);
        buf[..n].copy_from_slice(&self.pending[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

struct ChannelWriter {
    tx: mpsc::UnboundedSender<Cmd>,
}

impl Write for ChannelWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        self.tx.send(Cmd::Data(buf.to_vec())).map_err(|_| closed())?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Fake channel: echoes input uppercased, records resizes, exits on "exit".
    struct Echo {
        events: mpsc::UnboundedReceiver<PtyEvent>,
        loopback: mpsc::UnboundedSender<PtyEvent>,
        resizes: Arc<std::sync::Mutex<Vec<PtySize>>>,
    }

    impl RemoteChannel for Echo {
        async fn send(&mut self, data: Vec<u8>) -> io::Result<()> {
            if data == b"exit\n" {
                let _ = self.loopback.send(PtyEvent::Exit(3));
                let _ = self.loopback.send(PtyEvent::Eof);
                self.events.close();
                return Ok(());
            }
            let _ = self.loopback.send(PtyEvent::Data(data.to_ascii_uppercase()));
            Ok(())
        }
        async fn window_change(&mut self, size: PtySize) -> io::Result<()> {
            self.resizes.lock().unwrap().push(size);
            Ok(())
        }
        async fn next_event(&mut self) -> Option<PtyEvent> {
            self.events.recv().await
        }
        async fn hang_up(&mut self) -> io::Result<()> {
            self.events.close();
            Ok(())
        }
    }

    fn session(rt: &tokio::runtime::Runtime) -> (RemoteSession, Arc<std::sync::Mutex<Vec<PtySize>>>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let resizes = Arc::new(std::sync::Mutex::new(Vec::new()));
        let ch = Echo {
            events: rx,
            loopback: tx,
            resizes: Arc::clone(&resizes),
        };
        (RemoteSession::from_channel(rt.handle(), ch), resizes)
    }

    fn read_all_until(r: &mut Box<dyn Read + Send>, needle: &[u8]) -> Vec<u8> {
        let mut acc = Vec::new();
        let mut b = [0u8; 64];
        while !acc.windows(needle.len()).any(|w| w == needle) {
            match r.read(&mut b) {
                Ok(0) | Err(_) => break,
                Ok(n) => acc.extend_from_slice(&b[..n]),
            }
        }
        acc
    }

    /// Runs `f` on a helper thread and fails the test if it takes longer
    /// than `secs` (a blocked read must fail the test, never hang it).
    fn with_deadline(secs: u64, f: impl FnOnce() + Send + 'static) {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            f();
            let _ = tx.send(());
        });
        match rx.recv_timeout(Duration::from_secs(secs)) {
            Ok(()) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => panic!("test exceeded {secs}s deadline"),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => panic!("test body panicked"),
        }
    }

    #[test]
    fn bridges_io_resize_and_exit_status() {
        with_deadline(10, bridges_io_body);
    }

    fn bridges_io_body() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let (mut s, resizes) = session(&rt);
        let mut w = s.take_writer().unwrap();
        let mut r = s.take_reader().unwrap();
        assert!(s.take_reader().is_none() && s.take_writer().is_none());
        w.write_all(b"hello\n").unwrap();
        assert_eq!(read_all_until(&mut r, b"HELLO\n"), b"HELLO\n");
        s.resize(PtySize::cells(40, 100)).unwrap();
        w.write_all(b"exit\n").unwrap();
        let t0 = Instant::now();
        while s.try_wait().unwrap().is_none() {
            assert!(t0.elapsed() < Duration::from_secs(5), "exit not observed");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(s.try_wait().unwrap(), Some(3));
        assert_eq!(resizes.lock().unwrap().as_slice(), &[PtySize::cells(40, 100)]);
        // Reader drains to EOF once the task has ended.
        let mut rest = Vec::new();
        r.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty());
        assert_eq!(w.write(b"x").unwrap_err().kind(), io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn kill_closes_without_status() {
        with_deadline(10, kill_body);
    }

    fn kill_body() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let (mut s, _) = session(&rt);
        let mut r = s.take_reader().unwrap();
        s.kill().unwrap();
        let mut rest = Vec::new();
        r.read_to_end(&mut rest).unwrap();
        let t0 = Instant::now();
        while s.try_wait().unwrap().is_none() {
            assert!(t0.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(s.try_wait().unwrap(), Some(NO_EXIT_STATUS));
        s.kill().unwrap();
    }
}
