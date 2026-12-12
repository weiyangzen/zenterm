#!/usr/bin/env bash
# CHR-017 oracle: Extreme-scale lazy WorkspaceModel (512x512 ModelLimits, O(1) lazy startup load,
# O(N) ordering + batched SQLite writes, CHR-001 64x32 legacy non-regression) & viewport-virtualized
# TwoLayerTabBar (L1/L2 overscan culling, TextCache half-eviction, zero steady-state HashMap churn).
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

zt_crate_checks zenterm-workspace-model zenterm-two-layer-tabbar
zt_step "unsafe audit (chrome model + tabbar)" python3 verify/lib/unsafe_audit.py zenterm-workspace-model zenterm-two-layer-tabbar

grep -q "TAB_OVERSCAN_PX" targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l1.rs \
  || zt_fail "L1 tabbar must cull off-viewport tabs using TAB_OVERSCAN_PX"
grep -q "TAB_OVERSCAN_PX" targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l2.rs \
  || zt_fail "L2 tabbar must cull off-viewport tabs using TAB_OVERSCAN_PX"
grep -q "CACHE_CAP: usize = 16_384" targets/chrome/crates/zenterm-two-layer-tabbar/src/view/text.rs \
  || zt_fail "TextCache cap must be raised to 16_384"
zt_ok "static CHR-017 virtualization & cache invariants"

T="$(mktemp -d /tmp/ztchr170m.XXXX)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-workspace-model = { path = "@ROOT@/targets/chrome/crates/zenterm-workspace-model" }
zenterm-store = { path = "@ROOT@/platform/crates/zenterm-store" }
zenterm-core = { path = "@ROOT@/platform/crates/zenterm-core" }
tempfile = "3"
EOF

cat > "$T/t.rs" <<'EOF'
use std::sync::Arc;
use std::time::Instant;
use zenterm_core::{AccentToken, ConnectionRef, Tab, TabId, TabKind, Workspace, WorkspaceId};
use zenterm_store::Store;
use zenterm_workspace_model::{
    DEFAULT_SCALE_MAX_TABS_PER_WORKSPACE, DEFAULT_SCALE_MAX_WORKSPACES, MAX_WORKSPACES, ModelLimits,
    OpenOutcome, WorkspaceModel,
};

#[test]
fn lazy_load_300x300_is_fast_and_hydrates_only_active_workspace() {
    assert_eq!(MAX_WORKSPACES, 64, "legacy CHR-001 constant preserved");
    assert_eq!(DEFAULT_SCALE_MAX_WORKSPACES, 512);
    assert_eq!(DEFAULT_SCALE_MAX_TABS_PER_WORKSPACE, 512);

    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("scale.db")).unwrap());
    let mut win = store.get_window().unwrap();

    // Seed 256 L1 workspaces x 64 L2 tabs (= 16,384 tabs) in SQLite.
    for w in 0..256usize {
        let mut ws = Workspace::new(
            format!("/scale/ws-{w}"),
            ConnectionRef::Ssh {
                user: Some("ops".into()),
                host: format!("node-{w}.internal"),
                port: None,
            },
            AccentToken::nth(w),
        );
        ws.id = WorkspaceId::new(format!("ws-{w}"));
        ws.order = w as i64;
        ws.tab_order = (0..64).map(|t| TabId::new(format!("tab-{w}-{t}"))).collect();
        ws.active_tab = ws.tab_order.first().cloned();
        store.put_workspace(&ws).unwrap();
        for (t, tid) in ws.tab_order.iter().enumerate() {
            let mut tab = Tab::new(
                ws.id.clone(),
                if t == 0 { TabKind::Main } else { TabKind::TermTab },
                if t == 0 { "main".into() } else { format!("p{t}") },
                ws.root_path.clone(),
            );
            tab.id = tid.clone();
            tab.order = t as i64;
            store.put_tab(&tab).unwrap();
        }
        win.workspace_order.push(ws.id);
    }
    win.active_workspace = Some(WorkspaceId::new("ws-0"));
    store.put_window(&win).unwrap();

    let t0 = Instant::now();
    let mut model = WorkspaceModel::load_with_limits(store.clone(), ModelLimits::scale_default()).unwrap();
    let load_ms = t0.elapsed().as_secs_f64() * 1e3;

    assert_eq!(model.workspace_count(), 256);
    assert_eq!(
        model.loaded_workspace_tab_count(),
        1,
        "startup MUST hydrate ONLY the active workspace's tabs (lazy loading)"
    );
    assert!(
        load_ms < 250.0,
        "256-workspace lazy load took {load_ms:.1} ms (expected < 250 ms)"
    );
    assert_eq!(model.tabs(&WorkspaceId::new("ws-0")).len(), 64);
    assert_eq!(model.tab_count(&WorkspaceId::new("ws-200")), 64);
    // Reading tab_count on an inactive workspace must NOT hydrate it.
    assert_eq!(model.loaded_workspace_tab_count(), 1);

    // Activating an inactive workspace hydrates ONLY that workspace on demand.
    model.activate(&WorkspaceId::new("ws-200")).unwrap();
    assert_eq!(model.loaded_workspace_tab_count(), 2);
    assert_eq!(model.tabs(&WorkspaceId::new("ws-200")).len(), 64);

    // Scale limits allow creating > 64 workspaces and > 32 tabs per workspace.
    let new_tab = model.new_term_tab(&WorkspaceId::new("ws-200")).unwrap();
    assert_eq!(model.tabs(&WorkspaceId::new("ws-200")).len(), 65);
    assert_eq!(model.active_tab(&WorkspaceId::new("ws-200")).unwrap().id, new_tab);

    let extra_ws = model
        .open_folder(
            std::path::Path::new("/scale/ws-extra"),
            ConnectionRef::Ssh {
                user: Some("ops".into()),
                host: "extra.internal".into(),
                port: None,
            },
        )
        .unwrap();
    assert!(matches!(extra_ws, OpenOutcome::Opened(_)));
    assert_eq!(model.workspace_count(), 257);
}
EOF

zt_blackbox chr_v170_model_tabbar "$T/deps.toml" "$T/t.rs"
zt_step "non-regression gate_chr_workspace_model" bash verify/gates/gate_chr_workspace_model.sh
zt_validate_stack
echo "PASS gate_chr_v170_model_tabbar"
