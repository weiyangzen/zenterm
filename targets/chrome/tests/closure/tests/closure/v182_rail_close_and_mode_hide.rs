//! v1.8.2 headless GPUI closure regressions:
//! 1. The floating `Freeform | Preset | Dashboard` switcher pill is hidden so it never
//!    occludes the top-right pane header or its `×` close button; tabs previously persisted
//!    with `mode = "preset"` or `"dashboard"` open cleanly in `Freeform`.
//! 2. Every pane opened from the right widget rail (`files`, `sysinfo`, `processes`, `hosts`,
//!    `tunnels`, `snippets`, `settings`) renders a visible, unobstructed, clickable `×`
//!    button (`close-<id>`) that closes the pane cleanly — even with click micro-jitter and
//!    even when the right-rail pane is NOT focused!

use gpui::{
    AnyView, App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    Modifiers, MouseButton, Render, Styled, TestAppContext, VisualTestContext, Window, div, point, px,
};
use serde_json::json;
use std::rc::Rc;
use zenterm_chrome_closure::memory_store;
use zenterm_config::Config;
use zenterm_core::ConnectionRef;
use zenterm_cwd::HotCwdBus;
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, HostRequest, ShellHostApi};
use zenterm_view_api::{
    BlockCommand, BlockHeader, BlockId, BlockSpec, BlockStatus, HostError, PageViewMode, view_kind,
};
use zenterm_window_shell::{ShellDeps, WindowStyle, open_main_window};

const SETTINGS_KIND: &str = "settings";
const TAB_SYNERGY_META_KEY: &str = "synergy_layout";
use zenterm_workspace_model::{OpenOutcome, WorkspaceModel};

struct KindFactory {
    kind: &'static str,
}

impl BlockViewFactory for KindFactory {
    fn kind(&self) -> &'static str {
        self.kind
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
        Ok(Box::new(DummyBlock {
            kind: self.kind,
            spec,
            pane,
        }))
    }
}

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

struct DummyBlock {
    kind: &'static str,
    spec: BlockSpec,
    pane: Entity<DummyPane>,
}

