//! CHR-018 headless GPUI closure tests:
//! 1. Single-page `206`-block layout renders via the flat virtualized canvas viewport
//!    (`<= 36` visible tiles, `<= 48` mounted views, zero stack overflow), scrolls cleanly to
//!    pane #206, and supports `⌘M` zoom toggle.
//! 2. Multi-tab switching across `64` tabs × `4` panes (`256` blocks) bounds mounted panes to
//!    `<= max_mounted_panes` (`48` default) via LRU hibernation, gates hidden views via
//!    `BlockView::set_visible(false)`, and wakes hibernated blocks on demand via `SendToBlock`.
use gpui::{
    AnyView, App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    Render, Styled, TestAppContext, VisualTestContext, Window, div,
};
use std::cell::RefCell;
use std::rc::Rc;
use zenterm_chrome_closure::memory_store;
use zenterm_config::Config;
use zenterm_core::{Block, ConnectionRef, LayoutRecord};
use zenterm_cwd::HotCwdBus;
use zenterm_layout::{Direction, LayoutAction, LayoutState};
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, HostRequest, ShellHostApi};
use zenterm_view_api::{BlockCommand, BlockHeader, BlockId, BlockSpec, BlockStatus, HostError, view_kind};
use zenterm_window_shell::{ShellDeps, WindowStyle, open_main_window};
use zenterm_workspace_model::{ModelLimits, OpenOutcome, WorkspaceModel};

#[derive(Default)]
struct Telemetry {
    mounts: usize,
    drops: usize,
    visible_events: Vec<(BlockId, bool)>,
    commands: Vec<BlockId>,
}

struct ProbeFactory {
    tel: Rc<RefCell<Telemetry>>,
}

impl BlockViewFactory for ProbeFactory {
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
        self.tel.borrow_mut().mounts += 1;
        let pane = cx.new(|cx| ProbePane {
            focus: cx.focus_handle(),
        });
        Ok(Box::new(ProbeBlock {
            spec,
            pane,
            tel: self.tel.clone(),
        }))
    }
}

struct ProbePane {
    focus: FocusHandle,
}

impl Focusable for ProbePane {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ProbePane {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().track_focus(&self.focus)
    }
}

struct ProbeBlock {
    spec: BlockSpec,
    pane: Entity<ProbePane>,
    tel: Rc<RefCell<Telemetry>>,
}

impl Drop for ProbeBlock {
    fn drop(&mut self) {
        self.tel.borrow_mut().drops += 1;
    }
}

impl BlockView for ProbeBlock {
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
            title: self.spec.block_id.to_string(),
            location: self.spec.cwd.clone(),
            status: BlockStatus::Idle,
            badge: None,
        }
    }
    fn spec(&self, _cx: &App) -> BlockSpec {
        self.spec.clone()
    }
    fn set_visible(&self, visible: bool, _cx: &mut App) {
        self.tel
            .borrow_mut()
            .visible_events
            .push((self.spec.block_id.clone(), visible));
    }
    fn handle_command(
        &self,
        _cmd: BlockCommand,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Result<(), HostError> {
        self.tel.borrow_mut().commands.push(self.spec.block_id.clone());
        Ok(())
    }
}

