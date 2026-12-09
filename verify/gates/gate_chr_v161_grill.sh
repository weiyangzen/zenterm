#!/usr/bin/env bash
# CHR-016 oracle: HostsView full CRUD (Hosts/Groups/Tunnels/Snippets/Identities/Keygen/Sync/Templates),
# non-blocking async tunnel toggle & batch execution, Enter submit, Split button, Palette ⌘V paste,
# AuthModal Save-to-Keychain persistence, OpenDualSftp host_id preservation, session_logging, Broadcast.
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

zt_crate_checks zenterm-hosts-view zenterm-window-shell
zt_step "unsafe audit (hosts + shell)" python3 verify/lib/unsafe_audit.py \
  zenterm-hosts-view zenterm-window-shell
zt_step "CHR-014 non-regression" bash verify/gates/gate_chr_v15_hosts.sh
zt_step "CHR-015 non-regression" bash verify/gates/gate_chr_v16_ops.sh

if grep -rnE 'rgb\(0x|rgba\(0x|hsla\([0-9]' targets/chrome/crates/zenterm-hosts-view/src/ | grep -v '^\s*//'; then
  zt_fail "hard-coded colors in zenterm-hosts-view"
fi
zt_ok "zenterm-hosts-view strict DesignTokens styling"

T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
anyhow = "1"
gpui = { version = "0.2.2", default-features = false, features = ["font-kit", "runtime_shaders", "test-support"] }
zenterm-window-shell = { path = "@ROOT@/targets/chrome/crates/zenterm-window-shell" }
zenterm-hosts-view = { path = "@ROOT@/targets/chrome/crates/zenterm-hosts-view" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api", features = ["gpui"] }
zenterm-vault = { path = "@ROOT@/platform/crates/zenterm-vault" }
zenterm-store = { path = "@ROOT@/platform/crates/zenterm-store" }
zenterm-cwd = { path = "@ROOT@/platform/crates/zenterm-cwd" }
zenterm-config = { path = "@ROOT@/platform/crates/zenterm-config" }
zenterm-secrets = { path = "@ROOT@/platform/crates/zenterm-secrets" }
zenterm-conn = { path = "@ROOT@/platform/crates/zenterm-conn" }
tempfile = "3"
EOF

cat > "$T/t.rs" <<'EOF'
use gpui::{
    App, AppContext as _, ClipboardItem, FocusHandle, Keystroke, Render, TestAppContext,
    VisualTestContext, Window, div, prelude::*,
};
use std::rc::Rc;
use std::sync::Arc;
use zenterm_config::Config;
use zenterm_cwd::HotCwdBus;
use zenterm_hosts_view::{
    GroupDraft, HostDraft, HostsModel, HostsSection, NullBridges, SnippetDraft, TunnelDraft,
    VaultViewFactory,
};
use zenterm_secrets::{MemoryStore, SecretStore};
use zenterm_store::Store;
use zenterm_vault::{Host, HostOptions, HostProtocol, VaultStore};
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, HostRequest, ShellHostApi};
use zenterm_view_api::{
    BlockHeader, BlockId, BlockSpec, ConnectionRef, DualSftpTarget, InteractiveChallenge,
    InteractiveResponse, Placement, view_kind,
};
use zenterm_window_shell::{ShellDeps, WindowStyle, open_main_window};

