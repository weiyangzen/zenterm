#!/usr/bin/env bash
# TRM-006 oracle (headless): layered env at spawn + read-only `zt env`
# (blueprints/ENV_SETTINGS_SPEC.md §3, §4, §6 "Spawn contract"). Runs only /usr/bin/env and the
# zt binary on PTYs/pipes; opens no windows; secrets use an injected MemoryStore.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
CR="zenterm-pty zenterm-term-view zenterm-sh"
zt_crate_checks $CR
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py $CR
zt_step "build zt (debug)" cargo build -q -p zenterm-sh
ZT_BIN="$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys;print(json.load(sys.stdin)["target_directory"])')/debug/zenterm-sh"
[ -x "$ZT_BIN" ] || zt_fail "zenterm-sh binary not found"
export ZT_BIN
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-pty = { path = "@ROOT@/targets/term/crates/zenterm-pty" }
zenterm-term-view = { path = "@ROOT@/targets/term/crates/zenterm-term-view" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
zenterm-srv = { path = "@ROOT@/platform/crates/zenterm-srv" }
zenterm-rpc = { path = "@ROOT@/platform/crates/zenterm-rpc" }
zenterm-secrets = { path = "@ROOT@/platform/crates/zenterm-secrets" }
zenterm-core = { path = "@ROOT@/platform/crates/zenterm-core" }
serde_json = "1"
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use serde_json::json;
use std::collections::HashMap;
use std::io::Read;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};
use zenterm_term_view::backend::GridSize;
use zenterm_term_view::local::{layered_env, spawn_spec};
use zenterm_view_api::{BlockId, BlockSpec, ConnectionRef, EnvOverride};

const SIZE: GridSize = GridSize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 };

