//! Throughput probe: `cargo run --release -p zenterm-vt --example flood [MiB] [build|log]`.
//! Feeds coloured lines through `Terminal::advance` (sanitizer + VT core): `build` = long
//! build-log lines with many SGR runs, `log` = the desktop flood probe's short log lines.

use std::time::Instant;

use zenterm_vt::{Sanitizer, SanitizerPolicy, Terminal};

/// One long build-log line (64 coloured segments).
fn build_line() -> Vec<u8> {
    let mut line = Vec::new();
    for i in 0..64 {
        let seg = format!(
            "\x1b[3{}m[{:>5}] compiling crate_{} v0.1.{} \x1b[0m",
            i % 8,
            i,
            i,
            i
        );
        line.extend_from_slice(seg.as_bytes());
    }
    line.extend_from_slice(b"\r\n");
    line
}

/// The desktop flood probe's line.
fn log_line() -> Vec<u8> {
    "\x1b[32m2026-12-05T10:00:00Z\x1b[0m \x1b[1mINFO\x1b[0m zenterm::flood worker=7 bytes=4096 \u{2502} ok \u{2714}\r\n"
        .as_bytes()
        .to_vec()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mib: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(100);
    let line = match args.next().as_deref() {
        Some("log") => log_line(),
        _ => build_line(),
    };
    let mut chunk = Vec::new();
    while chunk.len() < 1 << 20 {
        chunk.extend_from_slice(&line);
    }
    let mut term = Terminal::new(40, 120, 10_000, SanitizerPolicy::default());
    let start = Instant::now();
    let mut total = 0usize;
    while total < mib << 20 {
        for batch in chunk.chunks(256 * 1024) {
            term.advance(batch);
        }
        total += chunk.len();
    }
    let secs = start.elapsed().as_secs_f64();
    let rate = total as f64 / secs / (1 << 20) as f64;
    eprintln!("terminal: {} MiB in {secs:.3} s ({rate:.0} MiB/s)", total >> 20);

    let mut sanitizer = Sanitizer::new(SanitizerPolicy::default());
    let (mut out, mut signals) = (Vec::with_capacity(chunk.len()), Vec::new());
    let start = Instant::now();
    for _ in 0..mib {
        out.clear();
        sanitizer.feed(&chunk, &mut out, &mut signals);
    }
    eprintln!("sanitizer only: {:.3} s", start.elapsed().as_secs_f64());
}
