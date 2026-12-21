//! v1.8.1 headless GPUI closure regressions:
//! 1. Startup active tab persists `term:job` synchronously into BOTH `ShellCore` and SQLite
//!    during `open_main_window` (before any `Hub::bind`), so cycling across >4 tabs to trigger
//!    the 48-pane LRU eviction and switching back reattaches to the exact same 12 jobs with
//!    zero duplicate spawns.
//! 2. `ShellHostApi::merge_block_meta` atomically merges `term:pending_input` into SQLite
//!    without clobbering `term:job`, and survives immediate shell reload.

use gpui::{
    AnyView, App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    Render, Styled, TestAppContext, VisualTestContext, Window, div,
};
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use zenterm_chrome_closure::memory_store;
use zenterm_config::Config;
use zenterm_core::{Block, ConnectionRef, LayoutRecord};
use zenterm_cwd::HotCwdBus;
use zenterm_layout::{Direction, LayoutAction, LayoutState};
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, ShellHostApi};
use zenterm_view_api::{
    BlockCommand, BlockHeader, BlockId, BlockSpec, BlockStatus, HostError, TabControl, view_kind,
};
use zenterm_window_shell::{ShellDeps, WindowStyle, open_main_window};
use zenterm_workspace_model::{ModelLimits, OpenOutcome, WorkspaceModel};

#[derive(Default)]
struct DurableFactoryState {
    next_job: usize,
    live_jobs: HashSet<String>,
    spawns_by_block: HashMap<BlockId, usize>,
    reattaches_by_block: HashMap<BlockId, usize>,
}

struct DurableMockFactory {
    state: Rc<RefCell<DurableFactoryState>>,
}

impl BlockViewFactory for DurableMockFactory {
    fn kind(&self) -> &'static str {
        view_kind::TERM
    }

    fn create(
        &self,
        mut spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        _window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>> {
        let mut st = self.state.borrow_mut();
        let existing = spec
            .meta
            .get("term:job")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if let Some(job_id) = existing.filter(|id| st.live_jobs.contains(id)) {
            *st.reattaches_by_block.entry(spec.block_id.clone()).or_default() += 1;
            let _ = job_id;
        } else {
            st.next_job += 1;
            let job_id = format!("job-mock-{}", st.next_job);
            st.live_jobs.insert(job_id.clone());
            *st.spawns_by_block.entry(spec.block_id.clone()).or_default() += 1;
            // Mimics TermBlockView::install_restore: updates its own spec.meta["term:job"]
            // immediately during create (before WindowShell finishes mounting or Hub::bind runs).
            spec.meta.insert("term:job".into(), Value::String(job_id));
        }
        drop(st);
        let pane = cx.new(|cx| DurableMockPane {
            focus: cx.focus_handle(),
        });
        Ok(Box::new(DurableMockBlock { spec, pane, host }))
    }
}

struct DurableMockPane {
    focus: FocusHandle,
}

impl Focusable for DurableMockPane {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DurableMockPane {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().track_focus(&self.focus)
    }
}

struct DurableMockBlock {
    spec: BlockSpec,
    pane: Entity<DurableMockPane>,
    host: Rc<dyn ShellHostApi>,
}

impl BlockView for DurableMockBlock {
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
    fn handle_command(&self, cmd: BlockCommand, window: &mut Window, cx: &mut App) -> Result<(), HostError> {
        if let BlockCommand::InjectInput { text, enter: false } = cmd {
            let mut updates = Map::new();
            updates.insert(
                "term:pending_input".into(),
                json!({
                    "text": text,
                    "injected_job": self.spec.meta.get("term:job").cloned().unwrap_or(Value::Null),
                }),
            );
            assert!(
                self.host
                    .merge_block_meta(&self.spec.block_id, &updates, window, cx),
                "ShellHostApi::merge_block_meta must succeed even without Hub::bind"
            );
        }
        Ok(())
    }
}

