//! Block mounting with mock `BlockViewFactory` stubs registered in a `BlockViewRegistry`:
//! the shell's headless mount plan, then real mounting in a GPUI test window. Unknown
//! kinds, missing block rows and failing factories all become placeholder panes.
use crate::open_new;
use gpui::{
    AnyView, App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, Render, TestAppContext,
    Window, div,
};
use std::cell::RefCell;
use std::rc::Rc;
use zenterm_chrome_closure::memory_store;
use zenterm_config::Config;
use zenterm_core::new_id;
use zenterm_cwd::HotCwdBus;
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, ShellHostApi};
use zenterm_view_api::{BlockHeader, BlockId, BlockSpec, BlockStatus, Placement, view_kind};
use zenterm_window_shell::mount::{MountPlan, PLACEHOLDER_KIND, placeholder_header, plan_mount};
use zenterm_window_shell::{ShellCore, ShellDeps, WindowStyle, open_main_window};
use zenterm_workspace_model::WorkspaceModel;

/// Kind with a factory that always fails.
const BROKEN: &str = "broken";
/// Kind nobody registers.
const UNKNOWN: &str = "settings";

/// Every `create` call a mock factory saw: `(kind, block, cwd)`.
type CreateLog = Rc<RefCell<Vec<(&'static str, BlockId, Option<String>)>>>;

/// Mock factory: records each call, then creates a [`MockBlock`] (or fails if `fail`).
struct MockFactory {
    kind: &'static str,
    fail: bool,
    log: CreateLog,
}

impl BlockViewFactory for MockFactory {
    fn kind(&self) -> &'static str {
        self.kind
    }

    fn create(
        &self,
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        _window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>> {
        self.log
            .borrow_mut()
            .push((self.kind, spec.block_id.clone(), spec.cwd.clone()));
        if self.fail {
            anyhow::bail!("mock factory for {} refuses", self.kind);
        }
        // The host handed to factories is live: tokens come from the shell.
        let _tokens = host.tokens(cx);
        let pane = cx.new(|cx| MockPane {
            focus: cx.focus_handle(),
        });
        Ok(Box::new(MockBlock {
            kind: self.kind,
            pane,
            spec,
        }))
    }
}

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
        div()
    }
}

struct MockBlock {
    kind: &'static str,
    pane: Entity<MockPane>,
    spec: BlockSpec,
}

impl BlockView for MockBlock {
    fn kind(&self) -> &'static str {
        self.kind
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
            title: format!("mock {}", self.kind),
            location: self.spec.cwd.clone(),
            status: BlockStatus::Idle,
            badge: None,
        }
    }
    fn spec(&self, _cx: &App) -> BlockSpec {
        self.spec.clone()
    }
}

fn registry(log: &CreateLog) -> BlockViewRegistry {
    let mut r = BlockViewRegistry::new();
    for (kind, fail) in [
        (view_kind::TERM, false),
        (view_kind::FILES, false),
        (BROKEN, true),
    ] {
        r.register(Rc::new(MockFactory {
            kind,
            fail,
            log: log.clone(),
        }));
    }
    r
}

