#!/usr/bin/env bash
# MST-008 oracle (headless): Zenterm v1.2 assembly (blueprints/V12_FIXES_SPEC.md).
# Opens no windows. The "crash" is simulated at library level: the desktop's real holder start-up,
# restore config, reaper and quit hook run against the real zenterm-jobd binary; the GUI side's
# handles are dropped without any quit hook (what a crash does), then a fresh handle reattaches.
# Killing the real app is a community-testing probe (docs/COMMUNITY_TESTING.md, v1.2 checks).
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
python3 - <<'PY' || zt_fail "dependencies not accepted"
import re, glob, sys
need = {"MST-006", "TRM-007", "TRM-008", "CHR-006", "CHR-007"}
marks = {}
for f in glob.glob("blueprints/*_Blueprint.md"):
    for m in re.finditer(r"^- \[(.)\] \[([A-Z]+-\d+)\]", open(f).read(), re.M):
        marks[m.group(2)] = m.group(1)
bad = [f"{i}=[{marks.get(i)}]" for i in sorted(need) if marks.get(i) != "x"]
if bad: print("not accepted:", *bad); sys.exit(1)
PY
zt_ok "MST-006, TRM-007, TRM-008, CHR-006, CHR-007 accepted"
grep -q '^version = "1.2.0"' Cargo.toml || zt_fail "workspace version must be 1.2.0"
zt_crate_checks zenterm-desktop zenterm-config
zt_step "unsafe audit (workspace)" python3 verify/lib/unsafe_audit.py
zt_step "secret scan" python3 verify/lib/secret_scan.py
D=app/zenterm-desktop/src
grep -q "ensure_holder" $D/app.rs && grep -q "start_reaper" $D/app.rs && grep -q "jobs::on_quit" $D/app.rs \
  || zt_fail "desktop does not start the holder, reap closed panes and close jobs on quit"
grep -q "with_restore" $D/app.rs && grep -q "term.resume_agents\|resume_agents: term.resume_agents" $D/app.rs \
  || zt_fail "desktop does not wire restore / term.resume_agents"
zt_ok "holder start, reaper, quit hook, restore config wired"
grep -q "zenterm-jobd" packaging/build_release.sh && grep -q 'Contents/MacOS/zenterm-jobd' packaging/build_release.sh \
  || zt_fail "build_release.sh does not ship zenterm-jobd in the .app"
grep -q 'bin/zenterm-jobd' .github/workflows/release-linux.yml || zt_fail "Linux tarball does not ship zenterm-jobd"
grep -q "v1.2 checks" docs/COMMUNITY_TESTING.md || zt_fail "COMMUNITY_TESTING.md lacks the v1.2 checks"
zt_ok "packaging ships zenterm-jobd; community-testing probes listed"

zt_step "build zenterm-jobd (debug)" cargo build -q -p zenterm-durable-job --bin zenterm-jobd
TD="$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys;print(json.load(sys.stdin)["target_directory"])')"
[ -x "$TD/debug/zenterm-jobd" ] || zt_fail "zenterm-jobd binary not found"
T="$(mktemp -d /tmp/ztv12.XXXXXX)"
cleanup() { pkill -f "$T/" 2>/dev/null || true; rm -rf "$T"; }
trap cleanup EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-desktop = { path = "@ROOT@/app/zenterm-desktop" }
zenterm-term-view = { path = "@ROOT@/targets/term/crates/zenterm-term-view" }
zenterm-durable-job = { path = "@ROOT@/targets/term/crates/zenterm-durable-job" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
zenterm-config = { path = "@ROOT@/platform/crates/zenterm-config" }
zenterm-store = { path = "@ROOT@/platform/crates/zenterm-store" }
zenterm-core = { path = "@ROOT@/platform/crates/zenterm-core" }
EOF
cat > "$T/t.rs" <<'EOF'
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use zenterm_desktop::{app, jobs};
use zenterm_term_view::restore::{self, Outcome};
use zenterm_term_view::{DurableJobs, GridSize, PtyBackend};
use zenterm_view_api::{BlockId, BlockSpec};

const SIZE: GridSize = GridSize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 };
const T: Duration = Duration::from_secs(20);

fn root() -> PathBuf { PathBuf::from(std::env::var("ZT_V12_TMP").unwrap()) }

/// A holder handle on a fresh socket under the gate's temp dir (pkill'ed by the gate).
fn fresh_jobs(name: &str) -> Arc<DurableJobs> {
    let dir = root().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    DurableJobs::new(dir.join("jobs.sock"))
}

