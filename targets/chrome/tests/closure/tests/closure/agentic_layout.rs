//! CHR-012: agentic layout CRUD, root splits, atomic 2×6 bento grid, zero-restart optimal
//! reflow, clean block/tab teardown, and live geometry queries (`V14_ZT_AGENTIC_LAYOUT_SPEC.md` §2.3).

use crate::open_new;
use gpui::{
    AnyView, App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, Render, TestAppContext,
    VisualTestContext, Window, WindowHandle, div, px, size,
};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use zenterm_chrome_closure::memory_store;
use zenterm_config::Config;
use zenterm_core::new_id;
use zenterm_cwd::HotCwdBus;
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, ShellHostApi};
use zenterm_view_api::{
    BlockHeader, BlockId, BlockSpec, BlockStatus, DesignTokens, LayoutControl, LayoutZone, Placement,
    ResizeTarget, TabControl, ThemeMode, view_kind,
};
use zenterm_window_shell::{ShellDeps, WindowShell, WindowStyle, open_main_window};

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
        div()
    }
}

struct CountingBlock {
    spec: BlockSpec,
    entity: Entity<CountingPane>,
}
impl BlockView for CountingBlock {
    fn kind(&self) -> &'static str {
        view_kind::TERM
    }
    fn block_id(&self) -> &BlockId {
        &self.spec.block_id
    }
    fn view(&self) -> AnyView {
        self.entity.clone().into()
    }
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.entity.read(cx).focus.clone()
    }
    fn header(&self, _cx: &App) -> BlockHeader {
        BlockHeader {
            title: "term".into(),
            location: self.spec.cwd.clone(),
            status: BlockStatus::Idle,
            badge: None,
        }
    }
    fn spec(&self, _cx: &App) -> BlockSpec {
        self.spec.clone()
    }
    fn grid_size(&self, _cx: &App) -> Option<(u16, u16)> {
        Some((80, 24))
    }
}

struct CountingTermFactory {
    created: Arc<AtomicUsize>,
}
impl BlockViewFactory for CountingTermFactory {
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
        self.created.fetch_add(1, Ordering::SeqCst);
        let entity = cx.new(|cx| CountingPane {
            focus: cx.focus_handle(),
        });
        Ok(Box::new(CountingBlock { spec, entity }))
    }
}

fn start_shell(
    width: f32,
    height: f32,
) -> (
    VisualTestContext,
    WindowHandle<WindowShell>,
    Arc<AtomicUsize>,
    tempfile::TempDir,
) {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = memory_store();
    {
        let mut model = zenterm_workspace_model::WorkspaceModel::load(store.clone()).expect("load");
        open_new(&mut model, dir.path());
    }
    let created = Arc::new(AtomicUsize::new(0));
    let mut registry = BlockViewRegistry::new();
    registry.register(Rc::new(CountingTermFactory {
        created: created.clone(),
    }));
    let mut cx = TestAppContext::single();
    let mut deps = ShellDeps::new(
        store,
        HotCwdBus::new("/home/closure"),
        registry,
        Config::default(),
    );
    deps.tokens = DesignTokens::for_mode(ThemeMode::Dark);
    deps.style = WindowStyle {
        opaque: true,
        ignore_hover: true,
        ..WindowStyle::default()
    };
    let handle = cx.update(|cx| open_main_window(cx, deps)).expect("open shell");
    cx.run_until_parked();
    let vcx = VisualTestContext::from_window(handle.into(), &cx);
    vcx.simulate_window_resize(handle.into(), size(px(width), px(height)));
    vcx.run_until_parked();
    (vcx, handle, created, dir)
}

fn new_term_specs(n: usize) -> Vec<BlockSpec> {
    (0..n)
        .map(|_| BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), view_kind::TERM))
        .collect()
}

