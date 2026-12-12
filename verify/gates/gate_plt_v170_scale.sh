#!/usr/bin/env bash
# PLT-018 oracle: Extreme-Scale Platform Core (zenterm-config [scale] + safe rustix RLIMIT_NOFILE,
# zenterm-view-api BlockView::set_visible, zenterm-store PRAGMAs + batch order/block helpers,
# zenterm-layout O(N) iterative traversals on 1,000-deep split chains + MAX_GRID_BLOCKS=256).
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

zt_crate_checks zenterm-config zenterm-view-api zenterm-store zenterm-layout
zt_step "unsafe audit (platform scale crates)" python3 verify/lib/unsafe_audit.py zenterm-config zenterm-view-api zenterm-store zenterm-layout

T="$(mktemp -d /tmp/ztplt170.XXXX)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-config = { path = "@ROOT@/platform/crates/zenterm-config" }
zenterm-store = { path = "@ROOT@/platform/crates/zenterm-store" }
zenterm-core = { path = "@ROOT@/platform/crates/zenterm-core" }
zenterm-layout = { path = "@ROOT@/platform/crates/zenterm-layout" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
tempfile = "3"
toml = "1"
EOF

cat > "$T/t.rs" <<'EOF'
use std::time::Instant;
use zenterm_config::{ScaleSettings, Settings, raise_nofile_limit};
use zenterm_core::{AccentToken, Block, ConnectionRef, Tab, TabKind, Workspace};
use zenterm_layout::{
    Axis, BlockId, Direction, GridOptions, LayoutAction, LayoutNode, LayoutState, MAX_GRID_BLOCKS,
    Rect, optimize_grid_dims,
};
use zenterm_store::Store;

#[test]
fn scale_settings_defaults_and_validation() {
    let s: Settings = toml::from_str("").unwrap();
    assert_eq!(s.scale, ScaleSettings::default());
    assert_eq!(s.scale.max_workspaces, 512);
    assert_eq!(s.scale.max_tabs_per_workspace, 512);
    assert_eq!(s.scale.max_blocks_per_tab, 256);
    assert_eq!(s.scale.max_mounted_panes, 48);
    assert_eq!(s.scale.max_visible_tiles, 36);
    assert_eq!(s.scale.vt_ring_bytes, 512 * 1024);
    assert_eq!(s.scale.job_ring_bytes, 512 * 1024);
    assert_eq!(s.scale.nofile_limit, 65_536);
    s.validate().unwrap();

    // Custom TOML override works and rejects invalid / unknown keys.
    let custom: Settings = toml::from_str(
        "[scale]\nmax_workspaces = 1024\nmax_mounted_panes = 64\nmax_visible_tiles = 24\n",
    )
    .unwrap();
    custom.validate().unwrap();
    assert_eq!(custom.scale.max_workspaces, 1024);
    assert_eq!(custom.scale.max_mounted_panes, 64);
    assert_eq!(custom.scale.max_visible_tiles, 24);
    assert!(toml::from_str::<Settings>("[scale]\nbogus = 1\n").is_err());

    let mut bad = Settings::default();
    bad.scale.max_mounted_panes = 0;
    assert!(bad.validate().is_err());

    let rep = raise_nofile_limit(s.scale.nofile_limit);
    #[cfg(unix)]
    assert!(rep.after_soft.unwrap_or(0) >= 1024, "nofile report: {rep:?}");
}

#[test]
fn store_batch_orders_and_existing_block_ids_at_scale() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("scale.db")).unwrap();

    let mut ws_updates = Vec::new();
    let mut tab_updates = Vec::new();
    let mut block_ids = Vec::new();

    for w in 0..32 {
        let mut ws = Workspace::new(format!("/ws/{w}"), ConnectionRef::Local, AccentToken::Cobalt);
        ws.order = (32 - w) as i64;
        store.put_workspace(&ws).unwrap();
        ws_updates.push((ws.id.clone(), w as i64));
        for t in 0..8 {
            let mut tab = Tab::new(
                ws.id.clone(),
                if t == 0 { TabKind::Main } else { TabKind::TermTab },
                format!("p{t}"),
                format!("/ws/{w}"),
            );
            tab.order = (8 - t) as i64;
            store.put_tab(&tab).unwrap();
            tab_updates.push((tab.id.clone(), t as i64));
            if w == 0 && t == 0 {
                for _ in 0..600 {
                    let b = Block::new(tab.id.clone(), "term");
                    store.put_block(&b).unwrap();
                    block_ids.push(b.id);
                }
            }
        }
    }

    store.batch_update_workspace_orders(&ws_updates).unwrap();
    store.batch_update_tab_orders(&tab_updates).unwrap();
    let counts = store.count_tabs_by_workspace().unwrap();
    assert_eq!(counts.len(), 32);
    assert!(counts.values().all(|&n| n == 8));

    let mut probe = block_ids.clone();
    probe.push(zenterm_core::BlockId::new("blk-missing-1"));
    probe.push(zenterm_core::BlockId::new("blk-missing-2"));
    let present = store.existing_block_ids(&probe).unwrap();
    assert_eq!(present.len(), 600);
    assert!(!present.contains(&zenterm_core::BlockId::new("blk-missing-1")));
}

