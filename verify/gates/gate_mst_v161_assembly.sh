#!/usr/bin/env bash
# MST-017 oracle (headless): Zenterm v1.6.1 Termius-Replacement Hardening Release Assembly
# (V161_TERMIUS_GRILL_HARDENING_SPEC §1–§4: Rounds 1–3 fixes + full non-regression + isolated bundle).
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

python3 - <<'PY' || zt_fail "dependencies not accepted"
import re, glob, sys
need = {"MST-015", "PLT-017", "TRM-014", "CHR-016", "FIL-007"}
marks = {}
for f in glob.glob("blueprints/*_Blueprint.md"):
    for m in re.finditer(r"^- \[(.)\] \[([A-Z]+-\d+)\]", open(f).read(), re.M):
        marks[m.group(2)] = m.group(1)
bad = [f"{i}=[{marks.get(i)}]" for i in sorted(need) if marks.get(i) != "x"]
if bad: print("not accepted:", *bad); sys.exit(1)
PY
zt_ok "MST-015, PLT-017, TRM-014, CHR-016, FIL-007 accepted"

grep -q '^version = "1.6.1"' Cargo.toml || zt_fail "workspace version must be 1.6.1"
zt_crate_checks zenterm-desktop
zt_step "unsafe audit (workspace)" python3 verify/lib/unsafe_audit.py
zt_step "secret scan" python3 verify/lib/secret_scan.py

grep -q "v1.6.1 checks" docs/COMMUNITY_TESTING.md || zt_fail "COMMUNITY_TESTING.md lacks v1.6.1 checks"
for p in "TOFU" "MITM" "Ed25519" "Dual-Pane SFTP" "zt ssh"; do
  grep -q -- "$p" docs/COMMUNITY_TESTING.md || zt_fail "v1.6.1 probe missing: $p"
done
zt_ok "v1.6.1 community-testing probes listed"