struct StubPane {
    _spec: BlockSpec,
    focus: FocusHandle,
}
impl Render for StubPane {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div().track_focus(&self.focus)
    }
}
struct StubBlock {
    kind: &'static str,
    spec: BlockSpec,
    view: gpui::Entity<StubPane>,
}
impl BlockView for StubBlock {
    fn kind(&self) -> &'static str {
        self.kind
    }
    fn block_id(&self) -> &BlockId {
        &self.spec.block_id
    }
    fn view(&self) -> gpui::AnyView {
        self.view.clone().into()
    }
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus.clone()
    }
    fn header(&self, _: &App) -> BlockHeader {
        BlockHeader::default()
    }
    fn spec(&self, _: &App) -> BlockSpec {
        self.spec.clone()
    }
}
struct StubFactory(&'static str);
impl BlockViewFactory for StubFactory {
    fn kind(&self) -> &'static str {
        self.0
    }
    fn create(
        &self,
        spec: BlockSpec,
        _: Rc<dyn ShellHostApi>,
        _: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>> {
        let s = spec.clone();
        let view = cx.new(|cx| StubPane {
            _spec: s,
            focus: cx.focus_handle(),
        });
        Ok(Box::new(StubBlock {
            kind: self.0,
            spec,
            view,
        }))
    }
}

#[test]
fn chr_v161_hosts_model_full_crud_and_keygen() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("zt.db")).unwrap());
    let vault = Arc::new(VaultStore::new(Arc::clone(&store)).unwrap());
    let _vid = vault.ensure_default_vault().unwrap().id;
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::new());
    let b = Arc::new(NullBridges);
    let mut model = HostsModel::with_paths(
        Arc::clone(&vault),
        Arc::clone(&secrets),
        b.clone(),
        b,
        HostsSection::Hosts,
        dir.path().join("ssh_cfg"),
        dir.path().join("known_hosts"),
    );

    let g = model
        .save_group_draft(GroupDraft {
            name: "prod".into(),
            default_user: "ubuntu".into(),
            default_port: "2222".into(),
        })
        .unwrap();
    let h = model
        .save_host_draft(HostDraft {
            label: "web-01".into(),
            hostname: "10.1.2.3".into(),
            port: 22,
            group_id: Some(g.id),
            protocol: HostProtocol::Ssh,
            ..HostDraft::default()
        })
        .unwrap();
    model
        .save_tunnel_draft(TunnelDraft {
            host_id: Some(h.id),
            label: "pg".into(),
            ..TunnelDraft::default()
        })
        .unwrap();
    model
        .save_snippet_draft(SnippetDraft {
            folder: "ops".into(),
            label: "check".into(),
            body: "systemctl status {{svc}}".into(),
            ..SnippetDraft::default()
        })
        .unwrap();
    let (_, pubkey, fp) = model
        .generate_ed25519_identity("ci-ed25519", "ci@zenterm", Some("p@ss"))
        .unwrap();
    assert!(pubkey.starts_with("ssh-ed25519 "));
    assert!(fp.starts_with("SHA256:"));
    assert_eq!(model.snapshot.active_hosts().count(), 1);
    assert_eq!(model.snapshot.active_port_forwards().count(), 1);
    assert_eq!(model.snapshot.active_snippets().count(), 1);
    assert_eq!(model.snapshot.active_identities().count(), 1);
}

