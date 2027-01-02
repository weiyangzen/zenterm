//! CHR-026 headless GPUI closure tests (`C-ZT-V184-SPEC`, `DEC-20`, `DEC-21`, `DEC-22`):
//! 1. TAB (L1) & PAGE (L2) pin, non-destructive push-to-back, and same-tier mouse drag reorder.
//! 2. Pane AGY-style pin, same-tier drag enforcement, per-PAGE minimize/restore dock,
//!    and one-click pinned-first Optimize Layout excluding minimized panes (zero PTY restart).
//! 3. Self-maintained global `#N` grid numbers and right-rail `Call for Grid` drawer moving
//!    grids across PAGEs & TABs (including minimized grids) with zero PTY restart.
#![forbid(unsafe_code)]

use crate::open_new;
use gpui::{
    AnyView, App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    Modifiers, MouseButton, Render, Styled, TestAppContext, VisualTestContext, Window, WindowHandle, div,
    point, px,
};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use zenterm_chrome_closure::memory_store;
use zenterm_config::Config;
use zenterm_core::WorkspaceId;
use zenterm_cwd::HotCwdBus;
use zenterm_two_layer_tabbar::TabBarEvent;
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, ShellHostApi};
use zenterm_view_api::{BlockHeader, BlockId, BlockSpec, BlockStatus, Placement, TabControl, WorkspaceControl, view_kind};
use zenterm_window_shell::{ShellDeps, WindowShell, WindowStyle, open_main_window};
use zenterm_workspace_model::WorkspaceModel;

#[derive(Default)]
struct LifecycleLog {
    creates: HashMap<BlockId, usize>,
    visible: HashMap<BlockId, bool>,
}

struct CountingPane {
    focus: FocusHandle,
}
impl Focusable for CountingPane {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for CountingPane {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().track_focus(&self.focus)
    }
}

struct CountingTerm {
    pane: Entity<CountingPane>,
    spec: BlockSpec,
    log: Arc<Mutex<LifecycleLog>>,
}
impl BlockView for CountingTerm {
    fn kind(&self) -> &'static str {
        view_kind::TERM
    }
    fn block_id(&self) -> &BlockId {
        &self.spec.block_id
    }
    fn view(&self) -> AnyView {
        self.pane.clone().into()
    }
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.pane.read(cx).focus.clone()
    }
    fn header(&self, _cx: &App) -> BlockHeader {
        BlockHeader {
            title: format!("term-{}", self.spec.block_id),
            location: self.spec.cwd.clone(),
            status: BlockStatus::Idle,
            badge: None,
        }
    }
    fn set_visible(&self, visible: bool, _cx: &mut App) {
        self.log
            .lock()
            .expect("log lock")
            .visible
            .insert(self.spec.block_id.clone(), visible);
    }
    fn spec(&self, _cx: &App) -> BlockSpec {
        self.spec.clone()
    }
}

struct CountingFactory {
    log: Arc<Mutex<LifecycleLog>>,
}
impl BlockViewFactory for CountingFactory {
    fn kind(&self) -> &'static str {
        view_kind::TERM
    }
    fn create(
        &self,
        spec: BlockSpec,
        _host: Rc<dyn ShellHostApi>,
        _window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>> {
        *self
            .log
            .lock()
            .expect("log lock")
            .creates
            .entry(spec.block_id.clone())
            .or_insert(0) += 1;
        let pane = cx.new(|cx| CountingPane {
            focus: cx.focus_handle(),
        });
        Ok(Box::new(CountingTerm {
            pane,
            spec,
            log: self.log.clone(),
        }))
    }
}

struct Harness {
    cx: VisualTestContext,
    handle: WindowHandle<WindowShell>,
    workspaces: Vec<WorkspaceId>,
    log: Arc<Mutex<LifecycleLog>>,
    _dirs: Vec<tempfile::TempDir>,
}

