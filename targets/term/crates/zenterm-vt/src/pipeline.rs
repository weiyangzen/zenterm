//! PTY → render pipeline: reader thread → lock-free SPSC byte ring (`rtrb`) → parser thread
//! (sanitizer + VT core under a fair mutex, dirty-row bitset) → UI woken at most once per frame.
//!
//! ```text
//!  PTY reader ──read()──▶ [rtrb ring] ──▶ parser ──lock_fair──▶ Terminal ──▶ dirty rows
//!                                            │                                   ▲
//!                                            ├─ on_signals / on_pty_reply        │ UI locks,
//!                                            └─ on_wake (once per frame) ────────┘ draws
//! ```
//!
//! The UI calls [`VtPipeline::frame_started`] *before* it locks the terminal to draw; that
//! re-arms exactly one wake-up, so bursts of output never queue more than one redraw.

use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle, Thread};
use std::time::{Duration, Instant};

use parking_lot::{Mutex, MutexGuard};
use rtrb::RingBuffer;

use crate::terminal::Terminal;
use crate::types::TermSignal;

/// The terminal shared between the parser thread and the UI.
pub type SharedTerminal = Arc<Mutex<Terminal>>;

/// Receives pipeline output on the parser thread. Implementations should hand work to the UI
/// thread quickly (post a message), never block.
pub trait PipelineSink: Send + 'static {
    /// Signals extracted from a batch, in stream order.
    fn on_signals(&mut self, _signals: Vec<TermSignal>) {}
    /// Bytes the VT core wants written back to the PTY (DA/DSR replies).
    fn on_pty_reply(&mut self, _bytes: Vec<u8>) {}
    /// New content is ready; called at most once per [`VtPipeline::frame_started`].
    fn on_wake(&mut self) {}
    /// The PTY reached EOF (or failed) and every byte has been parsed.
    fn on_eof(&mut self) {}
}

/// Pipeline sizing and scheduling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PipelineConfig {
    /// Ring capacity in bytes (back-pressure on the PTY beyond this).
    pub ring_bytes: usize,
    /// Size of one `read()` from the PTY.
    pub read_chunk: usize,
    /// Most bytes parsed per terminal lock (bounds how long the UI can wait for the lock).
    pub parse_batch: usize,
    /// Run the reader and parser threads at the highest normal scheduling priority — the
    /// level of the UI (main) thread on macOS. The parser holds the terminal lock while it
    /// works; at default priority an oversubscribed machine preempts it (or parks it on an
    /// efficiency core) *while holding the lock*, and the UI then stalls for tens of
    /// milliseconds per frame (priority inversion). Failing to raise is logged and ignored.
    pub interactive_priority: bool,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self {
            ring_bytes: 512 * 1024,
            read_chunk: 64 * 1024,
            parse_batch: 256 * 1024,
            interactive_priority: true,
        }
    }
}

/// Raise the calling thread to the highest normal (non-realtime) scheduling priority (the
/// UI thread's level on macOS) — for threads on the keystroke → echo path. Failing to
/// raise is logged and ignored.
pub fn raise_thread_priority() {
    if let Err(e) = thread_priority::set_current_thread_priority(thread_priority::ThreadPriority::Max) {
        tracing::debug!(error = ?e, "could not raise terminal thread priority");
    }
}

/// A read at least this large that is also the largest seen so far counts as part of a
/// burst (the PTY had more queued than one read returns; macOS caps PTY reads at 1 KiB).
const BURST_READ: usize = 1024;
/// During a burst the reader wakes the parser once per this many bytes, not per read.
const BURST_SIGNAL_BYTES: usize = 64 * 1024;
/// Longest the parser lets a burst accumulate before parsing what arrived.
const BURST_GATHER: Duration = Duration::from_millis(1);

#[derive(Debug)]
struct Shared {
    wake_armed: AtomicBool,
    /// The reader's latest read was part of a burst (see [`BURST_READ`]).
    burst: AtomicBool,
    /// Reader pushed bytes without calling `unpark()` mid-burst (Dekker pair with `parser_parked`).
    unsignaled: AtomicBool,
    /// Parser is about to park / parked on an empty ring (Dekker pair with `unsignaled`).
    parser_parked: AtomicBool,
    stop: AtomicBool,
    reader_done: AtomicBool,
    finished: AtomicBool,
    bytes_parsed: AtomicU64,
    /// Reference point of `parsed_at_ns`.
    epoch: Instant,
    /// When the latest batch was in the grid (ns since `epoch`; 0 = nothing parsed yet).
    parsed_at_ns: AtomicU64,
}

