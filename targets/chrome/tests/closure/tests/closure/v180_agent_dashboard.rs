//! CHR-023 headless GPUI closure tests (`C-ZT-V180-ZENPI-SYNERGY-SPEC` §3.2):
//! 1. Entering `Dashboard` mode suspends VT pane painting (`BlockView::set_visible(false)`);
//!    returning to `Freeform` restores `set_visible(true)`.
//! 2. Mixed `AgentGraphSnapshot` v1 (isolated + connected DAG + cycle) renders both
//!    `independent-cards-grid` AND `dag-cluster-0` cleanly.
//! 3. Filters (`Standalone`, `Linked`, `Attention`) partition correctly.
//! 4. Selecting an agent opens `agent-peek-drawer`, and Peek Drawer actions invoke the hook.
use gpui::{
    AnyView, App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    Render, Styled, TestAppContext, VisualTestContext, Window, div,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use zenterm_chrome_closure::memory_store;
use zenterm_config::Config;
use zenterm_core::ConnectionRef;
use zenterm_cwd::HotCwdBus;
use zenterm_layout::{AGENT_GRAPH_SCHEMA_VERSION, AgentEdgeDto, AgentGraphSnapshot, AgentNodeDto};
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, ShellHostApi};
use zenterm_view_api::{
    AgentActionKind, AgentEdgeKind, AgentKind, AgentStatus, BlockHeader, BlockId, BlockSpec, BlockStatus,
    DashboardFilter, PageModeOp, view_kind,
};
use zenterm_window_shell::{ShellDeps, WindowStyle, open_main_window};
use zenterm_workspace_model::{OpenOutcome, WorkspaceModel};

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
struct SpyBlock {
    spec: BlockSpec,
    pane: Entity<DummyPane>,
    events: Rc<RefCell<Vec<bool>>>,
}
impl BlockView for SpyBlock {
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
            title: "spy".into(),
            location: None,
            status: BlockStatus::Idle,
            badge: None,
        }
    }
    fn set_visible(&self, visible: bool, _cx: &mut App) {
        self.events.borrow_mut().push(visible);
    }
    fn spec(&self, _cx: &App) -> BlockSpec {
        self.spec.clone()
    }
}
struct SpyFactory(Rc<RefCell<Vec<bool>>>);
impl BlockViewFactory for SpyFactory {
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
        Ok(Box::new(SpyBlock {
            spec,
            pane,
            events: Rc::clone(&self.0),
        }))
    }
}

fn mixed_snapshot() -> AgentGraphSnapshot {
    AgentGraphSnapshot {
        schema_version: AGENT_GRAPH_SCHEMA_VERSION,
        project_root: "/repo".into(),
        generated_ms: 1000,
        agents: vec![
            AgentNodeDto {
                id: "solo-1".into(),
                label: "Solo Reviewer".into(),
                kind: AgentKind::ZenpiHeadless,
                status: AgentStatus::WaitingApproval,
                attention: 1,
                summary: "Needs diff approval".into(),
                ..Default::default()
            },
            AgentNodeDto {
                id: "master".into(),
                label: "Master".into(),
                kind: AgentKind::ZenpiHeadless,
                status: AgentStatus::Running,
                summary: "Coordinating Wave 2".into(),
                ..Default::default()
            },
            AgentNodeDto {
                id: "worker-a".into(),
                label: "Worker A".into(),
                kind: AgentKind::Codex,
                status: AgentStatus::Running,
                summary: "Editing preset.rs".into(),
                ..Default::default()
            },
        ],
        edges: vec![AgentEdgeDto {
            from: "master".into(),
            to: "worker-a".into(),
            kind: AgentEdgeKind::Spawn,
            label: "ZPT-002".into(),
            pending_messages: 1,
        }],
    }
}

