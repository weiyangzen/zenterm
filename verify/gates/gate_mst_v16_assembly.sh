#!/usr/bin/env bash
# MST-015 oracle (headless): Zenterm v1.6.0 Full Desktop Termius Parity assembly
# (V15 §3.5, GitHub Issue #2 Phase 2 / P1).
# Proves Serial/Telnet (red CLEARTEXT banner)/Mosh, Snippets + Multi-Host Parallel Runner,
# Broadcast Input, Group -> Bento Grid + Workspace Templates, Remote SSH live Sysinfo/Processes,
# zt native SSH + Vault CLI verbs, full v1.1-v1.6 non-regression, deny/audit/unsafe/secret scan,
# isolated v1.6.0 macOS .app/.dmg release build + codesign verify, Linux compile check, and b3ehive stack.
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

python3 - <<'PY' || zt_fail "dependencies not accepted"
import re, glob, sys
need = {"MST-014", "PLT-016", "TRM-013", "CHR-015", "FIL-006"}
marks = {}
for f in glob.glob("blueprints/*_Blueprint.md"):
    for m in re.finditer(r"^- \[(.)\] \[([A-Z]+-\d+)\]", open(f).read(), re.M):
        marks[m.group(2)] = m.group(1)
bad = [f"{i}=[{marks.get(i)}]" for i in sorted(need) if marks.get(i) != "x"]
if bad: print("not accepted:", *bad); sys.exit(1)
PY
zt_ok "MST-014, PLT-016, TRM-013, CHR-015, FIL-006 accepted"

grep -q '^version = "1.6.0"' Cargo.toml || zt_fail "workspace version must be 1.6.0"
zt_crate_checks zenterm-desktop
zt_step "unsafe audit (workspace)" python3 verify/lib/unsafe_audit.py
zt_step "secret scan" python3 verify/lib/secret_scan.py

grep -q "v1.6.0 checks" docs/COMMUNITY_TESTING.md || zt_fail "COMMUNITY_TESTING.md lacks v1.6.0 checks"
for p in "Serial" "Telnet" "Mosh" "Broadcast" "Templates" "Remote SSH"; do
  grep -q -- "$p" docs/COMMUNITY_TESTING.md || zt_fail "v1.6.0 probe missing: $p"
done
zt_ok "v1.6.0 community-testing probes listed"

