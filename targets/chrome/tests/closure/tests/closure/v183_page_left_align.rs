//! CHR-024 headless GPUI closure tests (`C-ZT-V183-SPEC` §2.2, `DEC-18`):
//! Layer-2 PAGE tabs MUST stay permanently flush-left at `m.l2_tabs_leading()` (`8.0 px`),
//! completely independent of which Layer-1 TAB is active (TAB 0, TAB 1, TAB 2, TAB 3, TAB 4),
//! across L2 PAGE drag reorder, and across window resizes (`900 px`, `1280 px`, `1600 px`).
#![forbid(unsafe_code)]

use crate::open_new;
use gpui::{
    AnyView, App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    Modifiers, MouseButton, Render, Styled, TestAppContext, VisualTestContext, Window, WindowHandle, div,
    point, px, size,
};
use std::rc::Rc;
use zenterm_chrome_closure::memory_store;
use zenterm_config::Config;
use zenterm_core::WorkspaceId;
use zenterm_cwd::HotCwdBus;
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, ShellHostApi};
use zenterm_view_api::{BlockHeader, BlockId, BlockSpec, BlockStatus, view_kind};
use zenterm_window_shell::{ShellDeps, WindowShell, WindowStyle, open_main_window};
use zenterm_workspace_model::WorkspaceModel;

struct DummyPane {
    focus: FocusHandle,
}
impl Focusable for DummyPane {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for DummyPane {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().track_focus(&self.focus)
    }
}

struct DummyTerm {
    pane: Entity<DummyPane>,
    spec: BlockSpec,
}
impl BlockView for DummyTerm {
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
            title: "term".into(),
            location: None,
            status: BlockStatus::Idle,
            badge: None,
        }
    }
    fn spec(&self, _cx: &App) -> BlockSpec {
        self.spec.clone()
    }
}

struct DummyFactory;
impl BlockViewFactory for DummyFactory {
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
        let pane = cx.new(|cx| DummyPane {
            focus: cx.focus_handle(),
        });
        Ok(Box::new(DummyTerm { pane, spec }))
    }
}

struct Harness {
    cx: VisualTestContext,
    handle: WindowHandle<WindowShell>,
    workspaces: Vec<WorkspaceId>,
    _dirs: Vec<tempfile::TempDir>,
}

fn open_multi_workspace(workspace_count: usize, pages_each: usize, width: f32) -> Harness {
    let store = memory_store();
    let dirs: Vec<_> = (0..workspace_count)
        .map(|_| tempfile::tempdir().expect("tempdir"))
        .collect();
    let workspaces: Vec<WorkspaceId> = {
        let mut model = WorkspaceModel::load(store.clone()).expect("load");
        let ids: Vec<_> = dirs.iter().map(|d| open_new(&mut model, d.path())).collect();
        for ws in &ids {
            for _ in 0..pages_each {
                model.new_term_tab(ws).expect("page");
            }
        }
        model.activate(&ids[0]).expect("activate first");
        ids
    };
    let mut registry = BlockViewRegistry::new();
    registry.register(Rc::new(DummyFactory));
    let mut cx = TestAppContext::single();
    let mut deps = ShellDeps::new(
        store,
        HotCwdBus::new("/home/closure"),
        registry,
        Config::default(),
    );
    deps.style = WindowStyle {
        size: (width, 800.0),
        opaque: true,
        ignore_hover: true,
        ..WindowStyle::default()
    };
    let handle = cx.update(|cx| open_main_window(cx, deps)).expect("open window");
    cx.run_until_parked();
    let mut vcx = VisualTestContext::from_window(handle.into(), &cx);
    vcx.run_until_parked();
    Harness {
        cx: vcx,
        handle,
        workspaces,
        _dirs: dirs,
    }
}

fn bounds_x(cx: &mut VisualTestContext, sel: &str) -> f32 {
    let leaked: &'static str = Box::leak(sel.to_owned().into_boxed_str());
    let b = cx
        .debug_bounds(leaked)
        .unwrap_or_else(|| panic!("{sel} must be rendered"));
    f32::from(b.origin.x)
}

