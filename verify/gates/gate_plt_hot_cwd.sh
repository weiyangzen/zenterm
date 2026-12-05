#!/usr/bin/env bash
# PLT-005 oracle: zenterm-cwd hot-window CWD bus (5-level zero-~ chain, debounce <= 50 ms, zero focus steal).
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
[ -f platform/crates/zenterm-cwd/Cargo.toml ] || zt_fail "missing crate zenterm-cwd"
zt_crate_checks zenterm-cwd
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py zenterm-cwd
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-cwd = { path = "@ROOT@/platform/crates/zenterm-cwd" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
EOF
cat > "$T/t.rs" <<'EOF'
use std::time::{Duration, Instant};
use zenterm_cwd::*;
use zenterm_view_api::*;

fn upd(b: &str, cwd: &str, conn: ConnectionRef) -> TermStateUpdate {
    TermStateUpdate { block_id: BlockId::from(b), connection: conn, cwd: Some(cwd.into()), source: CwdSource::Osc7, shell_state: Some(ShellState::Ready), has_cur_cwd: true, agent_badge: None }
}
fn root(id: &str, r: &str) -> RootRef { RootRef { id: id.into(), connection: ConnectionRef::Local, root: r.into(), git_branch: None } }

#[test]
fn five_level_chain() {
    let bus = HotCwdBus::new("/Users/me");
    let s = bus.resolve();
    assert_eq!((s.level, s.cwd.as_str()), (ResolutionLevel::Home, "/Users/me"), "level 5 only when nothing exists");
    bus.set_context(ActiveContext { workspace: Some(root("ws1", "/w")), tab: None, tab_term_blocks: vec![] });
    assert_eq!(bus.resolve().level, ResolutionLevel::WorkspaceRoot);
    assert_eq!(bus.resolve().cwd, "/w");
    bus.set_context(ActiveContext { workspace: Some(root("ws1", "/w")), tab: Some(root("tab1", "/w/.zenterm-worktrees/feat")), tab_term_blocks: vec![] });
    assert_eq!(bus.resolve().level, ResolutionLevel::TabRoot);
    assert_eq!(bus.resolve().cwd, "/w/.zenterm-worktrees/feat");
    bus.set_context(ActiveContext { workspace: Some(root("ws1", "/w")), tab: Some(root("tab1", "/w/t")), tab_term_blocks: vec![BlockId::from("t1"), BlockId::from("t2")] });
    bus.publish(upd("t1", "/w/a", ConnectionRef::Local));
    bus.publish(upd("t2", "/w/b", ConnectionRef::Local));
    bus.set_focus(Some(BlockId::from("t1")));
    bus.set_focus(Some(BlockId::from("t2")));
    let s = bus.resolve();
    assert_eq!((s.level, s.cwd.as_str()), (ResolutionLevel::FocusedTerm, "/w/b"));
    assert_eq!(s.block_id, Some(BlockId::from("t2")));
    // focusing a non-terminal block (files) never steals the hot terminal
    bus.set_focus(Some(BlockId::from("files-1")));
    let s = bus.resolve();
    assert_eq!(s.block_id, Some(BlockId::from("t2")), "zero focus steal");
    assert_eq!(s.level, ResolutionLevel::MruTerm);
    assert_eq!(s.cwd, "/w/b");
    // removing the MRU terminal falls back to the previous one, then to tab root
    bus.remove_block(&BlockId::from("t2"));
    assert_eq!(bus.resolve().cwd, "/w/a");
    bus.remove_block(&BlockId::from("t1"));
    assert_eq!(bus.resolve().level, ResolutionLevel::TabRoot);
}

#[test]
fn ssh_connection_and_shell_state_propagate() {
    let bus = HotCwdBus::new("/Users/me");
    let ssh: ConnectionRef = "ssh://alice@prod:22".parse().unwrap();
    bus.set_context(ActiveContext { workspace: None, tab: None, tab_term_blocks: vec![BlockId::from("s1"), BlockId::from("l1")] });
    bus.publish(upd("l1", "/tmp", ConnectionRef::Local));
    bus.publish(upd("s1", "/srv/app", ssh.clone()));
    bus.set_focus(Some(BlockId::from("s1")));
    let s = bus.resolve();
    assert_eq!(s.connection, ssh);
    assert_eq!(s.cwd, "/srv/app");
    bus.publish(TermStateUpdate { block_id: BlockId::from("s1"), connection: ssh.clone(), cwd: None, source: CwdSource::Osc16162, shell_state: Some(ShellState::Running { command: Some("vim".into()) }), has_cur_cwd: true, agent_badge: None });
    let s = bus.resolve();
    assert_eq!(s.cwd, "/srv/app", "cwd None keeps previous");
    assert!(!s.shell_state.accepts_injected_cd());
    bus.set_focus(Some(BlockId::from("l1")));
    assert_eq!(bus.resolve().connection, ConnectionRef::Local, "local <-> ssh focus hop");
    assert_eq!(bus.block_state(&BlockId::from("s1")).unwrap().cwd, "/srv/app");
}

#[test]
fn debounced_subscription() {
    let bus = HotCwdBus::new("/Users/me");
    bus.set_context(ActiveContext { workspace: None, tab: None, tab_term_blocks: vec![BlockId::from("t")] });
    let rx = bus.subscribe();
    let first = rx.recv_timeout(Duration::from_millis(500)).expect("initial value");
    assert_eq!(first.level, ResolutionLevel::Home);
    bus.set_focus(Some(BlockId::from("t")));
    let t0 = Instant::now();
    for i in 0..20 { bus.publish(upd("t", &format!("/d/{i}"), ConnectionRef::Local)); }
    let mut got = vec![];
    while let Ok(s) = rx.recv_timeout(Duration::from_millis(250)) { got.push((t0.elapsed(), s)); }
    assert!(!got.is_empty(), "burst produces an emission");
    assert!(got.len() <= 3, "burst coalesced, got {}", got.len());
    assert_eq!(got.last().unwrap().1.cwd, "/d/19", "last value wins");
    assert!(got[0].0 <= Duration::from_millis(100), "first emission within 100 ms (50 ms debounce), took {:?}", got[0].0);
    // no-op updates do not re-emit
    bus.publish(upd("t", "/d/19", ConnectionRef::Local));
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "unchanged resolution must not emit");
    let s = bus.resolve();
    assert!(s.seq >= first.seq);
}

#[test]
fn osc7_parsing() {
    assert_eq!(osc7::parse("file://mac.local/Users/me/My%20Proj"), Some((Some("mac.local".into()), "/Users/me/My Proj".into())));
    assert_eq!(osc7::parse("file:///tmp/x").map(|x| x.1), Some("/tmp/x".into()));
    assert_eq!(osc7::parse("file://h/%E4%BD%A0%E5%A5%BD").map(|x| x.1), Some("/你好".into()));
    assert!(osc7::parse("http://h/tmp").is_none());
    assert!(osc7::parse("file://h/tmp/%1b[2J").is_none(), "control chars rejected");
    assert!(osc7::parse("file://h/tmp/\u{7}bell").is_none());
    assert!(osc7::parse("file://hrelative").is_none());
    assert!(osc7::parse("").is_none());
}
EOF
zt_blackbox plt_hot_cwd "$T/deps.toml" "$T/t.rs"
zt_validate_stack
echo "PASS gate_plt_hot_cwd"
