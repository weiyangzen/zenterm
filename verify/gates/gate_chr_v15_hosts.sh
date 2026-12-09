#!/usr/bin/env bash
# CHR-014 oracle: Hosts/Groups/Identities/Known-Hosts/BYO-.ztvault/Tunnels UI,
# collision-free Shift+Cmd+K Quick Connect & Command Palette, Layer-1 [+] Local+SSH picker,
# and strict Interactive Auth / TOFU / Red-Alert MITM fail-closed modal (V15 §2.4).
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

zt_crate_checks zenterm-hosts-view zenterm-two-layer-tabbar zenterm-window-shell
zt_step "unsafe audit (hosts + tabbar + shell)" python3 verify/lib/unsafe_audit.py \
  zenterm-hosts-view zenterm-two-layer-tabbar zenterm-window-shell

if grep -rnE 'rgb\(0x|rgba\(0x|hsla\([0-9]' targets/chrome/crates/zenterm-hosts-view/src/ | grep -v '^\s*//'; then
  zt_fail "hard-coded colors in zenterm-hosts-view (must use DesignTokens)"
fi
zt_ok "zenterm-hosts-view token-driven styling"

T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
anyhow = "1"
gpui = { version = "0.2.2", default-features = false, features = ["font-kit", "runtime_shaders", "test-support"] }
zenterm-window-shell = { path = "@ROOT@/targets/chrome/crates/zenterm-window-shell" }
zenterm-hosts-view = { path = "@ROOT@/targets/chrome/crates/zenterm-hosts-view" }
zenterm-two-layer-tabbar = { path = "@ROOT@/targets/chrome/crates/zenterm-two-layer-tabbar" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api", features = ["gpui"] }
zenterm-vault = { path = "@ROOT@/platform/crates/zenterm-vault" }
zenterm-store = { path = "@ROOT@/platform/crates/zenterm-store" }
zenterm-cwd = { path = "@ROOT@/platform/crates/zenterm-cwd" }
zenterm-config = { path = "@ROOT@/platform/crates/zenterm-config" }
zenterm-secrets = { path = "@ROOT@/platform/crates/zenterm-secrets" }
tempfile = "3"
EOF

cat > "$T/t.rs" <<'EOF'
use gpui::{
    App, AppContext as _, FocusHandle, Keystroke, Render, TestAppContext, VisualTestContext, Window, div,
    prelude::*,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use zenterm_config::Config;
use zenterm_cwd::HotCwdBus;
use zenterm_hosts_view::{NullBridges, VaultViewFactory};
use zenterm_secrets::MemoryStore;
use zenterm_store::Store;
use zenterm_vault::{Host, HostGroup, VaultStore};
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, HostRequest, ShellHostApi};
use zenterm_view_api::{
    BlockHeader, BlockId, BlockSpec, ConnectionRef, InteractiveChallenge, InteractiveResponse, Placement,
    view_kind,
};
use zenterm_window_shell::{ShellDeps, WindowStyle, open_main_window};

struct StubPane {
    spec: BlockSpec,
    focus: FocusHandle,
}
impl Render for StubPane {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div().track_focus(&self.focus).child(self.spec.connection.to_string())
    }
}
struct StubBlock(BlockSpec, gpui::Entity<StubPane>);
impl BlockView for StubBlock {
    fn kind(&self) -> &'static str {
        view_kind::TERM
    }
    fn block_id(&self) -> &BlockId {
        &self.0.block_id
    }
    fn view(&self) -> gpui::AnyView {
        self.1.clone().into()
    }
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.1.read(cx).focus.clone()
    }
    fn header(&self, _: &App) -> BlockHeader {
        BlockHeader {
            title: self.0.connection.short_label(),
            ..BlockHeader::default()
        }
    }
    fn spec(&self, _: &App) -> BlockSpec {
        self.0.clone()
    }
}
struct StubTermFactory;
impl BlockViewFactory for StubTermFactory {
    fn kind(&self) -> &'static str {
        view_kind::TERM
    }
    fn create(
        &self,
        spec: BlockSpec,
        _: Rc<dyn ShellHostApi>,
        _: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>> {
        let s = spec.clone();
        let e = cx.new(|cx| StubPane {
            spec: s,
            focus: cx.focus_handle(),
        });
        Ok(Box::new(StubBlock(spec, e)))
    }
}