#[test]
fn mock_factory_mounting() {
    let log: CreateLog = Rc::default();
    let reg = registry(&log);
    assert_eq!(reg.kinds(), vec![BROKEN, view_kind::FILES, view_kind::TERM]);

    // Seed a tab whose panes cover every mount path: two registered kinds, an unknown
    // kind, a failing factory, and a block whose persisted row went missing.
    let dir = tempfile::tempdir().expect("tempdir");
    let store = memory_store();
    let mut model = WorkspaceModel::load(store.clone()).expect("load");
    open_new(&mut model, dir.path());
    let mut core = ShellCore::new(model, HotCwdBus::new("/home/closure"), view_kind::TERM);
    core.refresh().expect("refresh");
    let tab = core.active_tab_id().expect("tab");
    let term = core.focused().expect("default terminal pane");
    let mut add = |kind: &str| {
        let spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), kind).with_cwd("/srv/x");
        let id = spec.block_id.clone();
        core.add_block(&tab, spec, Placement::SplitRight).expect("add");
        id
    };
    let files = add(view_kind::FILES);
    let unknown = add(UNKNOWN);
    let broken = add(BROKEN);
    let orphan = add(view_kind::TERM);
    store
        .delete_block(&orphan)
        .expect("drop the row behind the layout");

    // Headless path: restore from the store and plan every mount.
    let model = WorkspaceModel::load(store.clone()).expect("reload");
    let mut core = ShellCore::new(model, HotCwdBus::new("/home/closure"), view_kind::TERM);
    core.refresh().expect("refresh");
    let (_, panes) = core.active_panes().expect("panes");
    assert_eq!(panes.mounted_blocks().len(), 5);
    let kind_of = |b: &BlockId| panes.specs[b].view.clone();
    assert_eq!(kind_of(&orphan), "", "a missing row restores as an empty spec");
    for b in panes.mounted_blocks() {
        let kind = kind_of(&b);
        match plan_mount(&reg, &kind) {
            MountPlan::Factory(f) => {
                assert!([view_kind::TERM, view_kind::FILES, BROKEN].contains(&kind.as_str()));
                assert_eq!(f.kind(), kind, "the factory registered for the spec's kind");
            }
            MountPlan::Placeholder { kind: k } => {
                assert!(b == unknown || b == orphan, "{b} ({kind}) unexpectedly unmounted");
                assert_eq!(k, kind);
                let h = placeholder_header(&panes.specs[&b]);
                if kind.is_empty() {
                    assert_eq!(h.title, "Missing block");
                } else {
                    assert!(h.title.contains(UNKNOWN), "{}", h.title);
                    assert_eq!(h.location.as_deref(), Some("/srv/x"));
                }
            }
        }
    }
    assert!(log.borrow().is_empty(), "planning never instantiates views");

    // Real mounting: the shell window (GPUI test platform) mounts every restored block
    // through the registry. Factories see the persisted spec; failures and unknown kinds
    // degrade to placeholders instead of breaking the window.
    let mut cx = TestAppContext::single();
    let mut deps = ShellDeps::new(
        store.clone(),
        HotCwdBus::new("/home/closure"),
        reg,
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
    let mounted = handle
        .update(&mut cx, |shell, _window, _cx| {
            [&term, &files, &unknown, &broken, &orphan].map(|b| shell.mounted_kind(b))
        })
        .expect("window alive");
    assert_eq!(
        mounted,
        [
            Some(view_kind::TERM),
            Some(view_kind::FILES),
            Some(PLACEHOLDER_KIND),
            Some(PLACEHOLDER_KIND),
            Some(PLACEHOLDER_KIND),
        ]
    );
    let calls = log.borrow().clone();
    let called: Vec<(&str, &BlockId)> = calls.iter().map(|(k, b, _)| (*k, b)).collect();
    assert_eq!(called.len(), 3, "one create per registered block: {called:?}");
    for want in [
        (view_kind::TERM, &term),
        (view_kind::FILES, &files),
        (BROKEN, &broken),
    ] {
        assert!(called.contains(&want), "{want:?} not created: {called:?}");
    }
    let files_cwd = calls
        .iter()
        .find(|(_, b, _)| b == &files)
        .and_then(|c| c.2.clone());
    assert_eq!(
        files_cwd.as_deref(),
        Some("/srv/x"),
        "factories receive the persisted spec"
    );

    // Re-syncing (a layout change) does not re-create mounted views.
    handle
        .update(&mut cx, |shell, _window, cx| shell.toggle_rail(cx))
        .expect("window alive");
    cx.run_until_parked();
    assert_eq!(log.borrow().len(), 3, "views are mounted once");
}
