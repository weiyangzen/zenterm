#!/usr/bin/env bash
# CHR-015 oracle: Snippets Library, Multi-Host Parallel Runner Report, Broadcast Input
# coordinator + banner, Group -> Bento Grid, and Workspace Templates save/launch (V15 §3.3).
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

zt_crate_checks zenterm-hosts-view zenterm-window-shell
zt_step "unsafe audit (hosts + shell)" python3 verify/lib/unsafe_audit.py \
  zenterm-hosts-view zenterm-window-shell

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
tempfile = "3"
EOF

cat > "$T/t.rs" <<'EOF'
use gpui::{App, AppContext as _, FocusHandle, Render, TestAppContext, VisualTestContext, Window, div, prelude::*};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use zenterm_config::Config;
use zenterm_cwd::HotCwdBus;
use zenterm_hosts_view::{HostsModel, HostsSection, NullBridges, VaultViewFactory};
use zenterm_secrets::MemoryStore;
use zenterm_store::Store;
use zenterm_vault::{Host, HostGroup, VaultStore};
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, HostRequest, ShellHostApi};
use zenterm_view_api::{BlockCommand, BlockHeader, BlockId, BlockSpec, HostError, view_kind};
use zenterm_window_shell::{ShellDeps, WindowStyle, open_main_window};

#[derive(Default)]
struct BroadcastLog {
    received: HashMap<BlockId, Vec<Vec<u8>>>,
    states: HashMap<BlockId, (bool, usize)>,
}

struct RecordingPane {
    focus: FocusHandle,
}
impl Render for RecordingPane {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div().track_focus(&self.focus)
    }
}
struct RecordingBlock {
    spec: BlockSpec,
    view: gpui::Entity<RecordingPane>,
    log: Rc<RefCell<BroadcastLog>>,
}
impl BlockView for RecordingBlock {
    fn kind(&self) -> &'static str {
        view_kind::TERM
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
        BlockHeader {
            title: self.spec.connection.short_label(),
            ..BlockHeader::default()
        }
    }
    fn handle_command(&self, cmd: BlockCommand, _: &mut Window, _: &mut App) -> Result<(), HostError> {
        let mut log = self.log.borrow_mut();
        match cmd {
            BlockCommand::SetBroadcast { active, peer_count } => {
                log.states.insert(self.spec.block_id.clone(), (active, peer_count));
                Ok(())
            }
            BlockCommand::ReceiveBroadcastBytes { bytes } => {
                log.received
                    .entry(self.spec.block_id.clone())
                    .or_default()
                    .push(bytes);
                Ok(())
            }
            _ => Ok(()),
        }
    }
    fn spec(&self, _: &App) -> BlockSpec {
        self.spec.clone()
    }
}
struct RecordingFactory(Rc<RefCell<BroadcastLog>>);
impl BlockViewFactory for RecordingFactory {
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
        let v = cx.new(|cx| RecordingPane {
            focus: cx.focus_handle(),
        });
        Ok(Box::new(RecordingBlock {
            spec,
            view: v,
            log: Rc::clone(&self.0),
        }))
    }
}