#[test]
fn atomic_2x6_grid_root_down_zero_restart_optimize_and_close() {
    let (mut cx, handle, created, _dir) = start_shell(3440.0, 1440.0);

    // 1. Atomic 2x6 grid in a new tab titled "W03" -> 12 equal panes (<= 1 px variance).
    let res = handle
        .update(&mut cx, |s, w, cx| {
            s.exec_open_grid(
                Some(2),
                Some(6),
                new_term_specs(12),
                true,
                Some("W03".into()),
                w,
                cx,
            )
        })
        .expect("window alive")
        .expect("open_grid");
    let tab_id = res["tab_id"].as_str().expect("tab_id").to_owned();
    let block_ids: Vec<String> = res["block_ids"]
        .as_array()
        .expect("block_ids")
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(block_ids.len(), 12);

    let blocks = handle
        .update(&mut cx, |s, w, cx| {
            s.query_blocks(None, Some(&tab_id), Some(view_kind::TERM), w, cx)
        })
        .expect("query_blocks");
    assert_eq!(blocks.len(), 12);
    let widths: Vec<f64> = blocks.iter().map(|b| b["rect"]["w"].as_f64().unwrap()).collect();
    let heights: Vec<f64> = blocks.iter().map(|b| b["rect"]["h"].as_f64().unwrap()).collect();
    let w_diff = widths.iter().cloned().fold(0.0, f64::max) - widths.iter().cloned().fold(f64::MAX, f64::min);
    let h_diff =
        heights.iter().cloned().fold(0.0, f64::max) - heights.iter().cloned().fold(f64::MAX, f64::min);
    assert!(
        w_diff <= 1.0 && h_diff <= 1.0,
        "2x6 variance too large: dw={w_diff} dh={h_diff}"
    );
    assert_eq!(blocks[0]["grid_size"]["cols"], 80);
    assert_eq!(blocks[0]["grid_size"]["rows"], 24);

    // 2. Zero-restart Optimize + Move + Swap + Resize + Balance: mounted views never recreated.
    let created_before = created.load(Ordering::SeqCst);
    let b0 = BlockId::new(&block_ids[0]);
    let b1 = BlockId::new(&block_ids[1]);
    handle
        .update(&mut cx, |s, w, cx| {
            s.exec_layout_op(
                None,
                LayoutControl::Resize {
                    target: ResizeTarget::Block(b0.clone()),
                    ratio: 0.30,
                },
                w,
                cx,
            )
            .expect("resize");
            s.exec_layout_op(
                None,
                LayoutControl::Move {
                    block: b0.clone(),
                    target: b1.clone(),
                    zone: LayoutZone::Center,
                },
                w,
                cx,
            )
            .expect("swap");
            s.exec_layout_op(None, LayoutControl::Balance { node: None }, w, cx)
                .expect("balance");
            let opt = s
                .exec_layout_op(
                    None,
                    LayoutControl::Optimize {
                        min_cols: 40,
                        min_rows: 12,
                        target_aspect: 1.6,
                        rows: None,
                        cols: None,
                    },
                    w,
                    cx,
                )
                .expect("optimize");
            assert_eq!((opt["rows"].as_u64(), opt["cols"].as_u64()), (Some(2), Some(6)));
        })
        .expect("window alive");
    assert_eq!(
        created.load(Ordering::SeqCst),
        created_before,
        "layout reflow/optimize must NEVER restart live views"
    );

    // 3. 1x6 + SplitRootDown -> full-width bottom row (never squished into col 1).
    let row_res = handle
        .update(&mut cx, |s, w, cx| {
            s.exec_open_grid(
                Some(1),
                Some(6),
                new_term_specs(6),
                true,
                Some("RowTest".into()),
                w,
                cx,
            )
        })
        .expect("window alive")
        .expect("1x6 grid");
    let row_tab = row_res["tab_id"].as_str().unwrap().to_owned();
    let bottom_spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), view_kind::TERM);
    let (bottom_id, _) = handle
        .update(&mut cx, |s, w, cx| {
            s.exec_open_block(bottom_spec, Placement::SplitRootDown, None, None, None, w, cx)
        })
        .expect("window alive")
        .expect("root-down");
    let tree = handle
        .update(&mut cx, |s, w, cx| s.query_layout_tree(None, w, cx))
        .expect("window alive")
        .expect("layout tree");
    let vp_w = tree["viewport"]["w"].as_f64().unwrap();
    let row_blocks = handle
        .update(&mut cx, |s, w, cx| {
            s.query_blocks(None, Some(&row_tab), None, w, cx)
        })
        .expect("window alive");
    let bottom = row_blocks
        .iter()
        .find(|b| b["id"].as_str() == Some(bottom_id.as_str()))
        .expect("bottom block present");
    let bw = bottom["rect"]["w"].as_f64().unwrap();
    assert!(
        (bw - vp_w).abs() <= 1.0,
        "root-down width {bw} != viewport {vp_w}"
    );

    // 4. Close block reaps block from layout/store/mounted views, and TabOp switches/closes tabs.
    handle
        .update(&mut cx, |s, w, cx| {
            let closed = s.exec_close_block(&bottom_id, w, cx).expect("close");
            assert_eq!(closed["status"], "closed");
            assert!(s.mounted_kind(&bottom_id).is_none());
            s.exec_tab_op(
                TabControl::Focus {
                    tab_id: zenterm_view_api::TabId::new("W03"),
                },
                w,
                cx,
            )
            .expect("switch by title");
            assert_eq!(s.core().active_tab_id().unwrap().as_str(), tab_id);
            s.exec_tab_op(
                TabControl::Close {
                    tab_id: zenterm_view_api::TabId::new(&row_tab),
                },
                w,
                cx,
            )
            .expect("close tab");
        })
        .expect("window alive");
}
