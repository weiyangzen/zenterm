//! CHR-008: TAB / PAGE drag reorder (`blueprints/V13_BENTO_REORDER_SPEC.md` §2.1), driven
//! headlessly: the real `TwoLayerTabBar` inside the real `WindowShell` on the GPUI test
//! platform (no real window, no focus stealing). Pointer input goes through the platform
//! event path (`simulate_event`), so hit-testing, occlusion and listener order take part.
use crate::open_new;
use gpui::{
    AnyView, App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    Modifiers, MouseButton, Pixels, Point, Render, Styled, TestAppContext, VisualTestContext, Window,
    WindowHandle, div, point, px,
};
use std::rc::Rc;
use std::sync::Arc;
use zenterm_chrome_closure::memory_store;
use zenterm_config::Config;
use zenterm_core::{TabId, WorkspaceId};
use zenterm_cwd::HotCwdBus;
use zenterm_store::Store;
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, ShellHostApi};
use zenterm_view_api::{BlockHeader, BlockId, BlockSpec, BlockStatus, view_kind};
use zenterm_window_shell::{ShellDeps, WindowShell, WindowStyle, open_main_window};
use zenterm_workspace_model::WorkspaceModel;

struct MockPane {
    focus: FocusHandle,
}
impl Focusable for MockPane {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for MockPane {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().track_focus(&self.focus)
    }
}
struct MockTerm {
    pane: Entity<MockPane>,
    spec: BlockSpec,
}
impl BlockView for MockTerm {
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
            title: "mock term".into(),
            location: None,
            status: BlockStatus::Idle,
            badge: None,
        }
    }
    fn spec(&self, _cx: &App) -> BlockSpec {
        self.spec.clone()
    }
}
struct MockTermFactory;
impl BlockViewFactory for MockTermFactory {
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
        let pane = cx.new(|cx| MockPane {
            focus: cx.focus_handle(),
        });
        Ok(Box::new(MockTerm { pane, spec }))
    }
}

/// The shell with three TABs (workspaces) and, in the active one, `Main` + two PAGEs.
pub(crate) struct Bar {
    pub(crate) cx: VisualTestContext,
    pub(crate) handle: WindowHandle<WindowShell>,
    pub(crate) store: Arc<Store>,
    _dirs: Vec<tempfile::TempDir>,
}

pub(crate) fn open_bar(pages: usize) -> Bar {
    let store = memory_store();
    let dirs: Vec<_> = (0..3).map(|_| tempfile::tempdir().expect("tempdir")).collect();
    {
        let mut model = WorkspaceModel::load(store.clone()).expect("load");
        let ids: Vec<_> = dirs.iter().map(|d| open_new(&mut model, d.path())).collect();
        model.activate(&ids[0]).expect("activate");
        for _ in 0..pages {
            model.new_term_tab(&ids[0]).expect("page");
        }
    }
    let mut registry = BlockViewRegistry::new();
    registry.register(Rc::new(MockTermFactory));
    let mut cx = TestAppContext::single();
    let mut deps = ShellDeps::new(
        store.clone(),
        HotCwdBus::new("/home/closure"),
        registry,
        Config::default(),
    );
    deps.style = WindowStyle {
        opaque: true,
        ignore_hover: true,
        ..WindowStyle::default()
    };
    let handle = cx
        .update(|cx| open_main_window(cx, deps))
        .expect("open the shell window");
    cx.run_until_parked();
    let cx = VisualTestContext::from_window(handle.into(), &cx);
    Bar {
        cx,
        handle,
        store,
        _dirs: dirs,
    }
}

impl Bar {
    pub(crate) fn workspaces(&mut self) -> Vec<WorkspaceId> {
        self.handle
            .update(&mut self.cx, |s, _, _| {
                s.core().model().workspaces().into_iter().map(|w| w.id).collect()
            })
            .expect("window alive")
    }
    pub(crate) fn pages(&mut self) -> Vec<TabId> {
        self.handle
            .update(&mut self.cx, |s, _, _| {
                let m = s.core().model();
                let ws = m.active().expect("active").id;
                m.tabs(&ws).into_iter().map(|t| t.id).collect()
            })
            .expect("window alive")
    }
    fn centre(&mut self, sel: String) -> Point<Pixels> {
        self.cx
            .debug_bounds(Box::leak(sel.clone().into_boxed_str()))
            .unwrap_or_else(|| panic!("{sel} is not rendered"))
            .center()
    }
    /// Press on `sel`, move by `dx` in `steps`, release.
    pub(crate) fn drag(&mut self, sel: String, dx: f32, steps: usize) {
        let from = self.centre(sel);
        self.cx
            .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        self.cx.run_until_parked();
        for i in 1..=steps {
            let p = point(from.x + px(dx * i as f32 / steps as f32), from.y);
            self.cx
                .simulate_mouse_move(p, MouseButton::Left, Modifiers::none());
            self.cx.run_until_parked();
        }
        let to = point(from.x + px(dx), from.y);
        self.cx
            .simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        self.cx.run_until_parked();
    }
}

#[test]
fn dragging_a_tab_right_moves_it() {
    let mut bar = open_bar(0);
    let before = bar.workspaces();
    bar.drag("l1-tab-0".into(), 400.0, 12);
    let after = bar.workspaces();
    assert_ne!(after, before, "TAB drag did not reorder");
    assert_eq!(after.last(), before.first(), "dragged far right: last");
}

