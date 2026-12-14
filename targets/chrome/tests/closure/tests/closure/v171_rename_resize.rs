//! CHR-019 / CHR-020 headless GPUI closure tests (`C-ZT-V171-RENAME-RESIZE-SPEC`):
//! 1. Cross-platform inline TAB/PAGE rename with native GPUI `EntityInputHandler` CJK IME
//!    composition & commit, pristine arrow collapse (no destructive wipe), and immediate
//!    keyboard focus restoration to the active terminal pane on `Enter` and `Escape`.
//! 2. Standard editing keys (`Shift+Arrows`, word/line selection), clipboard copy/paste with
//!    multi-line & Unicode bidi sanitization, and capture-phase non-hijacking (`Cmd+Shift+Left`,
//!    `Cmd+W`, etc. never reorder or close tabs while renaming).
//! 3. Validation error preservation (`Duplicate` / `Empty`) and ghost-rename cleanup when
//!    switching workspaces while editing an L2 tab.
use gpui::{
    AnyView, App, AppContext, ClipboardItem, Context, Entity, EntityInputHandler, FocusHandle, Focusable,
    InteractiveElement, IntoElement, Render, Styled, TestAppContext, VisualTestContext, Window, div,
};
use std::cell::RefCell;
use std::rc::Rc;
use zenterm_chrome_closure::memory_store;
use zenterm_config::Config;
use zenterm_core::ConnectionRef;
use zenterm_cwd::HotCwdBus;
use zenterm_two_layer_tabbar::{RenameError, TabHit};
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, ShellHostApi};
use zenterm_view_api::{BlockCommand, BlockHeader, BlockId, BlockSpec, BlockStatus, HostError, view_kind};
use zenterm_window_shell::{ShellDeps, WindowShell, WindowStyle, open_main_window};
use zenterm_workspace_model::{OpenOutcome, WorkspaceModel};

struct FocusPane {
    focus: FocusHandle,
}

impl Focusable for FocusPane {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for FocusPane {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().track_focus(&self.focus)
    }
}

struct FocusBlock {
    spec: BlockSpec,
    pane: Entity<FocusPane>,
}

impl BlockView for FocusBlock {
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
    fn handle_command(
        &self,
        _cmd: BlockCommand,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Result<(), HostError> {
        Ok(())
    }
}

struct FocusFactory {
    handles: Rc<RefCell<Vec<(BlockId, FocusHandle)>>>,
}

impl BlockViewFactory for FocusFactory {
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
        let pane = cx.new(|cx| FocusPane {
            focus: cx.focus_handle(),
        });
        let handle = pane.read(cx).focus.clone();
        self.handles.borrow_mut().push((spec.block_id.clone(), handle));
        Ok(Box::new(FocusBlock { spec, pane }))
    }
}

struct Harness {
    cx: VisualTestContext,
    shell: Entity<WindowShell>,
    handles: Rc<RefCell<Vec<(BlockId, FocusHandle)>>>,
    _dirs: Vec<tempfile::TempDir>,
}

impl Harness {
    fn open() -> Self {
        let store = memory_store();
        let mut model = WorkspaceModel::load(store.clone()).expect("model");
        let d1 = tempfile::tempdir().expect("d1");
        let d2 = tempfile::tempdir().expect("d2");
        let ws1 = match model.open_folder(d1.path(), ConnectionRef::Local).expect("ws1") {
            OpenOutcome::Opened(id) => id,
            other => panic!("unexpected {other:?}"),
        };
        let ws2 = match model.open_folder(d2.path(), ConnectionRef::Local).expect("ws2") {
            OpenOutcome::Opened(id) => id,
            other => panic!("unexpected {other:?}"),
        };
        model.rename(&ws1, "alpha").expect("rename ws1");
        model.rename(&ws2, "beta").expect("rename ws2");
        model.activate(&ws1).expect("activate ws1");
        let dev = model.new_term_tab(&ws1).expect("new term tab");
        model.rename_tab(&dev, "dev").expect("rename dev");
        drop(model);

        let handles = Rc::new(RefCell::new(Vec::new()));
        let mut registry = BlockViewRegistry::new();
        registry.register(Rc::new(FocusFactory {
            handles: handles.clone(),
        }));
        let mut deps = ShellDeps::new(store, HotCwdBus::new("/tmp"), registry, Config::default());
        deps.style = WindowStyle {
            opaque: true,
            ignore_hover: true,
            ..Default::default()
        };
        let test_cx = TestAppContext::single();
        let win = test_cx
            .update(|cx| open_main_window(cx, deps))
            .expect("open_main_window");
        let shell = win.entity(&test_cx).expect("shell");
        let cx = VisualTestContext::from_window(win.into(), &test_cx);
        cx.run_until_parked();
        Self {
            cx,
            shell,
            handles,
            _dirs: vec![d1, d2],
        }
    }

