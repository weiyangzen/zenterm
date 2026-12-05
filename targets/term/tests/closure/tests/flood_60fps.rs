//! Flood: 100 MiB of coloured build-log output through the real `VtPipeline` (reader thread →
//! SPSC ring → parser thread → shared terminal) while a simulated 60 Hz renderer runs on this
//! thread: every vsync tick it calls `frame_started`, locks the terminal, drains the dirty-row
//! set and extracts the text of every dirty row (the work a renderer does before shaping).
//!
//! What `ZT_MIN_FPS` measures: frames are presented on a 60 Hz vsync grid; a frame whose work
//! (lock wait + dirty-row extraction) finishes before the next tick is presented on that tick,
//! one that overruns slips to the first tick after it finished, and the next frame starts
//! there. The worst interval between consecutive presentations, over the whole flood, gives
//! the minimum frame rate actually achieved (60 when no frame ever missed its slot). It is
//! CPU-side render readiness, not GPU/photon timing. Raw wake-up jitter of the frame loop and
//! the worst lock wait / frame work are printed alongside for honesty.
//!
//! Scheduling mirrors the product: the pipeline's reader/parser threads raise themselves to
//! interactive priority (`PipelineConfig::interactive_priority`, on by default — added after
//! this probe showed 70–160 ms lock stalls on an oversubscribed host at default priority) and
//! this thread runs at the UI thread's priority. The content is SGR-dense coloured build-log
//! lines (one colour change every ~45 bytes), wrapping in a 200-column, 10k-scrollback grid.

use std::io::{self, Read};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use zenterm_term_closure::{Watchdog, as_ui_thread};
use zenterm_vt::{PipelineConfig, PipelineSink, SanitizerPolicy, Terminal, VtPipeline};

const TOTAL_BYTES: usize = 100 << 20;
const VSYNC: Duration = Duration::from_nanos(16_666_667);

/// Serves `total` bytes by cycling over one pre-built 1 MiB chunk of log lines.
struct Flood {
    chunk: Vec<u8>,
    pos: usize,
    left: usize,
}

impl Flood {
    fn new(total: usize) -> Self {
        let mut line = Vec::new();
        for i in 0..24 {
            line.extend_from_slice(
                format!("\x1b[3{}m[{i:>5}] compiling crate_{i} v0.1.{i} \x1b[0m", i % 8).as_bytes(),
            );
        }
        line.extend_from_slice(b"\r\n");
        let mut chunk = Vec::with_capacity(1 << 20);
        while chunk.len() + line.len() <= 1 << 20 {
            chunk.extend_from_slice(&line);
        }
        Self {
            chunk,
            pos: 0,
            left: total,
        }
    }
}

impl Read for Flood {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = buf.len().min(self.left).min(self.chunk.len() - self.pos);
        buf[..n].copy_from_slice(&self.chunk[self.pos..self.pos + n]);
        self.pos = (self.pos + n) % self.chunk.len();
        self.left -= n;
        Ok(n)
    }
}

/// Records when the parser finished the last byte.
struct EofSink(Arc<OnceLock<Instant>>);

impl PipelineSink for EofSink {
    fn on_eof(&mut self) {
        let _ = self.0.set(Instant::now());
    }
}

/// Sleep until shortly before `deadline`, then spin (sub-millisecond wake-up accuracy).
fn wait_until(deadline: Instant) {
    let now = Instant::now();
    if deadline > now + Duration::from_micros(1500) {
        std::thread::sleep(deadline - now - Duration::from_micros(1500));
    }
    while Instant::now() < deadline {
        std::hint::spin_loop();
    }
}

#[test]
fn flood_60fps() {
    let _w = Watchdog::new("flood_60fps", 120);
    // This thread plays the GPUI main (UI) thread; see `as_ui_thread`.
    as_ui_thread();
    let eof = Arc::new(OnceLock::new());
    let config = PipelineConfig {
        parse_batch: 64 * 1024,
        ..PipelineConfig::default()
    };
    let terminal = Terminal::new(50, 200, 10_000, SanitizerPolicy::default());
    let start = Instant::now();
    let pipeline = VtPipeline::spawn(
        Box::new(Flood::new(TOTAL_BYTES)),
        terminal,
        EofSink(eof.clone()),
        config,
    )
    .expect("spawn pipeline");

    let (mut presented_ticks, mut frames, mut rows_drawn, mut text_bytes) = (Vec::new(), 0u64, 0u64, 0usize);
    let (mut worst_lock, mut worst_work, mut worst_jitter) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    let mut row_text = String::new();
    let mut tick: u64 = 1;
    let parse_secs = loop {
        let deadline = start + VSYNC * tick as u32;
        wait_until(deadline);
        let frame_start = Instant::now();
        worst_jitter = worst_jitter.max(frame_start - deadline);
        if let Some(done) = eof.get()
            && pipeline.is_finished()
        {
            break (*done - start).as_secs_f64();
        }
        // ── one frame ──
        pipeline.frame_started();
        let mut term = pipeline.terminal().lock();
        let locked = Instant::now();
        for row in term.take_dirty_rows() {
            row_text.clear();
            row_text.push_str(&term.line_text(row));
            text_bytes += row_text.len();
            rows_drawn += 1;
        }
        drop(term);
        let done = Instant::now();
        frames += 1;
        worst_lock = worst_lock.max(locked - frame_start);
        worst_work = worst_work.max(done - frame_start);
        // Presented on the first vsync tick at or after `done`.
        let since = done.duration_since(start).as_nanos();
        let present = since.div_ceil(VSYNC.as_nanos()) as u64;
        presented_ticks.push(present);
        tick = present.max(tick + 1);
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "flood did not finish within 60 s"
        );
    };

    assert_eq!(pipeline.bytes_parsed(), TOTAL_BYTES as u64, "every byte parsed");
    let worst_ticks = presented_ticks
        .windows(2)
        .map(|w| w[1] - w[0])
        .max()
        .unwrap_or(1)
        .max(1);
    let worst_interval = VSYNC * worst_ticks as u32;
    let min_fps = 1.0 / worst_interval.as_secs_f64();
    let tail = pipeline.terminal().lock().line_text(48);
    assert!(
        tail.contains("compiling crate_"),
        "terminal shows the flood: {tail:?}"
    );
    pipeline.shutdown();

    println!(
        "flood: {} MiB parsed in {parse_secs:.3} s ({:.0} MiB/s) while rendering {frames} frames \
         ({rows_drawn} dirty rows, {text_bytes} text bytes); worst presentation interval {:.2} ms; \
         worst lock wait {:.3} ms, worst frame work {:.3} ms, worst frame-loop wake jitter {:.3} ms",
        TOTAL_BYTES >> 20,
        (TOTAL_BYTES >> 20) as f64 / parse_secs,
        worst_interval.as_secs_f64() * 1e3,
        worst_lock.as_secs_f64() * 1e3,
        worst_work.as_secs_f64() * 1e3,
        worst_jitter.as_secs_f64() * 1e3,
    );
    println!("ZT_MIN_FPS={min_fps:.1}");
    assert!(
        frames >= 3,
        "the renderer must actually draw during the flood ({frames} frames)"
    );
    assert!(
        parse_secs < 1.0,
        "100 MiB parse took {parse_secs:.3} s (budget 1.0 s)"
    );
}