#[test]
fn chr_v16_broadcast_group_grid_and_workspace_templates() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("zt.db")).unwrap());
    let vault = Arc::new(VaultStore::new(Arc::clone(&store)).unwrap());
    let vid = vault.ensure_default_vault().unwrap().id;

    // Seed 3 hosts in one group for Group -> Bento Grid.
    let grp = HostGroup::new(vid, "K8s Nodes");
    vault.upsert_group(&grp).unwrap();
    for i in 1..=3 {
        let mut h = Host::new_ssh(vid, format!("node-{i}"), format!("10.0.1.{i}"));
        h.group_id = Some(grp.id);
        vault.upsert_host(&h).unwrap();
    }

    let secrets: Arc<dyn zenterm_secrets::SecretStore> = Arc::new(MemoryStore::new());
    let null = Arc::new(NullBridges);
    let log = Rc::new(RefCell::new(BroadcastLog::default()));
    let mut reg = BlockViewRegistry::new();
    reg.register(Rc::new(RecordingFactory(Rc::clone(&log))));
    reg.register(Rc::new(VaultViewFactory::snippets(
        Arc::clone(&vault),
        Arc::clone(&secrets),
        null.clone(),
        null.clone(),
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

    // 1. Open Group in Bento Grid (3 hosts -> atomic new tab with 3 panes).
    let model = HostsModel::new(
        Arc::clone(&vault),
        Arc::clone(&secrets),
        null.clone(),
        null,
        HostsSection::Snippets,
    );
    let (rows, cols, specs, title) = model.build_group_bento_grid(grp.id).unwrap();
    assert_eq!(specs.len(), 3);
    let ids: Vec<BlockId> = specs.iter().map(|s| s.block_id.clone()).collect();
    handle
        .update(&mut vcx, |s, window, cx| {
            let h = s.host();
            h.request(
                HostRequest::OpenGrid {
                    rows,
                    cols,
                    specs,
                    new_tab: true,
                    tab_title: Some(title),
                },
                window,
                cx,
            )
            .unwrap();
        })
        .unwrap();
    vcx.run_until_parked();

    // 2. Enable Broadcast across all 3 panes and send bytes from pane[0] -> delivered ONLY to pane[1] & pane[2].
    handle
        .update(&mut vcx, |s, window, cx| {
            let h = s.host();
            h.request(
                HostRequest::SetBroadcast {
                    tab_id: None,
                    blocks: ids.clone(),
                },
                window,
                cx,
            )
            .unwrap();
        })
        .unwrap();
    vcx.run_until_parked();

    handle
        .update(&mut vcx, |s, _, _| assert_eq!(s.active_broadcast_count(), 3))
        .unwrap();

    handle
        .update(&mut vcx, |s, window, cx| {
            let h = s.host();
            h.request(
                HostRequest::BroadcastBytes {
                    source_block: ids[0].clone(),
                    bytes: b"uptime\r".to_vec(),
                },
                window,
                cx,
            )
            .unwrap();
        })
        .unwrap();
    vcx.run_until_parked();

    {
        let lg = log.borrow();
        assert_eq!(lg.states.get(&ids[0]), Some(&(true, 3)));
        assert_eq!(lg.states.get(&ids[1]), Some(&(true, 3)));
        assert_eq!(lg.states.get(&ids[2]), Some(&(true, 3)));
        assert!(
            !lg.received.contains_key(&ids[0]),
            "source pane must never receive echo of its own broadcast"
        );
        assert_eq!(lg.received.get(&ids[1]), Some(&vec![b"uptime\r".to_vec()]));
        assert_eq!(lg.received.get(&ids[2]), Some(&vec![b"uptime\r".to_vec()]));
    }

    // 3. Save active tab as a Workspace Template and re-open it in a fresh tab.
    handle
        .update(&mut vcx, |s, window, cx| {
            let h = s.host();
            h.request(
                HostRequest::SaveWorkspaceTemplate {
                    name: "K8s Ops Trio".into(),
                },
                window,
                cx,
            )
            .unwrap();
        })
        .unwrap();
    vcx.run_until_parked();

    let snap = vault.snapshot().unwrap();
    let tpl = snap
        .active_templates()
        .find(|t| t.label == "K8s Ops Trio")
        .expect("template persisted in vault");
    assert_eq!(tpl.panes.len(), 3);

    let tabs_before = handle.update(&mut vcx, |s, _, _| s.query_tabs().len()).unwrap();
    handle
        .update(&mut vcx, |s, window, cx| {
            let h = s.host();
            h.request(
                HostRequest::OpenWorkspaceTemplate {
                    template_id: tpl.id.to_string(),
                },
                window,
                cx,
            )
            .unwrap();
        })
        .unwrap();
    vcx.run_until_parked();
    let tabs_after = handle.update(&mut vcx, |s, _, _| s.query_tabs().len()).unwrap();
    assert_eq!(tabs_after, tabs_before + 1, "OpenWorkspaceTemplate launches a new tab");
}
EOF

zt_blackbox chr_v16_ops_e2e "$T/deps.toml" "$T/t.rs"
zt_validate_stack
echo "PASS gate_chr_v16_ops"