#[test]
fn startup_active_tab_persists_term_job_before_hub_bind_and_survives_lru_roundtrip() {
    let store = memory_store();
    let dir = tempfile::tempdir().expect("tmp");
    let mut model =
        WorkspaceModel::load_with_limits(store.clone(), ModelLimits::scale_default()).expect("model");
    let ws = match model.open_folder(dir.path(), ConnectionRef::Local).expect("open") {
        OpenOutcome::Opened(id) => id,
        _ => panic!("expected Opened"),
    };
    // 6 tabs × 12 panes = 72 panes (> default 48-pane LRU limit -> tab 0 evicted by tab 5).
    let mut tab_ids = vec![model.active_tab(&ws).expect("main").id];
    for _ in 0..5 {
        tab_ids.push(model.new_term_tab(&ws).expect("tab"));
    }
    let mut tab0_blocks = Vec::new();
    for (ti, tid) in tab_ids.iter().enumerate() {
        let mut layout = LayoutState::default();
        for bi in 0..12 {
            let bid = BlockId::new(format!("blk-w{ti:02}-{bi:02}"));
            if ti == 0 {
                tab0_blocks.push(bid.clone());
            }
            let mut row = Block::new(tid.clone(), view_kind::TERM);
            row.id = bid.clone();
            row.cwd = Some(dir.path().to_string_lossy().into_owned());
            // Pre-populate stale pre-restart dead term:job exactly like W20/W50 after reboot!
            row.meta
                .insert("term:job".into(), Value::String(format!("job-dead-{ti}-{bi}")));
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

    let state = Rc::new(RefCell::new(DurableFactoryState::default()));
    let mut reg = BlockViewRegistry::new();
    reg.register(Rc::new(DurableMockFactory { state: state.clone() }));

    let mut deps = ShellDeps::new(store.clone(), HotCwdBus::new("/h"), reg, Config::default());
    deps.style = WindowStyle {
        size: (1280.0, 800.0),
        opaque: true,
        ignore_hover: true,
        title: None,
    };

    let mut app_cx = TestAppContext::single();
    // Deliberately do NOT bind any Hub/zt_handler — mirrors startup ordering in app.rs!
    let handle = app_cx.update(|cx| open_main_window(cx, deps).expect("open"));
    app_cx.run_until_parked();
    let mut cx = VisualTestContext::from_window(handle.into(), &app_cx);

    // Every block in startup tab 0 must ALREADY have its new live term:job persisted in SQLite!
    let mut initial_tab0_jobs = HashMap::new();
    for bid in &tab0_blocks {
        let row = store.get_block(bid).expect("get").expect("row exists");
        let job_id = row
            .meta
            .get("term:job")
            .and_then(Value::as_str)
            .expect("term:job must be persisted synchronously at startup")
            .to_owned();
        assert!(
            job_id.starts_with("job-mock-"),
            "stale pre-restart term:job was NOT replaced in SQLite for {bid}: {job_id}"
        );
        initial_tab0_jobs.insert(bid.clone(), job_id);
    }

    // Inject unsubmitted draft via ShellHostApi::merge_block_meta -> must merge atomically without
    // clobbering term:job.
    let target_block = tab0_blocks[0].clone();
    let host = handle.update(&mut cx, |s, _, _| s.host()).expect("host");
    cx.update_window(handle.into(), |_, window, cx| {
        host.request(
            zenterm_view_api::host::HostRequest::SendToBlock {
                block_id: target_block.clone(),
                cmd: BlockCommand::InjectInput {
                    text: "preserve me across restart".into(),
                    enter: false,
                },
            },
            window,
            cx,
        )
        .expect("inject");
    })
    .expect("send");
    cx.run_until_parked();
    let persisted = store.get_block(&target_block).unwrap().unwrap();
    assert_eq!(
        persisted.meta.get("term:job").and_then(Value::as_str),
        Some(initial_tab0_jobs[&target_block].as_str()),
        "merge_block_meta must preserve term:job"
    );
    assert_eq!(
        persisted
            .meta
            .get("term:pending_input")
            .and_then(|v| v.get("text"))
            .and_then(Value::as_str),
        Some("preserve me across restart"),
        "merge_block_meta must persist term:pending_input synchronously to SQLite"
    );

    // Visit tabs 1..5 to exceed the 48-pane LRU cap and evict tab 0 completely.
    for tid in &tab_ids[1..] {
        handle
            .update(&mut cx, |s, window, cx| {
                s.exec_tab_op(TabControl::Focus { tab_id: tid.clone() }, window, cx)
                    .expect("focus tab");
            })
            .expect("focus");
        cx.run_until_parked();
    }
    assert!(
        handle
            .update(&mut cx, |s, _, _| s.mounted_kind(&tab0_blocks[0]).is_none())
            .expect("evicted"),
        "tab 0 must have been LRU-evicted after visiting 5 other 12-pane tabs"
    );

    // Switch back to tab 0: all 12 panes MUST reattach to their original job IDs with 0 respawns!
    handle
        .update(&mut cx, |s, window, cx| {
            s.exec_tab_op(
                TabControl::Focus {
                    tab_id: tab_ids[0].clone(),
                },
                window,
                cx,
            )
            .expect("focus tab 0");
        })
        .expect("focus 0");
    cx.run_until_parked();

    let st = state.borrow();
    for bid in &tab0_blocks {
        assert_eq!(
            st.spawns_by_block.get(bid).copied().unwrap_or(0),
            1,
            "startup tab block {bid} must spawn ONCE and never duplicate-spawn after LRU wake"
        );
        assert_eq!(
            st.reattaches_by_block.get(bid).copied().unwrap_or(0),
            1,
            "startup tab block {bid} must cleanly reattach after LRU wake"
        );
    }
}