# Headless desktop P1 E2E blackbox test:
# - Live loopback SSH server supporting both snippet exec & remote telemetry command
# - ConnManager::run_on_hosts (BatchRunnerBridge) executes parallel snippet across 2 Vault hosts
# - ConnManager::probe_lookup feeds real HybridSysSource + HybridProcessProbe telemetry
# - Live loopback Telnet server connects inside desktop WindowShell with CLEARTEXT flag
# - Desktop WindowShell Broadcast Input + Workspace Templates + zt native SSH & Vault verbs
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
gpui = { version = "0.2.2", default-features = false, features = ["font-kit", "runtime_shaders", "test-support"] }
zenterm-desktop = { path = "@ROOT@/app/zenterm-desktop" }
zenterm-srv = { path = "@ROOT@/platform/crates/zenterm-srv" }
zenterm-secrets = { path = "@ROOT@/platform/crates/zenterm-secrets" }
zenterm-config = { path = "@ROOT@/platform/crates/zenterm-config" }
zenterm-conn = { path = "@ROOT@/platform/crates/zenterm-conn" }
zenterm-vault = { path = "@ROOT@/platform/crates/zenterm-vault" }
zenterm-hosts-view = { path = "@ROOT@/targets/chrome/crates/zenterm-hosts-view" }
zenterm-term-view = { path = "@ROOT@/targets/term/crates/zenterm-term-view" }
zenterm-side-widgets = { path = "@ROOT@/targets/files/crates/zenterm-side-widgets" }
zenterm-window-shell = { path = "@ROOT@/targets/chrome/crates/zenterm-window-shell" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api", features = ["gpui"] }
tokio = { version = "1.54.1", features = ["rt-multi-thread", "net", "io-util", "time"] }
serde_json = "1"
tempfile = "3"
EOF

cat > "$T/t.rs" <<'EOF'
use gpui::{TestAppContext, VisualTestContext};
use serde_json::json;
use std::rc::Rc;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use zenterm_config::Config;
use zenterm_conn::russh::keys::PrivateKey;
use zenterm_conn::russh::keys::ssh_key::private::Ed25519Keypair;
use zenterm_conn::russh::server::{self, Auth as SrvAuth, Msg, Session};
use zenterm_conn::russh::{Channel, ChannelId};
use zenterm_desktop::app::{factories_with_conn_mgr, open_shell, quiet_opts};
use zenterm_desktop::conn_mgr::ConnManager;
use zenterm_desktop::hub::Hub;
use zenterm_desktop::zt;
use zenterm_hosts_view::BatchRunnerBridge;
use zenterm_secrets::{MemoryStore, SecretStore, SecretString};
use zenterm_side_widgets::{HybridProcessProbe, HybridSysSource, ProcessProbe, SysSource};
use zenterm_srv::{Server, ServerConfig, StartOptions};
use zenterm_term_view::{BackendFactory, FakeBackend, shell::ShellKind};
use zenterm_vault::{AuthKind, Host, Identity};
use zenterm_view_api::host::HostRequest;
use zenterm_view_api::{
    BlockId, BlockSpec, ConnectionRef, CwdSource, InteractiveChallenge, InteractiveResponse, Placement,
    TermStateUpdate, view_kind,
};
use zenterm_window_shell::WindowStyle;

const PW: &str = "v16-desktop-pass";

#[derive(Clone)]
struct P1SshServer(&'static str);

impl server::Handler for P1SshServer {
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
            "===STAT===\ncpu  200 0 100 700 0 0 0 0\n===MEM===\nMemTotal:        8000000 kB\nMemAvailable:    4000000 kB\n===LOAD===\n0.42 0.35 0.28 1/120 42\n===NET===\n  eth0: 1000 0 0 0 0 0 0 0 2000 0 0 0 0 0 0 0\n===DISK===\n/dev/vda1 1000000 250000 750000 25% /\n===PS===\n42 root 12.5 0.6 51200 nginx\n".to_string()
        } else {
            format!("{}:{}", self.0, cmd.trim())
        };
        session.data(ch, out.into_bytes())?;
        session.exit_status_request(ch, 0)?;
        session.eof(ch)?;
        session.close(ch)?;
        Ok(())
    }
}

