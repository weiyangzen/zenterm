#!/usr/bin/env bash
# TRM-015 oracle: Zero-wakeup idle VT pipeline, 512 KiB default rings, GPUI paint_layer
# BoundsTree isolation, async off-UI-thread process poll, BlockView::set_visible, and
# zenterm-jobd RLIMIT_NOFILE raise.
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

zt_crate_checks zenterm-vt zenterm-term-view zenterm-durable-job
zt_step "unsafe audit (term scale crates)" python3 verify/lib/unsafe_audit.py zenterm-vt zenterm-term-view zenterm-durable-job

# Static architectural invariants
grep -q "window.paint_layer(bounds" targets/term/crates/zenterm-term-view/src/element.rs \
  || zt_fail "paint_grid must wrap Steps 0-4 in window.paint_layer(bounds, ...)"
! grep -q "park_timeout(Duration::from_millis(50))" targets/term/crates/zenterm-vt/src/pipeline.rs \
  || zt_fail "50 ms idle wakeup loop must be removed from VtPipeline::parse_loop"
grep -q "raise_nofile" targets/term/crates/zenterm-durable-job/src/bin/zenterm-jobd.rs \
  || zt_fail "zenterm-jobd must raise RLIMIT_NOFILE on startup"
zt_ok "static TRM-015 invariants (paint_layer, zero-wakeup park, jobd nofile)"

T="$(mktemp -d /tmp/zttrm170.XXXX)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-vt = { path = "@ROOT@/targets/term/crates/zenterm-vt" }
zenterm-durable-job = { path = "@ROOT@/targets/term/crates/zenterm-durable-job" }
EOF

cat > "$T/t.rs" <<'EOF'
use std::io::{self, Read};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use zenterm_durable_job::DEFAULT_RING_BYTES;
use zenterm_vt::{PipelineConfig, PipelineSink, SanitizerPolicy, Terminal, VtPipeline};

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

struct CountSink(mpsc::Sender<()>);
impl PipelineSink for CountSink {
    fn on_wake(&mut self) {
        let _ = self.0.send(());
    }
}

#[test]
fn default_rings_are_512_kib_and_idle_pipeline_wakes_zero_times() {
    assert_eq!(PipelineConfig::default().ring_bytes, 512 * 1024);
    assert_eq!(DEFAULT_RING_BYTES, 512 * 1024);

    // Spawn 16 idle pipelines and verify they stay parked cleanly and still parse burst tails immediately.
    let mut txs = Vec::new();
    let mut pipes = Vec::new();
    let mut rxs = Vec::new();
    for _ in 0..16 {
        let (dtx, drx) = mpsc::channel();
        let (wtx, wrx) = mpsc::channel();
        let pipe = VtPipeline::spawn(
            Box::new(Gate(drx)),
            Terminal::new(24, 80, 1000, SanitizerPolicy::default()),
            CountSink(wtx),
            PipelineConfig::default(),
        )
        .unwrap();
        txs.push(dtx);
        pipes.push(pipe);
        rxs.push(wrx);
    }

    // Idle window: zero spurious wakes.
    std::thread::sleep(Duration::from_millis(120));
    for rx in &rxs {
        assert!(rx.try_recv().is_err(), "idle pipeline must not emit spurious wakes");
    }

    // Send a 3 KiB burst ending on a full 1024-byte read (no trailing short read): Dekker fence must wake and parse!
    let t0 = Instant::now();
    for (tx, pipe) in txs.iter().zip(&pipes) {
        for _ in 0..3 {
            tx.send(vec![b'A'; 1024]).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while pipe.bytes_parsed() < 3072 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(pipe.bytes_parsed(), 3072);
    }
    assert!(t0.elapsed() < Duration::from_secs(2));

    drop(txs);
    for pipe in pipes {
        pipe.shutdown();
    }
}
EOF

zt_blackbox trm_v170_scale "$T/deps.toml" "$T/t.rs"
zt_validate_stack
echo "PASS gate_trm_v170_scale"