fn reader_of(b: &mut Box<dyn PtyBackend>) -> mpsc::Receiver<Vec<u8>> {
    let mut r = b.take_reader().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = [0u8; 65536];
        loop {
            match r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() { break }
                }
            }
        }
    });
    rx
}

fn read_until(rx: &mpsc::Receiver<Vec<u8>>, seen: &mut String, needle: &str) {
    let deadline = Instant::now() + T;
    while !seen.contains(needle) {
        assert!(Instant::now() < deadline, "timed out waiting for {needle:?}; got:\n{seen}");
        if let Ok(b) = rx.recv_timeout(Duration::from_millis(50)) { seen.push_str(&String::from_utf8_lossy(&b)); }
    }
}

fn alive(pid: &str) -> bool { Command::new("kill").args(["-0", pid]).status().is_ok_and(|s| s.success()) }

fn sh_cfg(jobs: &Arc<DurableJobs>) -> restore::RestoreConfig {
    let mut cfg = app::restore_config(&zenterm_config::Config::default(), Some(jobs.clone()));
    cfg.shell = Some("/bin/sh".into());
    cfg
}

#[test]
fn holder_is_started_from_path_and_found_again() {
    let jobs = fresh_jobs("start");
    assert!(!jobs::holder_alive(&jobs), "no holder yet");
    assert!(jobs::holder_binary().is_some(), "zenterm-jobd on PATH");
    assert!(jobs::ensure_holder(&jobs), "holder started");
    assert!(jobs::holder_alive(&jobs));
    // A second launch finds the running holder (the one that kept panes alive across a crash).
    let again = DurableJobs::new(jobs.socket_path());
    assert!(jobs::ensure_holder(&again));
}

#[test]
fn restore_config_follows_term_settings() {
    let jobs = fresh_jobs("cfg");
    let mut c = zenterm_config::Config::default();
    let on = app::restore_config(&c, Some(jobs.clone()));
    assert!(on.durable.is_some() && on.resume_agents && on.argv_of.is_some());
    c.settings.term.durable = false;
    c.settings.term.resume_agents = false;
    let off = app::restore_config(&c, Some(jobs));
    assert!(off.durable.is_none() && !off.resume_agents, "term.durable / term.resume_agents = false");
}