impl BlockView for DummyBlock {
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
            title: self.kind.to_owned(),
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

fn bounds_for(cx: &mut VisualTestContext, selector: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
    let leaked: &'static str = Box::leak(selector.to_owned().into_boxed_str());
    cx.debug_bounds(leaked)
}

fn click_bounds(cx: &mut VisualTestContext, selector: &str, jitter_px: f32) {
    let b = bounds_for(cx, selector).unwrap_or_else(|| panic!("expected debug_bounds for `{selector}`"));
    let center = b.center();
    cx.simulate_mouse_move(center, None, Modifiers::none());
    cx.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
    if jitter_px != 0.0 {
        let moved = point(center.x + px(jitter_px), center.y + px(jitter_px));
        cx.simulate_mouse_move(moved, Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
    } else {
        cx.simulate_mouse_up(center, MouseButton::Left, Modifiers::none());
    }
    cx.run_until_parked();
}

#[test]
fn right_rail_opened_panes_have_working_close_x_and_mode_switcher_is_hidden() {
    let store = memory_store();
    let dir = tempfile::tempdir().expect("tmp");
    let mut model = WorkspaceModel::load(store.clone()).expect("model");
    let ws = match model.open_folder(dir.path(), ConnectionRef::Local).expect("open") {
        OpenOutcome::Opened(id) => id,
        _ => panic!("expected Opened"),
    };
    let main_tab = model.active_tab(&ws).expect("main tab").id;
    // Simulate a tab that had been saved in `Preset` mode on v1.8.0/v1.8.1: upgrading to v1.8.2
    // must open it cleanly in Freeform so the user is never trapped without a switcher.
    let mut tab_row = store.get_tab(&main_tab).unwrap().unwrap();
    tab_row.meta.insert(
        TAB_SYNERGY_META_KEY.into(),
        json!({ "mode": "preset", "preset_kind": "project" }),
    );
    store.put_tab(&tab_row).unwrap();

    let mut reg = BlockViewRegistry::new();
    for kind in [
        view_kind::TERM,
        view_kind::FILES,
        view_kind::SYSINFO,
        view_kind::PROCESSES,
        view_kind::HOSTS,
        view_kind::TUNNELS,
        view_kind::SNIPPETS,
        SETTINGS_KIND,
    ] {
        reg.register(Rc::new(KindFactory { kind }));
    }

    let mut deps = ShellDeps::new(store.clone(), HotCwdBus::new("/h"), reg, Config::default());
    // Interactive window (`ignore_hover = false`), matching real desktop runtime!
    deps.style = WindowStyle {
        size: (1280.0, 800.0),
        opaque: true,
        ignore_hover: false,
        title: None,
    };

    let mut app_cx = TestAppContext::single();
    let handle = app_cx.update(|cx| open_main_window(cx, deps).expect("open"));
    app_cx.run_until_parked();
    let mut cx = VisualTestContext::from_window(handle.into(), &app_cx);
    cx.run_until_parked();

    // 1. Mode is Freeform (not trapped in persisted Preset) AND switcher pill is NOT rendered.
    let mode = handle
        .update(&mut cx, |s, _, _| s.core().active_synergy().mode)
        .expect("mode");
    assert_eq!(mode, PageViewMode::Freeform);
    assert!(
        cx.debug_bounds("synergy-mode-switcher").is_none(),
        "Freeform/Preset/Dashboard switcher pill must be hidden so it never blocks top-right X"
    );

    let initial_term = handle
        .update(&mut cx, |s, _, _| s.core().focused().expect("initial term"))
        .expect("focused");

    // 2. Click every single right-rail button (including terminal, widgets, Termius views,
    //    and Settings overlay), verify its pane opens, and verify clicking its top-right `×`
    //    (with 2 px click jitter) closes it cleanly!
    for kind in [
        view_kind::TERM,
        view_kind::FILES,
        view_kind::SYSINFO,
        view_kind::PROCESSES,
        view_kind::HOSTS,
        view_kind::TUNNELS,
        view_kind::SNIPPETS,
        SETTINGS_KIND,
    ] {
        click_bounds(&mut cx, &format!("rail-item-{kind}"), 0.0);
        let opened = handle
            .update(&mut cx, |s, _, _| {
                let (_, p) = s.core().active_panes().expect("active panes");
                p.specs
                    .iter()
                    .find(|(id, spec)| spec.view == kind && *id != &initial_term)
                    .map(|(id, _)| id.clone())
            })
            .expect("query opened")
            .unwrap_or_else(|| panic!("rail button `{kind}` must open a pane"));

        let close_sel = format!("close-{opened}");
        assert!(
            bounds_for(&mut cx, &close_sel).is_some(),
            "pane opened by rail button `{kind}` must expose clickable `{close_sel}`"
        );
        // Click `×` with slight pointer jitter (2 px) to verify header drag never hijacks it.
        click_bounds(&mut cx, &close_sel, 2.0);

        let still_there = handle
            .update(&mut cx, |s, _, _| {
                let (_, p) = s.core().active_panes().expect("active panes");
                p.specs.contains_key(&opened)
            })
            .expect("query closed");
        assert!(
            !still_there,
            "clicking `{close_sel}` must immediately close rail-opened `{kind}` pane"
        );
    }

    // 3. Unfocused right-rail pane: open `files`, switch focus back to the terminal pane,
    //    then click `files`'s `×` button directly (must still be visible and close immediately!).
    click_bounds(&mut cx, "rail-item-files", 0.0);
    let files_block = handle
        .update(&mut cx, |s, _, _| {
            let (_, p) = s.core().active_panes().expect("active panes");
            p.specs
                .iter()
                .find(|(_, spec)| spec.view == view_kind::FILES)
                .map(|(id, _)| id.clone())
                .expect("files block")
        })
        .expect("files");

    // Return focus to the terminal pane so `files` is inactive.
    let host = handle.update(&mut cx, |s, _, _| s.host()).expect("host");
    cx.update_window(handle.into(), |_, window, cx| {
        host.request(
            HostRequest::FocusBlock {
                block_id: initial_term.clone(),
            },
            window,
            cx,
        )
        .expect("refocus term");
    })
    .expect("focus window");
    cx.run_until_parked();

    let files_close = format!("close-{files_block}");
    click_bounds(&mut cx, &files_close, 1.5);
    let files_still_open = handle
        .update(&mut cx, |s, _, _| {
            let (_, p) = s.core().active_panes().expect("active panes");
            p.specs.contains_key(&files_block)
        })
        .expect("check closed");
    assert!(
        !files_still_open,
        "clicking `{files_close}` on an unfocused right-rail pane must close it cleanly"
    );

    // 4. Open Settings, pin it into the tiled layout via `pin-<id>`, then close it via `×`.
    click_bounds(&mut cx, "rail-item-settings", 0.0);
    let settings_block = handle
        .update(&mut cx, |s, _, _| {
            let (_, p) = s.core().active_panes().expect("active panes");
            p.layout.ephemeral.clone().expect("settings ephemeral")
        })
        .expect("settings");
    click_bounds(&mut cx, &format!("pin-{settings_block}"), 0.0);
    let is_tiled = handle
        .update(&mut cx, |s, _, _| {
            let (_, p) = s.core().active_panes().expect("active panes");
            p.layout.ephemeral.is_none() && p.specs.contains_key(&settings_block)
        })
        .expect("pinned");
    assert!(is_tiled, "pinning Settings must promote it into the tiled layout");
    // Unfocus Settings, then click its always-visible `×`.
    cx.update_window(handle.into(), |_, window, cx| {
        host.request(
            HostRequest::FocusBlock {
                block_id: initial_term.clone(),
            },
            window,
            cx,
        )
        .expect("refocus term");
    })
    .expect("focus window");
    cx.run_until_parked();
    click_bounds(&mut cx, &format!("close-{settings_block}"), 1.5);
    let settings_still_open = handle
        .update(&mut cx, |s, _, _| {
            let (_, p) = s.core().active_panes().expect("active panes");
            p.specs.contains_key(&settings_block)
        })
        .expect("check settings closed");
    assert!(
        !settings_still_open,
        "pinned Settings pane must close via its `×` button"
    );

    // 5. Open multiple right-rail panes together (`files`, `sysinfo`, `hosts`) and close all
    //    three via their respective `×` buttons while keeping the terminal pane intact.
    for kind in [view_kind::FILES, view_kind::SYSINFO, view_kind::HOSTS] {
        click_bounds(&mut cx, &format!("rail-item-{kind}"), 0.0);
    }
    let opened_multi: Vec<BlockId> = handle
        .update(&mut cx, |s, _, _| {
            let (_, p) = s.core().active_panes().expect("active panes");
            p.specs
                .keys()
                .filter(|id| *id != &initial_term)
                .cloned()
                .collect()
        })
        .expect("multi");
    assert_eq!(opened_multi.len(), 3, "expected 3 right-rail panes open together");
    for bid in opened_multi {
        click_bounds(&mut cx, &format!("close-{bid}"), 1.0);
    }
    let remaining: Vec<BlockId> = handle
        .update(&mut cx, |s, _, _| {
            let (_, p) = s.core().active_panes().expect("active panes");
            p.specs.keys().cloned().collect()
        })
        .expect("remaining");
    assert_eq!(remaining, vec![initial_term]);
}

#[test]
fn persisted_dashboard_tab_recovers_into_freeform_without_trap() {
    let store = memory_store();
    let dir = tempfile::tempdir().expect("tmp");
    let mut model = WorkspaceModel::load(store.clone()).expect("model");
    let ws = match model.open_folder(dir.path(), ConnectionRef::Local).expect("open") {
        OpenOutcome::Opened(id) => id,
        _ => panic!("expected Opened"),
    };
    let main_tab = model.active_tab(&ws).expect("main tab").id;
    let mut tab_row = store.get_tab(&main_tab).unwrap().unwrap();
    tab_row.meta.insert(
        TAB_SYNERGY_META_KEY.into(),
        json!({ "mode": "dashboard", "dashboard_filter": "all", "suspend_vt": true }),
    );
    store.put_tab(&tab_row).unwrap();

    let mut reg = BlockViewRegistry::new();
    reg.register(Rc::new(KindFactory {
        kind: view_kind::TERM,
    }));
    let mut deps = ShellDeps::new(store.clone(), HotCwdBus::new("/h"), reg, Config::default());
    deps.style = WindowStyle {
        size: (1280.0, 800.0),
        opaque: true,
        ignore_hover: false,
        title: None,
    };

    let mut app_cx = TestAppContext::single();
    let handle = app_cx.update(|cx| open_main_window(cx, deps).expect("open"));
    app_cx.run_until_parked();
    let mut cx = VisualTestContext::from_window(handle.into(), &app_cx);
    cx.run_until_parked();

    let mode = handle
        .update(&mut cx, |s, _, _| s.core().active_synergy().mode)
        .expect("mode");
    assert_eq!(mode, PageViewMode::Freeform);
    assert!(cx.debug_bounds("synergy-mode-switcher").is_none());
}
