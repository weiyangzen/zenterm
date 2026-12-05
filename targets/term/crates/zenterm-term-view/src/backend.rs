//! The process behind a terminal pane, abstracted so the view, its tests and the golden
//! scenes run without a real PTY.
//!
//! [`PtyBackend`] is the narrow surface the view needs; the local backend wraps
//! `zenterm_pty::Pty`, and [`FakeBackend`] replays a fixed byte stream and records what the
//! view writes.
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;

use parking_lot::Mutex;
use zenterm_view_api::BlockSpec;

use crate::shell::ShellKind;

/// Grid + pixel size handed to the PTY (`TIOCSWINSZ`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct GridSize {
    pub rows: u16,
    pub cols: u16,
    pub pixel_width: u16,
    pub pixel_height: u16,
}

/// A running terminal process (local PTY, durable job, remote channel, or a fake).
pub trait PtyBackend: Send {
    /// The output stream (taken once by the VT pipeline).
    fn take_reader(&mut self) -> Option<Box<dyn Read + Send>>;
    /// The input stream (taken once by the writer thread).
    fn take_writer(&mut self) -> Option<Box<dyn Write + Send>>;
    /// Propagate a new window size.
    fn resize(&self, size: GridSize) -> io::Result<()>;
    /// The shell family (selects `cd` quoting).
    fn shell(&self) -> ShellKind;
    /// Name of the foreground process (`vim`, `claude`, …), if known.
    fn foreground_name(&self) -> Option<String> {
        None
    }
    /// The OS working directory of the foreground process (fallback before OSC 7 arrives).
    fn process_cwd(&self) -> Option<PathBuf> {
        None
    }
    /// `Some(code)` once the process exited.
    fn try_wait(&mut self) -> Option<i32> {
        None
    }
    /// Terminate the process.
    fn kill(&mut self) {}
}

/// Creates the backend for a new pane.
pub type BackendFactory = Arc<dyn Fn(&BlockSpec, GridSize) -> io::Result<Box<dyn PtyBackend>> + Send + Sync>;

/// A scripted backend: replays `script`, then stays open (no EOF) until dropped. Everything
/// the view writes is recorded in [`FakeBackend::written`].
pub struct FakeBackend {
    script: Option<Vec<u8>>,
    shell: ShellKind,
    written: Arc<Mutex<Vec<u8>>>,
    sizes: Arc<Mutex<Vec<GridSize>>>,
    hold: Option<mpsc::Sender<()>>,
    hold_rx: Option<mpsc::Receiver<()>>,
    foreground: Option<String>,
}

impl FakeBackend {
    /// Replay `script` as PTY output.
    pub fn replay(script: impl Into<Vec<u8>>, shell: ShellKind) -> Self {
        let (hold, hold_rx) = mpsc::channel();
        Self {
            script: Some(script.into()),
            shell,
            written: Arc::default(),
            sizes: Arc::default(),
            hold: Some(hold),
            hold_rx: Some(hold_rx),
            foreground: None,
        }
    }

    /// Report `name` as the foreground process.
    pub fn with_foreground(mut self, name: &str) -> Self {
        self.foreground = Some(name.to_owned());
        self
    }

    /// Bytes written by the view so far (shared handle).
    pub fn written(&self) -> Arc<Mutex<Vec<u8>>> {
        Arc::clone(&self.written)
    }

    /// Every size passed to [`PtyBackend::resize`] (shared handle).
    pub fn sizes(&self) -> Arc<Mutex<Vec<GridSize>>> {
        Arc::clone(&self.sizes)
    }

    /// Length of the scripted output.
    pub fn script_len(&self) -> usize {
        self.script.as_ref().map_or(0, Vec::len)
    }
}

/// Reader that yields the script, then blocks until the backend is dropped.
struct ReplayReader {
    data: io::Cursor<Vec<u8>>,
    hold: mpsc::Receiver<()>,
}

impl Read for ReplayReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.data.read(buf)? {
            0 => {
                // Blocks until every sender (the backend) is gone, then EOF.
                let _ = self.hold.recv();
                Ok(0)
            }
            n => Ok(n),
        }
    }
}

struct RecordingWriter(Arc<Mutex<Vec<u8>>>);

impl Write for RecordingWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl PtyBackend for FakeBackend {
    fn take_reader(&mut self) -> Option<Box<dyn Read + Send>> {
        let data = self.script.take()?;
        let hold = self.hold_rx.take()?;
        Some(Box::new(ReplayReader {
            data: io::Cursor::new(data),
            hold,
        }))
    }
    fn take_writer(&mut self) -> Option<Box<dyn Write + Send>> {
        Some(Box::new(RecordingWriter(Arc::clone(&self.written))))
    }
    fn resize(&self, size: GridSize) -> io::Result<()> {
        self.sizes.lock().push(size);
        Ok(())
    }
    fn shell(&self) -> ShellKind {
        self.shell
    }
    fn foreground_name(&self) -> Option<String> {
        self.foreground.clone()
    }
    fn kill(&mut self) {
        self.hold.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_replays_then_records_writes() {
        let mut fake = FakeBackend::replay(b"hello".to_vec(), ShellKind::Zsh);
        let written = fake.written();
        let mut reader = fake.take_reader().expect("reader");
        let mut buf = [0u8; 16];
        assert_eq!(reader.read(&mut buf).expect("read"), 5);
        let mut w = fake.take_writer().expect("writer");
        w.write_all(b"ls\r").expect("write");
        assert_eq!(&*written.lock(), b"ls\r");
        fake.kill();
        drop(fake);
        assert_eq!(reader.read(&mut buf).expect("eof"), 0);
    }
}
