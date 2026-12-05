//! PTY flood throughput without a window: `cargo run --release -p zenterm-term-view --example
//! pty_flood [MiB] [rounds] [both|pipe]`. Each round runs a raw PTY reader (64 KiB reads, no
//! parsing; skipped with `pipe`) and the full pane pipeline (reader → ring → parser into a
//! `Terminal`) over the same `cat` of a pre-generated coloured log, printing MiB/s for each.
use std::io::Read as _;
use std::time::{Duration, Instant};

use zenterm_term_view::io::PaneIo;
use zenterm_term_view::{GridSize, PtyBackend as _, local};
use zenterm_view_api::{BlockId, BlockSpec, view_kind};
use zenterm_vt::{SanitizerPolicy, Terminal};

const SIZE: GridSize = GridSize {
    rows: 40,
    cols: 120,
    pixel_width: 0,
    pixel_height: 0,
};

/// Seconds until a raw reader hit EOF, and how many reads it took.
fn raw(spec: &BlockSpec, argv: &[String]) -> anyhow::Result<(f64, u64)> {
    let t0 = Instant::now();
    let mut p = local::spawn_command(spec, argv, SIZE)?;
    let mut r = p.take_reader().ok_or_else(|| anyhow::anyhow!("no reader"))?;
    let (mut buf, mut reads) = (vec![0u8; 64 * 1024], 0u64);
    while let Ok(1..) = r.read(&mut buf) {
        reads += 1;
    }
    Ok((t0.elapsed().as_secs_f64(), reads))
}

/// Seconds until the pane pipeline parsed `bytes`.
fn pipeline(spec: &BlockSpec, argv: &[String], bytes: u64) -> anyhow::Result<f64> {
    let t0 = Instant::now();
    let p = local::spawn_command(spec, argv, SIZE)?;
    let term = Terminal::new(SIZE.rows, SIZE.cols, 10_000, SanitizerPolicy::default());
    let (io, _bell) = PaneIo::start(Box::new(p), term)?;
    while io.bytes_parsed() < bytes {
        std::thread::sleep(Duration::from_micros(200));
    }
    Ok(t0.elapsed().as_secs_f64())
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let mib: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(100);
    let rounds: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(3);
    let with_raw = args.next().as_deref() != Some("pipe");
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("flood.log");
    let line = "\x1b[32m2026-12-05T10:00:00Z\x1b[0m \x1b[1mINFO\x1b[0m zenterm::flood worker=7 bytes=4096 \u{2502} ok \u{2714}\r\n";
    let mut data = line.repeat((mib << 20) / line.len() + 1).into_bytes();
    data.truncate(mib << 20);
    std::fs::write(&file, &data)?;
    let total = data.len() as f64 / 1048576.0;
    let argv = [
        "/bin/sh".into(),
        "-c".into(),
        format!("stty raw -echo; exec cat '{}'", file.display()),
    ];
    let spec = BlockSpec::new(BlockId::new("flood"), view_kind::TERM);
    for _ in 0..rounds {
        if with_raw {
            let (secs, reads) = raw(&spec, &argv)?;
            let per_read = data.len() as f64 / 1024.0 / reads.max(1) as f64;
            print!(
                "raw {:.1} MiB/s ({reads} reads, {per_read:.1} KiB/read)  ",
                total / secs
            );
        }
        let secs = pipeline(&spec, &argv, data.len() as u64)?;
        println!("pipeline {:.1} MiB/s", total / secs);
    }
    Ok(())
}
