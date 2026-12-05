#!/usr/bin/env bash
# PLT-003 oracle: zenterm-wps, zenterm-rpc (0600 UDS + PEERCRED, zero TCP), zenterm-secrets, zenterm-config.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
CR="zenterm-wps zenterm-rpc zenterm-secrets zenterm-config"
for c in $CR; do [ -f "platform/crates/$c/Cargo.toml" ] || zt_fail "missing crate $c"; done
zt_crate_checks $CR
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py $CR
if grep -rnE 'TcpListener|TcpStream|UdpSocket|hyper::|axum|warp::|actix|tiny_http' platform/crates/*/src; then zt_fail "network listener/client API in platform (zero TCP)"; fi
zt_ok "zero TCP APIs in platform sources"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-wps = { path = "@ROOT@/platform/crates/zenterm-wps" }
zenterm-rpc = { path = "@ROOT@/platform/crates/zenterm-rpc" }
zenterm-secrets = { path = "@ROOT@/platform/crates/zenterm-secrets" }
zenterm-config = { path = "@ROOT@/platform/crates/zenterm-config" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
serde_json = "1"
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use serde_json::json;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

// ---------- wps ----------
#[test]
fn wildcard_topics() {
    use zenterm_wps::topic_matches as m;
    assert!(m("block:*:cwd", "block:blk-1:cwd"));
    assert!(!m("block:*:cwd", "block:a:b:cwd"));
    assert!(m("block:**", "block:a:b:cwd"));
    assert!(m("**", "anything:at:all"));
    assert!(m("block:**:cwd", "block:cwd"));
    assert!(!m("block:*", "tab:x"));
    assert!(m("cwd:hot", "cwd:hot"));
}
#[test]
fn broker_bounded() {
    let b = zenterm_wps::Broker::new(4);
    let sub = b.subscribe("block:*:cwd", 2);
    let s1 = b.publish("block:a:cwd", json!(1));
    b.publish("tab:a", json!(0));
    let s2 = b.publish("block:b:cwd", json!(2));
    assert!(s2 > s1);
    let e = sub.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(e.topic, "block:a:cwd");
    for i in 0..10 { b.publish("block:x:cwd", json!(i)); }
    assert!(sub.dropped() > 0, "slow subscriber drops oldest and counts");
    assert!(b.history("**").len() <= 4, "history ring bounded");
}

// ---------- rpc ----------
use zenterm_rpc::*;
fn router() -> Router {
    let r = Router::new();
    r.register("srv.ping", |_m: &str, _p: serde_json::Value, _c: &CallCtx| Ok(json!({"pong": true})));
    r.register("term.", |m: &str, p: serde_json::Value, c: &CallCtx| Ok(json!({"m": m, "p": p, "uid": c.peer_uid})));
    r
}
fn sock(d: &tempfile::TempDir) -> std::path::PathBuf { d.path().join("run/srv.sock") }
fn uid() -> u32 { let o = std::process::Command::new("id").arg("-u").output().unwrap(); String::from_utf8(o.stdout).unwrap().trim().parse().unwrap() }

#[test]
fn uds_0600_and_dispatch() {
    let d = tempfile::tempdir().unwrap();
    let srv = RpcServer::bind(&sock(&d), router()).unwrap();
    let m = std::fs::metadata(srv.path()).unwrap().permissions().mode() & 0o777;
    assert_eq!(m, 0o600, "socket must be 0600");
    let dm = std::fs::metadata(srv.path().parent().unwrap()).unwrap().permissions().mode() & 0o777;
    assert_eq!(dm, 0o700, "socket dir must be 0700");
    let mut c = RpcClient::connect(srv.path()).unwrap();
    assert_eq!(c.call("srv.ping", json!({})).unwrap(), json!({"pong": true}));
    let v = c.call("term.run", json!({"x": 1})).unwrap();
    assert_eq!(v["m"], "term.run");
    assert_eq!(v["uid"], json!(uid()));
    let e = c.call("nope.nothing", json!({}));
    assert!(e.is_err());
    srv.shutdown();
    assert!(!sock(&d).exists(), "shutdown removes socket");
}

#[test]
fn uid_mismatch_is_rejected() {
    let d = tempfile::tempdir().unwrap();
    let srv = RpcServer::bind_with_expected_uid(&sock(&d), router(), uid().wrapping_add(4242)).unwrap();
    let r = RpcClient::connect(srv.path()).and_then(|mut c| c.call_timeout("srv.ping", json!({}), Duration::from_secs(2)).map_err(|e| std::io::Error::other(e.to_string())));
    assert!(r.is_err(), "foreign uid must not be served");
    let t0 = Instant::now();
    while srv.rejected_connections() == 0 && t0.elapsed() < Duration::from_secs(2) { std::thread::sleep(Duration::from_millis(10)); }
    assert!(srv.rejected_connections() >= 1);
}

#[test]
fn oversize_and_garbage_frames_close_connection_server_survives() {
    let d = tempfile::tempdir().unwrap();
    let srv = RpcServer::bind(&sock(&d), router()).unwrap();
    let mut raw = std::os::unix::net::UnixStream::connect(srv.path()).unwrap();
    raw.write_all(&((MAX_FRAME_BYTES as u32) + 1).to_be_bytes()).unwrap();
    raw.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut buf = [0u8; 16];
    let n = std::io::Read::read(&mut raw, &mut buf).unwrap_or(0);
    assert_eq!(n, 0, "oversize frame closes the connection");
    let mut raw2 = std::os::unix::net::UnixStream::connect(srv.path()).unwrap();
    raw2.write_all(&5u32.to_be_bytes()).unwrap(); raw2.write_all(b"{{{{{").unwrap();
    raw2.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let _ = std::io::Read::read(&mut raw2, &mut buf);
    let mut c = RpcClient::connect(srv.path()).unwrap();
    assert_eq!(c.call("srv.ping", json!({})).unwrap()["pong"], true, "server survives hostile peers");
    // framing helpers reject oversize declared lengths
    let mut cur = std::io::Cursor::new(((MAX_FRAME_BYTES as u32) + 10).to_be_bytes().to_vec());
    assert!(read_frame(&mut cur).is_err());
}

#[test]
fn refuses_to_clobber_non_socket() {
    let d = tempfile::tempdir().unwrap();
    let p = sock(&d);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, b"important").unwrap();
    assert!(RpcServer::bind(&p, router()).is_err());
    assert_eq!(std::fs::read(&p).unwrap(), b"important");
}

#[test]
fn events_reach_subscribers() {
    let d = tempfile::tempdir().unwrap();
    let srv = RpcServer::bind(&sock(&d), router()).unwrap();
    let mut c = RpcClient::connect(srv.path()).unwrap();
    c.call("rpc.subscribe", json!({"pattern": "cwd:*"})).unwrap();
    let sink = srv.events();
    std::thread::sleep(Duration::from_millis(50));
    sink.publish("tab:x", json!(0));
    sink.publish("cwd:hot", json!({"cwd": "/tmp"}));
    let (t, v) = c.next_event(Duration::from_secs(2)).unwrap().expect("event");
    assert_eq!(t, "cwd:hot"); assert_eq!(v["cwd"], "/tmp");
}

// ---------- secrets ----------
#[test]
fn secrets_redaction() {
    use zenterm_secrets::*;
    let s = MemoryStore::default();
    let sec = SecretString::from("hunter2-zt-needle".to_string());
    s.set("ssh", "alice@box", &sec).unwrap();
    assert_eq!(s.get("ssh", "alice@box").unwrap().unwrap().expose_secret(), "hunter2-zt-needle");
    let red = redact("pw=hunter2-zt-needle ok", &[&sec]);
    assert!(!red.contains("hunter2") && red.contains("***"));
    assert!(!format!("{:?}", Redacted("hunter2-zt-needle")).contains("hunter2"));
    assert!(!format!("{}", Redacted("hunter2-zt-needle")).contains("hunter2"));
    s.delete("ssh", "alice@box").unwrap();
    assert!(s.get("ssh", "alice@box").unwrap().is_none());
}

// ---------- config ----------
#[test]
fn defaults_never_home_tilde() {
    use zenterm_config::*;
    let c = Config::default();
    let f = c.widgets.iter().find(|w| w.view == "files").expect("files widget");
    assert_eq!(f.file.as_deref(), Some(HOT_CWD));
    assert!(c.widgets.iter().all(|w| w.file.as_deref() != Some("~")));
    assert!(!c.settings.ssh_agent_forwarding);
    c.validate().unwrap();
}
#[test]
fn load_validate_and_watch() {
    use zenterm_config::*;
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("settings.toml"), "font_size = 15.0\n").unwrap();
    let c = Config::load(d.path()).unwrap();
    assert_eq!(c.settings.font_size, 15.0);
    std::fs::write(d.path().join("settings.toml"), "font_size = [[[\n").unwrap();
    assert!(Config::load(d.path()).is_err());
    std::fs::write(d.path().join("settings.toml"), "font_size = 14.0\n").unwrap();
    let (_w, rx) = ConfigWatcher::start(d.path()).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    std::fs::write(d.path().join("settings.toml"), "font_size = 18.0\n").unwrap();
    let got = rx.recv_timeout(Duration::from_secs(5)).expect("reload");
    assert_eq!(got.settings.font_size, 18.0);
    while rx.recv_timeout(Duration::from_millis(400)).is_ok() {}
    std::fs::write(d.path().join("settings.toml"), "font_size = {{{ broken\n").unwrap();
    assert!(rx.recv_timeout(Duration::from_millis(1200)).is_err(), "invalid edit keeps last good config, no emission");
}
#[test]
fn paths_honor_zenterm_home() {
    let d = tempfile::tempdir().unwrap();
    // SAFETY-free: single test touching env in this binary section
    unsafe_free_set_env(d.path());
    let s = zenterm_config::paths::socket_path();
    assert!(s.starts_with(d.path()), "{s:?}");
    assert!(s.as_os_str().len() < 100, "sun_path budget");
    assert!(zenterm_config::paths::db_path().starts_with(d.path()));
}
fn unsafe_free_set_env(p: &std::path::Path) {
    // edition 2024 marks set_var unsafe; run a child process instead to keep this test safe
    let exe = std::env::current_exe().unwrap();
    if std::env::var("ZT_CHILD").is_err() {
        let st = std::process::Command::new(exe).args(["--exact", "paths_child", "--nocapture"]).env("ZT_CHILD", "1").env("ZENTERM_HOME", p).env_remove("ZENTERM_SOCK").status().unwrap();
        assert!(st.success(), "child path test failed");
    }
}
#[test]
fn paths_child() {
    if std::env::var("ZT_CHILD").is_err() { return; }
    let home = std::path::PathBuf::from(std::env::var("ZENTERM_HOME").unwrap());
    let s = zenterm_config::paths::socket_path();
    assert!(s.starts_with(&home), "{s:?}");
    assert!(s.as_os_str().len() < 100);
    assert!(zenterm_config::paths::db_path().starts_with(&home));
    assert!(zenterm_config::paths::runtime_dir().starts_with(&home));
}
EOF
zt_blackbox plt_rpc_config "$T/deps.toml" "$T/t.rs"
zt_validate_stack
echo "PASS gate_plt_rpc_config"
