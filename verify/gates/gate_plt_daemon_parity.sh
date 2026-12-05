#!/usr/bin/env bash
# PLT-007 oracle: zenterm-srv headless daemon + platform parity & adversarial security gate.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
[ -f platform/crates/zenterm-srv/Cargo.toml ] || zt_fail "missing crate zenterm-srv"
zt_crate_checks zenterm-srv
zt_step "unsafe audit (workspace)" python3 verify/lib/unsafe_audit.py
zt_step "build zenterm-srv" cargo build -p zenterm-srv --bin zenterm-srv
BIN="$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys;print(json.load(sys.stdin)["target_directory"])')/debug/zenterm-srv"
[ -x "$BIN" ] || zt_fail "binary not found"
T="$(mktemp -d /tmp/ztsrv.XXXX)"; P1=""; P2=""
cleanup() { [ -n "$P1" ] && kill "$P1" 2>/dev/null; [ -n "$P2" ] && kill "$P2" 2>/dev/null; rm -rf "$T"; }
trap cleanup EXIT
mkdir -p "$T/home"
ZENTERM_HOME="$T/z" HOME="$T/home" ZENTERM_SOCK="$T/z/run/srv.sock" "$BIN" >"$T/stdout.log" 2>&1 & P1=$!
for i in $(seq 1 100); do [ -S "$T/z/run/srv.sock" ] && break; sleep 0.05; done
[ -S "$T/z/run/srv.sock" ] || { cat "$T/stdout.log"; zt_fail "daemon socket never appeared"; }
[ "$(stat -f %Lp "$T/z/run/srv.sock")" = "600" ] || zt_fail "socket not 0600"
[ "$(stat -f %Lp "$T/z/run")" = "700" ] || zt_fail "runtime dir not 0700"
DB="$(find "$T/z" -name 'zenterm.db' | head -1)"; [ -n "$DB" ] && [ "$(stat -f %Lp "$DB")" = "600" ] || zt_fail "db missing or not 0600"
NET="$(lsof -nP -a -p "$P1" -iTCP -iUDP 2>/dev/null | tail -n +2 || true)"
[ -z "$NET" ] || { echo "$NET"; zt_fail "daemon holds TCP/UDP sockets (zero-TCP violated)"; }
zt_ok "socket 0600, dir 0700, db 0600, zero TCP/UDP sockets (lsof)"
# second daemon expecting a foreign uid must reject us
ZENTERM_HOME="$T/z2" HOME="$T/home" ZENTERM_SOCK="$T/z2/srv.sock" ZENTERM_TEST_EXPECT_UID=4242424 "$BIN" >"$T/stdout2.log" 2>&1 & P2=$!
for i in $(seq 1 100); do [ -S "$T/z2/srv.sock" ] && break; sleep 0.05; done
cat > "$T/deps.toml" <<'EOF'
zenterm-rpc = { path = "@ROOT@/platform/crates/zenterm-rpc" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
serde_json = "1"
EOF
cat > "$T/t.rs" <<'EOF'
use serde_json::json;
use std::time::Duration;
use zenterm_rpc::RpcClient;
fn sock(v: &str) -> std::path::PathBuf { std::env::var(v).unwrap().into() }
#[test]
fn live_daemon_rpc() {
    let mut c = RpcClient::connect(&sock("ZT_SOCK1")).unwrap();
    assert_eq!(c.call("srv.ping", json!({})).unwrap()["pong"], true);
    assert!(c.call("srv.version", json!({})).unwrap().to_string().len() > 2);
    assert_eq!(c.call("workspace.list", json!({})).unwrap(), json!([]));
    let hot: zenterm_view_api::HotCwdSnapshot = serde_json::from_value(c.call("cwd.hot", json!({})).unwrap()).unwrap();
    assert_eq!(hot.level, zenterm_view_api::ResolutionLevel::Home);
    assert_eq!(hot.cwd, std::env::var("ZT_HOME").unwrap(), "level-5 home only when nothing else exists");
    let mut sub = RpcClient::connect(&sock("ZT_SOCK1")).unwrap();
    sub.call("rpc.subscribe", json!({"pattern": "cwd:*"})).unwrap();
    let upd = zenterm_view_api::TermStateUpdate { block_id: "blk-t1".into(), connection: zenterm_view_api::ConnectionRef::Local, cwd: Some("/tmp/zt-proj".into()), source: zenterm_view_api::CwdSource::Osc7, shell_state: Some(zenterm_view_api::ShellState::Ready), has_cur_cwd: true, agent_badge: None };
    c.call("cwd.publish", serde_json::to_value(&upd).unwrap()).unwrap();
    c.call("cwd.focus", json!({"block": "blk-t1"})).unwrap();
    let hot: zenterm_view_api::HotCwdSnapshot = serde_json::from_value(c.call("cwd.hot", json!({})).unwrap()).unwrap();
    assert_eq!((hot.level, hot.cwd.as_str()), (zenterm_view_api::ResolutionLevel::FocusedTerm, "/tmp/zt-proj"));
    let ev = sub.next_event(Duration::from_secs(2)).unwrap().expect("cwd:hot event");
    assert_eq!(ev.0, "cwd:hot");
    assert!(c.call("no.such.method", json!({})).is_err());
}
#[test]
fn foreign_uid_daemon_rejects() {
    let r = RpcClient::connect(&sock("ZT_SOCK2")).map_err(|e| e.to_string()).and_then(|mut c| c.call_timeout("srv.ping", json!({}), Duration::from_secs(2)).map_err(|e| e.to_string()));
    assert!(r.is_err(), "daemon expecting another uid must not serve us");
}
EOF
export ZT_SOCK1="$T/z/run/srv.sock" ZT_SOCK2="$T/z2/srv.sock" ZT_HOME="$T/home"
zt_blackbox plt_daemon "$T/deps.toml" "$T/t.rs"
# graceful shutdown
kill -TERM "$P1"; for i in $(seq 1 40); do kill -0 "$P1" 2>/dev/null || break; sleep 0.05; done
kill -0 "$P1" 2>/dev/null && zt_fail "daemon ignored SIGTERM"
wait "$P1" && RC=0 || RC=$?; P1=""
[ "$RC" = "0" ] || zt_fail "daemon exit code $RC on SIGTERM"
[ -e "$T/z/run/srv.sock" ] && zt_fail "socket not removed on shutdown"
zt_ok "graceful SIGTERM shutdown, socket removed"
LOG="$(find "$T/z" -name 'srv.log' | head -1)"; [ -n "$LOG" ] || zt_fail "srv.log missing"
[ "$(stat -f %Lp "$LOG")" = "600" ] || zt_fail "srv.log not 0600"
zt_step "secret scan srv.log" python3 verify/lib/secret_scan.py "$LOG" "$T/stdout.log"
# platform security re-runs
zt_step "SSH MITM + TOFU loopback re-run" cargo test -p zenterm-conn -- mitm tofu
zt_step "VFS escape re-run" cargo test -p zenterm-fs
# learn#LRN-006 fixture parity (layout replay + hot-cwd vectors) — required once the frozen corpus exists
if [ -f platform/learn_fixtures/MANIFEST.sha256 ]; then
  zt_step "fixture parity: zenterm-layout" cargo test -p zenterm-layout --test fixtures
  zt_step "fixture parity: zenterm-cwd" cargo test -p zenterm-cwd --test fixtures
  zt_step "fixture parity: zenterm-fs security corpus" cargo test -p zenterm-fs --test fixtures
else
  zt_fail "platform/learn_fixtures (LRN-006) missing: parity cannot be proven"
fi
zt_step "cargo deny check" cargo deny --log-level error check
zt_step "cargo audit" cargo audit -q
zt_validate_stack
echo "PASS gate_plt_daemon_parity"
