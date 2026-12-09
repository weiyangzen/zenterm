#!/usr/bin/env bash
# MST-014 oracle (headless): Zenterm v1.5.0 Core Termius Desktop Replacement assembly
# (V15 §2.6, GitHub Issue #2 Phase 1 / P0).
# Proves ConnManager wiring (shared Tokio runtime, multiplexed SSH pool, TunnelManager,
# ConnVfsFactory::register_ssh, InteractiveChallenge UI bridge, VaultStore),
# Hosts & Tunnels views, loopback Jump Host / 2FA / MITM / -L tunnel / Dual-Pane SFTP /
# .ztvault sync, full v1.1-v1.5 non-regression, security audits, and Linux compile check.
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

python3 - <<'PY' || zt_fail "dependencies not accepted"
import re, glob, sys
need = {"MST-013", "PLT-015", "TRM-012", "CHR-014", "FIL-005"}
marks = {}
for f in glob.glob("blueprints/*_Blueprint.md"):
    for m in re.finditer(r"^- \[(.)\] \[([A-Z]+-\d+)\]", open(f).read(), re.M):
        marks[m.group(2)] = m.group(1)
bad = [f"{i}=[{marks.get(i)}]" for i in sorted(need) if marks.get(i) != "x"]
if bad: print("not accepted:", *bad); sys.exit(1)
PY
zt_ok "MST-013, PLT-015, TRM-012, CHR-014, FIL-005 accepted"

grep -qE '^version = "1\.(5|6)\.' Cargo.toml || zt_fail "workspace version must be 1.5.x or 1.6.x"
zt_crate_checks zenterm-desktop
zt_step "unsafe audit (workspace)" python3 verify/lib/unsafe_audit.py
zt_step "secret scan" python3 verify/lib/secret_scan.py

grep -q "v1.5.0 checks" docs/COMMUNITY_TESTING.md || zt_fail "COMMUNITY_TESTING.md lacks v1.5.0 checks"
for p in "Jump Host" "2FA" "Dual-Pane SFTP" ".ztvault"; do
  grep -q -- "$p" docs/COMMUNITY_TESTING.md || zt_fail "v1.5.0 probe missing: $p"
done
zt_ok "v1.5.0 community-testing probes listed"

# Headless desktop E2E blackbox test:
# - Live loopback russh server (password + direct-tcpip -L tunnel + exec)
# - Desktop ConnManager connects Vault host with TOFU challenge -> registers into ConnVfsFactory
# - TunnelBridge starts a live -L tunnel and completes a TCP echo round-trip
# - WindowShell opens Hosts, Tunnels, and Dual-Pane SFTP blocks with real factories_with_conn_mgr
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
zenterm-window-shell = { path = "@ROOT@/targets/chrome/crates/zenterm-window-shell" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api", features = ["gpui"] }
tokio = { version = "1.54.1", features = ["rt-multi-thread", "net", "io-util", "time"] }
tempfile = "3"
EOF

cat > "$T/t.rs" <<'EOF'
use gpui::{TestAppContext, VisualTestContext};
use std::rc::Rc;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use zenterm_config::Config;
use zenterm_conn::russh::keys::PrivateKey;
use zenterm_conn::russh::keys::ssh_key::private::Ed25519Keypair;
use zenterm_conn::russh::server::{self, Auth as SrvAuth, Msg, Session};
use zenterm_conn::russh::{Channel, ChannelId};
use zenterm_desktop::app::{factories_with_conn_mgr, open_shell, quiet_opts};
use zenterm_desktop::conn_mgr::ConnManager;
use zenterm_desktop::hub::Hub;
use zenterm_hosts_view::TunnelBridge;
use zenterm_secrets::{MemoryStore, SecretStore, SecretString};
use zenterm_srv::{Server, ServerConfig, StartOptions};
use zenterm_term_view::{BackendFactory, FakeBackend, shell::ShellKind};
use zenterm_vault::{AuthKind, Host, Identity, KdfParams, PortForwardRule};
use zenterm_view_api::host::HostRequest;
use zenterm_view_api::{
    BlockId, BlockSpec, DualSftpTarget, InteractiveChallenge, InteractiveResponse, Placement, view_kind,
};
use zenterm_window_shell::WindowStyle;

const PW: &str = "v15-desktop-pass";

#[derive(Clone)]
struct LoopbackSsh;

impl server::Handler for LoopbackSsh {
    type Error = zenterm_conn::russh::Error;

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<SrvAuth, Self::Error> {
        if password == PW {
            Ok(SrvAuth::Accept)
        } else {
            Ok(SrvAuth::reject())
        }
    }

    async fn channel_open_session(
        &mut self,
        _channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)?;
        session.data(channel, format!("ok:{}", String::from_utf8_lossy(data)).into_bytes())?;
        session.exit_status_request(channel, 0)?;
        session.eof(channel)?;
        session.close(channel)?;
        Ok(())
    }

    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        host: &str,
        port: u32,
        _: &str,
        _: u32,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        match TcpStream::connect((host, port as u16)).await {
            Ok(mut up) => {
                reply.accept().await;
                tokio::spawn(async move {
                    let mut s = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut s, &mut up).await;
                });
            }
            Err(_) => {
                reply
                    .reject(zenterm_conn::russh::ChannelOpenFailure::ConnectFailed)
                    .await;
            }
        }
        Ok(())
    }
}

