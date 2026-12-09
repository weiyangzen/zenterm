#!/usr/bin/env bash
# PLT-015 oracle: Full zenterm-conn SSH engine (Include discovery/export, 2FA, Jump Hosts,
# HTTP/SOCKS5 proxies, -L/-R/-D tunnels, backoff reconnect), zenterm-fs chmod + chunked
# TransferEngine/Queue, and zenterm-srv Vault RPC.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh

for c in zenterm-conn zenterm-fs zenterm-srv; do
  [ -f "platform/crates/$c/Cargo.toml" ] || zt_fail "missing crate $c"
done

zt_crate_checks zenterm-conn zenterm-fs zenterm-srv
zt_step "unsafe audit PLT-015" python3 verify/lib/unsafe_audit.py zenterm-conn zenterm-fs zenterm-srv
zt_step "loopback Jump Hosts + MITM + 2FA + -L/-R/-D tunnels" cargo test -p zenterm-conn --test v15_features

# Source security policies intact
if grep -rnE 'check_server_key[^}]*\{\s*Ok\(true\)' platform/crates/zenterm-conn/src; then
  zt_fail "blanket host-key accept"
fi
if grep -rnE 'agent_forward\(' platform/crates/zenterm-conn/src | grep -v 'agent_forwarding' >/dev/null; then
  grep -rnE -B4 'agent_forward\(' platform/crates/zenterm-conn/src | grep -q 'agent_forwarding' || zt_fail "unguarded agent_forward"
fi
zt_ok "conn/fs/srv security policy"

# Black-box check: chmod + streaming TransferEngine + Vault RPC over 0600 UDS
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-fs = { path = "@ROOT@/platform/crates/zenterm-fs" }
zenterm-srv = { path = "@ROOT@/platform/crates/zenterm-srv" }
zenterm-rpc = { path = "@ROOT@/platform/crates/zenterm-rpc" }
zenterm-vault = { path = "@ROOT@/platform/crates/zenterm-vault" }
zenterm-secrets = { path = "@ROOT@/platform/crates/zenterm-secrets" }
serde_json = "1"
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::Duration;
use zenterm_fs::*;
use zenterm_rpc::RpcClient;
use zenterm_secrets::MemoryStore;
use zenterm_srv::{Server, ServerConfig, StartOptions};
use zenterm_vault::Host;

#[test]
fn vfs_chmod_and_streaming_transfer_queue() {
    let src_d = tempfile::tempdir().unwrap();
    let dst_d = tempfile::tempdir().unwrap();
    let src = Arc::new(LocalVfs::contained(src_d.path()).unwrap());
    let dst = Arc::new(LocalVfs::contained(dst_d.path()).unwrap());
    let data = vec![b'Z'; TRANSFER_CHUNK_SIZE * 2 + 123];
    src.write_file_atomic("payload.bin", &data, None).unwrap();
    src.chmod("payload.bin", 0o640).unwrap();
    let mode = std::fs::metadata(src_d.path().join("payload.bin")).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o640);

    let eng = TransferEngine::new();
    let id = eng.enqueue(src, "payload.bin", dst, "copied.bin", ConflictPolicy::Overwrite);
    for _ in 0..200 {
        let p = eng.progress(&id).unwrap();
        if p.state == TransferState::Completed {
            assert_eq!(p.bytes_done, data.len() as u64);
            assert_eq!(std::fs::read(dst_d.path().join("copied.bin")).unwrap(), data);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("transfer did not complete: {:?}", eng.progress(&id));
}

#[test]
fn srv_vault_uds_rpc_roundtrip() {
    let d = tempfile::tempdir().unwrap();
    let cfg = ServerConfig {
        socket_path: d.path().join("run/srv.sock"),
        db_path: d.path().join("data/zenterm.db"),
        config_dir: d.path().join("config"),
        home: d.path().to_string_lossy().into_owned(),
    };
    let sock = cfg.socket_path.clone();
    let opts = StartOptions {
        env_secrets: Some(Arc::new(MemoryStore::new())),
        ..StartOptions::default()
    };
    let srv = Server::start_with(cfg, opts).unwrap();
    let mut client = RpcClient::connect(&sock).unwrap();

    let v = srv.vault.ensure_default_vault().unwrap();
    let mut h = Host::new_ssh(v.id, "db-primary", "10.9.0.4");
    h.username = Some("pg".into());
    h.port = 2222;
    client.call("vault.hosts.upsert", serde_json::to_value(&h).unwrap()).unwrap();

    let list: Vec<Host> = serde_json::from_value(client.call("vault.hosts.list", serde_json::json!({})).unwrap()).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].label, "db-primary");

    let exported = client.call("vault.ssh_config.export", serde_json::json!({})).unwrap();
    assert!(exported["config"].as_str().unwrap().contains("Host db-primary"));

    srv.shutdown();
}
EOF
zt_blackbox plt_v15_ssh_sftp "$T/deps.toml" "$T/t.rs"

echo "PASS gate_plt_v15_ssh_sftp"