impl Shared {
    /// Record that a batch was just parsed into the grid (before its bytes are counted, so
    /// a reader that sees the count also sees this time or a later one).
    fn mark_parsed(&self) {
        let ns = u64::try_from(self.epoch.elapsed().as_nanos())
            .unwrap_or(u64::MAX)
            .max(1);
        self.parsed_at_ns.store(ns, Ordering::Release);
    }
}

/// A running pipeline. Dropping it stops the parser thread; the reader thread exits when the
/// PTY reader returns EOF/error (close the PTY to unblock it).
pub struct VtPipeline {
    terminal: SharedTerminal,
    shared: Arc<Shared>,
    parser: Option<JoinHandle<()>>,
    reader: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for VtPipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VtPipeline")
            .field("shared", &self.shared)
            .finish_non_exhaustive()
    }
}

impl VtPipeline {
    /// Start the reader and parser threads.
    pub fn spawn<S: PipelineSink>(
        reader: Box<dyn Read + Send>,
        terminal: Terminal,
        sink: S,
        config: PipelineConfig,
    ) -> io::Result<Self> {
        let terminal = Arc::new(Mutex::new(terminal));
        let shared = Arc::new(Shared {
            wake_armed: AtomicBool::new(true),
            burst: AtomicBool::new(false),
            unsignaled: AtomicBool::new(false),
            parser_parked: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            reader_done: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            bytes_parsed: AtomicU64::new(0),
            epoch: Instant::now(),
            parsed_at_ns: AtomicU64::new(0),
        });
        let (producer, consumer) = RingBuffer::<u8>::new(config.ring_bytes.max(4096));
        let reader_handle: Arc<OnceLock<Thread>> = Arc::new(OnceLock::new());
        let interactive = config.interactive_priority;

        let parser = {
            let (terminal, shared, reader_handle) = (terminal.clone(), shared.clone(), reader_handle.clone());
            let batch = config.parse_batch.max(1);
            thread::Builder::new()
                .name("zenterm-vt-parser".into())
                .spawn(move || {
                    if interactive {
                        raise_thread_priority();
                    }
                    parse_loop(consumer, &terminal, &shared, &reader_handle, sink, batch)
                })?
        };
        let reader = {
            let (shared, parser_thread) = (shared.clone(), parser.thread().clone());
            let chunk = config.read_chunk.max(1);
            thread::Builder::new()
                .name("zenterm-vt-reader".into())
                .spawn(move || {
                    if interactive {
                        raise_thread_priority();
                    }
                    read_loop(reader, producer, &shared, &parser_thread, chunk)
                })?
        };
        // The reader may already be running; it only needs this handle once the ring is full.
        let _ = reader_handle.set(reader.thread().clone());
        Ok(Self {
            terminal,
            shared,
            parser: Some(parser),
            reader: Some(reader),
        })
    }

    /// The shared terminal (lock it to draw; keep the lock short).
    pub fn terminal(&self) -> &SharedTerminal {
        &self.terminal
    }

    /// Call at the start of every frame, before locking the terminal: re-arms one wake-up.
    pub fn frame_started(&self) {
        self.shared.wake_armed.store(true, Ordering::Release);
    }

    /// `true` once the PTY hit EOF and every byte was parsed.
    pub fn is_finished(&self) -> bool {
        self.shared.finished.load(Ordering::Acquire)
    }

    /// Total bytes parsed so far.
    pub fn bytes_parsed(&self) -> u64 {
        self.shared.bytes_parsed.load(Ordering::Acquire)
    }

    /// When the parser thread finished the latest batch, i.e. the moment its bytes were in
    /// the grid (independent of when the UI next draws). `None` before the first batch.
    /// Read after [`Self::bytes_parsed`]: the time is that of the batch which brought the
    /// count there, or of a later one.
    pub fn last_parsed_at(&self) -> Option<Instant> {
        match self.shared.parsed_at_ns.load(Ordering::Acquire) {
            0 => None,
            ns => Some(self.shared.epoch + Duration::from_nanos(ns)),
        }
    }

