#!/usr/bin/env bash
# PLT-013 oracle: font_fallbacks config, fail-closed term.allow_pty_inject + atomic TOML
# helpers, view-api InjectInput/SetPtyInject/mono_fallbacks, and UDS zt.send fail-closed gate (V141 §2.1).
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

zt_crate_checks zenterm-config zenterm-view-api zenterm-srv
zt_step "unsafe audit (platform)" python3 verify/lib/unsafe_audit.py zenterm-config zenterm-view-api zenterm-srv

T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-config = { path = "@ROOT@/platform/crates/zenterm-config" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
zenterm-srv = { path = "@ROOT@/platform/crates/zenterm-srv" }
zenterm-rpc = { path = "@ROOT@/platform/crates/zenterm-rpc" }
zenterm-secrets = { path = "@ROOT@/platform/crates/zenterm-secrets" }
serde_json = "1"
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use serde_json::json;
use std::sync::Arc;
use zenterm_config::{Settings, read_pty_inject, write_pty_inject};
use zenterm_rpc::{ClientError, RpcClient};
use zenterm_secrets::MemoryStore;
use zenterm_srv::{ERR_POLICY_REFUSED, Server, ServerConfig, StartOptions};
use zenterm_view_api::{BlockCommand, DesignTokens};

#[test]
fn config_defaults_fallbacks_and_pty_inject_gate() {
    let s = Settings::default();
    assert!(!s.term.allow_pty_inject, "fail-closed default");
    assert!(s.font_fallbacks.is_empty());
    let mut bad = s.clone();
    bad.font_fallbacks = vec![" ".into()];
    assert!(bad.validate().is_err());

    let tokens = DesignTokens::dark();
    assert!(tokens.typography.mono_fallbacks.is_empty());
    let cmd = BlockCommand::InjectInput {
        text: "hello".into(),
        enter: true,
    };
    assert_eq!(
        serde_json::from_str::<BlockCommand>(&serde_json::to_string(&cmd).unwrap()).unwrap(),
        cmd
    );

    let dir = tempfile::tempdir().unwrap();
    let cfg = ServerConfig {
        socket_path: dir.path().join("srv.sock"),
        db_path: dir.path().join("zenterm.db"),
        config_dir: dir.path().join("cfg"),
        home: dir.path().to_string_lossy().into_owned(),
    };
    let config_dir = cfg.config_dir.clone();
    let srv = Server::start_with(
        cfg,
        StartOptions {
            env_secrets: Some(Arc::new(MemoryStore::new())),
            ..StartOptions::default()
        },
    )
    .unwrap();
    srv.set_zt_handler(Arc::new(|verb, req| Ok(json!({ "verb": verb, "block": req["block"] }))));

    let mut client = RpcClient::connect(srv.socket_path()).unwrap();
    // Default off -> refused BEFORE handler runs.
    let err = client
        .call("zt.exec", json!({ "verb": "send", "block": "blk-1", "text": "hi", "enter": true }))
        .unwrap_err();
    match err {
        ClientError::Rpc(e) => assert_eq!(e.code, ERR_POLICY_REFUSED),
        other => panic!("expected policy refusal, got {other:?}"),
    }
    assert!(!read_pty_inject(&config_dir));

    // Persisted true -> allowed over UDS.
    write_pty_inject(&config_dir, true).unwrap();
    assert!(read_pty_inject(&config_dir));
    let ok = client
        .call("zt.exec", json!({ "verb": "send", "block": "blk-1", "text": "hi", "enter": true }))
        .unwrap();
    assert_eq!(ok["ok"], true);

    // Persisted false -> refused again immediately.
    write_pty_inject(&config_dir, false).unwrap();
    let err2 = client
        .call("zt.exec", json!({ "verb": "send", "block": "blk-1", "text": "hi", "enter": true }))
        .unwrap_err();
    match err2 {
        ClientError::Rpc(e) => assert_eq!(e.code, ERR_POLICY_REFUSED),
        other => panic!("expected policy refusal, got {other:?}"),
    }
    srv.shutdown();
}
EOF
zt_blackbox plt_v141 "$T/deps.toml" "$T/t.rs"
zt_step "non-regression gate_plt_theme" bash verify/gates/gate_plt_theme.sh
zt_validate_stack
echo "PASS gate_plt_v141"