#[test]
fn crash_keeps_shell_and_agent_then_reattach_then_quit_clears() {
    let jobs = fresh_jobs("crash");
    assert!(jobs::ensure_holder(&jobs));
    let work = root().join("crash-work");
    std::fs::create_dir_all(&work).unwrap();
    let mut spec = BlockSpec::new(BlockId::new("blk-mst8-crash"), "term").with_cwd(work.to_string_lossy());
    let cfg = sh_cfg(&jobs);

    // Launch 1: a shell running a long-lived child (the stand-in for an agent).
    let opened = restore::open(&cfg, &spec, SIZE, None).expect("spawn");
    assert_eq!(opened.outcome, Outcome::Spawned);
    let job = opened.job.clone().expect("durable job");
    let meta = opened.initial_meta(&spec);
    restore::merge_meta(&mut spec, &meta);
    let mut b = opened.backend;
    let rx = reader_of(&mut b);
    let mut w = b.take_writer().unwrap();
    // Markers are split in the typed line so only the command's output matches, not the echo.
    w.write_all(b"sleep 600 & echo AGENT\"\"_PID=$(jobs -p); echo MARK_\"\"BEFORE_CRASH\n").unwrap();
    let mut seen = String::new();
    read_until(&rx, &mut seen, "MARK_BEFORE_CRASH\r\n");
    let pid = seen.split("AGENT_PID=").nth(1).unwrap().split_whitespace().next().unwrap().trim().to_string();
    assert!(alive(&pid));

    // "Crash": the GUI side's handles go away with no quit hook and no pane close.
    drop(w);
    drop(b);
    drop(cfg);
    drop(jobs);
    std::thread::sleep(Duration::from_millis(300));
    assert!(alive(&pid), "the agent survives the GUI going away");

    // Launch 2: same holder socket, same persisted spec -> reattach the same job.
    let jobs2 = DurableJobs::new(root().join("crash").join("jobs.sock"));
    assert!(jobs::ensure_holder(&jobs2), "the surviving holder is found");
    let cfg2 = sh_cfg(&jobs2);
    let o2 = restore::open(&cfg2, &spec, SIZE, None).expect("reattach");
    assert_eq!(o2.outcome, Outcome::Reattached);
    assert_eq!(o2.job.as_deref(), Some(job.as_str()));
    assert!(String::from_utf8_lossy(&o2.replay).contains("MARK_BEFORE_CRASH"), "ring replay shows pre-crash output");
    let mut b2 = o2.backend;
    let rx2 = reader_of(&mut b2);
    let mut w2 = b2.take_writer().unwrap();
    w2.write_all(b"echo STILL_HERE_$((40+2))\n").unwrap();
    let mut seen2 = String::new();
    read_until(&rx2, &mut seen2, "STILL_HERE_42");
    assert!(alive(&pid), "agent still running after reattach");

    // Normal quit: every job of this app is killed and removed.
    jobs::on_quit(&jobs2);
    let deadline = Instant::now() + T;
    loop {
        let left: Vec<_> = jobs2.client().unwrap().list_jobs().unwrap().into_iter()
            .filter(|j| !matches!(j.status, zenterm_core::JobStatus::Exited { .. })).collect();
        if left.is_empty() { break; }
        assert!(Instant::now() < deadline, "jobs left after quit: {left:?}");
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = Command::new("kill").arg(&pid).status();
}

#[test]
fn reaper_kills_jobs_of_closed_panes_only() {
    let jobs = fresh_jobs("reap");
    assert!(jobs::ensure_holder(&jobs));
    let store = Arc::new(zenterm_store::Store::open_in_memory().unwrap());
    // One pane whose block exists in the store, one whose block is gone (pane closed).
    use zenterm_core::{AccentToken, Block, Tab, TabKind, Workspace};
    let ws = Workspace::new("/tmp", zenterm_view_api::ConnectionRef::Local, AccentToken::Sage);
    store.put_workspace(&ws).unwrap();
    let tab = Tab::new(ws.id.clone(), TabKind::Main, "main", "/tmp");
    store.put_tab(&tab).unwrap();
    let kept = Block::new(tab.id.clone(), "term");
    store.put_block(&kept).unwrap();
    let cfg = sh_cfg(&jobs);
    let open = |id: &str| {
        let s = BlockSpec::new(BlockId::new(id), "term").with_cwd("/tmp");
        restore::open(&cfg, &s, SIZE, None).unwrap()
    };
    let keep = open(kept.id.as_str());
    let gone = open("blk-closed-pane");
    let (keep_job, gone_job) = (keep.job.clone().unwrap(), gone.job.clone().unwrap());
    drop(keep);
    drop(gone);
    jobs::start_reaper(jobs.clone(), store);
    let deadline = Instant::now() + T;
    loop {
        let ids: Vec<String> = jobs.client().unwrap().list_jobs().unwrap().into_iter()
            .filter(|j| !matches!(j.status, zenterm_core::JobStatus::Exited { .. })).map(|j| j.id.clone()).collect();
        if !ids.contains(&gone_job) {
            assert!(ids.contains(&keep_job), "the open pane's job must survive the reaper");
            break;
        }
        assert!(Instant::now() < deadline, "closed pane's job was not reaped");
        std::thread::sleep(Duration::from_millis(200));
    }
    jobs::on_quit(&jobs);
}
EOF
export ZT_V12_TMP="$T" PATH="$TD/debug:$PATH"
zt_blackbox mst_v12 "$T/deps.toml" "$T/t.rs"
# non-regression: the v1.1 and v1.2 item oracles on the assembled tree
for g in gate_plt_env gate_trm_env gate_chr_settings gate_trm_keys gate_trm_durable gate_chr_keys gate_chr_settings_env; do
  zt_step "non-regression $g" bash verify/gates/$g.sh
done
zt_step "cargo-deny" cargo deny --log-level error check
zt_step "cargo-audit" cargo audit -q
zt_step "release build" packaging/build_release.sh
[ -f target/release-bundle/Zenterm-1.2.0-arm64.dmg ] || zt_fail "missing Zenterm-1.2.0-arm64.dmg"
[ -x target/release-bundle/Zenterm.app/Contents/MacOS/zenterm-jobd ] || zt_fail ".app lacks zenterm-jobd"
zt_step "codesign verify .app" codesign --verify --deep --strict target/release-bundle/Zenterm.app
zt_step "Linux desktop + holder compile check (zig cc)" env CARGO_TARGET_DIR="$ZT_ROOT/target/linux-check" \
  cargo-zigbuild check -q -p zenterm-desktop -p zenterm-durable-job --target x86_64-unknown-linux-gnu
zt_validate_stack
echo "PASS gate_mst_v12_assembly"
