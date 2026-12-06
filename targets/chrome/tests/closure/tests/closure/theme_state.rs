//! CHR-011: theme switch and crash-safe UI state (`blueprints/V131_ENV_PASTE_SPEC.md` §2.3),
//! driven headlessly through the real window shell on the GPUI test platform (no real window,
//! no focus stealing). A "crash" is a second app opened over the same files while the first one
//! never quit: whatever the next start sees was written at the moment of the change.
use crate::open_new;
use crate::settings_env::{MockTermFactory, Recording, click_visible};
use gpui::{TestAppContext, VisualTestContext, WindowHandle, size};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use zenterm_chrome_closure::memory_store;
use zenterm_config::{Config, read_theme_pin};
use zenterm_cwd::HotCwdBus;
use zenterm_settings_view::{SettingsFactory, SettingsOptions, SettingsView};
use zenterm_store::Store;
use zenterm_view_api::host::BlockViewRegistry;
use zenterm_view_api::{DesignTokens, ThemeMode};
use zenterm_window_shell::{
    OpenSettings, ShellDeps, ThemeDark, ThemeLight, ThemeSystem, ToggleRail, ToggleTheme, WindowShell,
    WindowStyle, open_main_window,
};

/// The files that outlive a crash.
struct Files {
    store: Arc<Store>,
    config_dir: PathBuf,
    state_file: PathBuf,
    _dirs: Vec<tempfile::TempDir>,
}

fn files() -> Files {
    let cfg = tempfile::tempdir().expect("config dir");
    let data = tempfile::tempdir().expect("data dir");
    Files {
        store: memory_store(),
        config_dir: cfg.path().to_path_buf(),
        state_file: data.path().join("ui-state.json"),
        _dirs: vec![cfg, data],
    }
}

struct Shell {
    cx: VisualTestContext,
    handle: WindowHandle<WindowShell>,
    _dir: tempfile::TempDir,
}

/// Start the shell like the desktop does: the theme pin from `settings.toml`, the window state
/// from `ui-state.json`.
fn start(f: &Files) -> Shell {
    let dir = tempfile::tempdir().expect("tempdir");
    {
        let mut model = zenterm_workspace_model::WorkspaceModel::load(f.store.clone()).expect("load");
        if model.workspaces().is_empty() {
            open_new(&mut model, dir.path());
        }
    }
    let mut registry = BlockViewRegistry::new();
    let opts = SettingsOptions {
        config_dir: f.config_dir.clone(),
        home: dir.path().to_path_buf(),
        pointer_effects: false,
        ..SettingsOptions::default()
    };
    registry.register(Rc::new(
        SettingsFactory::new(Arc::new(Recording::default())).with_options(opts),
    ));
    registry.register(Rc::new(MockTermFactory(Rc::default())));
    let mut cx = TestAppContext::single();
    let pin = read_theme_pin(&f.config_dir);
    let mut deps = ShellDeps::new(
        f.store.clone(),
        HotCwdBus::new("/home/closure"),
        registry,
        Config::default(),
    );
    deps.tokens = DesignTokens::for_mode(pin.unwrap_or(ThemeMode::Dark));
    deps.style = WindowStyle {
        opaque: true,
        ignore_hover: true,
        ..WindowStyle::default()
    };
    deps.config_dir = Some(f.config_dir.clone());
    deps.state_file = Some(f.state_file.clone());
    let handle = cx
        .update(|cx| open_main_window(cx, deps))
        .expect("open the shell window");
    cx.run_until_parked();
    let mut cx = VisualTestContext::from_window(handle.into(), &cx);
    handle
        .update(&mut cx, |s, w, cx| s.set_theme_override(pin, w, cx))
        .expect("window alive");
    cx.run_until_parked();
    Shell {
        cx,
        handle,
        _dir: dir,
    }
}

impl Shell {
    fn mode(&mut self) -> ThemeMode {
        self.handle
            .update(&mut self.cx, |s, _, _| s.tokens().mode)
            .expect("window alive")
    }
    fn pin(&mut self) -> Option<ThemeMode> {
        self.handle
            .update(&mut self.cx, |s, _, _| s.theme_pin())
            .expect("window alive")
    }
    fn rail_collapsed(&mut self) -> bool {
        self.handle
            .update(&mut self.cx, |s, _, _| s.rail_collapsed())
            .expect("window alive")
    }
    fn act(&mut self, a: impl gpui::Action) {
        self.cx.dispatch_action(a);
        self.cx.run_until_parked();
    }
    fn click(&mut self, selector: &'static str) {
        click_visible(&mut self.cx, selector);
    }
    fn bounds(&mut self) -> gpui::Bounds<gpui::Pixels> {
        self.cx.update(|w, _| w.bounds())
    }
    fn settings(&mut self) -> Option<gpui::Entity<SettingsView>> {
        self.handle
            .update(&mut self.cx, |shell, _, _| {
                shell
                    .blocks()
                    .all()
                    .into_iter()
                    .find(|(_, v)| v.kind() == "settings")
                    .and_then(|(_, v)| v.view().downcast::<SettingsView>().ok())
            })
            .expect("window alive")
    }
    fn settings_choice(&mut self) -> Option<ThemeMode> {
        let v = self.settings().expect("Settings is open");
        self.cx.update(|_, cx| v.read(cx).theme_choice())
    }
}

fn settings_text(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(zenterm_config::SETTINGS_FILE)).unwrap_or_default()
}

fn state(f: &Files) -> Value {
    serde_json::from_str(&std::fs::read_to_string(&f.state_file).expect("ui-state.json")).expect("json")
}

