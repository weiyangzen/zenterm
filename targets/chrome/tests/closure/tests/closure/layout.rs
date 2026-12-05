//! Split / magnify / focus-stack invariance through the window shell's headless state,
//! cross-checked against a pure `zenterm-layout` replay of the same actions.
use crate::open_new;
use zenterm_chrome_closure::memory_store;
use zenterm_core::new_id;
use zenterm_cwd::HotCwdBus;
use zenterm_layout::{Direction, LayoutAction, LayoutState, Rect};
use zenterm_view_api::{BlockId, BlockSpec, Placement, view_kind};
use zenterm_window_shell::ShellCore;
use zenterm_workspace_model::WorkspaceModel;

const BOUNDS: Rect = Rect {
    x: 0.0,
    y: 64.0,
    w: 1216.0,
    h: 736.0,
};
const GAP: f32 = 4.0;

fn split(core: &mut ShellCore, kind: &str, placement: Placement) -> BlockId {
    let tab = core.active_tab_id().expect("active tab");
    let spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), kind);
    let id = spec.block_id.clone();
    core.add_block(&tab, spec, placement).expect("add block");
    id
}

fn layout(core: &ShellCore) -> LayoutState {
    core.active_panes().expect("panes").1.layout.clone()
}

/// Pane rects tile the bounds: inside them, pairwise disjoint.
fn assert_tiles(rects: &[(BlockId, Rect)]) {
    let eps = 0.01;
    for (i, (a, ra)) in rects.iter().enumerate() {
        assert!(ra.w > 0.0 && ra.h > 0.0, "{a} is empty");
        assert!(
            ra.x >= BOUNDS.x - eps
                && ra.y >= BOUNDS.y - eps
                && ra.x + ra.w <= BOUNDS.x + BOUNDS.w + eps
                && ra.y + ra.h <= BOUNDS.y + BOUNDS.h + eps,
            "{a} escapes the bounds: {ra:?}"
        );
        for (b, rb) in &rects[i + 1..] {
            let overlap_w = (ra.x + ra.w).min(rb.x + rb.w) - ra.x.max(rb.x);
            let overlap_h = (ra.y + ra.h).min(rb.y + rb.h) - ra.y.max(rb.y);
            assert!(overlap_w <= eps || overlap_h <= eps, "{a} overlaps {b}");
        }
    }
}

/// Apply `x` to the mirror layout.
fn act(m: &mut LayoutState, x: LayoutAction) {
    m.apply(&x).expect("mirror action");
}