    fn active_pane_focused(&mut self) -> bool {
        let focused_block = self.cx.read(|cx| self.shell.read(cx).core().focused());
        let Some(block_id) = focused_block else {
            return false;
        };
        let handle = self
            .handles
            .borrow()
            .iter()
            .rev()
            .find(|(id, _)| *id == block_id)
            .map(|(_, h)| h.clone());
        let Some(handle) = handle else {
            return false;
        };
        self.cx.update(|window, _| handle.is_focused(window))
    }

    fn tabbar(&mut self) -> Entity<zenterm_two_layer_tabbar::TwoLayerTabBar> {
        self.cx.read(|cx| self.shell.read(cx).tabbar())
    }
}

#[test]
fn rename_ime_cjk_composition_commit_and_focus_return() {
    let mut h = Harness::open();
    assert!(h.active_pane_focused(), "terminal pane starts focused");

    let bar = h.tabbar();
    let ws1 =
        h.cx.read(|cx| h.shell.read(cx).core().model().workspaces()[0].id.clone());

    h.cx.update(|window, cx| {
        bar.update(cx, |b, cx| {
            b.begin_rename(TabHit::Workspace(ws1.clone()), window, cx)
        });
    });
    h.cx.run_until_parked();
    assert!(h.cx.read(|cx| bar.read(cx).is_renaming()));
    assert!(!h.active_pane_focused(), "focus moved to tab bar for rename");

    // Pressing Right while pristine collapses selection to the end without wiping "alpha".
    h.cx.simulate_keystrokes("right");
    h.cx.run_until_parked();
    assert_eq!(
        h.cx.read(|cx| bar.read(cx).rename_text().map(str::to_owned)),
        Some("alpha".into())
    );

    // Typing a printable character flows cleanly through GPUI's EntityInputHandler without
    // double-insertion.
    h.cx.simulate_keystrokes("-");
    h.cx.run_until_parked();
    assert_eq!(
        h.cx.read(|cx| bar.read(cx).rename_text().map(str::to_owned)),
        Some("alpha-".into())
    );

    // Simulate OS CJK IME composition (marked text) followed by commit.
    h.cx.update(|window, cx| {
        bar.update(cx, |b, cx| {
            b.replace_and_mark_text_in_range(None, "zh", None, window, cx);
            assert!(
                b.marked_text_range(window, cx).is_some(),
                "IME marked span active"
            );
            assert_eq!(b.rename_text(), Some("alpha-zh"));
            b.replace_text_in_range(None, "中文", window, cx);
            assert!(
                b.marked_text_range(window, cx).is_none(),
                "IME marked span committed"
            );
            assert_eq!(b.rename_text(), Some("alpha-中文"));
        });
    });
    h.cx.run_until_parked();

    // Commit via Enter: name persists AND keyboard focus returns directly to the active pane.
    h.cx.simulate_keystrokes("enter");
    h.cx.run_until_parked();
    assert!(!h.cx.read(|cx| bar.read(cx).is_renaming()));
    let persisted = h.cx.read(|cx| {
        h.shell.read(cx).core().model().workspaces()[0]
            .display_name()
            .to_owned()
    });
    assert_eq!(persisted, "alpha-中文");
    assert!(
        h.active_pane_focused(),
        "Enter after inline rename must restore focus to the active terminal pane"
    );
}