#[test]
fn layout_1000_deep_chain_is_iterative_and_linear_time() {
    assert_eq!(MAX_GRID_BLOCKS, 256);
    // Build a 1,000-deep unbalanced right-leaning split chain directly.
    let mut node = LayoutNode::Leaf {
        id: 0,
        block: BlockId::from("b0"),
    };
    let mut next_id = 1u64;
    for i in 1..1000 {
        let leaf = LayoutNode::Leaf {
            id: next_id,
            block: BlockId::from(format!("b{i}")),
        };
        next_id += 1;
        let split_id = next_id;
        next_id += 1;
        node = LayoutNode::Split {
            id: split_id,
            axis: Axis::Horizontal,
            ratio: 0.5,
            first: Box::new(leaf),
            second: Box::new(node),
        };
    }
    let mut st = LayoutState {
        root: Some(node),
        focus_stack: vec![BlockId::from("b0")],
        magnified: None,
        ephemeral: None,
        next_node_id: next_id,
    };
    st.validate().unwrap();
    let bounds = Rect::new(0.0, 0.0, 2000.0, 1200.0);

    let t0 = Instant::now();
    let rects = st.compute_rects(bounds, 4.0);
    let divs = st.dividers(bounds, 4.0);
    st.apply(&LayoutAction::Balance { node: None }).unwrap();
    let snap = st.snapshot(bounds, 4.0);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1e3;

    assert_eq!(rects.len(), 1000);
    assert_eq!(divs.len(), 999);
    assert!(snap.root.is_some());
    assert!(
        elapsed_ms < 250.0,
        "1000-deep chain ops must be linear and fast, took {elapsed_ms:.1} ms"
    );

    // 206-block dense grid planning works cleanly.
    let plan = optimize_grid_dims(206, (1920.0, 1080.0), (7.8, 16.0), GridOptions::default());
    assert!(usize::from(plan.rows) * usize::from(plan.cols) >= 206);
    // Non-regression on canonical 12-pane ultrawide plan.
    let ultra = optimize_grid_dims(12, (3440.0, 1440.0), (7.8, 16.0), GridOptions::default());
    assert_eq!((ultra.rows, ultra.cols), (2, 6));

    // Also verify Add works cleanly without recursion blowup.
    let mut small = LayoutState::new();
    small
        .apply(&LayoutAction::Add {
            block: BlockId::from("x"),
            target: None,
            dir: Direction::Right,
        })
        .unwrap();
    assert_eq!(small.blocks().len(), 1);
}
EOF

zt_blackbox plt_v170_scale "$T/deps.toml" "$T/t.rs"
zt_validate_stack
echo "PASS gate_plt_v170_scale"