#[test]
fn rail_button_and_menu_switch_and_save_the_theme() {
    let f = files();
    std::fs::write(
        f.config_dir.join(zenterm_config::SETTINGS_FILE),
        "# my settings\nfont_size = 14\n",
    )
    .unwrap();
    let mut s = start(&f);
    assert_eq!(s.mode(), ThemeMode::Dark);

    // The rail button (sun in dark mode) pins light, live and on disk at once.
    s.click("rail-theme");
    assert_eq!(s.mode(), ThemeMode::Light);
    assert_eq!(s.pin(), Some(ThemeMode::Light));
    assert_eq!(read_theme_pin(&f.config_dir), Some(ThemeMode::Light));
    let text = settings_text(&f.config_dir);
    assert!(
        text.contains("# my settings") && text.contains("font_size = 14"),
        "comments and other keys kept: {text}"
    );
    s.click("rail-theme");
    assert_eq!(s.mode(), ThemeMode::Dark);
    assert_eq!(read_theme_pin(&f.config_dir), Some(ThemeMode::Dark));

    // View ▸ Theme ▸ Light / Dark / System, and the ToggleTheme action.
    s.act(ThemeLight);
    assert_eq!(
        (s.mode(), read_theme_pin(&f.config_dir)),
        (ThemeMode::Light, Some(ThemeMode::Light))
    );
    s.act(ToggleTheme);
    assert_eq!(
        (s.mode(), read_theme_pin(&f.config_dir)),
        (ThemeMode::Dark, Some(ThemeMode::Dark))
    );
    s.act(ThemeSystem);
    assert_eq!(s.pin(), None);
    assert_eq!(read_theme_pin(&f.config_dir), None);
    assert!(
        !settings_text(&f.config_dir).contains("theme"),
        "System removes the key"
    );
    s.act(ThemeDark);
    assert_eq!(read_theme_pin(&f.config_dir), Some(ThemeMode::Dark));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let m = std::fs::metadata(f.config_dir.join(zenterm_config::SETTINGS_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(m & 0o777, 0o600);
    }
}

#[test]
fn settings_appearance_switches_and_follows_the_rail() {
    let f = files();
    let mut s = start(&f);
    s.act(OpenSettings);
    assert_eq!(s.settings_choice(), None, "no pin: System");
    s.click("settings-theme-light");
    assert_eq!(s.mode(), ThemeMode::Light);
    assert_eq!(s.pin(), Some(ThemeMode::Light));
    assert_eq!(read_theme_pin(&f.config_dir), Some(ThemeMode::Light));
    assert_eq!(s.settings_choice(), Some(ThemeMode::Light));
    assert!(s.settings().is_some(), "the click keeps Settings open");

    // The rail button changes the theme; Settings shows the new choice.
    s.act(ToggleTheme);
    assert_eq!(s.mode(), ThemeMode::Dark);
    assert_eq!(s.settings_choice(), Some(ThemeMode::Dark));

    s.click("settings-theme-system");
    assert_eq!(s.pin(), None);
    assert_eq!(read_theme_pin(&f.config_dir), None);
    assert_eq!(s.settings_choice(), None);
}

#[test]
fn theme_rail_and_window_survive_a_crash() {
    let f = files();
    let mut s = start(&f);
    let first = s.bounds();

    // Rail: written on toggle.
    s.act(ToggleRail);
    assert!(s.rail_collapsed());
    assert_eq!(state(&f)["rail_collapsed"], Value::Bool(true));

    // Bounds: written 300 ms after the last resize.
    s.cx.simulate_resize(size(gpui::px(1000.0), gpui::px(700.0)));
    s.cx.run_until_parked();
    s.cx.executor().advance_clock(Duration::from_millis(150));
    s.cx.simulate_resize(size(gpui::px(1040.0), gpui::px(720.0)));
    s.cx.executor().advance_clock(Duration::from_millis(299));
    s.cx.run_until_parked();
    assert_ne!(
        state(&f)["window"]["w"],
        Value::from(1040.0),
        "not before 300 ms of quiet"
    );
    s.cx.executor().advance_clock(Duration::from_millis(2));
    s.cx.run_until_parked();
    let w = state(&f)["window"].clone();
    assert_eq!(
        (w["w"].as_f64(), w["h"].as_f64()),
        (Some(1040.0), Some(720.0)),
        "{w}"
    );
    assert_eq!(w["mode"], "windowed");
    let resized = s.bounds();
    assert_eq!(resized.size, size(gpui::px(1040.0), gpui::px(720.0)));
    assert_eq!(resized.origin, first.origin);

    s.act(ThemeLight);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let m = std::fs::metadata(&f.state_file).unwrap().permissions().mode();
        assert_eq!(m & 0o777, 0o600);
    }

    // Crash: the first app never quits; a new one starts over the same files.
    let mut again = start(&f);
    assert_eq!(again.mode(), ThemeMode::Light, "theme restored");
    assert!(again.rail_collapsed(), "rail restored");
    assert_eq!(again.bounds(), resized, "window restored");
    drop(s);
}

#[test]
fn bad_state_falls_back_to_defaults() {
    // Off every display: centred at the default size.
    let f = files();
    let default = start(&f).bounds();
    std::fs::write(
        &f.state_file,
        r#"{"version":1,"rail_collapsed":true,"window":{"x":5000,"y":40,"w":900,"h":600,"mode":"windowed"}}"#,
    )
    .unwrap();
    let mut s = start(&f);
    assert_eq!(s.bounds(), default, "bounds off every display are ignored");
    assert!(s.rail_collapsed(), "the rest of the file still applies");

    // Corrupt (a write torn by a crash): defaults.
    std::fs::write(&f.state_file, "{\"rail_collapsed\": tr").unwrap();
    let mut s = start(&f);
    assert!(!s.rail_collapsed());
    assert_eq!(s.bounds(), default);
}