#[test]
fn rename_editing_keys_clipboard_and_capture_non_hijack() {
    let mut h = Harness::open();
    let bar = h.tabbar();
    let ws1 =
        h.cx.read(|cx| h.shell.read(cx).core().model().workspaces()[0].id.clone());
    let tabs_before: Vec<_> = h.cx.read(|cx| {
        h.shell
            .read(cx)
            .core()
            .model()
            .tabs(&ws1)
            .iter()
            .map(|t| t.id.clone())
            .collect()
    });
    assert_eq!(tabs_before.len(), 2);
    let dev_id = tabs_before[1].clone();

    h.cx.update(|window, cx| {
        bar.update(cx, |b, cx| {
            b.begin_rename(TabHit::Tab(dev_id.clone()), window, cx)
        });
    });
    h.cx.run_until_parked();

    // Collapse to end, select 2 chars ("ev") with Shift+Left, replace with "b" -> "db".
    h.cx.simulate_keystrokes("right shift-left shift-left b");
    h.cx.run_until_parked();
    assert_eq!(
        h.cx.read(|cx| bar.read(cx).rename_text().map(str::to_owned)),
        Some("db".into())
    );

    // Paste multi-line + bidi-override payload via platform paste shortcut.
    h.cx.update(|_, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(
            "\n  \n-v2\u{202E}X\nignored line".into(),
        ));
    });
    let paste_key = if cfg!(target_os = "macos") {
        "cmd-v"
    } else {
        "ctrl-v"
    };
    h.cx.simulate_keystrokes(paste_key);
    h.cx.run_until_parked();
    assert_eq!(
        h.cx.read(|cx| bar.read(cx).rename_text().map(str::to_owned)),
        Some("db-v2X".into()),
        "multi-line & bidi characters must be sanitized on paste"
    );

    // Chrome capture-phase shortcuts must NOT hijack rename (neither reorder nor close tab).
    if cfg!(target_os = "macos") {
        h.cx.simulate_keystrokes("cmd-shift-left");
        h.cx.simulate_keystrokes("cmd-w");
    } else {
        h.cx.simulate_keystrokes("ctrl-shift-left");
        h.cx.simulate_keystrokes("ctrl-shift-w");
    }
    h.cx.run_until_parked();
    assert!(h.cx.read(|cx| bar.read(cx).is_renaming()), "rename stayed open");
    let tabs_mid: Vec<_> = h.cx.read(|cx| {
        h.shell
            .read(cx)
            .core()
            .model()
            .tabs(&ws1)
            .iter()
            .map(|t| t.id.clone())
            .collect()
    });
    assert_eq!(
        tabs_mid, tabs_before,
        "tabs were neither reordered nor closed during rename"
    );

    // Cancel via Escape: original title preserved AND focus restored to active pane.
    h.cx.simulate_keystrokes("escape");
    h.cx.run_until_parked();
    assert!(!h.cx.read(|cx| bar.read(cx).is_renaming()));
    let title_after =
        h.cx.read(|cx| h.shell.read(cx).core().model().tabs(&ws1)[1].title.clone());
    assert_eq!(title_after, "dev");
    assert!(
        h.active_pane_focused(),
        "Escape from inline rename must restore focus to the active terminal pane"
    );
}

#[test]
fn rename_validation_error_stays_open_and_ghost_rename_clears() {
    let mut h = Harness::open();
    let bar = h.tabbar();
    let (ws1, ws2) = h.cx.read(|cx| {
        let ws = h.shell.read(cx).core().model().workspaces();
        (ws[0].id.clone(), ws[1].id.clone())
    });

    // Attempt to rename ws1 to duplicate name "beta".
    h.cx.update(|window, cx| {
        bar.update(cx, |b, cx| {
            b.begin_rename(TabHit::Workspace(ws1.clone()), window, cx)
        });
    });
    h.cx.run_until_parked();
    h.cx.simulate_keystrokes("b e t a enter");
    h.cx.run_until_parked();
    assert!(
        h.cx.read(|cx| bar.read(cx).is_renaming()),
        "duplicate error keeps rename open"
    );
    assert_eq!(
        h.cx.read(|cx| bar.read(cx).rename_error().cloned()),
        Some(RenameError::Duplicate)
    );

    // Editing clears the validation error; valid Enter commits cleanly.
    let select_all = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    h.cx.simulate_keystrokes(select_all);
    h.cx.simulate_keystrokes("g a m m a");
    h.cx.run_until_parked();
    assert!(h.cx.read(|cx| bar.read(cx).rename_error().is_none()));
    h.cx.simulate_keystrokes("enter");
    h.cx.run_until_parked();
    assert!(!h.cx.read(|cx| bar.read(cx).is_renaming()));
    assert_eq!(
        h.cx.read(|cx| {
            h.shell.read(cx).core().model().workspaces()[0]
                .display_name()
                .to_owned()
        }),
        "gamma"
    );

    // Start renaming an L2 tab in ws1, then switch snapshot to ws2 (where that tab doesn't
    // exist): ghost rename must clear automatically.
    let dev_id =
        h.cx.read(|cx| h.shell.read(cx).core().model().tabs(&ws1)[1].id.clone());
    h.cx.update(|window, cx| {
        bar.update(cx, |b, cx| b.begin_rename(TabHit::Tab(dev_id), window, cx));
    });
    h.cx.run_until_parked();
    assert!(h.cx.read(|cx| bar.read(cx).is_renaming()));

    // Push a snapshot for ws2 (does not contain `dev_id`).
    h.cx.update(|_, cx| {
        let mut snap = bar.read(cx).snapshot().clone();
        snap.active_workspace = Some(1);
        snap.tabs.retain(|t| t.title == "main");
        bar.update(cx, |b, cx| b.set_snapshot(snap, cx));
    });
    assert!(
        !h.cx.read(|cx| bar.read(cx).is_renaming()),
        "ghost rename must clear when its target leaves the snapshot"
    );
    let _ = ws2;
}