fn open_harness(workspace_count: usize, pages_per_first_ws: usize) -> Harness {
    let store = memory_store();
    let dirs: Vec<_> = (0..workspace_count)
        .map(|_| tempfile::tempdir().expect("tempdir"))
        .collect();
    let workspaces: Vec<WorkspaceId> = {
        let mut model = WorkspaceModel::load(store.clone()).expect("load");
        let ids: Vec<_> = dirs.iter().map(|d| open_new(&mut model, d.path())).collect();
        for _ in 0..pages_per_first_ws {
            model.new_term_tab(&ids[0]).expect("page");
        }
        model.activate(&ids[0]).expect("activate ws0");
        let main = model.tabs(&ids[0])[0].id.clone();
        model.activate_tab(&main).expect("activate main");
        ids
    };
    let log = Arc::new(Mutex::new(LifecycleLog::default()));
    let mut registry = BlockViewRegistry::new();
    registry.register(Rc::new(CountingFactory { log: log.clone() }));
    let mut cx = TestAppContext::single();
    let mut cfg = Config::default();
    cfg.settings.reduce_motion = Some(true);
    let mut deps = ShellDeps::new(
        store,
        HotCwdBus::new("/home/closure"),
        registry,
        cfg,
    );
    deps.style = WindowStyle {
        size: (1280.0, 800.0),
        opaque: true,
        ignore_hover: false,
        ..WindowStyle::default()
    };
    let handle = cx.update(|cx| open_main_window(cx, deps)).expect("open window");
    cx.run_until_parked();
    let vcx = VisualTestContext::from_window(handle.into(), &cx);
    vcx.run_until_parked();
    Harness {
        cx: vcx,
        handle,
        workspaces,
        log,
        _dirs: dirs,
    }
}

