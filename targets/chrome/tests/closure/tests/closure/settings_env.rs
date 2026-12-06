//! CHR-007: Settings "+ Variable" saves (`blueprints/V12_FIXES_SPEC.md` §3), driven
//! headlessly: the real `SettingsView` (real `SettingsFactory`) mounted by the real window
//! shell on the GPUI test platform (no real window, no focus stealing). Pointer input goes
//! through the platform event path (`simulate_click` / `simulate_input`), so the window
//! shell's capture-phase key routing, pane focus and overlay scrim all take part.
//!
//! Root cause (regression-tested by `clicks_inside_the_overlay_never_close_it`): the
//! Settings page opens as the ephemeral overlay, drawn over a scrim whose mouse-down closes
//! the overlay. GPUI delivers a press to every hitbox under the pointer unless one occludes,
//! and the overlay pane did not, so the click on "+ Variable" (or any field) also closed
//! the page and the edit was dropped without a save.
use crate::open_new;
use gpui::{
    AnyView, App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    Modifiers, Render, ScrollDelta, ScrollWheelEvent, Styled, TestAppContext, TouchPhase, VisualTestContext,
    Window, WindowHandle, div, point, px,
};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use zenterm_chrome_closure::memory_store;
use zenterm_config::Config;
use zenterm_config::env::EnvLayer;
use zenterm_cwd::HotCwdBus;
use zenterm_settings_view::model::{EnvBackend, RpcEnvBackend, ScopeKind};
use zenterm_settings_view::{EnvPageState, SettingsFactory, SettingsOptions, SettingsView};
use zenterm_store::Store;
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, ShellHostApi};
use zenterm_view_api::{BlockHeader, BlockId, BlockSpec, BlockStatus, EnvOverride, view_kind};
use zenterm_window_shell::{OpenSettings, ShellDeps, SplitRight, WindowShell, WindowStyle, open_main_window};
use zenterm_workspace_model::WorkspaceModel;

// ----- fixtures -----------------------------------------------------------------------------

/// In-memory backend recording every `env.set`.
#[derive(Default)]
pub(crate) struct Recording {
    pub(crate) layers: Mutex<HashMap<String, Value>>,
    pub(crate) sets: Mutex<Vec<(String, Value)>>,
}

impl Recording {
    pub(crate) fn layer(&self, scope_prefix: &str) -> Option<Value> {
        self.layers
            .lock()
            .unwrap()
            .iter()
            .find(|(k, _)| k.starts_with(scope_prefix))
            .map(|(_, v)| v.clone())
    }
    pub(crate) fn sets_for(&self, scope_prefix: &str) -> Vec<Value> {
        self.sets
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, _)| k.starts_with(scope_prefix))
            .map(|(_, v)| v.clone())
            .collect()
    }
}

impl EnvBackend for Recording {
    fn get(&self, scope: &str) -> anyhow::Result<EnvLayer> {
        let v = self
            .layers
            .lock()
            .unwrap()
            .get(scope)
            .cloned()
            .unwrap_or_else(|| json!({}));
        Ok(EnvLayer::from_json(&v)?)
    }
    fn set(&self, scope: &str, entries: Value) -> anyhow::Result<()> {
        self.sets
            .lock()
            .unwrap()
            .push((scope.to_owned(), entries.clone()));
        self.layers.lock().unwrap().insert(scope.to_owned(), entries);
        Ok(())
    }
}

/// Every terminal spec the mock `term` factory mounted (with its resolved layered env).
pub(crate) type TermLog = Rc<RefCell<Vec<BlockSpec>>>;

pub(crate) struct MockTermFactory(pub(crate) TermLog);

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
        self.0.borrow_mut().push(spec.clone());
        let pane = cx.new(|cx| MockPane {
            focus: cx.focus_handle(),
        });
        Ok(Box::new(MockTerm { pane, spec }))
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
        // Tracked like a real terminal, so actions dispatched while it is focused bubble
        // up to the window shell.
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

/// How the shell is wired for a test.
pub(crate) struct Wiring {
    pub(crate) backend: Arc<dyn EnvBackend>,
    pub(crate) store: Arc<Store>,
    /// `settings.toml` folder; also enables layered env for new terminals.
    pub(crate) config_dir: PathBuf,
    pub(crate) secrets: Arc<dyn zenterm_secrets::SecretStore>,
}

