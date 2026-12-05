//! PTY flood throughput without a window: `cargo run --release -p zenterm-term-view --example
//! pty_flood [MiB] [rounds]`. Alternates a raw PTY reader (64 KiB reads, no parsing) with the
//! full pane pipeline (reader → ring → parser into a `Terminal`) over the same `cat` of a
//! pre-generated coloured log, printing MiB/s for each.
use std::io::Read as _;
use std::time::{Duration, Instant};

use zenterm_term_view::io::PaneIo;
use zenterm_term_view::{GridSize, PtyBackend as _, local};
use zenterm_view_api::{BlockId, BlockSpec, view_kind};
use zenterm_vt::{SanitizerPolicy, Terminal};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let mib: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(100);
    let rounds: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(3);
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("flood.log");
    let line = "\x1b[32m2026-12-05T10:00:00Z\x1b[0m \x1b[1mINFO\x1b[0m zenterm::flood worker=7 bytes=4096 \u{2502} ok \u{2714}\r\n";
    let mut data = line.repeat((mib << 20) / line.len() + 1).into_bytes();
    data.truncate(mib << 20);
    std::fs::write(&file, &data)?;
    let total = data.len() as f64 / 1048576.0;
    let stty = std::env::var("ZT_STTY").unwrap_or_default();
    let argv = ["/bin/sh".into(), "-c".into(), format!("stty raw -echo {stty}; exec cat '{}'", file.display())];
    let spec = BlockSpec::new(BlockId::new("flood"), view_kind::TERM);
    let size = GridSize { rows: 40, cols: 120, ..GridSize::default() };
    let only = std::env::var("ZT_ONLY").unwrap_or_default();
    for _ in 0..rounds {
        let t0 = Instant::now();
        if only == "pipe" {
            let p = local::spawn_command(&spec, &argv, size)?;
            let term = Terminal::new(size.rows, size.cols, 10_000, SanitizerPolicy::default());
            let (io, _bell) = PaneIo::start(Box::new(p), term)?;
            while io.bytes_parsed() < data.len() as u64 {
                std::thread::sleep(Duration::from_micros(200));
            }
            println!("pipeline {:.1} MiB/s", total / t0.elapsed().as_secs_f64());
            continue;
        }
        let mut p = local::spawn_command(&spec, &argv, size)?;
        let mut r = p.take_reader().ok_or_else(|| anyhow::anyhow!("no reader"))?;
        let (mut buf, mut reads) = (vec![0u8; 64 * 1024], 0u64);
        while let Ok(1..) = r.read(&mut buf) {
            reads += 1;
        }
        let raw = t0.elapsed().as_secs_f64();
        drop(p);

        let t0 = Instant::now();
        let p = local::spawn_command(&spec, &argv, size)?;
        let term = Terminal::new(size.rows, size.cols, 10_000, SanitizerPolicy::default());
        let (io, _bell) = PaneIo::start(Box::new(p), term)?;
        while io.bytes_parsed() < data.len() as u64 {
            std::thread::sleep(Duration::from_micros(200));
        }
        let piped = t0.elapsed().as_secs_f64();
        println!(
            "raw {:.1} MiB/s ({} reads, {:.1} KiB/read)  pipeline {:.1} MiB/s  load1={}",
            total / raw,
            reads,
            data.len() as f64 / 1024.0 / reads as f64,
            total / piped,
            load1()
        );
    }
    Ok(())
}

fn load1() -> String {
    std::process::Command::new("sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().nth(1).unwrap_or("?").to_owned())
        .unwrap_or_default()
}