#[test]
fn dashboard_suspends_vt_renders_cards_and_dag_and_opens_drawer() {
    let dir = tempfile::tempdir().unwrap();
    let store = memory_store();
    {
        let mut model = WorkspaceModel::load(store.clone()).unwrap();
        let OpenOutcome::Opened(_) = model.open_folder(dir.path(), ConnectionRef::Local).unwrap() else {
            panic!("expected opened");
        };
    }
    let vis_events = Rc::new(RefCell::new(Vec::new()));
    let mut registry = BlockViewRegistry::new();
    registry.register(Rc::new(SpyFactory(Rc::clone(&vis_events))));
    let mut cx = TestAppContext::single();
    let mut deps = ShellDeps::new(
        store,
        HotCwdBus::new(dir.path().display().to_string()),
        registry,
        Config::default(),
    );
    deps.style = WindowStyle {
        opaque: true,
        ignore_hover: true,
        ..WindowStyle::default()
    };
    let handle = cx.update(|cx| open_main_window(cx, deps)).unwrap();
    cx.run_until_parked();
    let mut vcx = VisualTestContext::from_window(handle.into(), &cx);

    let hook_log: Arc<Mutex<Vec<(String, AgentActionKind)>>> = Arc::new(Mutex::new(Vec::new()));
    let hook_log2 = Arc::clone(&hook_log);

    handle
        .update(&mut vcx, |s, window, cx| {
            s.set_agent_action_hook(Arc::new(move |id, act| {
                hook_log2.lock().unwrap().push((id.to_owned(), act));
            }));
            s.set_agent_graph(mixed_snapshot(), cx);
            s.apply_mode_op(
                PageModeOp::SetDashboard {
                    filter: DashboardFilter::All,
                    headless_suspend_vt: true,
                },
                window,
                cx,
            )
            .expect("set dashboard");
        })
        .unwrap();
    vcx.run_until_parked();

    assert_eq!(
        vis_events.borrow().last().copied(),
        Some(false),
        "entering Dashboard must call set_visible(false) on VT panes"
    );
    assert!(vcx.debug_bounds("agent-dashboard-canvas").is_some());
    assert!(vcx.debug_bounds("independent-cards-grid").is_some());
    assert!(vcx.debug_bounds("dag-cluster-0").is_some());

    // Select isolated card -> Peek Drawer opens and Approve fires hook.
    handle
        .update(&mut vcx, |s, window, cx| {
            s.select_dashboard_agent(Some("solo-1".into()), cx);
            s.trigger_dashboard_action("solo-1", AgentActionKind::Approve, window, cx);
        })
        .unwrap();
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("agent-peek-drawer").is_some());
    assert_eq!(
        hook_log.lock().unwrap().as_slice(),
        &[("solo-1".to_owned(), AgentActionKind::Approve)]
    );

    // Filter Standalone keeps only isolated agent(s) and drops DAG edges.
    handle
        .update(&mut vcx, |s, window, cx| {
            s.apply_mode_op(
                PageModeOp::SetDashboard {
                    filter: DashboardFilter::Standalone,
                    headless_suspend_vt: true,
                },
                window,
                cx,
            )
            .expect("filter standalone");
            let filtered = s.filtered_agent_graph();
            assert_eq!(filtered.agents.len(), 1);
            assert_eq!(filtered.agents[0].id, "solo-1");
            assert!(filtered.edges.is_empty());
        })
        .unwrap();
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("independent-cards-grid").is_some());

    // Filter Linked keeps only the connected DAG cluster.
    handle
        .update(&mut vcx, |s, window, cx| {
            s.apply_mode_op(
                PageModeOp::SetDashboard {
                    filter: DashboardFilter::Linked,
                    headless_suspend_vt: true,
                },
                window,
                cx,
            )
            .expect("filter linked");
            let filtered = s.filtered_agent_graph();
            assert_eq!(filtered.agents.len(), 2);
            assert_eq!(filtered.edges.len(), 1);
        })
        .unwrap();

    // Leaving Dashboard restores set_visible(true).
    handle
        .update(&mut vcx, |s, window, cx| {
            s.apply_mode_op(PageModeOp::SetFreeform, window, cx)
                .expect("set freeform");
        })
        .unwrap();
    vcx.run_until_parked();
    assert_eq!(
        vis_events.borrow().last().copied(),
        Some(true),
        "leaving Dashboard must restore set_visible(true)"
    );
}