/// The real window shell (GPUI test platform) with the real Settings factory and a mock
/// terminal factory; Settings opened with `Cmd+,` (`OpenSettings`).
pub(crate) struct Page {
    pub(crate) cx: VisualTestContext,
    pub(crate) handle: WindowHandle<WindowShell>,
    pub(crate) terms: TermLog,
    _dir: tempfile::TempDir,
}

pub(crate) fn open_page(w: Wiring) -> Page {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut model = WorkspaceModel::load(w.store.clone()).expect("load");
    if model.workspaces().is_empty() {
        open_new(&mut model, dir.path());
    }
    let terms: TermLog = Rc::default();
    let mut registry = BlockViewRegistry::new();
    let opts = SettingsOptions {
        config_dir: w.config_dir.clone(),
        home: dir.path().to_path_buf(),
        pointer_effects: false,
        ..SettingsOptions::default()
    };
    registry.register(Rc::new(SettingsFactory::new(w.backend).with_options(opts)));
    registry.register(Rc::new(MockTermFactory(terms.clone())));
    let mut cx = TestAppContext::single();
    let mut deps = ShellDeps::new(
        w.store,
        HotCwdBus::new("/home/closure"),
        registry,
        Config::default(),
    );
    deps.style = WindowStyle {
        opaque: true,
        ignore_hover: true,
        ..WindowStyle::default()
    };
    deps.env_secrets = Some(w.secrets);
    deps.config_dir = Some(w.config_dir);
    deps.home = Some("/home/closure".into());
    let handle = cx
        .update(|cx| open_main_window(cx, deps))
        .expect("open the shell window");
    cx.run_until_parked();
    let cx = VisualTestContext::from_window(handle.into(), &cx);
    let mut p = Page {
        cx,
        handle,
        terms,
        _dir: dir,
    };
    p.reopen();
    p
}

pub(crate) fn recording_page() -> (Arc<Recording>, Page, tempfile::TempDir) {
    let backend = Arc::new(Recording::default());
    let cfg = tempfile::tempdir().expect("config dir");
    let p = open_page(Wiring {
        backend: backend.clone(),
        store: memory_store(),
        config_dir: cfg.path().to_path_buf(),
        secrets: Arc::new(zenterm_secrets::MemoryStore::default()),
    });
    (backend, p, cfg)
}

impl Page {
    /// `Cmd+,`: opens (or re-scopes) the Settings page.
    pub(crate) fn reopen(&mut self) {
        self.cx.dispatch_action(OpenSettings);
        self.cx.run_until_parked();
        assert!(self.settings_block().is_some(), "Settings did not open");
    }

    pub(crate) fn settings_block(&mut self) -> Option<BlockId> {
        self.handle
            .update(&mut self.cx, |shell, _, _| {
                shell
                    .blocks()
                    .all()
                    .into_iter()
                    .find(|(_, v)| v.kind() == "settings")
                    .map(|(b, _)| b)
            })
            .expect("window alive")
    }

    pub(crate) fn state(&mut self) -> EnvPageState {
        let block = self.settings_block().expect("Settings is open");
        self.handle
            .update(&mut self.cx, |shell, _, cx| {
                let v = shell.blocks().view(&block).expect("view");
                let view = v.view().downcast::<SettingsView>().expect("a SettingsView");
                view.read(cx).page_state()
            })
            .expect("window alive")
    }

    /// Click `selector`, first scrolling the Settings page into view ([`click_visible`]).
    pub(crate) fn click(&mut self, selector: &'static str) {
        click_visible(&mut self.cx, selector);
    }

    pub(crate) fn scope(&mut self, k: ScopeKind) {
        let sel = match k {
            ScopeKind::Global => "settings-scope-GLOBAL",
            ScopeKind::Tab => "settings-scope-TAB",
            ScopeKind::Page => "settings-scope-PAGE",
        };
        self.click(sel);
        assert_eq!(self.state().scope, k);
    }

    pub(crate) fn typing(&mut self, text: &str) {
        self.cx.simulate_input(text);
    }

    pub(crate) fn key(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
    }

    /// "+ Variable", then `NAME` `Tab` `VALUE` `Enter`.
    pub(crate) fn add(&mut self, name: &str, value: &str) {
        self.click("settings-add-variable");
        self.typing(name);
        self.key("tab");
        if !value.is_empty() {
            self.typing(value);
        }
        self.key("enter");
    }