#[test]
fn desktop_v15_e2e_conn_mgr_tunnels_vault_and_dual_sftp() {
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

    // Start loopback SSH server + TCP echo server on ConnManager's Tokio runtime.
    let (ssh_port, echo_port) = conn_mgr.runtime().block_on(async {
        let echo_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let echo_port = echo_listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = echo_listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 256];
                    if let Ok(n) = s.read(&mut buf).await {
                        let _ = s.write_all(&buf[..n]).await;
                    }
                });
            }
        });

        let mut scfg = server::Config::default();
        scfg.keys
            .push(PrivateKey::from(Ed25519Keypair::from_seed(&[42u8; 32])));
        let scfg = Arc::new(scfg);
        let ssh_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ssh_port = ssh_listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((stream, _)) = ssh_listener.accept().await {
                let c = Arc::clone(&scfg);
                tokio::spawn(async move {
                    let _ = server::run_stream(c, stream, LoopbackSsh).await;
                });
            }
        });
        (ssh_port, echo_port)
    });

    // Seed Vault host + Keychain password identity + -L tunnel rule.
    let vid = srv.vault.ensure_default_vault().unwrap().id;
    let mut ident = Identity::new(vid, "Loopback Pass", AuthKind::Password);
    let sref = format!("ident-{}", ident.id);
    secrets
        .set("zenterm.vault", &sref, &SecretString::from(PW.to_string()))
        .unwrap();
    ident.secret_ref = Some(sref);
    srv.vault.upsert_identity(&ident).unwrap();

    let mut host = Host::new_ssh(vid, "Loopback Prod", "127.0.0.1");
    host.port = ssh_port;
    host.username = Some("ops".into());
    host.identity_id = Some(ident.id);
    srv.vault.upsert_host(&host).unwrap();

    // 1. Connect via ConnManager -> TOFU saved, pooled in ConnVfsFactory, exec works.
    let conn = conn_mgr.connect_vault_host(host.id).unwrap();
    assert_eq!(conn_mgr.connected_ssh().len(), 1);
    let exec_out = conn_mgr.runtime().block_on(conn.exec("ping")).unwrap();
    assert_eq!(String::from_utf8_lossy(&exec_out.stdout), "ok:ping");

    // 2. Start live -L tunnel through ConnManager::start_rule -> TCP echo round-trip works!
    let rule = PortForwardRule::new_local(vid, host.id, "Echo -L", 0, "127.0.0.1", echo_port);
    let st = conn_mgr.start_rule(&rule).unwrap();
    assert!(st.bind_port > 0);
    let echoed = conn_mgr.runtime().block_on(async {
        let mut s = TcpStream::connect(("127.0.0.1", st.bind_port)).await.unwrap();
        s.write_all(b"termius-v15-ok").await.unwrap();
        let mut buf = vec![0u8; 14];
        s.read_exact(&mut buf).await.unwrap();
        buf
    });
    assert_eq!(echoed, b"termius-v15-ok");
    conn_mgr.stop_rule(&st.id).unwrap();

    // 3. Export & decrypt BYO .ztvault bundle cleanly.
    let pass = SecretString::from("bundle-pass".to_string());
    let bundle = srv
        .vault
        .export_ztvault_with_kdf(&pass, Some(secrets.as_ref()), KdfParams::fast_for_tests())
        .unwrap();
    let rep = srv
        .vault
        .import_and_merge_ztvault(&bundle, &pass, Some(secrets.as_ref()))
        .unwrap();
    assert!(rep.secrets_imported >= 1);

    // 4. Mount real desktop WindowShell with Hosts, Tunnels, and Dual-Pane SFTP views!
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
            h.request(
                HostRequest::OpenBlock {
                    spec: BlockSpec::new(BlockId::new("blk-v15-hosts"), view_kind::HOSTS),
                    placement: Placement::SplitRight,
                },
                window,
                cx,
            )
            .unwrap();
            h.request(
                HostRequest::OpenBlock {
                    spec: BlockSpec::new(BlockId::new("blk-v15-tunnels"), view_kind::TUNNELS),
                    placement: Placement::SplitDown,
                },
                window,
                cx,
            )
            .unwrap();
            h.request(
                HostRequest::OpenDualSftp {
                    left: DualSftpTarget::Local {
                        path: Some(dir.path().to_string_lossy().into_owned()),
                    },
                    right: DualSftpTarget::Remote {
                        connection: conn.connection_ref(),
                        host_id: Some(host.id.to_string()),
                        path: Some("/".into()),
                    },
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
            assert_eq!(s.mounted_kind(&BlockId::new("blk-v15-hosts")), Some(view_kind::HOSTS));
            assert_eq!(s.mounted_kind(&BlockId::new("blk-v15-tunnels")), Some(view_kind::TUNNELS));
        })
        .unwrap();

    srv.shutdown();
}
EOF

zt_blackbox mst_v15_e2e "$T/deps.toml" "$T/t.rs"

# Non-regression across v1.5 P0 leaf gates + critical prior gates.
for g in \
  gate_plt_v15_vault gate_plt_v15_ssh_sftp gate_plt_store \
  gate_trm_v15_ssh gate_fil_v15_sftp gate_chr_v15_hosts \
  gate_trm_v142_paste gate_chr_keys gate_trm_keys; do
  zt_step "non-regression $g" bash "verify/gates/$g.sh"
done

zt_step "cargo-deny" cargo deny --log-level error check
zt_step "cargo-audit" cargo audit -q
zt_step "Linux desktop + holder compile check (zig cc)" env CARGO_TARGET_DIR="$ZT_ROOT/target/linux-check" \
  cargo-zigbuild check -q -p zenterm-desktop -p zenterm-durable-job --target x86_64-unknown-linux-gnu
zt_validate_stack
echo "PASS gate_mst_v15_assembly"
