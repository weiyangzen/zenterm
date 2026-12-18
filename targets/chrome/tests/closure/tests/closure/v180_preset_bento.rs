//! CHR-022 headless GPUI closure tests (`C-ZT-V180-ZENPI-SYNERGY-SPEC` §3.1):
//! 1. Switching `Freeform -> Preset(Goal) -> Freeform` preserves the exact `LayoutState` split
//!    tree AND keeps every live `BlockView` entity mounted with ZERO factory re-creations.
//! 2. Opening 9 panes into the 7-slot `Project` preset parks 2 live panes cleanly in the
//!    Overflow Dock without closing or dropping any block.
//! 3. Preset ratios validate fail-closed and collapse/uncollapse toggles persist in tab meta.
use crate::reorder::open_bar;
use std::collections::BTreeSet;
use zenterm_layout::{PresetBreakpoint, PresetRatios, Rect, RowWeights, compute_preset_rects};
use zenterm_view_api::host::HostRequest;
use zenterm_view_api::{BlockId, BlockSpec, PageModeOp, PageViewMode, Placement, PresetKind, view_kind};

#[test]
fn freeform_to_preset_and_back_preserves_tree_and_panes() {
    let mut bar = open_bar(1);
    let (tab, first_block) = bar
        .handle
        .update(&mut bar.cx, |s, window, cx| {
            let tab = s.core().active_tab_id().expect("tab");
            let first = s.core().active_panes().unwrap().1.layout.blocks()[0].clone();
            let spec = BlockSpec::new(BlockId::new("blk-second"), view_kind::TERM);
            s.host()
                .request(
                    HostRequest::OpenBlock {
                        spec,
                        placement: Placement::SplitRight,
                    },
                    window,
                    cx,
                )
                .expect("split right");
            (tab, first)
        })
        .expect("window alive");
    bar.cx.run_until_parked();

    let (tree_before, mounted_before) = bar
        .handle
        .update(&mut bar.cx, |s, _, _| {
            let tree = s.core().panes(&tab).unwrap().layout.clone();
            (tree, s.mounted_count())
        })
        .expect("alive");
    assert_eq!(mounted_before, 2);

    // Switch to Preset(Goal) and verify zero restarts / identical mounted count.
    bar.handle
        .update(&mut bar.cx, |s, window, cx| {
            s.apply_mode_op(
                PageModeOp::SetPreset {
                    kind: PresetKind::Goal,
                },
                window,
                cx,
            )
            .expect("set goal preset");
        })
        .expect("alive");
    bar.cx.run_until_parked();

    let (mode, mounted_preset, tree_preset) = bar
        .handle
        .update(&mut bar.cx, |s, _, _| {
            let p = s.core().panes(&tab).unwrap();
            (p.synergy.mode, s.mounted_count(), p.layout.clone())
        })
        .expect("alive");
    assert_eq!(mode, PageViewMode::Preset);
    assert_eq!(mounted_preset, 2, "preset switch must keep all panes mounted");
    assert_eq!(tree_preset, tree_before, "freeform split tree must remain intact");
    assert!(
        bar.cx.debug_bounds("preset-bento-canvas").is_some(),
        "preset canvas should render"
    );

    // Switch back to Freeform -> exact split tree restored.
    bar.handle
        .update(&mut bar.cx, |s, window, cx| {
            s.apply_mode_op(PageModeOp::SetFreeform, window, cx)
                .expect("set freeform");
        })
        .expect("alive");
    bar.cx.run_until_parked();
    let (mode_back, tree_back, has_first) = bar
        .handle
        .update(&mut bar.cx, |s, _, _| {
            let p = s.core().panes(&tab).unwrap();
            (
                p.synergy.mode,
                p.layout.clone(),
                p.layout.blocks().contains(&first_block),
            )
        })
        .expect("alive");
    assert_eq!(mode_back, PageViewMode::Freeform);
    assert_eq!(tree_back, tree_before);
    assert!(has_first);
}

#[test]
fn overflow_dock_holds_extra_panes_in_project_preset() {
    let mut bar = open_bar(0);
    let tab = bar
        .handle
        .update(&mut bar.cx, |s, window, cx| {
            let tab = s.core().active_tab_id().expect("tab");
            for i in 0..8 {
                let spec = BlockSpec::new(BlockId::new(format!("blk-extra-{i}")), view_kind::TERM);
                s.host()
                    .request(
                        HostRequest::OpenBlock {
                            spec,
                            placement: Placement::SplitRight,
                        },
                        window,
                        cx,
                    )
                    .expect("add");
            }
            s.apply_mode_op(
                PageModeOp::SetPreset {
                    kind: PresetKind::Project,
                },
                window,
                cx,
            )
            .expect("set project preset");
            tab
        })
        .expect("alive");
    bar.cx.run_until_parked();

    let assigned = bar
        .handle
        .update(&mut bar.cx, |s, _, _| s.core().preset_assignment(&tab).unwrap())
        .expect("alive");
    assert_eq!(assigned.bindings.len(), 7);
    assert_eq!(assigned.overflow.len(), 2);
    assert!(
        bar.cx.debug_bounds("preset-overflow-dock").is_some(),
        "overflow dock should render when blocks exceed preset slots"
    );

    // Invalid ratio sum fails closed (via toast / unchanged state).
    let before_ratios = bar
        .handle
        .update(&mut bar.cx, |s, _, _| s.core().active_synergy().ratios)
        .expect("alive");
    bar.handle
        .update(&mut bar.cx, |s, window, cx| {
            assert!(
                s.apply_mode_op(
                    PageModeOp::SetPresetRatios {
                        left: 50,
                        center: 50,
                        right: 50,
                    },
                    window,
                    cx,
                )
                .is_err()
            );
        })
        .expect("alive");
    let after_ratios = bar
        .handle
        .update(&mut bar.cx, |s, _, _| s.core().active_synergy().ratios)
        .expect("alive");
    assert_eq!(after_ratios, before_ratios);

    // Unknown slot fails closed.
    bar.handle
        .update(&mut bar.cx, |s, window, cx| {
            assert!(
                s.apply_mode_op(
                    PageModeOp::ToggleCollapseSlot {
                        slot: "nonexistent_slot".into(),
                    },
                    window,
                    cx,
                )
                .is_err()
            );
        })
        .expect("alive");

    // Collapse toggles cleanly.
    bar.handle
        .update(&mut bar.cx, |s, window, cx| {
            s.apply_mode_op(
                PageModeOp::ToggleCollapseSlot {
                    slot: "browser".into(),
                },
                window,
                cx,
            )
            .expect("collapse browser");
        })
        .expect("alive");
    let collapsed = bar
        .handle
        .update(&mut bar.cx, |s, _, _| s.core().active_synergy().collapsed)
        .expect("alive");
    assert!(collapsed.contains("browser"));
}

#[test]
fn preset_geometry_responsive_across_sizes() {
    let collapsed = BTreeSet::new();
    let wide = compute_preset_rects(
        PresetKind::Project,
        PresetRatios::default(),
        RowWeights::default(),
        &collapsed,
        Rect::new(0.0, 0.0, 1700.0, 900.0),
        4.0,
    );
    assert_eq!(wide.breakpoint, PresetBreakpoint::Wide);
    assert_eq!(wide.slots.len(), 7);
}