#[test]
fn single_page_206_blocks_virtualizes_scrolls_and_zooms_without_stack_overflow() {
    let store = memory_store();
    let dir = tempfile::tempdir().expect("tmp");
    let mut model =
        WorkspaceModel::load_with_limits(store.clone(), ModelLimits::scale_default()).expect("model");
    let ws = match model.open_folder(dir.path(), ConnectionRef::Local).expect("open") {
        OpenOutcome::Opened(id) => id,
        _ => panic!("expected Opened"),
    };
    let tab = model.active_tab(&ws).expect("main tab");

    // Build a 206-block deep split layout (reproducing the user's real 206-block crash DB).
    let mut layout = LayoutState::default();
    let mut block_ids = Vec::with_capacity(206);
    for i in 0..206 {
        let bid = BlockId::new(format!("blk-dense-{i:04}"));
        let mut row = Block::new(tab.id.clone(), view_kind::TERM);
        row.id = bid.clone();
        row.cwd = Some(dir.path().to_string_lossy().into_owned());
        store.put_block(&row).expect("put block");
        let dir_step = if i % 2 == 0 {
            Direction::Right
        } else {
            Direction::Down
        };
        layout
            .apply(&LayoutAction::Insert {
                block: bid.clone(),
                target: None,
                dir: dir_step,
            })
            .expect("insert");
        block_ids.push(bid);
    }
    store
        .put_layout(&LayoutRecord::new(tab.id.clone(), layout.to_json()))
        .expect("put layout");

    let tel = Rc::new(RefCell::new(Telemetry::default()));
    let mut reg = BlockViewRegistry::new();
    reg.register(Rc::new(ProbeFactory { tel: tel.clone() }));

    let mut deps = ShellDeps::new(store.clone(), HotCwdBus::new("/h"), reg, Config::default());
    deps.style = WindowStyle {
        size: (1280.0, 800.0),
        opaque: true,
        ignore_hover: true,
        title: None,
    };

    let mut app_cx = TestAppContext::single();
    let handle = app_cx.update(|cx| open_main_window(cx, deps).expect("open"));
    app_cx.run_until_parked();
    let mut cx = VisualTestContext::from_window(handle.into(), &app_cx);

    let (virtualized, mounted, visible) = handle
        .update(&mut cx, |s, window, _| {
            (
                s.is_canvas_virtualized(window),
                s.mounted_count(),
                s.visible_count(),
            )
        })
        .expect("window");
    assert!(virtualized, "206-block page must enter virtualized canvas mode");
    assert!(
        (10..=36).contains(&visible),
        "expected 10..=36 visible tiles, got {visible}"
    );
    assert!(
        mounted <= 48,
        "mounted count {mounted} must stay <= default max_mounted_panes (48)"
    );
    assert!(
        tel.borrow().mounts <= 48,
        "must not eagerly mount 206 views on open (mounted {})",
        tel.borrow().mounts
    );

    // Scroll to the bottom of the 206-block page in multiple steps; LRU eviction must keep
    // mounted_count <= 48 and reveal pane #206.
    for target in [1500.0_f32, 3500.0, 999_999.0] {
        handle
            .update(&mut cx, |s, window, cx| {
                assert!(s.scroll_canvas_to(target, window, cx));
            })
            .expect("scroll");
        cx.run_until_parked();
        let m = handle
            .update(&mut cx, |s, _, _| s.mounted_count())
            .expect("mounted");
        assert!(
            m <= 48,
            "mounted count {m} exceeded default cap 48 at scroll {target}"
        );
    }
    assert!(
        tel.borrow().drops > 0,
        "LRU hibernation must drop scrolled-away views"
    );
    let last_mounted = handle
        .update(&mut cx, |s, _, _| s.mounted_kind(&block_ids[205]).is_some())
        .expect("last");
    assert!(last_mounted, "pane #206 must be mounted when scrolled to bottom");

    // ⌘M zoom exits virtualized grid into single full-canvas magnified pane, then restores cleanly.
    cx.simulate_keystrokes("cmd-m");
    cx.run_until_parked();
    let after_zoom = handle
        .update(&mut cx, |s, window, _| s.is_canvas_virtualized(window))
        .expect("zoom");
    assert!(!after_zoom, "⌘M zoom must exit virtualized grid mode");
    cx.simulate_keystrokes("cmd-m");
    cx.run_until_parked();
    let restored = handle
        .update(&mut cx, |s, window, _| s.is_canvas_virtualized(window))
        .expect("unzoom");
    assert!(restored, "second ⌘M must restore virtualized grid mode");
}

