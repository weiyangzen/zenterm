#!/usr/bin/env bash
# FIL-001 oracle: zenterm-files-model hot-window-linked explorer state machine (DEC-05).
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
[ -f targets/files/crates/zenterm-files-model/Cargo.toml ] || zt_fail "missing crate"
zt_crate_checks zenterm-files-model
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py zenterm-files-model
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-files-model = { path = "@ROOT@/targets/files/crates/zenterm-files-model" }
zenterm-cwd = { path = "@ROOT@/platform/crates/zenterm-cwd" }
zenterm-fs = { path = "@ROOT@/platform/crates/zenterm-fs" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use std::sync::Arc;
use std::time::{Duration, Instant};
use zenterm_cwd::*;
use zenterm_files_model::*;
use zenterm_fs::*;
use zenterm_view_api::*;

struct Local;
impl VfsFactory for Local { fn vfs_for(&self, c: &ConnectionRef) -> Result<Arc<dyn Vfs>, FsError> { if c.is_local() { Ok(Arc::new(LocalVfs::new())) } else { Err(FsError::Unsupported) } } }
fn upd(b: &str, cwd: &str, st: ShellState) -> TermStateUpdate { TermStateUpdate { block_id: b.into(), connection: ConnectionRef::Local, cwd: Some(cwd.into()), source: CwdSource::Osc7, shell_state: Some(st), has_cur_cwd: true, agent_badge: None } }
fn dirs() -> (tempfile::TempDir, String, String, String) {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().canonicalize().unwrap();
    for x in ["ws", "ws/a", "ws/b"] { std::fs::create_dir_all(r.join(x)).unwrap(); }
    std::fs::write(r.join("ws/a/readme.md"), "# hi").unwrap();
    std::fs::write(r.join("ws/a/.hidden"), "").unwrap();
    std::fs::create_dir(r.join("ws/a/zdir")).unwrap();
    let s = |p: &str| r.join(p).to_string_lossy().into_owned();
    (d, s("ws"), s("ws/a"), s("ws/b"))
}

#[test]
fn never_starts_at_home_when_context_exists() {
    let (_d, ws, a, _b) = dirs();
    let bus = HotCwdBus::new("/Users/nobody");
    bus.set_context(ActiveContext { workspace: Some(RootRef { id: "w".into(), connection: ConnectionRef::Local, root: ws.clone(), git_branch: None }), tab: None, tab_term_blocks: vec!["t1".into()] });
    let m = FilesModel::new(bus.clone(), Arc::new(Local));
    assert_eq!(m.location().1, ws, "workspace root, not ~");
    bus.publish(upd("t1", &a, ShellState::Ready)); bus.set_focus(Some("t1".into()));
    let m = FilesModel::new(bus.clone(), Arc::new(Local));
    assert_eq!(m.location().1, a, "opens at hot terminal cwd");
    assert!(matches!(m.state(), FollowState::Following), "Following by default");
}

#[test]
fn follow_autopin_manualpin_resync() {
    let (_d, ws, a, b) = dirs();
    let bus = HotCwdBus::with_debounce("/Users/nobody", Duration::from_millis(10));
    bus.set_context(ActiveContext { workspace: Some(RootRef { id: "w".into(), connection: ConnectionRef::Local, root: ws, git_branch: None }), tab: None, tab_term_blocks: vec!["t1".into(), "t2".into()] });
    bus.publish(upd("t1", &a, ShellState::Ready)); bus.set_focus(Some("t1".into()));
    let mut m = FilesModel::new(bus.clone(), Arc::new(Local));
    m.refresh().unwrap();
    let names: Vec<String> = m.entries().iter().map(|e| e.name.clone()).collect();
    assert_eq!(names.first().map(|s| s.as_str()), Some("zdir"), "dirs first: {names:?}");
    assert!(!names.contains(&".hidden".to_string()), "hidden off by default");
    m.toggle_hidden(); assert!(m.entries().iter().any(|e| e.name == ".hidden"));
    m.set_filter("read"); assert_eq!(m.entries().len(), 1); m.set_filter("");
    // hot term cd → follows within <= 100 ms (local)
    let rx = bus.subscribe(); let _ = rx.recv_timeout(Duration::from_millis(200));
    let t0 = Instant::now();
    bus.publish(upd("t1", &b, ShellState::Ready));
    let snap = rx.recv_timeout(Duration::from_millis(500)).unwrap();
    assert!(m.on_hot_cwd(snap));
    assert!(t0.elapsed() <= Duration::from_millis(100), "local sync took {:?}", t0.elapsed());
    assert_eq!(m.location().1, b);
    // open a file → AutoPinnedFile; background cd does not move us
    m.open_file(&format!("{a}/readme.md"));
    assert!(matches!(m.state(), FollowState::AutoPinnedFile { .. }));
    bus.publish(upd("t1", &a, ShellState::Ready));
    let snap = rx.recv_timeout(Duration::from_millis(500)).unwrap();
    assert!(!m.on_hot_cwd(snap), "auto-pinned survives background cd");
    assert_eq!(m.location().1, b);
    m.follow(); assert!(matches!(m.state(), FollowState::Following)); assert_eq!(m.location().1, a, "1-click re-sync");
    m.navigate(&b).unwrap(); assert!(matches!(m.state(), FollowState::ManualPinned));
    assert!(m.back()); assert_eq!(m.location().1, a);
    m.pin(); assert!(matches!(m.state(), FollowState::ManualPinned));
    m.follow(); assert!(matches!(m.state(), FollowState::Following));
}

#[test]
fn focus_hop_and_zero_focus_steal() {
    let (_d, _ws, a, b) = dirs();
    let bus = HotCwdBus::with_debounce("/Users/nobody", Duration::from_millis(5));
    bus.set_context(ActiveContext { workspace: None, tab: None, tab_term_blocks: vec!["t1".into(), "t2".into()] });
    bus.publish(upd("t1", &a, ShellState::Ready)); bus.publish(upd("t2", &b, ShellState::Ready));
    bus.set_focus(Some("t1".into()));
    let mut m = FilesModel::new(bus.clone(), Arc::new(Local));
    bus.set_focus(Some("t2".into()));
    assert!(m.on_hot_cwd(bus.resolve())); assert_eq!(m.location().1, b, "split focus hop switches dir");
    bus.set_focus(Some("files-1".into()));
    m.on_hot_cwd(bus.resolve()); assert_eq!(m.location().1, b, "focusing files itself does not steal");
}

#[test]
fn cd_hot_term_gated_on_ready() {
    let (_d, _ws, a, b) = dirs();
    let bus = HotCwdBus::new("/Users/nobody");
    bus.set_context(ActiveContext { workspace: None, tab: None, tab_term_blocks: vec!["t1".into()] });
    bus.publish(upd("t1", &a, ShellState::Ready)); bus.set_focus(Some("t1".into()));
    let mut m = FilesModel::new(bus.clone(), Arc::new(Local));
    m.navigate(&b).unwrap();
    let (blk, cmd) = m.cd_hot_term_here().unwrap();
    assert_eq!(blk, BlockId::from("t1"));
    assert_eq!(cmd, BlockCommand::CdTo { path: b.clone() });
    bus.publish(upd("t1", &a, ShellState::Running { command: Some("vim".into()) }));
    m.on_hot_cwd(bus.resolve());
    assert!(matches!(m.cd_hot_term_here(), Err(HostError::TerminalBusy)), "busy PTY refuses cd injection");
}

#[test]
fn traversal_rejected() {
    let (_d, _ws, a, _b) = dirs();
    let bus = HotCwdBus::new("/Users/nobody");
    let mut m = FilesModel::new(bus, Arc::new(Local));
    assert!(m.navigate(&format!("{a}/\0bad")).is_err());
    assert!(m.navigate("relative/path").is_err(), "relative paths rejected");
}
EOF
zt_blackbox fil_hot_cwd_model "$T/deps.toml" "$T/t.rs"
zt_validate_stack
echo "PASS gate_fil_hot_cwd_model"
