#!/usr/bin/env bash
# PLT-008 oracle (headless): layered environment variables in the platform
# (blueprints/ENV_SETTINGS_SPEC.md §2-§6). Never touches the real keychain: secrets go through
# an injected zenterm_secrets::MemoryStore.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
CR="zenterm-config zenterm-view-api zenterm-srv"
zt_crate_checks $CR
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py $CR
grep -q 'toml_edit' platform/crates/zenterm-config/Cargo.toml || zt_fail "zenterm-config must use toml_edit for comment-preserving writes"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-config = { path = "@ROOT@/platform/crates/zenterm-config" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
zenterm-srv = { path = "@ROOT@/platform/crates/zenterm-srv" }
zenterm-rpc = { path = "@ROOT@/platform/crates/zenterm-rpc" }
zenterm-secrets = { path = "@ROOT@/platform/crates/zenterm-secrets" }
zenterm-core = { path = "@ROOT@/platform/crates/zenterm-core" }
zenterm-store = { path = "@ROOT@/platform/crates/zenterm-store" }
serde_json = "1"
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use zenterm_config::env::{self, EnvLayer, EnvOp, EnvWarning, LayerKind};

fn layer(v: serde_json::Value) -> EnvLayer { EnvLayer::from_json(&v).expect("valid layer") }
fn inh(map: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let m: HashMap<String, String> = map.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    move |k| m.get(k).cloned()
}
fn no_secret(_: LayerKind, _: &str) -> Option<String> { None }
fn val(r: &env::Resolution, name: &str) -> Option<Option<String>> {
    r.vars.iter().find(|v| v.name == name).map(|v| v.value.clone())
}
fn kind(r: &env::Resolution, name: &str) -> LayerKind {
    r.vars.iter().find(|v| v.name == name).expect("var present").layer.clone()
}

#[test]
fn precedence_global_tab_page() {
    let g = layer(json!({"A": "g", "B": "g", "C": "g"}));
    let t = layer(json!({"B": "t", "C": "t"}));
    let p = layer(json!({"C": "p"}));
    let r = env::resolve(&inh(&[("A", "inherited")]), &[(LayerKind::Global, &g), (LayerKind::Tab, &t), (LayerKind::Page, &p)], &no_secret, Path::new("/home/u"));
    assert_eq!(val(&r, "A"), Some(Some("g".into())));
    assert_eq!(val(&r, "B"), Some(Some("t".into())));
    assert_eq!(val(&r, "C"), Some(Some("p".into())));
    assert!(matches!(kind(&r, "A"), LayerKind::Global));
    assert!(matches!(kind(&r, "B"), LayerKind::Tab));
    assert!(matches!(kind(&r, "C"), LayerKind::Page));
    let names: Vec<_> = r.vars.iter().map(|v| v.name.clone()).collect();
    let mut sorted = names.clone(); sorted.sort();
    assert_eq!(names, sorted, "vars sorted by name");
    assert!(r.warnings.is_empty());
}

#[test]
fn expansion_sees_lower_layers_not_own_layer() {
    let g = layer(json!({"ROOT": "/proj", "X": "${HOME}/x"}));
    let t = layer(json!({"BIN": "${ROOT}/bin", "SAME": "${BIN}", "LIT": "$$HOME", "UNK": "a${NOPE}b"}));
    let r = env::resolve(&inh(&[("HOME", "/home/u")]), &[(LayerKind::Global, &g), (LayerKind::Tab, &t)], &no_secret, Path::new("/home/u"));
    assert_eq!(val(&r, "X"), Some(Some("/home/u/x".into())));
    assert_eq!(val(&r, "BIN"), Some(Some("/proj/bin".into())));
    assert_eq!(val(&r, "SAME"), Some(Some("".into())), "same-layer reference is not visible");
    assert_eq!(val(&r, "LIT"), Some(Some("$HOME".into())));
    assert_eq!(val(&r, "UNK"), Some(Some("ab".into())));
}

#[test]
fn unset_prepend_append() {
    let g = layer(json!({"HTTP_PROXY": {"unset": true}, "PATH": {"prepend": ["~/.cargo/bin", "${ROOT}/bin"]}, "ROOT": "/r"}));
    let t = layer(json!({"PATH": {"append": ["/opt/x"]}, "MANPATH": {"append": ["/m"]}}));
    let r = env::resolve(&inh(&[("PATH", "/usr/bin:/bin"), ("HTTP_PROXY", "http://p"), ("ROOT", "/old")]),
        &[(LayerKind::Global, &g), (LayerKind::Tab, &t)], &no_secret, Path::new("/home/u"));
    assert_eq!(val(&r, "HTTP_PROXY"), Some(None), "unset is reported with value None");
    // ROOT in the same (global) layer is not visible to PATH: the inherited /old is used.
    assert_eq!(val(&r, "PATH"), Some(Some("/home/u/.cargo/bin:/old/bin:/usr/bin:/bin:/opt/x".into())));
    assert!(matches!(kind(&r, "PATH"), LayerKind::Tab));
    assert_eq!(val(&r, "MANPATH"), Some(Some("/m".into())), "append to an unset name is just the items");
}

#[test]
fn secrets_resolve_and_warn() {
    let g = layer(json!({"API_KEY": {"secret": true}, "MISSING": {"secret": true}}));
    let lookup = |l: LayerKind, n: &str| (matches!(l, LayerKind::Global) && n == "API_KEY").then(|| "sk-zt-test-123".to_string());
    let r = env::resolve(&inh(&[]), &[(LayerKind::Global, &g)], &lookup, Path::new("/h"));
    let v = r.vars.iter().find(|v| v.name == "API_KEY").unwrap();
    assert_eq!(v.value.as_deref(), Some("sk-zt-test-123"));
    assert!(v.secret);
    assert!(r.vars.iter().all(|v| v.name != "MISSING"), "missing secret leaves the name untouched");
    assert!(r.warnings.iter().any(|w| matches!(w, EnvWarning::MissingSecret { name, .. } if name == "MISSING")));
}

#[test]
fn invalid_layer_is_skipped_with_warning() {
    let bad = EnvLayer(BTreeMap::from([("1BAD".to_string(), EnvOp::Set("x".into()))]));
    let ok = layer(json!({"GOOD": "1"}));
    let r = env::resolve(&inh(&[]), &[(LayerKind::Global, &bad), (LayerKind::Page, &ok)], &no_secret, Path::new("/h"));
    assert_eq!(val(&r, "GOOD"), Some(Some("1".into())));
    assert!(val(&r, "1BAD").is_none());
    assert!(r.warnings.iter().any(|w| matches!(w, EnvWarning::InvalidLayer { .. })));
}

#[test]
fn validation_rules() {
    for name in ["TERM", "COLORTERM", "TERM_PROGRAM", "TERM_PROGRAM_VERSION", "ZENTERM_BLOCK", "ZENTERM_SOCK", "ZENTERM_ANYTHING"] {
        assert!(env::is_protected(name), "{name} protected");
        assert!(EnvLayer::from_json(&json!({name: "x"})).and_then(|l| l.validate()).is_err(), "{name} rejected");
    }
    assert!(!env::is_protected("PATH"));
    for bad in ["", "1A", "A-B", "A B", "ÄB"] {
        let l = EnvLayer(BTreeMap::from([(bad.to_string(), EnvOp::Set("x".into()))]));
        assert!(l.validate().is_err(), "name {bad:?} rejected");
    }
    let long_name = "A".repeat(129);
    assert!(EnvLayer(BTreeMap::from([(long_name, EnvOp::Set("x".into()))])).validate().is_err());
    assert!(EnvLayer(BTreeMap::from([("OK".into(), EnvOp::Set("a\0b".into()))])).validate().is_err(), "NUL");
    assert!(EnvLayer(BTreeMap::from([("OK".into(), EnvOp::Set("x".repeat(32 * 1024 + 1)))])).validate().is_err(), "32 KiB");
    assert!(EnvLayer(BTreeMap::from([("OK".into(), EnvOp::Set("x".repeat(32 * 1024)))])).validate().is_ok());
    let many: BTreeMap<String, EnvOp> = (0..257).map(|i| (format!("V{i}"), EnvOp::Set("1".into()))).collect();
    assert!(EnvLayer(many).validate().is_err(), "> 256 entries");
    assert!(EnvLayer(BTreeMap::from([("P".into(), EnvOp::Prepend(vec![]))])).validate().is_err(), "empty list");
    assert!(EnvLayer(BTreeMap::from([("P".into(), EnvOp::Prepend(vec!["a:b".into()]))])).validate().is_err(), "':' in item");
    assert!(EnvLayer(BTreeMap::from([("P".into(), EnvOp::Append(vec!["x".into(); 65]))])).validate().is_err(), "> 64 items");
    assert!(EnvLayer::from_json(&json!({"A": {"bogus": 1}})).is_err(), "unknown op");
}

#[test]
fn json_round_trip_and_empty() {
    let v = json!({"A": "1", "B": {"unset": true}, "C": {"prepend": ["x"]}, "D": {"append": ["y"]}, "E": {"secret": true}});
    let l = layer(v.clone());
    assert_eq!(l.to_json(), v);
    assert!(!l.is_empty());
    assert!(layer(json!({})).is_empty());
    assert_eq!(zenterm_config::Settings::default().env, EnvLayer::default());
}

#[test]
fn write_global_preserves_comments_and_is_0600() {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("settings.toml");
    std::fs::write(&f, "# my settings\nfont_size = 15.0 # keep me\n\n[env]\n# old env comment\nOLD = \"1\"\n").unwrap();
    env::write_global(d.path(), &layer(json!({"NEW": "2", "PATH": {"prepend": ["~/bin"]}, "K": {"secret": true}}))).unwrap();
    let s = std::fs::read_to_string(&f).unwrap();
    assert!(s.contains("# my settings") && s.contains("# keep me"), "comments outside [env] survive:\n{s}");
    assert!(s.contains("font_size = 15.0"));
    assert!(!s.contains("OLD"), "[env] replaced");
    assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
    let cfg = zenterm_config::Config::load(d.path()).unwrap();
    assert_eq!(cfg.settings.font_size, 15.0);
    assert_eq!(cfg.settings.env.to_json(), json!({"K": {"secret": true}, "NEW": "2", "PATH": {"prepend": ["~/bin"]}}));
    // works when the file does not exist yet
    let d2 = tempfile::tempdir().unwrap();
    env::write_global(d2.path(), &layer(json!({"X": "1"}))).unwrap();
    assert_eq!(zenterm_config::Config::load(d2.path()).unwrap().settings.env.to_json(), json!({"X": "1"}));
    assert!(std::fs::read_dir(d.path()).unwrap().all(|e| e.unwrap().file_name() == "settings.toml"), "no temp files left");
}

#[test]
fn blockspec_env_never_serialized() {
    use zenterm_view_api::{BlockId, BlockSpec, EnvOverride};
    let spec = BlockSpec::new(BlockId::new("blk-1"), "term")
        .with_env(vec![EnvOverride::Set("API_KEY".into(), "sk-zt-secret-777".into()), EnvOverride::Unset("X".into())]);
    assert_eq!(spec.env.len(), 2);
    let s = serde_json::to_string(&spec).unwrap();
    assert!(!s.contains("sk-zt-secret-777") && !s.contains("API_KEY"), "env must not serialize: {s}");
    let back: BlockSpec = serde_json::from_str(&s).unwrap();
    assert!(back.env.is_empty());
}

// ---------- daemon RPC, in process, MemoryStore secrets ----------
struct Daemon { _d: tempfile::TempDir, server: zenterm_srv::Server, mem: Arc<zenterm_secrets::MemoryStore>, cfg_dir: std::path::PathBuf, db: std::path::PathBuf }
fn daemon() -> Daemon {
    let d = tempfile::tempdir().unwrap();
    let cfg_dir = d.path().join("config");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    let db = d.path().join("data/zenterm.db");
    let cfg = zenterm_srv::ServerConfig { socket_path: d.path().join("run/srv.sock"), db_path: db.clone(), config_dir: cfg_dir.clone(), home: "/home/u".into() };
    let mem = Arc::new(zenterm_secrets::MemoryStore::default());
    let opts = zenterm_srv::StartOptions { env_secrets: Some(mem.clone() as Arc<dyn zenterm_secrets::SecretStore>), ..Default::default() };
    let server = zenterm_srv::Server::start_with(cfg, opts).unwrap();
    Daemon { _d: d, server, mem, cfg_dir, db }
}
fn client(d: &Daemon) -> zenterm_rpc::RpcClient { zenterm_rpc::RpcClient::connect(d.server.socket_path()).unwrap() }
fn seed(d: &Daemon) -> (String, String, String) {
    use zenterm_core::{AccentToken, Block, ConnectionRef, Tab, TabKind, Workspace};
    let store = d.server.store();
    let w = Workspace::new("/proj", ConnectionRef::Local, AccentToken::Sage);
    store.put_workspace(&w).unwrap();
    let t = Tab::new(w.id.clone(), TabKind::Main, "main", "/proj");
    store.put_tab(&t).unwrap();
    let b = Block::new(t.id.clone(), "term");
    store.put_block(&b).unwrap();
    (w.id.to_string(), t.id.to_string(), b.id.to_string())
}

#[test]
fn rpc_layers_explain_and_secret_masking() {
    let d = daemon();
    let (ws, tab, blk) = seed(&d);
    let mut c = client(&d);
    c.call("env.set", json!({"scope": "global", "entries": {"A": "g", "PATH": {"prepend": ["/g/bin"]}, "KEY": {"secret": true, "value": "sk-zt-secret-777"}}})).unwrap();
    c.call("env.set", json!({"scope": format!("ws:{ws}"), "entries": {"A": "t", "B": "t"}})).unwrap();
    c.call("env.set", json!({"scope": format!("tab:{tab}"), "entries": {"B": "p", "GONE": {"unset": true}}})).unwrap();

    let g = c.call("env.get", json!({"scope": "global"})).unwrap();
    assert_eq!(g["entries"]["KEY"], json!({"secret": true}));
    assert_eq!(g["entries"]["A"], json!("g"));
    let t = c.call("env.get", json!({"scope": format!("tab:{tab}")})).unwrap();
    assert_eq!(t["entries"], json!({"B": "p", "GONE": {"unset": true}}));

    let ex = c.call("env.explain", json!({"block": blk})).unwrap();
    let vars = ex["vars"].as_array().unwrap();
    let get = |n: &str| vars.iter().find(|v| v["name"] == n).cloned().unwrap_or(json!(null));
    assert_eq!((get("A")["value"].clone(), get("A")["layer"].clone()), (json!("t"), json!("tab")));
    assert_eq!((get("B")["value"].clone(), get("B")["layer"].clone()), (json!("p"), json!("page")));
    assert_eq!(get("GONE")["value"], json!(null));
    assert_eq!((get("KEY")["value"].clone(), get("KEY")["secret"].clone()), (json!("••••"), json!(true)));
    assert_eq!(get("PATH")["value"], json!("/g/bin"), "explain resolves against an empty inherited environment");

    // the secret value lives only in the injected secret store
    use zenterm_secrets::{ExposeSecret, SecretStore};
    let s = d.mem.get("dev.zenkit.zenterm.env", "global/KEY").unwrap().expect("secret stored");
    assert_eq!(s.expose_secret(), "sk-zt-secret-777");
    let toml = std::fs::read_to_string(d.cfg_dir.join("settings.toml")).unwrap();
    assert!(!toml.contains("sk-zt-secret-777") && toml.contains("KEY"), "settings.toml holds the marker only:\n{toml}");
    let dbdir = d.db.parent().unwrap();
    for e in std::fs::read_dir(dbdir).unwrap() {
        let bytes = std::fs::read(e.unwrap().path()).unwrap();
        assert!(!bytes.windows(16).any(|w| w == b"sk-zt-secret-777"), "secret leaked into the database files");
    }
    let replies = format!("{g}{t}{ex}");
    assert!(!replies.contains("sk-zt-secret-777"));
}

#[test]
fn rpc_rejects_invalid_and_protected() {
    let d = daemon();
    let mut c = client(&d);
    for bad in [json!({"TERM": "dumb"}), json!({"ZENTERM_SOCK": "/x"}), json!({"1X": "a"}), json!({"P": {"prepend": []}})] {
        let r = c.call("env.set", json!({"scope": "global", "entries": bad}));
        assert!(r.is_err(), "rejected: {bad}");
    }
    assert!(c.call("env.set", json!({"scope": "ws:ws-does-not-exist", "entries": {"A": "1"}})).is_err());
    assert!(c.call("env.set", json!({"scope": "bogus", "entries": {"A": "1"}})).is_err());
    assert!(c.call("env.explain", json!({"block": "blk-nope"})).is_err());
    // nothing was written by the rejected calls
    let g = c.call("env.get", json!({"scope": "global"})).unwrap();
    assert_eq!(g["entries"], json!({}));
}

#[test]
fn deleting_tab_and_workspace_deletes_their_secrets() {
    let d = daemon();
    let (ws, tab, _blk) = seed(&d);
    let mut c = client(&d);
    c.call("env.set", json!({"scope": format!("tab:{tab}"), "entries": {"T": {"secret": true, "value": "tab-secret-1"}}})).unwrap();
    c.call("env.set", json!({"scope": format!("ws:{ws}"), "entries": {"W": {"secret": true, "value": "ws-secret-1"}}})).unwrap();
    use zenterm_secrets::SecretStore;
    assert!(d.mem.get("dev.zenkit.zenterm.env", &format!("tab:{tab}/T")).unwrap().is_some());
    // replacing a layer without the secret removes the stored value
    c.call("env.set", json!({"scope": format!("tab:{tab}"), "entries": {}})).unwrap();
    assert!(d.mem.get("dev.zenkit.zenterm.env", &format!("tab:{tab}/T")).unwrap().is_none(), "dropped secret entry deletes its value");
    c.call("env.set", json!({"scope": format!("tab:{tab}"), "entries": {"T": {"secret": true, "value": "tab-secret-2"}}})).unwrap();
    // the workspace (and with it the tab) is deleted through the store; env.gc removes orphaned secrets
    let store = d.server.store();
    store.delete_workspace(&zenterm_core::WorkspaceId::new(ws.clone())).unwrap();
    let gc = c.call("env.gc", json!({})).unwrap();
    assert_eq!(gc["deleted"], json!(2), "ws W + tab T secrets: {gc}");
    assert!(d.mem.get("dev.zenkit.zenterm.env", &format!("ws:{ws}/W")).unwrap().is_none());
    assert!(d.mem.get("dev.zenkit.zenterm.env", &format!("tab:{tab}/T")).unwrap().is_none());
    assert_eq!(c.call("env.gc", json!({})).unwrap()["deleted"], json!(0), "idempotent");
}
EOF
zt_blackbox plt_env "$T/deps.toml" "$T/t.rs"
zt_validate_stack
echo "PASS gate_plt_env"