fn click_selector(cx: &mut VisualTestContext, sel: &str) {
    let leaked: &'static str = Box::leak(sel.to_owned().into_boxed_str());
    let bounds = cx
        .debug_bounds(leaked)
        .unwrap_or_else(|| panic!("expected debug_bounds({sel:?})"));
    let center = bounds.center();
    cx.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(center, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

#[test]
fn tab_and_page_pin_push_to_back_and_same_tier_mouse_drag() {
    let mut h = open_harness(4, 3);
    let ws = h.workspaces.clone();

    // Pin TAB 2 and TAB 3 -> [ws[2](P), ws[3](P), ws[0], ws[1]].
    h.handle
        .update(&mut h.cx, |shell, window, cx| {
            shell
                .exec_workspace_op(
                    WorkspaceControl::Pin {
                        workspace_id: ws[2].clone(),
                        pinned: true,
                    },
                    window,
                    cx,
                )
                .expect("pin ws2");
            shell
                .exec_workspace_op(
                    WorkspaceControl::Pin {
                        workspace_id: ws[3].clone(),
                        pinned: true,
                    },
                    window,
                    cx,
                )
                .expect("pin ws3");
        })
        .expect("update");
    h.cx.run_until_parked();

    let order = |h: &mut Harness| -> Vec<WorkspaceId> {
        h.handle
            .read_with(&h.cx, |s, _| {
                s.core().model().workspaces().into_iter().map(|w| w.id).collect()
            })
            .expect("read")
    };
    assert_eq!(order(&mut h), vec![ws[2].clone(), ws[3].clone(), ws[0].clone(), ws[1].clone()]);
    assert!(h.cx.debug_bounds("l1-pin-0").is_some(), "pinned TAB 0 renders pin icon");
    assert!(h.cx.debug_bounds("l1-pin-1").is_some(), "pinned TAB 1 renders pin icon");
    assert!(h.cx.debug_bounds("l1-pin-2").is_none(), "normal TAB 2 has no pin icon");

    // Drag pinned TAB 0 far to the right: swaps with pinned TAB 1, NEVER enters normal tier.
    let from = h.cx.debug_bounds("l1-tab-0").expect("l1-tab-0").center();
    h.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    h.cx.run_until_parked();
    for step in 1..=10 {
        let p = point(from.x + px(700.0 * step as f32 / 10.0), from.y);
        h.cx.simulate_mouse_move(p, MouseButton::Left, Modifiers::none());
        h.cx.run_until_parked();
    }
    h.cx.simulate_mouse_up(
        point(from.x + px(700.0), from.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    h.cx.run_until_parked();
    assert_eq!(
        order(&mut h),
        vec![ws[3].clone(), ws[2].clone(), ws[0].clone(), ws[1].clone()],
        "dragging pinned TAB swaps within pinned tier only"
    );

    // Drag normal TAB 3 far left: swaps with normal TAB 2, NEVER crosses into pinned tier.
    let from_n = h.cx.debug_bounds("l1-tab-3").expect("l1-tab-3").center();
    h.cx.simulate_mouse_down(from_n, MouseButton::Left, Modifiers::none());
    h.cx.run_until_parked();
    for step in 1..=10 {
        let p = point(from_n.x - px(600.0 * step as f32 / 10.0), from_n.y);
        h.cx.simulate_mouse_move(p, MouseButton::Left, Modifiers::none());
        h.cx.run_until_parked();
    }
    h.cx.simulate_mouse_up(
        point(from_n.x - px(600.0), from_n.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    h.cx.run_until_parked();
    assert_eq!(
        order(&mut h),
        vec![ws[3].clone(), ws[2].clone(), ws[1].clone(), ws[0].clone()],
        "dragging normal TAB swaps within normal tier only"
    );

    // Push pinned TAB ws[3] to back: unpins and moves to the end non-destructively.
    h.handle
        .update(&mut h.cx, |shell, window, cx| {
            shell
                .exec_workspace_op(
                    WorkspaceControl::SendToBack {
                        workspace_id: ws[3].clone(),
                    },
                    window,
                    cx,
                )
                .expect("back ws3");
        })
        .expect("update");
    h.cx.run_until_parked();
    assert_eq!(
        order(&mut h),
        vec![ws[2].clone(), ws[1].clone(), ws[0].clone(), ws[3].clone()]
    );

    // Activate ws[0] (which has Main + 3 TermTabs) and test PAGE pin / push-to-back / same-tier drag.
    let tabs0: Vec<_> = h
        .handle
        .update(&mut h.cx, |shell, window, cx| {
            shell.tabbar().update(cx, |_, cx| {
                cx.emit(TabBarEvent::SelectWorkspace(ws[0].clone()));
            });
            let _ = window;
            shell.core().model().tabs(&ws[0]).into_iter().map(|t| t.id).collect()
        })
        .expect("tabs");
    h.cx.run_until_parked();
    assert_eq!(tabs0.len(), 4);

    h.handle
        .update(&mut h.cx, |shell, window, cx| {
            shell
                .exec_tab_op(
                    TabControl::Pin {
                        tab_id: tabs0[2].clone(),
                        pinned: true,
                    },
                    window,
                    cx,
                )
                .expect("pin page 2");
            shell
                .exec_tab_op(
                    TabControl::Pin {
                        tab_id: tabs0[3].clone(),
                        pinned: true,
                    },
                    window,
                    cx,
                )
                .expect("pin page 3");
        })
        .expect("pin pages");
    h.cx.run_until_parked();

    let page_order = |h: &mut Harness| {
        h.handle
            .read_with(&h.cx, |s, _| {
                s.core().model().tabs(&ws[0]).into_iter().map(|t| t.id).collect::<Vec<_>>()
            })
            .expect("read pages")
    };
    // Pinning pages 2 & 3 moves them to the front (the first page is NOT force-locked).
    assert_eq!(
        page_order(&mut h),
        vec![tabs0[2].clone(), tabs0[3].clone(), tabs0[0].clone(), tabs0[1].clone()]
    );
    assert!(h.cx.debug_bounds("l2-pin-0").is_some());
    assert!(h.cx.debug_bounds("l2-pin-1").is_some());
    assert!(h.cx.debug_bounds("l2-pin-2").is_none());

    // Drag pinned PAGE 0 far right -> swaps with pinned PAGE 1, never passes into normal tier.
    let p_from = h.cx.debug_bounds("l2-tab-0").expect("l2-tab-0").center();
    h.cx.simulate_mouse_down(p_from, MouseButton::Left, Modifiers::none());
    h.cx.run_until_parked();
    for step in 1..=10 {
        let p = point(p_from.x + px(500.0 * step as f32 / 10.0), p_from.y);
        h.cx.simulate_mouse_move(p, MouseButton::Left, Modifiers::none());
        h.cx.run_until_parked();
    }
    h.cx.simulate_mouse_up(
        point(p_from.x + px(500.0), p_from.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    h.cx.run_until_parked();
    assert_eq!(
        page_order(&mut h),
        vec![tabs0[3].clone(), tabs0[2].clone(), tabs0[0].clone(), tabs0[1].clone()]
    );

    // Push pinned PAGE tabs0[3] to back -> unpins and moves to end.
    h.handle
        .update(&mut h.cx, |shell, window, cx| {
            shell
                .exec_tab_op(
                    TabControl::SendToBack {
                        tab_id: tabs0[3].clone(),
                    },
                    window,
                    cx,
                )
                .expect("push page back");
        })
        .expect("update");
    h.cx.run_until_parked();
    assert_eq!(
        page_order(&mut h),
        vec![tabs0[2].clone(), tabs0[0].clone(), tabs0[1].clone(), tabs0[3].clone()]
    );

    // Original first PAGE tabs0[0] can also be pinned and pushed to back like any other PAGE.
    h.handle
        .update(&mut h.cx, |shell, window, cx| {
            shell
                .exec_tab_op(
                    TabControl::Pin {
                        tab_id: tabs0[0].clone(),
                        pinned: true,
                    },
                    window,
                    cx,
                )
                .expect("pin original first page");
        })
        .expect("update");
    h.cx.run_until_parked();
    assert_eq!(
        page_order(&mut h),
        vec![tabs0[2].clone(), tabs0[0].clone(), tabs0[1].clone(), tabs0[3].clone()]
    );
    assert!(h.cx.debug_bounds("l2-pin-1").is_some());
}

#[test]
fn pane_pin_minimize_dock_pinned_first_optimize_and_zero_pty_restart() {
    let mut h = open_harness(1, 0);

    // Open 3 additional terminal panes so active PAGE has 4 panes (#1, #2, #3, #4).
    let ids: Vec<BlockId> = h
        .handle
        .update(&mut h.cx, |shell, window, cx| {
            let b1 = shell.core().focused().expect("b1");
            let mut out = vec![b1];
            for _ in 0..3 {
                let spec = BlockSpec::new(
                    BlockId::new(zenterm_core::new_id(BlockId::PREFIX)),
                    view_kind::TERM,
                );
                let (id, _) = shell
                    .exec_open_block(spec, Placement::SplitRight, None, None, None, window, cx)
                    .expect("split");
                out.push(id);
            }
            out
        })
        .expect("open 4 panes");
    h.cx.run_until_parked();
    assert_eq!(ids.len(), 4);

    // Verify self-maintained monotonic #N grid numbers and header badges.
    let nums: Vec<Option<u32>> = h
        .handle
        .read_with(&h.cx, |s, _| {
            ids.iter().map(|id| s.core().block_grid_num(id)).collect()
        })
        .expect("read");
    assert_eq!(nums, vec![Some(1), Some(2), Some(3), Some(4)]);
    for id in &ids {
        let sel: &'static str = Box::leak(format!("pane-grid-num-{id}").into_boxed_str());
        assert!(h.cx.debug_bounds(sel).is_some(), "missing #N badge for {id}");
    }

    // Record initial mount counts (each block created exactly once).
    for id in &ids {
        assert_eq!(h.log.lock().unwrap().creates.get(id).copied(), Some(1));
    }

    // Pin panes #3 (ids[2]) and #4 (ids[3]) via header pin buttons.
    click_selector(&mut h.cx, &format!("pane-pin-{}", ids[2]));
    click_selector(&mut h.cx, &format!("pane-pin-{}", ids[3]));

    // Verify same-tier pane drag constraint: pinned<->pinned succeeds; pinned<->normal rejected.
    h.handle
        .update(&mut h.cx, |shell, window, cx| {
            assert!(shell.core().is_block_pinned(&ids[2]));
            assert!(shell.core().is_block_pinned(&ids[3]));
            assert!(!shell.core().is_block_pinned(&ids[0]));
            // Cross-tier move rejected via exec_layout_op
            assert!(
                shell
                    .exec_layout_op(
                        None,
                        zenterm_view_api::LayoutControl::Swap {
                            a: ids[3].clone(),
                            b: ids[0].clone(),
                        },
                        window,
                        cx,
                    )
                    .is_err(),
                "cross-tier pane swap must be rejected"
            );
            // Same-tier pinned swap succeeds
            shell
                .exec_layout_op(
                    None,
                    zenterm_view_api::LayoutControl::Swap {
                        a: ids[3].clone(),
                        b: ids[2].clone(),
                    },
                    window,
                    cx,
                )
                .expect("pinned<->pinned swap succeeds");
            // Same-tier normal swap succeeds
            shell
                .exec_layout_op(
                    None,
                    zenterm_view_api::LayoutControl::Swap {
                        a: ids[0].clone(),
                        b: ids[1].clone(),
                    },
                    window,
                    cx,
                )
                .expect("normal<->normal swap succeeds");
        })
        .expect("tier check");
    h.cx.run_until_parked();

    // Minimize pane ids[1] (which is currently normal & visible) via header minimize button.
    // Focus ids[1] first so its minimize button is visible in test context.
    h.handle
        .update(&mut h.cx, |shell, window, cx| {
            shell.exec_pane_op(
                zenterm_view_api::PaneOp::Minimize {
                    block_id: ids[1].clone(),
                },
                window,
                cx,
            )
            .expect("minimize");
        })
        .expect("min");
    h.cx.run_until_parked();

    assert!(
        h.cx.debug_bounds("minimized-panes-dock").is_some(),
        "minimized dock must appear"
    );
    assert_eq!(
        h.log.lock().unwrap().visible.get(&ids[1]).copied(),
        Some(false),
        "minimized pane pauses via set_visible(false)"
    );
    assert_eq!(
        h.log.lock().unwrap().creates.get(&ids[1]).copied(),
        Some(1),
        "minimize must NOT restart PTY"
    );

    // Click right-rail one-click Optimize Layout -> visible panes become [pinned] ++ [normal],
    // while minimized ids[1] remains untouched in the dock and zero PTYs restart.
    click_selector(&mut h.cx, "rail-optimize-layout");
    let (visible_after_opt, minimized_after_opt) = h
        .handle
        .read_with(&h.cx, |s, _| {
            let (_, p) = s.core().active_panes().expect("active");
            (p.layout.blocks(), p.layout.minimized().to_vec())
        })
        .expect("read");
    assert_eq!(visible_after_opt.len(), 3);
    // First two visible panes MUST be the pinned panes (ids[3], ids[2] after earlier swap),
    // followed by normal visible pane ids[0].
    assert_eq!(visible_after_opt, vec![ids[3].clone(), ids[2].clone(), ids[0].clone()]);
    assert_eq!(minimized_after_opt, vec![ids[1].clone()]);

    // Click restore pill in the bottom dock -> ids[1] restores with ZERO PTY restart!
    click_selector(&mut h.cx, &format!("min-restore-{}", ids[1]));
    let (visible_after_restore, minimized_after_restore) = h
        .handle
        .read_with(&h.cx, |s, _| {
            let (_, p) = s.core().active_panes().expect("active");
            (p.layout.blocks(), p.layout.minimized().to_vec())
        })
        .expect("read after restore");
    assert!(minimized_after_restore.is_empty(), "dock empties on restore");
    assert_eq!(visible_after_restore.len(), 4);
    assert!(visible_after_restore.contains(&ids[1]));
    assert_eq!(h.log.lock().unwrap().visible.get(&ids[1]).copied(), Some(true));
    for id in &ids {
        assert_eq!(
            h.log.lock().unwrap().creates.get(id).copied(),
            Some(1),
            "pane {id} must NEVER restart across pin, minimize, optimize, and restore"
        );
    }

    // Minimize ALL panes -> calm empty prompt + Restore All button restores all 4 panes.
    h.handle
        .update(&mut h.cx, |shell, window, cx| {
            for id in &ids {
                shell.minimize_pane(id, window, cx);
            }
        })
        .expect("min all");
    h.cx.run_until_parked();
    assert!(h.cx.debug_bounds("all-minimized-empty").is_some());
    click_selector(&mut h.cx, "restore-all-minimized");
    let count = h
        .handle
        .read_with(&h.cx, |s, _| {
            s.core().active_panes().expect("p").1.layout.blocks().len()
        })
        .expect("count");
    assert_eq!(count, 4);
}

#[test]
fn right_rail_call_for_grid_moves_grid_across_pages_and_tabs_without_restart() {
    let mut h = open_harness(2, 1);
    let ws = h.workspaces.clone();

    // ws[0] has Main (#1) and term 1 (page 2). Activate page 2 so its default block (#2) is created.
    let (main0, page2, block_page2, num_page2, block_ws1, num_ws1) = h
        .handle
        .update(&mut h.cx, |shell, window, cx| {
            let tabs0 = shell.core().model().tabs(&ws[0]);
            let main0 = tabs0[0].id.clone();
            let page2 = tabs0[1].id.clone();

            shell
                .exec_tab_op(TabControl::Focus { tab_id: page2.clone() }, window, cx)
                .expect("focus page2");
            let b_p2 = shell.core().focused().expect("b_p2");
            shell.toggle_pane_pin(&b_p2, window, cx);
            let n_p2 = shell.core().block_grid_num(&b_p2).expect("num p2");

            // Switch to ws[1], create/inspect its block, and minimize it.
            let main1 = shell.core().model().tabs(&ws[1])[0].id.clone();
            shell
                .exec_tab_op(TabControl::Focus { tab_id: main1 }, window, cx)
                .expect("focus ws1");
            let b_w1 = shell.core().focused().expect("b_w1");
            let n_w1 = shell.core().block_grid_num(&b_w1).expect("num w1");
            shell.minimize_pane(&b_w1, window, cx);

            // Switch back to ws[0] / Main.
            shell
                .exec_tab_op(TabControl::Focus { tab_id: main0.clone() }, window, cx)
                .expect("focus main0");
            (main0, page2, b_p2, n_p2, b_w1, n_w1)
        })
        .expect("setup cross-page/tab blocks");
    h.cx.run_until_parked();

    assert_eq!(h.log.lock().unwrap().creates.get(&block_page2).copied(), Some(1));
    assert_eq!(h.log.lock().unwrap().creates.get(&block_ws1).copied(), Some(1));

    // Open Call for Grid drawer via right-sidebar rail button and type num_page2 + Enter.
    click_selector(&mut h.cx, "rail-call-grid");
    assert!(
        h.cx.debug_bounds("call-grid-overlay").is_some(),
        "Call for Grid drawer must open"
    );
    for ch in num_page2.to_string().chars() {
        h.cx.simulate_keystrokes(&ch.to_string());
    }
    h.cx.simulate_keystrokes("enter");
    h.cx.run_until_parked();

    // Verify block_page2 moved into ws[0]/Main with same BlockId, grid_num, pinned=true, ZERO restart!
    h.handle
        .read_with(&h.cx, |s, _| {
            assert_eq!(s.core().active_tab_id(), Some(main0.clone()));
            assert_eq!(s.core().tab_of(&block_page2), Some(main0.clone()));
            assert_eq!(s.core().block_grid_num(&block_page2), Some(num_page2));
            assert!(s.core().is_block_pinned(&block_page2), "pin state preserved across move");
            assert!(
                s.core()
                    .panes(&main0)
                    .expect("main0")
                    .layout
                    .blocks()
                    .contains(&block_page2)
            );
            assert!(
                !s.core()
                    .panes(&page2)
                    .expect("page2")
                    .layout
                    .all_blocks()
                    .contains(&block_page2)
            );
        })
        .expect("verify page2 move");
    assert_eq!(
        h.log.lock().unwrap().creates.get(&block_page2).copied(),
        Some(1),
        "Call for Grid must NOT restart PTY"
    );

    // Open Call for Grid again and click row for minimized cross-TAB grid #num_ws1.
    click_selector(&mut h.cx, "rail-call-grid");
    click_selector(&mut h.cx, &format!("call-grid-row-{num_ws1}"));
    h.handle
        .read_with(&h.cx, |s, _| {
            assert_eq!(s.core().tab_of(&block_ws1), Some(main0.clone()));
            let p = s.core().panes(&main0).expect("main0");
            assert!(
                p.layout.blocks().contains(&block_ws1),
                "minimized cross-TAB grid must be restored visible on arrival"
            );
            assert!(!p.layout.is_minimized(&block_ws1));
        })
        .expect("verify cross-tab move");
    assert_eq!(
        h.log.lock().unwrap().creates.get(&block_ws1).copied(),
        Some(1),
        "Cross-TAB Call for Grid must NOT restart PTY"
    );
}
