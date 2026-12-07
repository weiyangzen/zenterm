//! CHR-013: Settings -> Security double-confirmation switch (`term.allow_pty_inject`)
//! and `WindowShell::set_typography` propagation across theme switches (`V141_FIXES_AND_INJECT_SPEC.md` §2.3).

use crate::open_new;
use crate::settings_env::{MockTermFactory, Recording, click_visible};
use gpui::{Keystroke, TestAppContext, VisualTestContext, WindowHandle};
use std::rc::Rc;
use std::sync::Arc;
use zenterm_chrome_closure::memory_store;
use zenterm_config::{Config, read_pty_inject};
use zenterm_cwd::HotCwdBus;
use zenterm_settings_view::{SettingsFactory, SettingsOptions, SettingsView};
use zenterm_view_api::host::BlockViewRegistry;
use zenterm_view_api::{DesignTokens, ThemeMode};
use zenterm_window_shell::{OpenSettings, ShellDeps, WindowShell, WindowStyle, open_main_window};

struct Harness {
    cx: VisualTestContext,
    handle: WindowHandle<WindowShell>,
    config_dir: tempfile::TempDir,
    _ws_dir: tempfile::TempDir,
}

fn start() -> Harness {
    let config_dir = tempfile::tempdir().expect("cfg");
    let ws_dir = tempfile::tempdir().expect("ws");
    let store = memory_store();
    {
        let mut model = zenterm_workspace_model::WorkspaceModel::load(store.clone()).expect("load");
        open_new(&mut model, ws_dir.path());
    }
    let mut registry = BlockViewRegistry::new();
    let opts = SettingsOptions {
        config_dir: config_dir.path().to_path_buf(),
        home: ws_dir.path().to_path_buf(),
        pointer_effects: false,
        ..SettingsOptions::default()
    };
    registry.register(Rc::new(
        SettingsFactory::new(Arc::new(Recording::default())).with_options(opts),
    ));
    registry.register(Rc::new(MockTermFactory(Rc::default())));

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
    deps.config_dir = Some(config_dir.path().to_path_buf());
    let handle = cx.update(|cx| open_main_window(cx, deps)).expect("open shell");
    cx.run_until_parked();
    let vcx = VisualTestContext::from_window(handle.into(), &cx);
    Harness {
        cx: vcx,
        handle,
        config_dir,
        _ws_dir: ws_dir,
    }
}

impl Harness {
    fn open_settings(&mut self) -> gpui::Entity<SettingsView> {
        self.cx.dispatch_action(OpenSettings);
        self.cx.run_until_parked();
        self.handle
            .update(&mut self.cx, |s, _, _| {
                s.blocks()
                    .all()
                    .into_iter()
                    .find_map(|(_, v)| v.view().downcast::<SettingsView>().ok())
            })
            .expect("window alive")
            .expect("settings mounted")
    }
}

#[test]
fn security_switch_requires_double_confirm_and_typography_persists_across_theme() {
    let mut h = start();
    let settings = h.open_settings();

    // 1. Fail-closed default OFF.
    assert!(!read_pty_inject(h.config_dir.path()));
    assert_eq!(
        h.cx.read(|cx| settings.read(cx).pty_inject_state()),
        (false, false)
    );

    // 2. First click while OFF enters pending confirmation WITHOUT writing config.
    click_visible(&mut h.cx, "settings-security-pty-inject-toggle");
    assert_eq!(
        h.cx.read(|cx| settings.read(cx).pty_inject_state()),
        (false, true)
    );
    assert!(
        !read_pty_inject(h.config_dir.path()),
        "must not enable before second confirm"
    );

    // 3. Cancel aborts with zero writes.
    click_visible(&mut h.cx, "settings-security-pty-inject-cancel");
    assert_eq!(
        h.cx.read(|cx| settings.read(cx).pty_inject_state()),
        (false, false)
    );
    assert!(!read_pty_inject(h.config_dir.path()));

    // 4. Esc also aborts pending confirmation with zero writes.
    click_visible(&mut h.cx, "settings-security-pty-inject-toggle");
    assert_eq!(
        h.cx.read(|cx| settings.read(cx).pty_inject_state()),
        (false, true)
    );
    h.cx.dispatch_keystroke(h.handle.into(), Keystroke::parse("escape").unwrap());
    h.cx.run_until_parked();
    assert_eq!(
        h.cx.read(|cx| settings.read(cx).pty_inject_state()),
        (false, false)
    );
    assert!(!read_pty_inject(h.config_dir.path()));

    // 5. Toggle + Confirm enable persists term.allow_pty_inject = true.
    click_visible(&mut h.cx, "settings-security-pty-inject-toggle");
    assert_eq!(
        h.cx.read(|cx| settings.read(cx).pty_inject_state()),
        (false, true)
    );
    click_visible(&mut h.cx, "settings-security-pty-inject-confirm");
    assert_eq!(
        h.cx.read(|cx| settings.read(cx).pty_inject_state()),
        (true, false)
    );
    assert!(read_pty_inject(h.config_dir.path()));
    let enabled_in_shell = h
        .handle
        .update(&mut h.cx, |s, _, _| s.pty_inject_enabled())
        .expect("window alive");
    assert!(enabled_in_shell);

    // 6. Clicking while ON disables immediately in 1 click (safe direction).
    click_visible(&mut h.cx, "settings-security-pty-inject-toggle");
    assert_eq!(
        h.cx.read(|cx| settings.read(cx).pty_inject_state()),
        (false, false)
    );
    assert!(!read_pty_inject(h.config_dir.path()));

    // 7. WindowShell::set_typography applies font family/size/fallbacks and survives theme switches.
    h.handle
        .update(&mut h.cx, |s, w, cx| {
            s.set_typography(
                Some("JetBrainsMono Nerd Font".into()),
                15.0,
                vec!["Symbols Nerd Font Mono".into()],
                cx,
            );
            assert_eq!(s.tokens().typography.mono_family, "JetBrainsMono Nerd Font");
            assert_eq!(s.tokens().typography.mono_size, 15.0);
            assert_eq!(
                s.tokens().typography.mono_fallbacks,
                vec!["Symbols Nerd Font Mono"]
            );

            s.set_theme(Some(ThemeMode::Light), w, cx);
            assert_eq!(s.tokens().mode, ThemeMode::Light);
            assert_eq!(s.tokens().typography.mono_family, "JetBrainsMono Nerd Font");
            assert_eq!(s.tokens().typography.mono_size, 15.0);
            assert_eq!(
                s.tokens().typography.mono_fallbacks,
                vec!["Symbols Nerd Font Mono"]
            );
        })
        .expect("window alive");
}