#[test]
fn chr_v15_hosts_palette_connect_and_mitm_modal() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("zt.db")).unwrap());
    let vault = Arc::new(VaultStore::new(Arc::clone(&store)).unwrap());
    let vid = vault.ensure_default_vault().unwrap().id;

    let mut grp = HostGroup::new(vid, "Prod");
    grp.defaults.username = Some("deploy".into());
    grp.defaults.port = Some(2222);
    vault.upsert_group(&grp).unwrap();

    let mut host = Host::new_ssh(vid, "Edge EU", "10.9.8.7");
    host.group_id = Some(grp.id);
    host.port = 0; // inherit group port 2222
    vault.upsert_host(&host).unwrap();

    let secrets: Arc<dyn zenterm_secrets::SecretStore> = Arc::new(MemoryStore::new());
    let null = Arc::new(NullBridges);
    let mut reg = BlockViewRegistry::new();
    reg.register(Rc::new(StubTermFactory));
    reg.register(Rc::new(VaultViewFactory::hosts(
        Arc::clone(&vault),
        Arc::clone(&secrets),
        null.clone(),
        null.clone(),
    )));
    reg.register(Rc::new(VaultViewFactory::tunnels(
        Arc::clone(&vault),
        Arc::clone(&secrets),
        null.clone(),
        null,
    )));

    let bus = HotCwdBus::new(dir.path().to_string_lossy().as_ref());
    let mut deps = ShellDeps::new(store, bus, reg, Config::default());
    deps.launch_dir = Some(dir.path().to_path_buf());
    deps.vault = Some(Arc::clone(&vault));
    deps.style = WindowStyle {
        opaque: true,
        ignore_hover: true,
        ..WindowStyle::default()
    };

    let mut cx = TestAppContext::single();
    let handle = cx.update(|cx| open_main_window(cx, deps)).unwrap();
    cx.run_until_parked();
    let win: gpui::AnyWindowHandle = handle.into();
    let mut vcx = VisualTestContext::from_window(win, &cx);

    // 1. Mount Hosts and Tunnels views via HostRequest::OpenBlock.
    handle
        .update(&mut vcx, |s, window, cx| {
            let h = s.host();
            let s1 = BlockSpec::new(BlockId::new("blk-hosts-1"), view_kind::HOSTS);
            let s2 = BlockSpec::new(BlockId::new("blk-tunnels-1"), view_kind::TUNNELS);
            h.request(
                HostRequest::OpenBlock {
                    spec: s1,
                    placement: Placement::SplitRight,
                },
                window,
                cx,
            )
            .unwrap();
            h.request(
                HostRequest::OpenBlock {
                    spec: s2,
                    placement: Placement::SplitDown,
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
            assert_eq!(s.mounted_kind(&BlockId::new("blk-hosts-1")), Some(view_kind::HOSTS));
            assert_eq!(s.mounted_kind(&BlockId::new("blk-tunnels-1")), Some(view_kind::TUNNELS));
        })
        .unwrap();

    // 2. HostRequest::ConnectHost resolves group inheritance (deploy@10.9.8.7:2222).
    handle
        .update(&mut vcx, |s, window, cx| {
            let h = s.host();
            h.request(
                HostRequest::ConnectHost {
                    host_id: host.id.to_string(),
                    placement: Placement::SplitRight,
                },
                window,
                cx,
            )
            .unwrap();
        })
        .unwrap();
    vcx.run_until_parked();
    handle
        .update(&mut vcx, |s, _, cx| {
            let blocks = s.blocks().all();
            assert!(
                blocks.iter().any(|(_, v)| {
                    v.spec(cx).connection
                        == ConnectionRef::Ssh {
                            user: Some("deploy".into()),
                            host: "10.9.8.7".into(),
                            port: Some(2222),
                        }
                }),
                "ConnectHost must mount a terminal with inherited SSH ConnectionRef"
            );
        })
        .unwrap();

    // 3. Shift+Cmd+K opens Command Palette; Escape closes it.
    vcx.dispatch_keystroke(win, Keystroke::parse("shift-cmd-k").unwrap());
    vcx.run_until_parked();
    vcx.dispatch_keystroke(win, Keystroke::parse("escape").unwrap());
    vcx.run_until_parked();

    // 4. Red-alert MITM HostKeyMismatch modal: Enter NEVER accepts; always resolves Reject!
    let mitm_reply = Rc::new(RefCell::new(None));
    let mr = Rc::clone(&mitm_reply);
    handle
        .update(&mut vcx, |s, _, cx| {
            s.present_auth_challenge(
                InteractiveChallenge::HostKeyMismatch {
                    host: "10.9.8.7".into(),
                    port: 2222,
                    expected: "SHA256:good".into(),
                    presented: "SHA256:evil".into(),
                },
                move |resp| *mr.borrow_mut() = Some(resp),
                cx,
            );
        })
        .unwrap();
    vcx.dispatch_keystroke(win, Keystroke::parse("enter").unwrap());
    vcx.run_until_parked();
    assert_eq!(*mitm_reply.borrow(), Some(InteractiveResponse::Reject));
}
EOF

zt_blackbox chr_v15_hosts_e2e "$T/deps.toml" "$T/t.rs"
zt_step "non-regression gate_chr_keys (collision + SHORTCUTS.md parity)" bash verify/gates/gate_chr_keys.sh
zt_validate_stack
echo "PASS gate_chr_v15_hosts"