fn env_of(spawn: &zenterm_pty::SpawnSpec) -> HashMap<String, String> {
    let mut s = spawn.clone();
    s.program = "/usr/bin/env".into();
    s.args = vec![];
    let mut pty = zenterm_pty::Pty::spawn(&s).expect("spawn env");
    let mut r = pty.take_reader().unwrap();
    let mut out = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut buf = [0u8; 8192];
    while Instant::now() < deadline {
        match r.read(&mut buf) { Ok(0) | Err(_) => break, Ok(n) => out.extend_from_slice(&buf[..n]) }
    }
    let _ = pty.wait();
    String::from_utf8_lossy(&out).lines()
        .filter_map(|l| l.trim_end_matches('\r').split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn spec_with(env: Vec<EnvOverride>) -> BlockSpec {
    let d = std::env::temp_dir();
    BlockSpec::new(BlockId::new("blk-envtest"), "term").with_cwd(d.to_string_lossy()).with_env(env)
}

#[test]
fn layered_env_filters_protected_and_remote() {
    let env = vec![
        EnvOverride::Set("API_KEY".into(), "k1".into()),
        EnvOverride::Set("TERM".into(), "dumb".into()),
        EnvOverride::Set("ZENTERM_BLOCK".into(), "evil".into()),
        EnvOverride::Unset("HOME".into()),
    ];
    let local = layered_env(&spec_with(env.clone()));
    assert!(local.contains(&EnvOverride::Set("API_KEY".into(), "k1".into())));
    assert!(local.contains(&EnvOverride::Unset("HOME".into())));
    assert!(local.iter().all(|o| !matches!(o, EnvOverride::Set(k, _) | EnvOverride::Unset(k) if k == "TERM" || k.starts_with("ZENTERM_"))));
    let mut remote = spec_with(env);
    remote.connection = ConnectionRef::Ssh { host: "example.invalid".into(), user: None, port: None };
    assert!(layered_env(&remote).is_empty(), "layered env never reaches remote connections");
}

#[test]
fn spawned_process_sees_layers_in_order() {
    let run = tempfile::tempdir().unwrap();
    let spec = spec_with(vec![
        EnvOverride::Set("ZT_LAYER_A".into(), "alpha".into()),
        EnvOverride::Set("PATH".into(), "/zt/bin:/usr/bin:/bin".into()),
        EnvOverride::Set("TERM".into(), "dumb".into()),
        EnvOverride::Set("ZENTERM_BLOCK".into(), "evil".into()),
        EnvOverride::Unset("HOME".into()),
    ]);
    let (spawn, _) = spawn_spec(&spec, SIZE, "/bin/sh", run.path()).unwrap();
    assert_eq!(spawn.env_remove, vec!["HOME".to_string()]);
    let pos = |k: &str| spawn.env.iter().rposition(|(n, _)| n == k);
    assert!(pos("ZT_LAYER_A").unwrap() < pos("ZENTERM_BLOCK").unwrap(), "layers before ZENTERM_*");
    let e = env_of(&spawn);
    assert_eq!(e.get("ZT_LAYER_A").map(String::as_str), Some("alpha"));
    assert_eq!(e.get("PATH").map(String::as_str), Some("/zt/bin:/usr/bin:/bin"));
    assert_eq!(e.get("TERM").map(String::as_str), Some("xterm-256color"), "TERM is protected");
    assert_eq!(e.get("ZENTERM_BLOCK").map(String::as_str), Some("blk-envtest"), "ZENTERM_BLOCK is protected");
    assert!(!e.contains_key("HOME"), "unset removes an inherited variable");
}

#[test]
fn shell_integration_wins_over_layers() {
    let run = tempfile::tempdir().unwrap();
    let spec = spec_with(vec![EnvOverride::Set("ZDOTDIR".into(), "/mine".into()), EnvOverride::Set("KEEP".into(), "1".into())]);
    let (spawn, _) = spawn_spec(&spec, SIZE, "/bin/zsh", run.path()).unwrap();
    let last = spawn.env.iter().rev().find(|(k, _)| k == "ZDOTDIR").map(|(_, v)| v.clone());
    assert!(last.is_some() && last.as_deref() != Some("/mine"), "integration ZDOTDIR applied last: {last:?}");
    assert!(spawn.env.iter().any(|(k, v)| k == "KEEP" && v == "1"));
}

#[test]
fn no_layers_means_no_change() {
    let run = tempfile::tempdir().unwrap();
    let (spawn, _) = spawn_spec(&spec_with(vec![]), SIZE, "/bin/sh", run.path()).unwrap();
    assert!(spawn.env_remove.is_empty());
    let e = env_of(&spawn);
    assert!(e.contains_key("HOME") && e.contains_key("PATH"));
}

// ---------- zt env against an in-process daemon ----------
fn daemon() -> (tempfile::TempDir, zenterm_srv::Server, String) {
    use zenterm_core::{AccentToken, Block, Tab, TabKind, Workspace};
    let d = tempfile::tempdir().unwrap();
    let cfg = zenterm_srv::ServerConfig { socket_path: d.path().join("run/srv.sock"), db_path: d.path().join("data/zenterm.db"), config_dir: d.path().join("config"), home: "/home/u".into() };
    std::fs::create_dir_all(&cfg.config_dir).unwrap();
    let mem: Arc<dyn zenterm_secrets::SecretStore> = Arc::new(zenterm_secrets::MemoryStore::default());
    let server = zenterm_srv::Server::start_with(cfg, zenterm_srv::StartOptions { env_secrets: Some(mem), ..Default::default() }).unwrap();
    let store = server.store();
    let w = Workspace::new("/proj", ConnectionRef::Local, AccentToken::Sage); store.put_workspace(&w).unwrap();
    let t = Tab::new(w.id.clone(), TabKind::Main, "main", "/proj"); store.put_tab(&t).unwrap();
    let b = Block::new(t.id.clone(), "term"); store.put_block(&b).unwrap();
    let mut c = zenterm_rpc::RpcClient::connect(server.socket_path()).unwrap();
    c.call("env.set", json!({"scope": "global", "entries": {"G_ONLY": "g", "SHARED": "g", "API_KEY": {"secret": true, "value": "sk-zt-cli-999"}}})).unwrap();
    c.call("env.set", json!({"scope": format!("ws:{}", w.id), "entries": {"SHARED": "t"}})).unwrap();
    c.call("env.set", json!({"scope": format!("tab:{}", t.id), "entries": {"P_ONLY": "p", "GONE": {"unset": true}}})).unwrap();
    (d, server, b.id.to_string())
}
fn zt(server: &zenterm_srv::Server, block: &str, args: &[&str]) -> (i32, String, String) {
    let o = Command::new(std::env::var("ZT_BIN").unwrap()).args(args)
        .env("ZENTERM_SOCK", server.socket_path()).env("ZENTERM_BLOCK", block).output().unwrap();
    (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

#[test]
fn zt_env_text_json_and_name() {
    let (_d, server, blk) = daemon();
    let (code, out, err) = zt(&server, &blk, &["env"]);
    assert_eq!(code, 0, "{err}");
    let gi = out.find("GLOBAL").expect("GLOBAL section"); let ti = out.find("TAB").expect("TAB section"); let pi = out.find("PAGE").expect("PAGE section");
    assert!(gi < ti && ti < pi, "sections in order:\n{out}");
    let section = |a: usize, b: usize| out[a..b].to_string();
    assert!(section(gi, ti).contains("G_ONLY=g") && section(gi, ti).contains("API_KEY=••••"));
    assert!(section(ti, pi).contains("SHARED=t") && !section(gi, ti).contains("SHARED"));
    assert!(out[pi..].contains("P_ONLY=p") && out[pi..].contains("GONE (unset)"));
    assert!(!out.contains("sk-zt-cli-999") && !err.contains("sk-zt-cli-999"), "secret value never printed");

    let (code, out, _) = zt(&server, &blk, &["env", "--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).expect("json output");
    assert!(v["vars"].as_array().unwrap().iter().any(|x| x["name"] == "SHARED" && x["layer"] == "tab"));
    assert!(!out.contains("sk-zt-cli-999"));

    let (code, out, _) = zt(&server, &blk, &["env", "SHARED"]);
    assert_eq!((code, out.trim()), (0, "SHARED=t (tab)"));
    let (code, out, _) = zt(&server, &blk, &["env", "NOT_THERE"]);
    assert_eq!(code, 1); assert!(out.contains("not set by zenterm"));
}

#[test]
fn zt_env_without_daemon_fails_cleanly() {
    let o = Command::new(std::env::var("ZT_BIN").unwrap()).arg("env")
        .env("ZENTERM_SOCK", "/nonexistent/zt.sock").env("ZENTERM_BLOCK", "blk-x").output().unwrap();
    assert_eq!(o.status.code(), Some(2), "stderr: {}", String::from_utf8_lossy(&o.stderr));
    assert!(!String::from_utf8_lossy(&o.stderr).is_empty());
}
EOF
zt_blackbox trm_env "$T/deps.toml" "$T/t.rs"
# running shells are never touched: no code path may inject exports into a live PTY
if grep -rnE 'export [A-Z_]+=|write_all\(.*export' targets/term/crates/zenterm-term-view/src targets/term/crates/zenterm-sh/src 2>/dev/null | grep -v '^.*//' ; then zt_fail "live-shell env injection found"; fi
zt_ok "no live-shell env injection"
zt_validate_stack
echo "PASS gate_trm_env"