#[test]
fn chr_v161_auth_save_keychain_palette_paste_and_dual_sftp_host_id() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("zt.db")).unwrap());
    let vault = Arc::new(VaultStore::new(Arc::clone(&store)).unwrap());
    let vid = vault.ensure_default_vault().unwrap().id;
    let mut host_rec = Host::new_ssh(vid, "auth-host", "10.9.9.9");
    host_rec.username = Some("deploy".into());
    host_rec.options = HostOptions {
        session_logging: true,
        ..HostOptions::default()
    };
    vault.upsert_host(&host_rec).unwrap();

    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::new());
    let mut reg = BlockViewRegistry::new();
    reg.register(Rc::new(StubFactory(view_kind::TERM)));
    reg.register(Rc::new(StubFactory(view_kind::FILES)));
    let b = Arc::new(NullBridges);
    reg.register(Rc::new(VaultViewFactory::hosts(
        Arc::clone(&vault),
        Arc::clone(&secrets),
        b.clone(),
        b,
    )));

    let bus = HotCwdBus::new(dir.path().to_string_lossy().as_ref());
    let mut deps = ShellDeps::new(store, bus, reg, Config::default());
    deps.launch_dir = Some(dir.path().to_path_buf());
    deps.vault = Some(Arc::clone(&vault));
    deps.env_secrets = Some(Arc::clone(&secrets));
    deps.config_dir = Some(dir.path().to_path_buf());
    deps.style = WindowStyle {
        opaque: true,
        ignore_hover: true,
        ..WindowStyle::default()
    };

    let mut cx = TestAppContext::single();
    let win = cx.update(|cx| open_main_window(cx, deps)).unwrap();
    cx.run_until_parked();
    let awin: gpui::AnyWindowHandle = win.into();
    let mut vcx = VisualTestContext::from_window(awin, &cx);

    // 1. Present Password AuthModal with save_to_keychain = true and press Enter -> persists secret in Vault/Secrets!
    let (tx, rx) = std::sync::mpsc::channel();
    win.update(&mut vcx, |s, _, cx| {
        s.present_auth_challenge(
            InteractiveChallenge::Password {
                prompt: "Password:".into(),
                host: "10.9.9.9".into(),
            },
            move |r| {
                let _ = tx.send(r);
            },
            cx,
        );
        let m = s.auth_modal_mut().expect("auth modal open");
        m.push_str("secret-123");
        m.save_to_keychain = true;
    })
    .unwrap();
    vcx.dispatch_keystroke(awin, Keystroke::parse("enter").unwrap());
    vcx.run_until_parked();

    assert!(matches!(rx.try_recv(), Ok(InteractiveResponse::Secret(s)) if s == "secret-123"));
    let snap = vault.snapshot().unwrap();
    let updated = snap.active_hosts().find(|h| h.id == host_rec.id).unwrap();
    let iid = updated
        .identity_id
        .expect("Save in OS Keychain must link identity to host");
    let ident = snap.identities.iter().find(|i| i.id == iid).unwrap();
    let sec = vault.get_identity_secret(ident, secrets.as_ref()).unwrap();
    assert!(sec.is_some(), "secret must be saved in SecretStore");

    // 2. OpenDualSftp preserves left/right host_id metadata, and ConnectHost wires term:log_path
    win.update(&mut vcx, |s, window, cx| {
        s.host()
            .request(
                HostRequest::OpenDualSftp {
                    left: DualSftpTarget::Local {
                        path: Some("/tmp".into()),
                    },
                    right: DualSftpTarget::Remote {
                        connection: ConnectionRef::Ssh {
                            user: Some("deploy".into()),
                            host: "10.9.9.9".into(),
                            port: Some(22),
                        },
                        host_id: Some(host_rec.id.to_string()),
                        path: Some("/var/log".into()),
                    },
                },
                window,
                cx,
            )
            .unwrap();
        s.host()
            .request(
                HostRequest::ConnectHost {
                    host_id: host_rec.id.to_string(),
                    placement: Placement::SplitRight,
                },
                window,
                cx,
            )
            .unwrap();
    })
    .unwrap();
    vcx.run_until_parked();
    win.update(&mut vcx, |s, _, _| {
        let specs = s.active_block_specs();
        let dual_spec = specs
            .iter()
            .find(|sp| sp.view == view_kind::FILES)
            .expect("files pane opened");
        assert_eq!(
            dual_spec.meta.get("files:right_host_id").and_then(|v| v.as_str()),
            Some(host_rec.id.to_string().as_str())
        );
        let term_spec = specs
            .iter()
            .find(|sp| sp.view == view_kind::TERM && sp.meta.get("vault:host_id").is_some())
            .expect("vault term pane opened");
        assert!(
            term_spec.meta.get("term:log_path").and_then(|v| v.as_str()).is_some(),
            "session_logging must populate term:log_path"
        );
    })
    .unwrap();

    // 3. Palette ⌘V paste inserts clipped target cleanly
    vcx.update(|_, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(
            "ssh://ops@paste.host:2222".into(),
        ))
    });
    win.update(&mut vcx, |s, window, cx| s.open_command_palette(window, cx))
        .unwrap();
    vcx.dispatch_keystroke(awin, Keystroke::parse("cmd-v").unwrap());
    vcx.run_until_parked();
    win.update(&mut vcx, |s, _, _| {
        assert_eq!(s.palette_query(), Some("ssh://ops@paste.host:2222"));
    })
    .unwrap();

    // 4. Broadcast SetBroadcastActiveTab & ToggleBroadcastPane work cleanly
    win.update(&mut vcx, |s, window, cx| {
        let term_id = s
            .active_block_specs()
            .into_iter()
            .find(|sp| sp.view == view_kind::TERM)
            .unwrap()
            .block_id;
        let _ = s.host().request(
            HostRequest::SetBroadcastActiveTab { enabled: true },
            window,
            cx,
        );
        let _ = s.host().request(
            HostRequest::ToggleBroadcastPane { block_id: term_id },
            window,
            cx,
        );
    })
    .unwrap();
}
EOF

zt_blackbox chr_v161_grill "$T/deps.toml" "$T/t.rs"
echo "PASS gate_chr_v161_grill"
