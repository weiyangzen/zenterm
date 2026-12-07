#!/usr/bin/env bash
# PLT-012 oracle: agentic layout CRUD, root-split, atomic bento grid, pure optimal geometry
# solver, LayoutSnapshot export, view-api contract, and sync UDS zt.exec reply (V14 §2.1).
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

zt_crate_checks zenterm-view-api zenterm-layout zenterm-srv
zt_step "unsafe audit (platform)" python3 verify/lib/unsafe_audit.py zenterm-view-api zenterm-layout zenterm-srv

T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-layout = { path = "@ROOT@/platform/crates/zenterm-layout" }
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
use zenterm_layout::{
    BlockId, Direction, GridOptions, LayoutAction, LayoutState, Rect, optimize_grid_dims,
};
use zenterm_rpc::RpcClient;
use zenterm_secrets::MemoryStore;
use zenterm_srv::{Server, ServerConfig, StartOptions};
use zenterm_view_api::Placement;

#[test]
fn atomic_2x6_grid_and_root_down_and_optimal_solver() {
    let blocks: Vec<BlockId> = (1..=12).map(|i| BlockId::from(format!("b{i}"))).collect();
    let mut st = LayoutState::new();
    st.apply(&LayoutAction::TileGrid {
        blocks: blocks.clone(),
        rows: 2,
        cols: 6,
    })
    .unwrap();
    let bounds = Rect::new(0.0, 0.0, 3440.0, 1440.0);
    let rects = st.compute_rects(bounds, 4.0);
    assert_eq!(rects.len(), 12);
    let w_min = rects.iter().map(|(_, r)| r.w).fold(f32::MAX, f32::min);
    let w_max = rects.iter().map(|(_, r)| r.w).fold(0.0f32, f32::max);
    let h_min = rects.iter().map(|(_, r)| r.h).fold(f32::MAX, f32::min);
    let h_max = rects.iter().map(|(_, r)| r.h).fold(0.0f32, f32::max);
    assert!(w_max - w_min <= 1.0 && h_max - h_min <= 1.0);

    // 1x6 + AddRoot(Down) yields a full-width bottom row.
    let mut row = LayoutState::new();
    row.apply(&LayoutAction::TileGrid {
        blocks: blocks[..6].to_vec(),
        rows: 1,
        cols: 6,
    })
    .unwrap();
    let b7 = BlockId::from("b7");
    row.apply(&LayoutAction::AddRoot {
        block: b7.clone(),
        dir: Direction::Down,
    })
    .unwrap();
    let r7 = row.compute_rects(bounds, 4.0).into_iter().find(|(id, _)| id == &b7).unwrap().1;
    assert!((r7.w - bounds.w).abs() <= 1.0);

    // Pure optimal geometry solver.
    let p_ultra = optimize_grid_dims(12, (3440.0, 1440.0), (7.8, 16.0), GridOptions::default());
    assert_eq!((p_ultra.rows, p_ultra.cols), (2, 6));
    let p_fhd = optimize_grid_dims(12, (1920.0, 1080.0), (7.8, 16.0), GridOptions::default());
    assert_eq!((p_fhd.rows, p_fhd.cols), (3, 4));

    // Placement enum carries root splits.
    assert_ne!(Placement::SplitRootDown, Placement::SplitRootRight);
    let snap = st.snapshot(bounds, 4.0);
    assert!(snap.root.is_some());
}

#[test]
fn sync_uds_zt_exec_round_trip() {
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
    srv.set_zt_handler(Arc::new(|verb, _| {
        Ok(json!({ "verb": verb, "block_id": "blk-1", "tab_id": "tab-1" }))
    }));
    let mut client = RpcClient::connect(srv.socket_path()).unwrap();
    let reply = client
        .call("zt.exec", json!({ "verb": "grid", "rows": 2, "cols": 6 }))
        .unwrap();
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["block_id"], "blk-1");
    assert_eq!(reply["tab_id"], "tab-1");
    srv.shutdown();
}
EOF
zt_blackbox plt_agentic_layout "$T/deps.toml" "$T/t.rs"
zt_step "non-regression gate_plt_bento" bash verify/gates/gate_plt_bento.sh
zt_validate_stack
echo "PASS gate_plt_agentic_layout"