#[test]
fn dragging_a_page_right_moves_it() {
    let mut bar = open_bar(2);
    let before = bar.pages();
    assert_eq!(before.len(), 3);
    bar.drag("l2-tab-1".into(), 400.0, 12);
    let after = bar.pages();
    assert_eq!(after[0], before[0], "Main stays first");
    assert_eq!(
        after,
        vec![before[0].clone(), before[2].clone(), before[1].clone()],
        "PAGE drag did not reorder"
    );
}

impl Bar {
    /// Press on `sel`, move by `dx` then `dy` (to leave the strip), run `mid`, release.
    fn drag_with(&mut self, sel: &str, dx: f32, dy: f32, mid: impl FnOnce(&mut Self)) {
        let from = self.centre(sel.to_owned());
        self.cx
            .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        self.cx.run_until_parked();
        for i in 1..=10 {
            let p = point(
                from.x + px(dx * i as f32 / 10.0),
                from.y + px(dy * i as f32 / 10.0),
            );
            self.cx
                .simulate_mouse_move(p, MouseButton::Left, Modifiers::none());
            self.cx.run_until_parked();
        }
        mid(self);
        let to = point(from.x + px(dx), from.y + px(dy));
        self.cx
            .simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        self.cx.run_until_parked();
    }
    fn persisted_workspaces(&self) -> Vec<WorkspaceId> {
        let m = WorkspaceModel::load(self.store.clone()).expect("reload");
        m.workspaces().into_iter().map(|w| w.id).collect()
    }
    fn persisted_pages(&self) -> Vec<TabId> {
        let m = WorkspaceModel::load(self.store.clone()).expect("reload");
        let ws = m.active().expect("active").id;
        m.tabs(&ws).into_iter().map(|t| t.id).collect()
    }
}

#[test]
fn two_equal_tabs_swap_and_the_order_persists() {
    // v1.2 root cause: with two equal tabs the clamped centre never crossed the neighbour's.
    let mut bar = open_bar(0);
    let before = bar.workspaces();
    // Tabs are 130 px with 2 px gaps: the left edge must pass the neighbour's centre (67 px).
    bar.drag("l1-tab-1".into(), -60.0, 6);
    assert_eq!(bar.workspaces(), before, "not yet past the neighbour's centre");
    bar.drag("l1-tab-1".into(), -80.0, 6);
    let after = bar.workspaces();
    assert_eq!(
        after[0], before[1],
        "past the neighbour's centre: swapped {after:?}"
    );
    assert_eq!(bar.persisted_workspaces(), after, "order survives a reload");
}

#[test]
fn release_outside_the_strip_still_commits() {
    let mut bar = open_bar(0);
    let before = bar.workspaces();
    bar.drag_with("l1-tab-0", 500.0, 400.0, |_| {});
    assert_eq!(bar.workspaces().last(), before.first(), "released over the panes");
}

#[test]
fn escape_cancels_a_drag() {
    let mut bar = open_bar(0);
    let before = bar.workspaces();
    bar.drag_with("l1-tab-0", 500.0, 0.0, |b| {
        b.cx.simulate_keystrokes("escape");
        b.cx.run_until_parked();
    });
    assert_eq!(bar.workspaces(), before, "Esc puts the tab back");
}

#[test]
fn click_or_tiny_move_never_reorders() {
    let mut bar = open_bar(2);
    let (ws, pages) = (bar.workspaces(), bar.pages());
    bar.drag("l2-tab-2".into(), -2.0, 2);
    assert_eq!(bar.pages(), pages);
    bar.drag("l1-tab-1".into(), 2.0, 2);
    assert_eq!(bar.workspaces(), ws);
}

#[test]
fn main_page_stays_first() {
    let mut bar = open_bar(2);
    let before = bar.pages();
    bar.drag("l2-tab-0".into(), 400.0, 10);
    assert_eq!(bar.pages(), before, "Main is not draggable");
    bar.drag("l2-tab-2".into(), -600.0, 10);
    let after = bar.pages();
    assert_eq!(
        after,
        vec![before[0].clone(), before[2].clone(), before[1].clone()],
        "nothing drops before Main"
    );
    assert_eq!(bar.persisted_pages(), after);
}

#[test]
fn cmd_shift_arrows_move_the_active_page() {
    let mut bar = open_bar(2);
    let before = bar.pages();
    // Activate PAGE 2 (index 1), then move it right and back.
    bar.cx.simulate_keystrokes("cmd-2");
    bar.cx.run_until_parked();
    bar.cx.simulate_keystrokes("cmd-shift-right");
    bar.cx.run_until_parked();
    assert_eq!(
        bar.pages(),
        vec![before[0].clone(), before[2].clone(), before[1].clone()]
    );
    bar.cx.simulate_keystrokes("cmd-shift-left");
    bar.cx.run_until_parked();
    assert_eq!(bar.pages(), before);
    // On Main the chord does nothing.
    bar.cx.simulate_keystrokes("cmd-1");
    bar.cx.run_until_parked();
    bar.cx.simulate_keystrokes("cmd-shift-right");
    bar.cx.run_until_parked();
    assert_eq!(bar.pages(), before);
}