#[test]
fn l2_page_bar_stays_flush_left_across_all_l1_tab_switches() {
    let mut h = open_multi_workspace(5, 2, 1280.0);

    let baseline_l2_x = bounds_x(&mut h.cx, "l2-tab-0");
    assert!(
        (baseline_l2_x - 8.0).abs() <= 0.5,
        "Main PAGE tab must sit flush-left at 8.0 px (got {baseline_l2_x:.2} px)"
    );

    // Click each Layer-1 TAB (0..5) and verify L2 Main stays flush-left at 8.0 px
    // even while Layer-1 TABs sit far to the right (x = 78, 220, 360, 500, 640+ px).
    for idx in 0..h.workspaces.len() {
        let sel = format!("l1-tab-{idx}");
        let leaked: &'static str = Box::leak(sel.into_boxed_str());
        let l1_bounds =
            h.cx.debug_bounds(leaked)
                .unwrap_or_else(|| panic!("l1-tab-{idx} missing"));
        let l1_x = f32::from(l1_bounds.origin.x);
        let center = l1_bounds.center();
        h.cx.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
        h.cx.simulate_mouse_up(center, MouseButton::Left, Modifiers::none());
        h.cx.run_until_parked();

        let l2_x = bounds_x(&mut h.cx, "l2-tab-0");
        assert!(
            l2_x <= 12.0 && (l2_x - baseline_l2_x).abs() <= 0.5,
            "L2 Main shifted when L1 tab {idx} (l1_x={l1_x:.1}) became active: l2_x={l2_x:.2}, baseline={baseline_l2_x:.2}"
        );
        if idx >= 1 {
            assert!(
                l1_x > l2_x + 40.0,
                "sanity check: L1 tab {idx} (x={l1_x:.1}) is right of flush-left L2 (x={l2_x:.1})"
            );
        }
    }
}

#[test]
fn l2_page_bar_stays_flush_left_across_window_resize_and_page_reorder() {
    let mut h = open_multi_workspace(4, 2, 1280.0);

    // Activate L1 tab 3 (well to the right on Layer 1).
    let l1_3 = h.cx.debug_bounds("l1-tab-3").expect("l1-tab-3").center();
    h.cx.simulate_mouse_down(l1_3, MouseButton::Left, Modifiers::none());
    h.cx.simulate_mouse_up(l1_3, MouseButton::Left, Modifiers::none());
    h.cx.run_until_parked();

    for width in [900.0_f32, 1280.0, 1600.0] {
        h.cx.simulate_resize(size(px(width), px(800.0)));
        h.cx.run_until_parked();
        let l2_x = bounds_x(&mut h.cx, "l2-tab-0");
        assert!(
            (l2_x - 8.0).abs() <= 0.5,
            "L2 Main must stay at 8.0 px after resize to width={width} (got {l2_x:.2})"
        );
    }

    // Reorder PAGE 1 past PAGE 2 while L1 tab 3 is active; Main stays pinned flush-left at 8 px.
    let from = h.cx.debug_bounds("l2-tab-1").expect("l2-tab-1").center();
    h.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    h.cx.run_until_parked();
    for step in 1..=10 {
        let p = point(from.x + px(320.0 * step as f32 / 10.0), from.y);
        h.cx.simulate_mouse_move(p, MouseButton::Left, Modifiers::none());
        h.cx.run_until_parked();
    }
    h.cx.simulate_mouse_up(
        point(from.x + px(320.0), from.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    h.cx.run_until_parked();

    let after_x = bounds_x(&mut h.cx, "l2-tab-0");
    assert!(
        (after_x - 8.0).abs() <= 0.5,
        "L2 Main must remain flush-left at 8.0 px after L2 drag reorder (got {after_x:.2})"
    );
    let _ = &h.handle;
}