#[test]
fn lru_hibernation_visibility_gating_and_wake_on_send_across_64_tabs() {
    let store = memory_store();
    let dir = tempfile::tempdir().expect("tmp");
    let mut model =
        WorkspaceModel::load_with_limits(store.clone(), ModelLimits::scale_default()).expect("model");
    let ws = match model.open_folder(dir.path(), ConnectionRef::Local).expect("open") {
        OpenOutcome::Opened(id) => id,
        _ => panic!("expected Opened"),
    };
    let mut tab_ids = vec![model.active_tab(&ws).expect("main").id];
    for _ in 0..63 {
        tab_ids.push(model.new_term_tab(&ws).expect("tab"));
    }
    // Seed 4 terminal blocks on every tab = 256 blocks across 64 tabs.
    let mut first_tab_block = None;
    for (ti, tid) in tab_ids.iter().enumerate() {
        let mut layout = LayoutState::default();
        for bi in 0..4 {
            let bid = BlockId::new(format!("blk-t{ti:02}-{bi}"));
            if ti == 0 && bi == 0 {
                first_tab_block = Some(bid.clone());
            }
            let mut row = Block::new(tid.clone(), view_kind::TERM);
            row.id = bid.clone();
            row.cwd = Some(dir.path().to_string_lossy().into_owned());
            store.put_block(&row).expect("put block");
            layout
                .apply(&LayoutAction::Insert {
                    block: bid,
                    target: None,
                    dir: Direction::Right,
                })
                .expect("insert");
        }
        store
            .put_layout(&LayoutRecord::new(tid.clone(), layout.to_json()))
            .expect("put layout");
    }
    model.activate_tab(&tab_ids[0]).expect("activate 0");

    let tel = Rc::new(RefCell::new(Telemetry::default()));
    let mut reg = BlockViewRegistry::new();
    reg.register(Rc::new(ProbeFactory { tel: tel.clone() }));

    let mut deps = ShellDeps::new(store.clone(), HotCwdBus::new("/h"), reg, Config::default());
    deps.style = WindowStyle {
        size: (1280.0, 800.0),
        opaque: true,
        ignore_hover: true,
        title: None,
    };

    let mut app_cx = TestAppContext::single();
    let handle = app_cx.update(|cx| open_main_window(cx, deps).expect("open"));
    app_cx.run_until_parked();
    let mut cx = VisualTestContext::from_window(handle.into(), &app_cx);

    // Cold open must mount ONLY tab 0's 4 blocks (not 256!).
    let initial_mounted = handle.update(&mut cx, |s, _, _| s.mounted_count()).expect("m0");
    assert_eq!(
        initial_mounted, 4,
        "cold open must mount ONLY active tab's 4 panes"
    );

    // Cycle through all 64 tabs via zt tab focus path.
    for tid in &tab_ids[1..] {
        handle
            .update(&mut cx, |s, window, cx| {
                s.exec_tab_op(
                    zenterm_view_api::TabControl::Focus { tab_id: tid.clone() },
                    window,
                    cx,
                )
                .expect("switch tab");
            })
            .expect("switch");
        cx.run_until_parked();
        let m = handle.update(&mut cx, |s, _, _| s.mounted_count()).expect("m");
        assert!(m <= 48, "mounted panes {m} exceeded default max_mounted_panes=48");
    }

    let first_block = first_tab_block.expect("block0");
    assert!(
        handle
            .update(&mut cx, |s, _, _| s.mounted_kind(&first_block).is_none())
            .expect("hibernated"),
        "tab 0's block must have been hibernated after visiting 64 tabs"
    );
    assert!(
        tel.borrow().visible_events.iter().any(|(_, v)| !*v),
        "hidden panes must receive BlockView::set_visible(false)"
    );
    assert!(
        tel.borrow().drops >= 200,
        "expected >= 200 hibernated drops across 256 visited panes, got {}",
        tel.borrow().drops
    );

    // SendToBlock on the hibernated block in tab 0 must wake it on demand and deliver the command!
    let host = handle.update(&mut cx, |s, _, _| s.host()).expect("host");
    cx.update_window(handle.into(), |_, window, cx| {
        host.request(
            HostRequest::SendToBlock {
                block_id: first_block.clone(),
                cmd: BlockCommand::CdTo { path: "/tmp".into() },
            },
            window,
            cx,
        )
        .expect("SendToBlock must wake hibernated block");
    })
    .expect("send");
    assert!(
        tel.borrow().commands.contains(&first_block),
        "woken hibernated block must receive the dispatched BlockCommand"
    );
}