#[test]
fn rename_click_outside_commits_valid_edit() {
    let mut h = Harness::open();
    let bar = h.tabbar();
    let ws1 =
        h.cx.read(|cx| h.shell.read(cx).core().model().workspaces()[0].id.clone());

    h.cx.update(|window, cx| {
        bar.update(cx, |b, cx| {
            b.begin_rename(TabHit::Workspace(ws1.clone()), window, cx)
        });
    });
    h.cx.run_until_parked();
    h.cx.simulate_keystrokes("o m e g a");
    h.cx.run_until_parked();
    assert_eq!(
        h.cx.read(|cx| bar.read(cx).rename_text().map(str::to_owned)),
        Some("omega".into())
    );

    // Click in the empty canvas well outside `rename-field`: `on_mouse_down_out` commits.
    h.cx.simulate_click(
        gpui::point(gpui::px(600.0), gpui::px(400.0)),
        gpui::Modifiers::default(),
    );
    h.cx.run_until_parked();
    assert!(
        !h.cx.read(|cx| bar.read(cx).is_renaming()),
        "clicking outside rename-field must close inline rename"
    );
    assert_eq!(
        h.cx.read(|cx| {
            h.shell.read(cx).core().model().workspaces()[0]
                .display_name()
                .to_owned()
        }),
        "omega",
        "clicking outside rename-field must commit valid edit"
    );
}

#[test]
fn csd_resize_geometry_and_windows_top_inset_contracts() {
    use gpui::{CursorStyle, ResizeEdge, Tiling};
    use zenterm_two_layer_tabbar::{WIN_TOP_RESIZE_INSET_PX, win_top_resize_inset};
    use zenterm_window_shell::resize::{active_resize_edges, cursor_for_resize_edge, resize_edge_at};

    let vp = (1280.0, 800.0);
    let floating = Tiling::default();
    let mask = active_resize_edges(floating, false, false);
    assert!(mask.top && mask.bottom && mask.left && mask.right);
    assert!(mask.top_left && mask.top_right && mask.bottom_left && mask.bottom_right);

    for (pos, expected_edge, expected_cursor) in [
        ((640.0, 2.0), ResizeEdge::Top, CursorStyle::ResizeUpDown),
        ((640.0, 798.0), ResizeEdge::Bottom, CursorStyle::ResizeUpDown),
        ((2.0, 400.0), ResizeEdge::Left, CursorStyle::ResizeLeftRight),
        ((1278.0, 400.0), ResizeEdge::Right, CursorStyle::ResizeLeftRight),
        (
            (2.0, 2.0),
            ResizeEdge::TopLeft,
            CursorStyle::ResizeUpLeftDownRight,
        ),
        (
            (1278.0, 798.0),
            ResizeEdge::BottomRight,
            CursorStyle::ResizeUpLeftDownRight,
        ),
        (
            (1277.0, 2.0),
            ResizeEdge::TopRight,
            CursorStyle::ResizeUpRightDownLeft,
        ),
        (
            (4.0, 796.0),
            ResizeEdge::BottomLeft,
            CursorStyle::ResizeUpRightDownLeft,
        ),
    ] {
        assert_eq!(
            resize_edge_at(pos, vp, floating, false, false),
            Some(expected_edge)
        );
        assert_eq!(cursor_for_resize_edge(expected_edge), expected_cursor);
    }
    assert_eq!(resize_edge_at((500.0, 500.0), vp, floating, false, false), None);

    // Maximized / fullscreen disable all CSD handles.
    assert!(!active_resize_edges(floating, true, false).any());
    assert!(!active_resize_edges(floating, false, true).any());

    // Windows floating top inset opens y = 0..6 px for WM_NCHITTEST HTTOP/HTTOPLEFT/HTTOPRIGHT.
    assert_eq!(win_top_resize_inset(true, false, false), WIN_TOP_RESIZE_INSET_PX);
    assert!(WIN_TOP_RESIZE_INSET_PX >= 5.0);
    assert_eq!(win_top_resize_inset(true, true, false), 0.0);
    assert_eq!(win_top_resize_inset(true, false, true), 0.0);
    assert_eq!(win_top_resize_inset(false, false, false), 0.0);
}