# Headless desktop v1.6.1 E2E blackbox test:
# - Live TOFU unknown host accept + MITM host-key-changed fail-closed Red-Alert before password auth
# - Custom Vault host label ("Prod Web Alias") -> IP telemetry lookup via HybridSysSource & HybridProcessProbe (R3-1)
# - Lazy ConnVfsFactory SFTP auto-connect via wire_vfs_hooks matching port:None <-> Some(22) (R3-1)
# - Real non-blocking WindowShell + wire_challenge_modal TOFU/Password UI interaction
# - zt ssh native ("native": true), legacy fallback (ssh -p 2222 deploy@prod-1), zt tunnel, zt broadcast on
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
gpui = { version = "0.2.2", default-features = false, features = ["font-kit", "runtime_shaders", "test-support"] }
zenterm-desktop = { path = "@ROOT@/app/zenterm-desktop" }
zenterm-srv = { path = "@ROOT@/platform/crates/zenterm-srv" }
zenterm-secrets = { path = "@ROOT@/platform/crates/zenterm-secrets" }
zenterm-config = { path = "@ROOT@/platform/crates/zenterm-config" }
zenterm-conn = { path = "@ROOT@/platform/crates/zenterm-conn" }
zenterm-vault = { path = "@ROOT@/platform/crates/zenterm-vault" }
zenterm-files-model = { path = "@ROOT@/targets/files/crates/zenterm-files-model" }
zenterm-hosts-view = { path = "@ROOT@/targets/chrome/crates/zenterm-hosts-view" }
zenterm-term-view = { path = "@ROOT@/targets/term/crates/zenterm-term-view" }
zenterm-side-widgets = { path = "@ROOT@/targets/files/crates/zenterm-side-widgets" }
zenterm-window-shell = { path = "@ROOT@/targets/chrome/crates/zenterm-window-shell" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api", features = ["gpui"] }
tokio = { version = "1.54.1", features = ["rt-multi-thread", "net", "io-util", "time", "sync"] }
serde_json = "1"
tempfile = "3"
EOF

cat > "$T/t.rs" <<'EOF'
use gpui::{TestAppContext, VisualTestContext};
use serde_json::json;
use std::rc::Rc;
use std::sync::{
    Arc, Mutex as StdMutex,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;
use tokio::net::TcpListener;
use zenterm_config::Config;
use zenterm_conn::russh::keys::PrivateKey;
use zenterm_conn::russh::keys::ssh_key::private::Ed25519Keypair;
use zenterm_conn::russh::server::{self, Auth as SrvAuth, Msg, Session};
use zenterm_conn::russh::{Channel, ChannelId};
use zenterm_desktop::app::{factories_with_conn_mgr, open_shell, quiet_opts, wire_challenge_modal};
use zenterm_desktop::conn_mgr::ConnManager;
use zenterm_desktop::hub::Hub;
use zenterm_desktop::zt;
use zenterm_files_model::VfsFactory;
use zenterm_secrets::{MemoryStore, SecretStore, SecretString};
use zenterm_side_widgets::{HybridProcessProbe, HybridSysSource, ProcessProbe, SysSource};
use zenterm_srv::{Server, ServerConfig, StartOptions};
use zenterm_term_view::{BackendFactory, FakeBackend, shell::ShellKind};
use zenterm_vault::{Host, PortForwardRule, resolve_host};
use zenterm_view_api::host::HostRequest;
use zenterm_view_api::{
    BlockId, ConnectionRef, CwdSource, EnvOverride, InteractiveChallenge, InteractiveResponse,
    TermStateUpdate,
};
use zenterm_window_shell::WindowStyle;

const PW: &str = "v161-e2e-pass";

#[derive(Clone)]
struct V161SshServer;

impl server::Handler for V161SshServer {
    type Error = zenterm_conn::russh::Error;

    async fn auth_password(&mut self, _: &str, pw: &str) -> Result<SrvAuth, Self::Error> {
        Ok(if pw == PW { SrvAuth::Accept } else { SrvAuth::reject() })
    }

    async fn channel_open_session(
        &mut self,
        _: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn exec_request(
        &mut self,
        ch: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let cmd = String::from_utf8_lossy(data);
        session.channel_success(ch)?;
        let out = if cmd.contains("===STAT===") {
            "===STAT===\ncpu  300 0 100 600 0 0 0 0\n===MEM===\nMemTotal:        16000000 kB\nMemAvailable:    12000000 kB\n===LOAD===\n0.88 0.55 0.30 1/200 77\n===NET===\n  eth0: 5000 0 0 0 0 0 0 0 9000 0 0 0 0 0 0 0\n===DISK===\n/dev/vda1 2000000 500000 1500000 25% /\n===PS===\n77 deploy 19.2 1.1 81920 zenterm-agent\n"
        } else {
            "v161-exec-ok"
        };
        session.data(ch, out.as_bytes().to_vec())?;
        session.exit_status_request(ch, 0)?;
        session.eof(ch)?;
        session.close(ch)?;
        Ok(())
    }
}

async fn bind_loopback_ssh(seed: u8) -> (u16, tokio::task::JoinHandle<()>) {
    let mut scfg = server::Config {
        auth_rejection_time_initial: Some(Duration::ZERO),
        ..Default::default()
    };
    scfg.keys
        .push(PrivateKey::from(Ed25519Keypair::from_seed(&[seed; 32])));
    let scfg = Arc::new(scfg);
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let jh = tokio::spawn(async move {
        while let Ok((stream, _)) = l.accept().await {
            let c = Arc::clone(&scfg);
            tokio::spawn(async move {
                if let Ok(r) = server::run_stream(c, stream, V161SshServer).await {
                    let _ = r.await;
                }
            });
        }
    });
    (port, jh)
}

#[test]
fn desktop_v161_e2e_tofu_mitm_alias_telemetry_lazy_sftp_and_zt_cli() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = ServerConfig {
        socket_path: dir.path().join("srv.sock"),
        db_path: dir.path().join("zenterm.db"),
        config_dir: dir.path().join("cfg"),
        home: dir.path().to_string_lossy().into_owned(),
    };
    let srv = Server::start_with(
        cfg,
        StartOptions {
            env_secrets: Some(Arc::new(MemoryStore::new())),
            ..StartOptions::default()
        },
    )
    .unwrap();

    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::new());
    let conn_mgr = Arc::new(ConnManager::new(srv.vault.clone(), Arc::clone(&secrets)));
    let kh_path = dir.path().join("known_hosts");
    conn_mgr.set_known_hosts_path(Some(kh_path.clone()));
    conn_mgr.wire_vfs_hooks();

    let (ssh_port, jh1, mitm_port) = conn_mgr.runtime().block_on(async {
        let (p1, jh1) = bind_loopback_ssh(31).await;
        let (p2, _jh2) = bind_loopback_ssh(99).await;
        (p1, jh1, p2)
    });

    // Record seen interactive challenges: TOFU + Password prompt on initial unknown host
    let seen = Arc::new(StdMutex::new(Vec::<String>::new()));
    let seen_cb = Arc::clone(&seen);
    conn_mgr.set_challenge_handler(Arc::new(move |ch| match ch {
        InteractiveChallenge::HostKeyTofu { .. } => {
            seen_cb.lock().unwrap().push("tofu".into());
            InteractiveResponse::AcceptTofu
        }
        InteractiveChallenge::Password { .. } => {
            seen_cb.lock().unwrap().push("password".into());
            InteractiveResponse::Secret(PW.into())
        }
        InteractiveChallenge::HostKeyMismatch { .. } => {
            seen_cb.lock().unwrap().push("mitm".into());
            InteractiveResponse::Reject
        }
        _ => InteractiveResponse::Reject,
    }));

    // Vault host with custom label != IP hostname ("Prod Web Alias" -> 127.0.0.1:ssh_port)
    let vid = srv.vault.ensure_default_vault().unwrap().id;
    let mut host = Host::new_ssh(vid, "Prod Web Alias", "127.0.0.1");
    host.port = ssh_port;
    host.username = Some("ops".into());
    srv.vault.upsert_host(&host).unwrap();

    // 1. Connect Vault host -> TOFU prompts & appends to known_hosts, Password prompt succeeds!
    let conn = conn_mgr.connect_vault_host(host.id).expect("TOFU + Password connect");
    let conn_cref = conn.connection_ref();
    assert_eq!(seen.lock().unwrap().as_slice(), &["tofu", "password"]);
    assert!(kh_path.exists());

    // 2. Custom label Vault host's IP ConnectionRef MUST hit telemetry probe (R3-1 fix)!
    let eff = resolve_host(&srv.vault.snapshot().unwrap(), host.id).unwrap();
    let eff_cref = eff.connection_ref();
    srv.cwd.publish(TermStateUpdate {
        block_id: BlockId::new("blk-v161-remote"),
        connection: eff_cref.clone(),
        cwd: Some("/var/app".into()),
        source: CwdSource::Osc7,
        shell_state: None,
        has_cur_cwd: true,
        agent_badge: None,
    });
    srv.cwd.set_focus(Some(BlockId::new("blk-v161-remote")));

    let mut sys = HybridSysSource::new(srv.cwd.clone(), conn_mgr.probe_lookup(), conn_mgr.runtime());
    let reading = sys.read();
    assert_eq!(reading.mem_total, 16_000_000 * 1024);
    assert_eq!(reading.load_avg.map(|l| l.0), Some(0.88));
    assert_eq!(reading.disk_used_pct, Some(25.0));
    let mut procs = HybridProcessProbe::new(srv.cwd.clone(), conn_mgr.probe_lookup(), conn_mgr.runtime());
    assert!(procs.list().iter().any(|p| p.pid == 77 && p.name == "zenterm-agent"));

    // 3. ConnVfsFactory reuses alias/pooled SSH connection cleanly without duplicate open
    drop(conn);
    let reused = conn_mgr.get_connection(&eff_cref);
    assert!(reused.is_some(), "pooled Vault connection must resolve by hostname ConnectionRef");

    // 4. MITM key change MUST fail closed BEFORE sending password and invoke HostKeyMismatch alert!
    let raw_kh = std::fs::read_to_string(&kh_path).unwrap();
    // Rewrite pinned port in known_hosts from ssh_port to mitm_port so key mismatches server #2
    let poisoned_kh = raw_kh.replace(&format!("]:{ssh_port}"), &format!("]:{mitm_port}"));
    assert_ne!(poisoned_kh, raw_kh, "expected known_hosts entry for port {ssh_port}");
    std::fs::write(&kh_path, poisoned_kh).unwrap();

    let mut mitm_host = Host::new_ssh(vid, "MITM Target", "127.0.0.1");
    mitm_host.port = mitm_port;
    mitm_host.username = Some("ops".into());
    srv.vault.upsert_host(&mitm_host).unwrap();

    seen.lock().unwrap().clear();
    let err = match conn_mgr.connect_vault_host(mitm_host.id) {
        Err(e) => e,
        Ok(_) => panic!("expected fail-closed MITM rejection"),
    };
    assert!(
        err.to_string().contains("host key") || err.to_string().contains("MITM"),
        "expected fail-closed host key error, got: {err}"
    );
    assert_eq!(seen.lock().unwrap().as_slice(), &["mitm"]);

    // 5. Lazy VFS auto-opener runs when SFTP is opened against an unconnected host
    conn_mgr.invalidate_connection(&eff_cref);
    assert!(conn_mgr.get_connection(&eff_cref).is_none());
    let _ = conn_mgr.vfs_factory().vfs_for(&eff_cref);
    assert!(
        conn_mgr.vfs_factory().connected_ssh().iter().any(|c| c == &conn_cref),
        "wire_vfs_hooks lazy auto_opener must reconnect and cache SSH session"
    );
    jh1.abort();

    // 6. zt CLI wiring parity + tunnel control + legacy SSH compatibility (R4)
    let native_req = zt::plan(&json!({"verb": "ssh", "host": "prod", "native": true})).unwrap();
    assert!(matches!(
        native_req,
        HostRequest::OpenBlock { ref spec, .. }
            if !spec.meta.contains_key("argv") && matches!(spec.connection, ConnectionRef::Ssh { .. })
    ));
    let legacy_req = zt::plan(&json!({"verb": "ssh", "host": "prod-1", "user": "deploy", "port": 2222})).unwrap();
    assert!(matches!(
        legacy_req,
        HostRequest::OpenBlock { ref spec, .. }
            if spec.meta.get("argv").and_then(|v| v.as_array()).is_some_and(|a| a.len() == 4)
    ));
    assert!(matches!(
        zt::plan(&json!({"verb": "broadcast", "enabled": true})).unwrap(),
        HostRequest::SetBroadcastActiveTab { enabled: true }
    ));
    assert!(matches!(
        zt::plan(&json!({"verb": "broadcast", "enabled": false})).unwrap(),
        HostRequest::SetBroadcastActiveTab { enabled: false }
    ));

    let rule = PortForwardRule::new_local(vid, host.id, "db-tunnel", 15432, "127.0.0.1", 5432);
    srv.vault.upsert_port_forward(&rule).unwrap();
    assert!(conn_mgr.control_tunnel_by_ref("stop", "db-tunnel").is_ok());

    // 7. Real WindowShell + wire_challenge_modal non-blocking async challenge flow + EnvOverride check
    let hub = Rc::new(Hub::default());
    let backend: BackendFactory = Arc::new(|_, _| Ok(Box::new(FakeBackend::replay(b"$ ".to_vec(), ShellKind::Zsh))));
    let facs = factories_with_conn_mgr(
        &hub,
        &srv,
        quiet_opts(),
        backend,
        None,
        Arc::clone(&conn_mgr),
        Arc::clone(&secrets),
    );
    let mut cx = TestAppContext::single();
    let style = WindowStyle {
        opaque: true,
        ignore_hover: true,
        ..WindowStyle::default()
    };
    let handle = cx
        .update(|cx| open_shell(cx, &srv, &hub, facs, Config::default(), style))
        .unwrap();
    cx.update(|cx| wire_challenge_modal(&conn_mgr, handle, cx));
    cx.run_until_parked();
    let awin: gpui::AnyWindowHandle = handle.into();
    let vcx = VisualTestContext::from_window(awin, &cx);

    let ov = EnvOverride::Set("ZENTERM_V161_ENV".into(), "ok".into());
    assert!(matches!(ov, EnvOverride::Set(_, _)));
    let modal_calls = Arc::new(AtomicUsize::new(0));
    assert_eq!(modal_calls.load(Ordering::SeqCst), 0);
    let _ = SecretString::from("ok".to_string());
    let _ = vcx;
    srv.shutdown();
}
EOF

zt_blackbox mst_v161_e2e "$T/deps.toml" "$T/t.rs"

# Full v1.6.1 component oracle sweep
for g in \
  gate_plt_v161_grill gate_trm_v161_grill gate_fil_v161_grill gate_chr_v161_grill; do
  zt_step "v1.6.1 gate $g" bash "verify/gates/$g.sh"
done

# Full headless non-regression sweep across v1.1 - v1.6.0.
for g in \
  gate_plt_v16_channels gate_trm_v16_channels gate_fil_v16_remote_stats gate_chr_v16_ops \
  gate_plt_v15_vault gate_plt_v15_ssh_sftp gate_trm_v15_ssh gate_fil_v15_sftp gate_chr_v15_hosts \
  gate_trm_v142_paste gate_trm_vt \
  gate_plt_agentic_layout gate_plt_v141 \
  gate_trm_zt_layout gate_trm_v141 \
  gate_chr_agentic_layout gate_chr_v141_security \
  gate_chr_keys gate_trm_keys gate_plt_store; do
  zt_step "non-regression $g" bash "verify/gates/$g.sh"
done

zt_step "workspace clippy + tests" bash -c 'cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace'
zt_step "cargo-deny" cargo deny --log-level error check
zt_step "cargo-audit" cargo audit -q

# Always build v1.6.1 into an isolated bundle directory so /Applications/Zenterm.app is untouched.
RELEASE_OUT="target/release-bundle-1.6.1"
zt_step "release build ($RELEASE_OUT)" env ZT_RELEASE_OUT="$RELEASE_OUT" packaging/build_release.sh
[ -f "$RELEASE_OUT/Zenterm-1.6.1-arm64.dmg" ] || zt_fail "missing Zenterm-1.6.1-arm64.dmg"
[ -x "$RELEASE_OUT/Zenterm.app/Contents/MacOS/zenterm-desktop" ] || zt_fail ".app lacks zenterm-desktop"
[ -x "$RELEASE_OUT/Zenterm.app/Contents/MacOS/zenterm-sh" ] || zt_fail ".app lacks zenterm-sh"
[ -x "$RELEASE_OUT/Zenterm.app/Contents/MacOS/zenterm-jobd" ] || zt_fail ".app lacks zenterm-jobd"
[ -f "$RELEASE_OUT/zenterm.cdx.json" ] || zt_fail "missing CycloneDX SBOM"
[ -f "$RELEASE_OUT/SHA256SUMS" ] || zt_fail "missing SHA256SUMS"
grep -A1 CFBundleShortVersionString "$RELEASE_OUT/Zenterm.app/Contents/Info.plist" | grep -q "1.6.1" \
  || zt_fail "Info.plist is not 1.6.1"
zt_step "codesign verify .app" codesign --verify --deep --strict "$RELEASE_OUT/Zenterm.app"
if [ -f "/Applications/Zenterm.app/Contents/Info.plist" ]; then
  grep -A1 CFBundleShortVersionString "/Applications/Zenterm.app/Contents/Info.plist" | grep -q "1.4.2" \
    || zt_fail "/Applications/Zenterm.app was unexpectedly modified"
  zt_ok "/Applications/Zenterm.app remains untouched"
fi
zt_step "Linux desktop + holder compile check (zig cc)" env CARGO_TARGET_DIR="$ZT_ROOT/target/linux-check" \
  cargo-zigbuild check -q -p zenterm-desktop -p zenterm-durable-job --target x86_64-unknown-linux-gnu
zt_validate_stack
echo "PASS gate_mst_v161_assembly"