    /// Stop the parser, wait for it, and join the reader if it already finished.
    pub fn shutdown(mut self) {
        self.stop_threads();
    }

    fn stop_threads(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(parser) = self.parser.take() {
            parser.thread().unpark();
            if parser.join().is_err() {
                tracing::error!("zenterm-vt parser thread panicked");
            }
        }
        // A reader still blocked in read() exits on PTY EOF; it is detached here.
        if let Some(reader) = self.reader.take()
            && reader.is_finished()
        {
            let _ = reader.join();
        }
    }
}

impl Drop for VtPipeline {
    fn drop(&mut self) {
        self.stop_threads();
    }
}

fn read_loop(
    mut reader: Box<dyn Read + Send>,
    mut producer: rtrb::Producer<u8>,
    shared: &Shared,
    parser: &Thread,
    chunk: usize,
) {
    let mut buf = vec![0u8; chunk];
    // Wake-ups are what a flood costs beyond parsing: a PTY hands out ~1 KiB per read, and
    // waking the parser for each read means a park/unpark pair per KiB on both threads.
    // A read into an empty ring (an idle parser: a keystroke echo, the first output) or a
    // short read (the end of a burst) wakes it at once; during a burst the parser gathers
    // reads for up to `BURST_GATHER` and is woken every `BURST_SIGNAL_BYTES`.
    let (mut largest, mut unsignaled) = (0usize, 0usize);
    'read: while !shared.stop.load(Ordering::Acquire) {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => {
                tracing::debug!(error = %e, "PTY read ended");
                break;
            }
        };
        largest = largest.max(n);
        let burst = n >= BURST_READ && n == largest;
        shared.burst.store(burst, Ordering::Release);
        let was_empty = producer.slots() == producer.buffer().capacity();
        let mut data = &buf[..n];
        while !data.is_empty() {
            // One memcpy into the ring (wrapping at most once); no per-chunk allocation.
            let (pushed, rest) = producer.push_partial_slice(data);
            if pushed.is_empty() {
                if shared.stop.load(Ordering::Acquire) {
                    break 'read;
                }
                parser.unpark();
                thread::park_timeout(Duration::from_millis(2));
                continue;
            }
            data = rest;
        }
        unsignaled += n;
        if was_empty || !burst || unsignaled >= BURST_SIGNAL_BYTES {
            unsignaled = 0;
            shared.unsignaled.store(false, Ordering::Release);
            parser.unpark();
        } else {
            // Dekker fence with `parse_loop`: if the parser already parked after draining,
            // wake it immediately; otherwise the parser's SeqCst re-check sees these bytes.
            shared.unsignaled.store(true, Ordering::SeqCst);
            if shared.parser_parked.load(Ordering::SeqCst) {
                unsignaled = 0;
                shared.unsignaled.store(false, Ordering::Release);
                parser.unpark();
            }
        }
    }
    shared.reader_done.store(true, Ordering::SeqCst);
    parser.unpark();
}

