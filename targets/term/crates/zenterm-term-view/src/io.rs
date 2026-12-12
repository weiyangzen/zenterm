//! PTY plumbing for one pane: the `zenterm-vt` pipeline (reader → SPSC ring → parser), a
//! writer thread so the UI never blocks on PTY input, and an event queue that wakes the UI
//! thread with a single doorbell per batch.
use std::io::{self, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use parking_lot::Mutex;
use zenterm_vt::{PipelineConfig, PipelineSink, SharedTerminal, TermSignal, Terminal, VtPipeline};

use crate::backend::{GridSize, PtyBackend};

/// Something the parser thread reported.
#[derive(Debug)]
pub enum PtyEvent {
    Signals(Vec<TermSignal>),
    /// New content: redraw (at most once per frame).
    Wake,
    /// The process output ended.
    Eof,
}

/// Queue shared between the parser thread and the UI.
#[derive(Default)]
struct Queue {
    events: Mutex<Vec<PtyEvent>>,
    rung: AtomicBool,
}

struct Sink {
    queue: Arc<Queue>,
    bell: UnboundedSender<()>,
    input: Sender<Vec<u8>>,
}

impl Sink {
    fn push(&self, ev: PtyEvent) {
        self.queue.events.lock().push(ev);
        if !self.queue.rung.swap(true, Ordering::AcqRel) {
            let _ = self.bell.unbounded_send(());
        }
    }
}

impl PipelineSink for Sink {
    fn on_signals(&mut self, signals: Vec<TermSignal>) {
        self.push(PtyEvent::Signals(signals));
    }
    fn on_pty_reply(&mut self, bytes: Vec<u8>) {
        let _ = self.input.send(bytes);
    }
    fn on_wake(&mut self) {
        self.push(PtyEvent::Wake);
    }
    fn on_eof(&mut self) {
        self.push(PtyEvent::Eof);
    }
}

/// A running pane process with its pipeline.
pub struct PaneIo {
    pipeline: VtPipeline,
    input: Sender<Vec<u8>>,
    backend: Arc<Mutex<Box<dyn PtyBackend>>>,
    queue: Arc<Queue>,
}

impl PaneIo {
    /// Start the pipeline and writer for `backend` with default pipeline sizing.
    pub fn start(
        backend: Box<dyn PtyBackend>,
        terminal: Terminal,
    ) -> io::Result<(Self, UnboundedReceiver<()>)> {
        Self::start_with_config(backend, terminal, PipelineConfig::default())
    }

    /// Start the pipeline and writer for `backend` with custom [`PipelineConfig`] (`TRM-015`).
    pub fn start_with_config(
        mut backend: Box<dyn PtyBackend>,
        terminal: Terminal,
        config: PipelineConfig,
    ) -> io::Result<(Self, UnboundedReceiver<()>)> {
        let reader = backend
            .take_reader()
            .ok_or_else(|| io::Error::other("PTY reader already taken"))?;
        let writer = backend
            .take_writer()
            .ok_or_else(|| io::Error::other("PTY writer already taken"))?;
        let (input, input_rx) = crossbeam_channel::unbounded::<Vec<u8>>();
        std::thread::Builder::new()
            .name("zenterm-term-writer".into())
            .spawn(move || {
                // Keystrokes go through this thread: keep it off the efficiency cores and
                // ahead of background load, like the reader and parser threads.
                zenterm_vt::raise_thread_priority();
                write_loop(writer, &input_rx);
            })?;
        let (bell, bell_rx) = unbounded();
        let queue = Arc::new(Queue::default());
        let sink = Sink {
            queue: Arc::clone(&queue),
            bell,
            input: input.clone(),
        };
        let pipeline = VtPipeline::spawn(reader, terminal, sink, config)?;
        Ok((
            Self {
                pipeline,
                input,
                backend: Arc::new(Mutex::new(backend)),
                queue,
            },
            bell_rx,
        ))
    }

    /// The shared terminal (lock briefly).
    pub fn terminal(&self) -> &SharedTerminal {
        self.pipeline.terminal()
    }

    /// Re-arm the once-per-frame wake-up; call before locking the terminal to draw.
    pub fn frame_started(&self) {
        self.pipeline.frame_started();
    }

    /// Queue bytes for the PTY.
    pub fn write(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() && self.input.send(bytes).is_err() {
            tracing::debug!("PTY writer closed; input dropped");
        }
    }

    /// Take all pending events (clears the doorbell first so nothing is missed).
    pub fn drain(&self) -> Vec<PtyEvent> {
        self.queue.rung.store(false, Ordering::Release);
        std::mem::take(&mut *self.queue.events.lock())
    }

    /// Total bytes of process output parsed so far.
    pub fn bytes_parsed(&self) -> u64 {
        self.pipeline.bytes_parsed()
    }

    /// When the parser thread last put output into the grid (see
    /// [`VtPipeline::last_parsed_at`]).
    pub fn last_parsed_at(&self) -> Option<Instant> {
        self.pipeline.last_parsed_at()
    }

    /// Block (bounded) until `bytes` of output were parsed — deterministic golden scenes.
    pub fn wait_parsed(&self, bytes: u64, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while self.pipeline.bytes_parsed() < bytes {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        true
    }

    /// The backend (resize, foreground polling, exit status).
    pub fn backend(&self) -> &Arc<Mutex<Box<dyn PtyBackend>>> {
        &self.backend
    }

    /// Propagate a new grid size to the PTY.
    pub fn resize(&self, size: GridSize) {
        if let Err(e) = self.backend.lock().resize(size) {
            tracing::debug!(error = %e, "PTY resize failed");
        }
    }
}

impl Drop for PaneIo {
    fn drop(&mut self) {
        self.backend.lock().kill();
    }
}

fn write_loop(mut writer: Box<dyn Write + Send>, rx: &crossbeam_channel::Receiver<Vec<u8>>) {
    for chunk in rx {
        if let Err(e) = writer.write_all(&chunk).and_then(|()| writer.flush()) {
            tracing::debug!(error = %e, "PTY write ended");
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::FakeBackend;
    use crate::shell::ShellKind;
    use zenterm_vt::SanitizerPolicy;

    #[test]
    fn replays_and_round_trips_input() {
        let script = b"\x1b]7;file:///tmp/w\x07hello\x1b[6n".to_vec();
        let fake = FakeBackend::replay(script.clone(), ShellKind::Zsh);
        let written = fake.written();
        let (io, _bell) = PaneIo::start(
            Box::new(fake),
            Terminal::new(5, 20, 10, SanitizerPolicy::default()),
        )
        .expect("start");
        assert!(io.wait_parsed(script.len() as u64, Duration::from_secs(5)));
        assert_eq!(io.terminal().lock().line_text(0), "hello");
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut cwd_seen = false;
        while Instant::now() < deadline && !cwd_seen {
            cwd_seen = io.drain().iter().any(|e| matches!(e, PtyEvent::Signals(s) if s.iter().any(|s| matches!(s, TermSignal::Cwd { .. }))));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(cwd_seen);
        io.write(b"ls\r".to_vec());
        while Instant::now() < deadline && !written.lock().ends_with(b"ls\r") {
            std::thread::sleep(Duration::from_millis(5));
        }
        let w = written.lock().clone();
        assert!(
            w.starts_with(b"\x1b[1;6R"),
            "DSR reply goes straight back to the PTY: {w:?}"
        );
        assert!(w.ends_with(b"ls\r"));
    }
}