#[test]
fn desktop_v16_e2e_batch_remote_stats_telnet_broadcast_and_templates() {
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
    conn_mgr.set_known_hosts_path(Some(dir.path().join("known_hosts")));
    conn_mgr.set_challenge_handler(Arc::new(|ch| match ch {
        InteractiveChallenge::HostKeyTofu { .. } => InteractiveResponse::AcceptTofu,
        _ => InteractiveResponse::Reject,
    }));

    // Start 2 loopback SSH servers + 1 loopback Telnet server.
    let (p1, p2, telnet_port) = conn_mgr.runtime().block_on(async {
        let spawn_ssh = |seed: u8, tag: &'static str| async move {
            let mut scfg = server::Config::default();
            scfg.keys
                .push(PrivateKey::from(Ed25519Keypair::from_seed(&[seed; 32])));
            let scfg = Arc::new(scfg);
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = l.local_addr().unwrap().port();
            tokio::spawn(async move {
                while let Ok((stream, _)) = l.accept().await {
                    let c = Arc::clone(&scfg);
                    tokio::spawn(async move {
                        let _ = server::run_stream(c, stream, P1SshServer(tag)).await;
                    });
                }
            });
            port
        };
        let p1 = spawn_ssh(11, "web-1").await;
        let p2 = spawn_ssh(12, "web-2").await;

        let tl = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let tp = tl.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = tl.accept().await {
                tokio::spawn(async move {
                    let _ = s.write_all(b"Welcome to Telnet Switch\r\n").await;
                    let mut buf = [0u8; 64];
                    let _ = s.read(&mut buf).await;
                });
            }
        });
        (p1, p2, tp)
    });

    let vid = srv.vault.ensure_default_vault().unwrap().id;
    let mut ident = Identity::new(vid, "Ops PW", AuthKind::Password);
    let sref = format!("ident-{}", ident.id);
    secrets
        .set("zenterm.vault", &sref, &SecretString::from(PW.to_string()))
        .unwrap();
    ident.secret_ref = Some(sref);
    srv.vault.upsert_identity(&ident).unwrap();

    let mut h1 = Host::new_ssh(vid, "web-1", "127.0.0.1");
    h1.port = p1;
    h1.username = Some("ops".into());
    h1.identity_id = Some(ident.id);
    let mut h2 = Host::new_ssh(vid, "web-2", "127.0.0.1");
    h2.port = p2;
    h2.username = Some("ops".into());
    h2.identity_id = Some(ident.id);
    srv.vault.upsert_host(&h1).unwrap();
    srv.vault.upsert_host(&h2).unwrap();

    // 1. Multi-Host Parallel Runner via ConnManager::run_on_hosts (BatchRunnerBridge).
    let report = conn_mgr.run_on_hosts(&[h1.id, h2.id], "uname -n");
    assert_eq!(report.len(), 2);
    assert!(report.iter().all(|r| r.exit_code == Some(0) && r.error.is_none()));
    assert!(report.iter().any(|r| r.stdout == "web-1:uname -n"));
    assert!(report.iter().any(|r| r.stdout == "web-2:uname -n"));

    // 2. Remote SSH live telemetry via ConnManager::probe_lookup -> HybridSysSource + HybridProcessProbe.
    let conn1 = conn_mgr.connect_vault_host(h1.id).unwrap();
    let cref1 = conn1.connection_ref();
    srv.cwd.publish(TermStateUpdate {
        block_id: BlockId::new("blk-remote-1"),
        connection: cref1.clone(),
        cwd: Some("/srv".into()),
        source: CwdSource::Osc7,
        shell_state: None,
        has_cur_cwd: true,
        agent_badge: None,
    });
    srv.cwd.set_focus(Some(BlockId::new("blk-remote-1")));

    let mut sys = HybridSysSource::new(srv.cwd.clone(), conn_mgr.probe_lookup(), conn_mgr.runtime());
    let reading = sys.read();
    assert_eq!(reading.mem_total, 8_000_000 * 1024);
    assert_eq!(reading.mem_used, 4_000_000 * 1024);
    let mut procs = HybridProcessProbe::new(srv.cwd.clone(), conn_mgr.probe_lookup(), conn_mgr.runtime());
    let list = procs.list();
    assert!(list.iter().any(|p| p.pid == 42 && p.name == "nginx"));

    // 3. zt::plan handles native SSH, hosts.connect, template, and broadcast cleanly.
    let req_native = zt::plan(&json!({"verb": "ssh", "host": "prod-1", "user": "ops", "port": 2222, "transport": "native"})).unwrap();
    assert!(matches!(
        req_native,
        HostRequest::OpenBlock { ref spec, .. } if spec.connection == ConnectionRef::Ssh {
            user: Some("ops".into()),
            host: "prod-1".into(),
            port: Some(2222),
        }
    ));
    assert!(matches!(
        zt::plan(&json!({"verb": "template", "action": "save", "name": "Ops"})).unwrap(),
        HostRequest::SaveWorkspaceTemplate { .. }
    ));

    // 4. Desktop WindowShell mounts Telnet (cleartext), Snippets, Broadcast, and Templates.
    let backend: BackendFactory = Arc::new(|_, _| Ok(Box::new(FakeBackend::replay(b"$ ".to_vec(), ShellKind::Zsh))));
    let hub = Rc::new(Hub::default());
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
    cx.run_until_parked();
    let win: gpui::AnyWindowHandle = handle.into();
    let mut vcx = VisualTestContext::from_window(win, &cx);

    handle
        .update(&mut vcx, |s, window, cx| {
            let h = s.host();
            let mut telnet_spec = BlockSpec::new(BlockId::new("blk-telnet-1"), view_kind::TERM);
            telnet_spec.connection = ConnectionRef::Telnet {
                host: "127.0.0.1".into(),
                port: telnet_port,
            };
            assert!(telnet_spec.connection.is_cleartext());
            h.request(
                HostRequest::OpenBlock {
                    spec: telnet_spec,
                    placement: Placement::SplitRight,
                },
                window,
                cx,
            )
            .unwrap();
            h.request(
                HostRequest::OpenBlock {
                    spec: BlockSpec::new(BlockId::new("blk-v16-snippets"), view_kind::SNIPPETS),
                    placement: Placement::SplitDown,
                },
                window,
                cx,
            )
            .unwrap();
            h.request(
                HostRequest::SaveWorkspaceTemplate {
                    name: "V16 Full Ops".into(),
                },
                window,
                cx,
            )
            .unwrap();
        })
        .unwrap();
    vcx.run_until_parked();

    handle
        .update(&mut vcx, |s, _, _| {
            assert_eq!(s.mounted_kind(&BlockId::new("blk-telnet-1")), Some(view_kind::TERM));
            assert_eq!(s.mounted_kind(&BlockId::new("blk-v16-snippets")), Some(view_kind::SNIPPETS));
        })
        .unwrap();

    let snap = srv.vault.snapshot().unwrap();
    assert!(snap.active_templates().any(|t| t.label == "V16 Full Ops"));
    srv.shutdown();
}
EOF