fn parse_loop<S: PipelineSink>(
    mut consumer: rtrb::Consumer<u8>,
    terminal: &Mutex<Terminal>,
    shared: &Shared,
    reader: &OnceLock<Thread>,
    mut sink: S,
    batch: usize,
) {
    loop {
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        let available = consumer.slots();
        if available == 0 {
            if shared.reader_done.load(Ordering::Acquire) && consumer.slots() == 0 {
                shared.finished.store(true, Ordering::Release);
                sink.on_eof();
                return;
            }
            // Zero-wakeup idle park (`TRM-015`): Dekker check prevents lost burst tails while
            // letting completely idle terminals consume 0 wakeups/sec and 0% CPU.
            shared.unsignaled.store(false, Ordering::Release);
            shared.parser_parked.store(true, Ordering::SeqCst);
            if consumer.slots() > 0
                || shared.unsignaled.load(Ordering::SeqCst)
                || shared.reader_done.load(Ordering::SeqCst)
                || shared.stop.load(Ordering::SeqCst)
            {
                shared.parser_parked.store(false, Ordering::Release);
                continue;
            }
            thread::park();
            shared.parser_parked.store(false, Ordering::Release);
            continue;
        }
        // Mid-burst with little queued: let more arrive (bounded) and parse it in one batch.
        let available = if available < BURST_SIGNAL_BYTES
            && shared.burst.load(Ordering::Acquire)
            && !shared.reader_done.load(Ordering::Acquire)
        {
            thread::park_timeout(BURST_GATHER);
            consumer.slots()
        } else {
            available
        };
        let Ok(chunk) = consumer.read_chunk(available.min(batch)) else {
            continue;
        };
        let (first, second) = chunk.as_slices();
        let (signals, replies) = {
            let mut term = terminal.lock();
            let mut signals = term.advance(first);
            if !second.is_empty() {
                signals.extend(term.advance(second));
            }
            let replies = term.take_pty_replies();
            MutexGuard::unlock_fair(term);
            (signals, replies)
        };
        let len = chunk.len() as u64;
        chunk.commit_all();
        shared.mark_parsed();
        shared.bytes_parsed.fetch_add(len, Ordering::Release);
        if let Some(reader) = reader.get() {
            reader.unpark();
        }
        if !signals.is_empty() {
            sink.on_signals(signals);
        }
        if !replies.is_empty() {
            sink.on_pty_reply(replies);
        }
        if shared.wake_armed.swap(false, Ordering::AcqRel) {
            sink.on_wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::types::SanitizerPolicy;

    enum Event {
        Signals(Vec<TermSignal>),
        Reply(Vec<u8>),
        Wake,
        Eof,
    }

    struct ChannelSink(mpsc::Sender<Event>);

    impl PipelineSink for ChannelSink {
        fn on_signals(&mut self, signals: Vec<TermSignal>) {
            let _ = self.0.send(Event::Signals(signals));
        }
        fn on_pty_reply(&mut self, bytes: Vec<u8>) {
            let _ = self.0.send(Event::Reply(bytes));
        }
        fn on_wake(&mut self) {
            let _ = self.0.send(Event::Wake);
        }
        fn on_eof(&mut self) {
            let _ = self.0.send(Event::Eof);
        }
    }

    #[test]
    fn drains_stream_and_coalesces_wakes() {
        let mut input = b"\x1b]7;file:///w/x\x07\x1b[6n".to_vec();
        for i in 0..200_000 {
            input.extend_from_slice(format!("line {i}\r\n").as_bytes());
        }
        input.extend_from_slice(b"\x1b]16162;ready\x07done");
        let total = input.len() as u64;
        let (tx, rx) = mpsc::channel();
        let config = PipelineConfig {
            ring_bytes: 64 * 1024,
            read_chunk: 8 * 1024,
            parse_batch: 16 * 1024,
            ..PipelineConfig::default()
        };
        let pipeline = VtPipeline::spawn(
            Box::new(io::Cursor::new(input)),
            Terminal::new(10, 40, 1000, SanitizerPolicy::default()),
            ChannelSink(tx),
            config,
        )
        .expect("spawn");

        let (mut signals, mut replies, mut wakes) = (Vec::new(), Vec::new(), 0);
        loop {
            match rx
                .recv_timeout(Duration::from_secs(30))
                .expect("pipeline progress")
            {
                Event::Signals(s) => signals.extend(s),
                Event::Reply(r) => replies.extend(r),
                Event::Wake => wakes += 1,
                Event::Eof => break,
            }
        }
        assert!(pipeline.is_finished());
        assert_eq!(pipeline.bytes_parsed(), total);
        assert_eq!(wakes, 1, "no frame_started: exactly one wake");
        assert_eq!(replies, b"\x1b[1;1R");
        assert!(
            signals
                .iter()
                .any(|s| matches!(s, TermSignal::Cwd { path, .. } if path == "/w/x"))
        );
        assert!(signals.contains(&TermSignal::Shell(zenterm_view_api::ShellState::Ready)));
        let term = pipeline.terminal().lock();
        assert_eq!(term.line_text(9), "done");
        assert_eq!(term.line_text(8), "line 199999");
        drop(term);
        pipeline.shutdown();
    }

    /// Priority of the parser thread, observed from inside a sink callback.
    fn parser_priority(interactive: bool) -> thread_priority::ThreadPriority {
        struct Probe(mpsc::Sender<thread_priority::ThreadPriority>);
        impl PipelineSink for Probe {
            fn on_eof(&mut self) {
                let p = thread_priority::get_current_thread_priority().expect("read priority");
                let _ = self.0.send(p);
            }
        }
        let (tx, rx) = mpsc::channel();
        let config = PipelineConfig {
            interactive_priority: interactive,
            ..PipelineConfig::default()
        };
        let _pipeline = VtPipeline::spawn(
            Box::new(io::Cursor::new(b"x".to_vec())),
            Terminal::new(2, 10, 0, SanitizerPolicy::default()),
            Probe(tx),
            config,
        )
        .expect("spawn");
        rx.recv_timeout(Duration::from_secs(10)).expect("eof")
    }

    #[test]
    fn interactive_priority_raises_pipeline_threads() {
        let fresh = || {
            thread::spawn(|| {
                let default = thread_priority::get_current_thread_priority().expect("read");
                raise_thread_priority();
                (
                    default,
                    thread_priority::get_current_thread_priority().expect("read"),
                )
            })
            .join()
            .expect("probe thread")
        };
        let (default, raised) = fresh();
        assert_eq!(parser_priority(true), raised, "raised like an explicit raise");
        assert_eq!(parser_priority(false), default, "opt-out keeps the default");
        #[cfg(target_os = "macos")]
        assert_ne!(
            raised, default,
            "macOS lets any thread reach the UI priority band"
        );
    }

    /// A PTY stand-in: each read returns the next message (EOF once the sender is gone).
    struct Gate(mpsc::Receiver<Vec<u8>>);
    impl Read for Gate {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.0.recv() {
                Ok(data) => {
                    buf[..data.len()].copy_from_slice(&data);
                    Ok(data.len())
                }
                Err(_) => Ok(0),
            }
        }
    }

    #[test]
    fn frame_started_rearms_wake() {
        let (data_tx, data_rx) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let pipeline = VtPipeline::spawn(
            Box::new(Gate(data_rx)),
            Terminal::new(5, 20, 10, SanitizerPolicy::default()),
            ChannelSink(tx),
            PipelineConfig::default(),
        )
        .expect("spawn");
        let wait_wake = |rx: &mpsc::Receiver<Event>| loop {
            if let Event::Wake = rx.recv_timeout(Duration::from_secs(10)).expect("wake") {
                break;
            }
        };
        assert_eq!(pipeline.last_parsed_at(), None, "nothing parsed yet");
        let before = std::time::Instant::now();
        data_tx.send(b"a".to_vec()).expect("send");
        wait_wake(&rx);
        let parsed_at = pipeline.last_parsed_at().expect("parse time recorded");
        assert!(parsed_at >= before && parsed_at <= std::time::Instant::now());
        data_tx.send(b"b".to_vec()).expect("send");
        // Not re-armed: no wake for "b"; re-arm and the next batch wakes again.
        thread::sleep(Duration::from_millis(100));
        assert!(rx.try_recv().is_err());
        pipeline.frame_started();
        data_tx.send(b"c".to_vec()).expect("send");
        wait_wake(&rx);
        assert_eq!(pipeline.terminal().lock().line_text(0), "abc");
        drop(data_tx);
        loop {
            if let Event::Eof = rx.recv_timeout(Duration::from_secs(10)).expect("eof") {
                break;
            }
        }
    }

    #[test]
    fn burst_ending_on_a_full_read_is_parsed_without_more_input() {
        let (data_tx, data_rx) = mpsc::channel::<Vec<u8>>();
        let pipeline = VtPipeline::spawn(
            Box::new(Gate(data_rx)),
            Terminal::new(5, 20, 10, SanitizerPolicy::default()),
            ChannelSink(mpsc::channel().0),
            PipelineConfig::default(),
        )
        .expect("spawn");
        // Full-size reads (a burst) and then silence, not EOF: the reader blocks in read()
        // and never signals again, so the parser must pick the tail up by itself.
        let total = 64 * BURST_READ;
        for _ in 0..64 {
            data_tx.send(vec![b'x'; BURST_READ]).expect("send");
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while pipeline.bytes_parsed() < total as u64 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(pipeline.bytes_parsed(), total as u64);
        // A short read after the burst (a keystroke echo) is parsed too.
        data_tx.send(b"!".to_vec()).expect("send");
        while pipeline.bytes_parsed() < total as u64 + 1 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(pipeline.bytes_parsed(), total as u64 + 1);
        drop(data_tx);
    }
}
