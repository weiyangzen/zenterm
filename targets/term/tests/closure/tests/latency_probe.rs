//! Key-to-render-ready latency over a real PTY.
//!
//! Path per sample: `encode_key` → write to the master side of a real PTY (`zenterm_pty::Pty`)
//! running `cat` with the line discipline's ECHO on (the default: the kernel echoes the typed
//! byte back, exactly as an interactive shell's tty does) → the pipeline's reader thread →
//! SPSC ring → parser thread (sanitizer + VT core) → wake-up → the "renderer" (this thread)
//! locks the terminal and sees the dirty row with the new glyph at the expected cell.
//!
//! HONEST SCOPE: this measures key-to-render-READY (the moment a renderer could start drawing
//! the echoed glyph), not key-to-photon. Excluded: OS keyboard event delivery into the app,
//! GPUI layout/shaping/paint, the GPU, compositor and display scan-out.

use std::io::Write;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use zenterm_pty::{Pty, PtySize, SpawnSpec};
use zenterm_term_closure::{Watchdog, as_ui_thread, percentile, wait_until};
use zenterm_vt::{PipelineConfig, PipelineSink, SanitizerPolicy, Terminal, VtPipeline, encode_key};

const WARMUP: usize = 20;
const SAMPLES: usize = 240;
/// Characters typed per line before Enter (keeps the cursor inside the 120 columns).
const LINE: usize = 60;
const STEP: Duration = Duration::from_secs(3);

struct WakeSink(mpsc::Sender<()>);

impl PipelineSink for WakeSink {
    fn on_wake(&mut self) {
        let _ = self.0.send(());
    }
}

/// Type one key and wait until the renderer can see it; returns the latency.
fn sample(pipeline: &VtPipeline, writer: &mut dyn Write, wakes: &mpsc::Receiver<()>, c: char) -> Duration {
    let (row, col) = pipeline.terminal().lock().cursor();
    while wakes.try_recv().is_ok() {}
    pipeline.frame_started();
    let key = encode_key(&c.to_string(), false, false, false, false).expect("printable key encodes");
    let t0 = Instant::now();
    writer.write_all(&key).expect("write key to pty");
    writer.flush().expect("flush pty");
    let mut row_dirty = false;
    loop {
        let left = STEP.saturating_sub(t0.elapsed());
        wakes
            .recv_timeout(left)
            .unwrap_or_else(|_| panic!("no echo of {c:?} within {STEP:?}"));
        // Re-arm before locking (the documented frame protocol) so no batch is missed.
        pipeline.frame_started();
        let mut term = pipeline.terminal().lock();
        row_dirty |= term.take_dirty_rows().contains(&row);
        if row_dirty && term.cursor() == (row, col + 1) && term.line_text(row).chars().nth(col) == Some(c) {
            return t0.elapsed();
        }
    }
}

/// Press Enter and wait until `cat` has echoed the line back (not measured).
fn newline(pipeline: &VtPipeline, writer: &mut dyn Write, typed: &str) {
    let enter = encode_key("enter", false, false, false, false).expect("enter encodes");
    writer.write_all(&enter).expect("write enter");
    writer.flush().expect("flush pty");
    wait_until("cat to echo the line", STEP, || {
        let term = pipeline.terminal().lock();
        let (row, col) = term.cursor();
        col == 0 && row >= 2 && term.line_text(row - 1) == typed && term.line_text(row - 2) == typed
    });
}

#[test]
fn latency_probe() {
    let _w = Watchdog::new("latency_probe", 120);
    // This thread plays the GPUI main (UI) thread that types and renders; see `as_ui_thread`.
    as_ui_thread();
    let dir = tempfile::tempdir().expect("tempdir");
    let mut spec = SpawnSpec::new("cat", vec![], dir.path());
    spec.size = PtySize::cells(24, 120);
    let mut pty = Pty::spawn(&spec).expect("spawn cat on a pty");
    let mut writer = pty.take_writer().expect("pty writer");
    let reader = pty.take_reader().expect("pty reader");
    let (tx, wakes) = mpsc::channel();
    let pipeline = VtPipeline::spawn(
        reader,
        Terminal::new(24, 120, 1000, SanitizerPolicy::default()),
        WakeSink(tx),
        PipelineConfig::default(),
    )
    .expect("spawn pipeline");

    let mut latencies = Vec::with_capacity(SAMPLES);
    let mut typed = String::new();
    for i in 0..WARMUP + SAMPLES {
        if typed.len() == LINE {
            newline(&pipeline, writer.as_mut(), &typed);
            typed.clear();
        }
        let c = char::from(b'a' + (i % 26) as u8);
        let dt = sample(&pipeline, writer.as_mut(), &wakes, c);
        typed.push(c);
        if i >= WARMUP {
            latencies.push(u64::try_from(dt.as_micros()).unwrap_or(u64::MAX));
        }
    }

    drop(writer);
    let _ = pty.kill();
    pipeline.shutdown();

    assert!(latencies.len() >= 200, "need >= 200 samples");
    let mut v = latencies.clone();
    let (p50, p95, p99) = (
        percentile(&mut v, 50.0),
        percentile(&mut v, 95.0),
        percentile(&mut v, 99.0),
    );
    let max = *v.last().expect("samples");
    println!(
        "latency_probe: {} samples key -> pty(echo) -> reader -> parser -> dirty row ready: \
         p50={p50}us p95={p95}us p99={p99}us max={max}us (render-ready, not photons)",
        latencies.len()
    );
    println!("ZT_P95_US={p95}");
    assert!(p95 <= 4000, "key-to-render-ready p95 {p95}us exceeds 4000us");
}