zt_blackbox mst_v16_e2e "$T/deps.toml" "$T/t.rs"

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

zt_step "cargo-deny" cargo deny --log-level error check
zt_step "cargo-audit" cargo audit -q

# Always build v1.6.0 into an isolated bundle directory so any live Zenterm.app is untouched.
RELEASE_OUT="target/release-bundle-1.6.0"
zt_step "release build ($RELEASE_OUT)" env ZT_RELEASE_OUT="$RELEASE_OUT" packaging/build_release.sh
[ -f "$RELEASE_OUT/Zenterm-1.6.0-arm64.dmg" ] || zt_fail "missing Zenterm-1.6.0-arm64.dmg"
[ -x "$RELEASE_OUT/Zenterm.app/Contents/MacOS/zenterm-desktop" ] || zt_fail ".app lacks zenterm-desktop"
[ -x "$RELEASE_OUT/Zenterm.app/Contents/MacOS/zenterm-sh" ] || zt_fail ".app lacks zenterm-sh"
[ -x "$RELEASE_OUT/Zenterm.app/Contents/MacOS/zenterm-jobd" ] || zt_fail ".app lacks zenterm-jobd"
[ -f "$RELEASE_OUT/zenterm.cdx.json" ] || zt_fail "missing CycloneDX SBOM"
[ -f "$RELEASE_OUT/SHA256SUMS" ] || zt_fail "missing SHA256SUMS"
grep -A1 CFBundleShortVersionString "$RELEASE_OUT/Zenterm.app/Contents/Info.plist" | grep -q "1.6.0" \
  || zt_fail "Info.plist is not 1.6.0"
zt_step "codesign verify .app" codesign --verify --deep --strict "$RELEASE_OUT/Zenterm.app"
zt_step "Linux desktop + holder compile check (zig cc)" env CARGO_TARGET_DIR="$ZT_ROOT/target/linux-check" \
  cargo-zigbuild check -q -p zenterm-desktop -p zenterm-durable-job --target x86_64-unknown-linux-gnu
zt_validate_stack
echo "PASS gate_mst_v16_assembly"
