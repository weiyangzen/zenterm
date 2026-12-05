//! Throughput probe: `cargo run --release -p zenterm-vt --example flood [MiB]`.
//! Feeds coloured build-log lines through `Terminal::advance` (sanitizer + VT core).

use std::time::Instant;

use zenterm_vt::{Sanitizer, SanitizerPolicy, Terminal};

fn main() {
    let mib: usize = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(100);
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
    let mut chunk = Vec::new();
    while chunk.len() < 1 << 20 {
        chunk.extend_from_slice(&line);
    }
    let mut term = Terminal::new(50, 200, 10_000, SanitizerPolicy::default());
    let start = Instant::now();
    let mut total = 0usize;
    while total < mib << 20 {
        term.advance(&chunk);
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