    /// A press on the canvas outside the overlay: the scrim, which closes the page.
    pub(crate) fn click_scrim(&mut self) {
        self.cx
            .simulate_click(point(px(24.0), px(120.0)), Modifiers::none());
        self.cx.run_until_parked();
    }

    pub(crate) fn rows(&mut self) -> Vec<(String, String)> {
        self.state().rows
    }
}

/// Click `selector`, first scrolling the Settings page (wheel over it) until the target
/// is inside the visible page, as a user would.
pub(crate) fn click_visible(cx: &mut VisualTestContext, selector: &'static str) {
    for _ in 0..40 {
        let b = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not rendered"));
        let Some(page) = cx.debug_bounds("settings-view") else {
            break;
        };
        let (top, bottom) = (page.top() + px(8.0), page.bottom() - px(8.0));
        let dy = if b.bottom() > bottom {
            -(b.bottom() - bottom + px(16.0))
        } else if b.top() < top {
            top - b.top() + px(16.0)
        } else {
            break;
        };
        cx.simulate_event(ScrollWheelEvent {
            position: point(page.center().x, page.top() + px(40.0)),
            delta: ScrollDelta::Pixels(point(px(0.0), dy)),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
        });
        cx.run_until_parked();
    }
    let b = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not rendered"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

pub(crate) fn row(n: &str, v: &str) -> (String, String) {
    (n.to_owned(), v.to_owned())
}

// ----- the reported flow ----------------------------------------------------------------------

#[test]
fn clicks_inside_the_overlay_never_close_it() {
    let (_b, mut p, _cfg) = recording_page();
    for sel in [
        "settings-scope-GLOBAL",
        "settings-preview",
        "settings-scope-TAB",
        "settings-add-variable",
    ] {
        p.click(sel);
        assert!(
            p.settings_block().is_some(),
            "a click on {sel} closed the Settings overlay"
        );
    }
    // Outside the overlay the scrim still dismisses it.
    p.click_scrim();
    assert!(
        p.settings_block().is_none(),
        "the scrim no longer closes the overlay"
    );
}

#[test]
fn add_variable_type_tab_enter_saves() {
    let (b, mut p, _cfg) = recording_page();
    assert_eq!(
        p.state().scope,
        ScopeKind::Page,
        "Cmd+, starts on the focused PAGE"
    );
    p.scope(ScopeKind::Global);

    // 1. "+ Variable" adds a row and starts editing its name; typed characters appear.
    p.click("settings-add-variable");
    let s = p.state();
    assert_eq!(s.rows, vec![row("", "")]);
    assert_eq!(s.editing, Some((0, "name", String::new())));
    p.typing("FOO");
    assert_eq!(p.state().editing, Some((0, "name", "FOO".to_owned())));

    // 2. Tab moves to the value and saves the now valid, name-only row as FOO="".
    p.key("tab");
    let s = p.state();
    assert_eq!(s.editing, Some((0, "value", String::new())));
    assert_eq!(b.sets_for("global"), vec![json!({"FOO": ""})]);
    p.typing("bar baz");
    assert_eq!(p.state().editing, Some((0, "value", "bar baz".to_owned())));
    p.key("enter");
    let s = p.state();
    assert_eq!(s.editing, None);
    assert_eq!(s.rows, vec![row("FOO", "bar baz")]);
    assert_eq!(s.status, "Saved");
    assert_eq!(b.layer("global"), Some(json!({"FOO": "bar baz"})));
    assert!(p.settings_block().is_some());

    // 4. A fresh view shows the saved row.
    p.click_scrim();
    assert!(p.settings_block().is_none());
    p.reopen();
    p.scope(ScopeKind::Global);
    assert_eq!(p.rows(), vec![row("FOO", "bar baz")]);
}

// ----- every exit path commits and saves --------------------------------------------------------

#[test]
fn every_exit_path_commits_and_saves() {
    let (b, mut p, _cfg) = recording_page();

    // Clicking elsewhere on the page.
    p.scope(ScopeKind::Global);
    p.click("settings-add-variable");
    p.typing("CLICKED");
    p.click("settings-preview");
    assert_eq!(p.state().editing, None);
    assert_eq!(b.layer("global"), Some(json!({"CLICKED": ""})));

    // Switching scope.
    p.scope(ScopeKind::Page);
    p.click("settings-add-variable");
    p.typing("SWITCHED");
    p.key("tab");
    p.typing("v1");
    p.scope(ScopeKind::Tab);
    assert_eq!(b.layer("tab:"), Some(json!({"SWITCHED": "v1"})));

    // Closing the page from the scrim, mid-edit.
    p.click("settings-add-variable");
    p.typing("SCRIM");
    p.key("tab");
    p.typing("closed");
    p.click_scrim();
    assert!(p.settings_block().is_none());
    assert_eq!(b.layer("ws:"), Some(json!({"SCRIM": "closed"})));

    // Closing the page with Cmd+W, mid-edit (no click at all: the release flush).
    p.reopen();
    p.scope(ScopeKind::Tab);
    assert_eq!(p.rows(), vec![row("SCRIM", "closed")]);
    p.click("settings-add-variable");
    p.typing("KEYBOARD");
    p.key("cmd-w");
    assert!(p.settings_block().is_none(), "Cmd+W closes the overlay first");
    assert_eq!(b.layer("ws:"), Some(json!({"SCRIM": "closed", "KEYBOARD": ""})));

    // Leaving the window saves what was typed (the row keeps it).
    p.reopen();
    p.scope(ScopeKind::Global);
    p.click("settings-add-variable");
    p.typing("AWAY");
    // The test platform only deactivates the active window: activate it first.
    p.cx.update(|window, _| window.activate_window());
    p.cx.run_until_parked();
    assert_eq!(
        b.layer("global"),
        Some(json!({"CLICKED": ""})),
        "nothing saved yet"
    );
    p.cx.deactivate_window();
    assert_eq!(b.layer("global"), Some(json!({"CLICKED": "", "AWAY": ""})));
    assert_eq!(p.rows(), vec![row("CLICKED", ""), row("AWAY", "")]);

    // Reopening shows every saved row in every scope.
    p.click_scrim();
    p.reopen();
    p.scope(ScopeKind::Global);
    assert_eq!(p.rows(), vec![row("AWAY", ""), row("CLICKED", "")]);
    p.scope(ScopeKind::Page);
    assert_eq!(p.rows(), vec![row("SWITCHED", "v1")]);
}

// ----- invalid rows ----------------------------------------------------------------------------

#[test]
fn invalid_rows_keep_input_and_show_their_reason() {
    let (b, mut p, _cfg) = recording_page();
    p.scope(ScopeKind::Global);
    p.add("1BAD", "kept");
    let s = p.state();
    assert_eq!(
        s.rows,
        vec![row("1BAD", "kept")],
        "typed input is never discarded"
    );
    assert_eq!(s.errors.len(), 1);
    assert_eq!(s.errors[0].0, 0);
    assert!(s.errors[0].1.contains("letters, digits"), "{:?}", s.errors);
    assert_eq!(s.status, "Invalid");
    assert_eq!(b.layer("global"), None, "nothing valid to save yet");

    // A valid row saves as soon as it is valid, whatever the invalid row holds.
    p.add("GOOD", "");
    let s = p.state();
    assert_eq!(s.rows, vec![row("1BAD", "kept"), row("GOOD", "")]);
    assert_eq!(b.layer("global"), Some(json!({"GOOD": ""})));
    assert_eq!(s.status, "Invalid", "the invalid row still asks for a fix");

    // Fixing the name saves it; the value typed earlier is still there.
    p.click("settings-name-0");
    p.key("home delete");
    p.key("enter");
    let s = p.state();
    assert_eq!(s.rows, vec![row("BAD", "kept"), row("GOOD", "")]);
    assert!(s.errors.is_empty());
    assert_eq!(b.layer("global"), Some(json!({"BAD": "kept", "GOOD": ""})));
    assert_eq!(s.status, "Saved");

    // Reserved names and duplicates explain themselves on the row too.
    p.add("TERM", "dumb");
    p.add("GOOD", "again");
    let s = p.state();
    let reasons: HashMap<usize, String> = s.errors.into_iter().collect();
    assert!(reasons[&2].contains("reserved"), "{reasons:?}");
    assert!(reasons[&3].contains("already set"), "{reasons:?}");
    assert_eq!(s.rows[2], row("TERM", "dumb"));
    assert_eq!(s.rows[3], row("GOOD", "again"));
}

// ----- the real daemon: GLOBAL in settings.toml, TAB / PAGE in meta, new terminals ------------

pub(crate) fn daemon(dir: &Path) -> zenterm_srv::Server {
    let cfg = zenterm_srv::ServerConfig {
        socket_path: dir.join("run/srv.sock"),
        db_path: dir.join("data/zenterm.db"),
        config_dir: dir.join("config"),
        home: "/home/closure".into(),
    };
    std::fs::create_dir_all(&cfg.config_dir).expect("config dir");
    let mem: Arc<dyn zenterm_secrets::SecretStore> = Arc::new(zenterm_secrets::MemoryStore::default());
    zenterm_srv::Server::start_with(
        cfg,
        zenterm_srv::StartOptions {
            env_secrets: Some(mem),
            ..Default::default()
        },
    )
    .expect("start the daemon")
}

pub(crate) fn env_of(spec: &BlockSpec) -> HashMap<String, String> {
    spec.env
        .iter()
        .filter_map(|o| match o {
            EnvOverride::Set(k, v) => Some((k.clone(), v.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn layers_persist_through_the_real_daemon() {
    let d = tempfile::tempdir().expect("tempdir");
    let server = daemon(d.path());
    let store = server.store();
    let config_dir = d.path().join("config");
    let mut p = open_page(Wiring {
        backend: Arc::new(RpcEnvBackend::new(server.socket_path().to_path_buf())),
        store: store.clone(),
        config_dir: config_dir.clone(),
        secrets: Arc::new(zenterm_secrets::MemoryStore::default()),
    });

    p.scope(ScopeKind::Global);
    p.add("ZT_GLOBAL", "g");
    p.scope(ScopeKind::Tab);
    p.add("ZT_TAB", "t");
    p.scope(ScopeKind::Page);
    p.add("ZT_PAGE", "p");
    p.add("ZT_NAME_ONLY", "");
    assert_eq!(p.state().status, "Saved");

    // GLOBAL lands in settings.toml [env]; TAB / PAGE in workspace / tab meta.
    let global = zenterm_config::env::read_global(&config_dir).expect("read settings.toml");
    assert_eq!(global.to_json(), json!({"ZT_GLOBAL": "g"}));
    let text = std::fs::read_to_string(config_dir.join("settings.toml")).expect("settings.toml");
    assert!(text.contains("[env]") && text.contains("ZT_GLOBAL"), "{text}");
    let check_meta = |why: &str| {
        let ws = store.list_workspaces().expect("workspaces");
        assert_eq!(ws.len(), 1);
        assert_eq!(ws[0].meta.get("env"), Some(&json!({"ZT_TAB": "t"})), "{why}");
        let tabs = store.list_tabs(&ws[0].id).expect("tabs");
        assert_eq!(
            tabs[0].meta.get("env"),
            Some(&json!({"ZT_PAGE": "p", "ZT_NAME_ONLY": ""})),
            "{why}"
        );
    };
    check_meta("after the saves");

    // A fresh view shows them.
    p.click_scrim();
    p.reopen();
    assert_eq!(p.rows(), vec![row("ZT_NAME_ONLY", ""), row("ZT_PAGE", "p")]);
    p.scope(ScopeKind::Tab);
    assert_eq!(p.rows(), vec![row("ZT_TAB", "t")]);
    p.scope(ScopeKind::Global);
    assert_eq!(p.rows(), vec![row("ZT_GLOBAL", "g")]);
    p.click_scrim();

    // A new terminal resolves all three layers.
    let before = p.terms.borrow().len();
    p.cx.dispatch_action(SplitRight);
    p.cx.run_until_parked();
    let terms = p.terms.borrow().clone();
    assert_eq!(terms.len(), before + 1, "the split mounted one terminal");
    let env = env_of(terms.last().expect("new terminal"));
    assert_eq!(env.get("ZT_GLOBAL").map(String::as_str), Some("g"));
    assert_eq!(env.get("ZT_TAB").map(String::as_str), Some("t"));
    assert_eq!(env.get("ZT_PAGE").map(String::as_str), Some("p"));
    assert_eq!(env.get("ZT_NAME_ONLY").map(String::as_str), Some(""));

    // The shell's own writes (layout, focus) never clobber the layers.
    check_meta("after the shell wrote its layout");
    drop(p);
    server.shutdown();
}