#[test]
fn split_magnify_focus_stack_invariance() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = memory_store();
    let mut model = WorkspaceModel::load(store.clone()).expect("load");
    open_new(&mut model, dir.path());
    let mut core = ShellCore::new(model, HotCwdBus::new("/home/closure"), view_kind::TERM);
    core.refresh().expect("refresh");

    // Build a 4-pane split through the shell, mirroring each step on a pure layout.
    let a = core.focused().expect("default pane");
    let mut mirror = LayoutState::new();
    act(
        &mut mirror,
        LayoutAction::Insert {
            block: a.clone(),
            target: None,
            dir: Direction::Right,
        },
    );
    let b = split(&mut core, view_kind::FILES, Placement::SplitRight);
    act(
        &mut mirror,
        LayoutAction::Insert {
            block: b.clone(),
            target: None,
            dir: Direction::Right,
        },
    );
    let c = split(&mut core, view_kind::TERM, Placement::SplitDown);
    act(
        &mut mirror,
        LayoutAction::Insert {
            block: c.clone(),
            target: None,
            dir: Direction::Down,
        },
    );
    let d = split(&mut core, view_kind::SYSINFO, Placement::SplitRight);
    act(
        &mut mirror,
        LayoutAction::Insert {
            block: d.clone(),
            target: None,
            dir: Direction::Right,
        },
    );
    for x in [&a, &c] {
        core.focus(x).expect("focus");
        act(&mut mirror, LayoutAction::Focus { block: x.clone() });
    }
    assert_eq!(
        layout(&core),
        mirror,
        "shell layout == pure zenterm-layout replay"
    );
    assert_eq!(
        layout(&core).focus_stack,
        [c.clone(), a.clone(), d.clone(), b.clone()]
    );
    assert_eq!(
        core.bus().state().focused(),
        Some(&c),
        "focus reaches the hot-CWD bus"
    );
    let tiled = core.rects(BOUNDS, GAP);
    assert_eq!(tiled.len(), 4);
    assert_tiles(&tiled);

    // Magnify each pane in turn: while magnified only it is shown (filling the bounds);
    // un-magnifying restores tree, focus stack and rects exactly.
    for x in [&a, &b, &c, &d] {
        core.focus(x).expect("focus");
        let before = layout(&core);
        let rects_before = core.rects(BOUNDS, GAP);
        assert!(core.toggle_magnify().expect("magnify"));
        let on = layout(&core);
        assert_eq!(on.magnified.as_ref(), Some(x));
        assert_eq!(
            on.focus_stack, before.focus_stack,
            "magnify keeps the focus stack"
        );
        assert_eq!(on.blocks(), before.blocks(), "magnify keeps the tree");
        on.validate().expect("valid while magnified");
        assert_eq!(core.rects(BOUNDS, GAP), vec![(x.clone(), BOUNDS)]);
        assert_eq!(core.focused().as_ref(), Some(x));

        // A reload while magnified restores the magnified state.
        let reloaded = WorkspaceModel::load(store.clone()).expect("reload");
        let mut again = ShellCore::new(reloaded, HotCwdBus::new("/h"), view_kind::TERM);
        again.refresh().expect("refresh");
        assert_eq!(layout(&again), on);

        assert!(!core.toggle_magnify().expect("un-magnify"));
        assert_eq!(layout(&core), before, "magnify on/off is an identity");
        assert_eq!(core.rects(BOUNDS, GAP), rects_before);

        // The same holds for the pure layout.
        let mut pure = before.clone();
        let toggle = LayoutAction::ToggleMagnify { block: x.clone() };
        pure.apply(&toggle).expect("pure magnify");
        assert_eq!(pure.compute_rects(BOUNDS, GAP), vec![(x.clone(), BOUNDS)]);
        pure.apply(&toggle).expect("pure un-magnify");
        assert_eq!(pure, before);
    }

    // Closing the focused pane hands focus to the next MRU entry; the rest still tiles.
    core.focus(&b).expect("focus b");
    core.focus(&d).expect("focus d");
    let stack = layout(&core).focus_stack;
    assert_eq!(stack[..2], [d.clone(), b.clone()]);
    core.close_block(&d).expect("close d");
    let after = layout(&core);
    assert_eq!(after.focus_stack, stack[1..], "MRU order survives a close");
    assert_eq!(core.focused().as_ref(), Some(&b));
    assert_eq!(core.bus().state().focused(), Some(&b));
    let rects = core.rects(BOUNDS, GAP);
    assert_eq!(rects.len(), 3);
    assert_tiles(&rects);

    // Directional focus and swaps never disturb the set of blocks or the invariants.
    let blocks: std::collections::BTreeSet<BlockId> = after.blocks().into_iter().collect();
    let tab = core.active_tab_id().expect("tab");
    for dir in [Direction::Left, Direction::Down, Direction::Right, Direction::Up] {
        core.apply(&tab, &LayoutAction::FocusDirection { dir })
            .expect("focus dir");
        let l = layout(&core);
        l.validate().expect("valid");
        assert_eq!(
            l.blocks().into_iter().collect::<std::collections::BTreeSet<_>>(),
            blocks
        );
        assert_eq!(l.focus_stack.len(), blocks.len());
    }
    core.apply(
        &tab,
        &LayoutAction::Swap {
            a: a.clone(),
            b: c.clone(),
        },
    )
    .expect("swap");
    let swapped = layout(&core);
    swapped.validate().expect("valid after swap");
    assert_eq!(swapped.focus_stack.len(), blocks.len());
    assert_tiles(&core.rects(BOUNDS, GAP));
}
