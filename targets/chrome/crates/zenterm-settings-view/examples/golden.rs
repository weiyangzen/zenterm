//! Golden scene protocol (`.b3/leaf_contract.md` "Golden scenes"):
//!
//! ```text
//! cargo run -p zenterm-settings-view --example golden -- --scene <S> --theme dark|light
//! ```
//!
//! Opens one opaque 1280×800 window titled `zenterm golden <S>`, renders the Settings page
//! over an in-memory env backend with fixed layers, a fixed About (version, hash, contacts)
//! and a stub host (Reduce Motion, no pointer effects), prints `ZT_GOLDEN_READY` after the
//! first painted frame and stays open until killed. Scenes: `settings-env`,
//! `settings-about` (scrolled to About). Rendered only in the operator-scheduled session.

use gpui::{
    App, AppContext, Application, Bounds, Context, IntoElement, ParentElement, Render, Styled,
    TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, div, px, size,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use zenterm_config::env::EnvLayer;
use zenterm_settings_view::about::{AboutInfo, Contact, ContactKind, REPOSITORY};
use zenterm_settings_view::model::{EnvBackend, LayerRef, ScopeKind, SettingsContext};
use zenterm_settings_view::{Section, SettingsFactory, SettingsOptions};
use zenterm_view_api::host::{BlockView, BlockViewFactory, HostRequest, ShellHostApi};
use zenterm_view_api::{
    BlockId, BlockSpec, ConnectionRef, CwdSource, DesignTokens, HostError, HotCwdSnapshot, ResolutionLevel,
    ShellState, TermStateUpdate, ThemeMode,
};

const SCENES: [&str; 2] = ["settings-env", "settings-about"];

/// Fixed layers keyed by scope string.
struct FixtureBackend(Mutex<HashMap<String, EnvLayer>>);

impl FixtureBackend {
    fn new() -> Self {
        let l = |v: Value| EnvLayer::from_json(&v).unwrap_or_default();
        let map = HashMap::from([
            (
                "global".to_owned(),
                l(
                    json!({"EDITOR": "hx", "PATH": {"prepend": ["~/.cargo/bin", "${HOME}/bin"]}, "HTTP_PROXY": {"unset": true}}),
                ),
            ),
            (
                "ws:ws-golden".to_owned(),
                l(json!({"RUST_LOG": "info", "OPENAI_API_KEY": {"secret": true}})),
            ),
            (
                "tab:tab-golden".to_owned(),
                l(json!({"RUST_LOG": "zenterm=debug", "MANPATH": {"append": ["/opt/man"]}})),
            ),
        ]);
        Self(Mutex::new(map))
    }
}

impl EnvBackend for FixtureBackend {
    fn get(&self, scope: &str) -> anyhow::Result<EnvLayer> {
        let m = self.0.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
        Ok(m.get(scope).cloned().unwrap_or_default())
    }
    fn set(&self, scope: &str, entries: Value) -> anyhow::Result<()> {
        let layer = EnvLayer::from_json(&entries)?;
        let mut m = self.0.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
        m.insert(scope.to_owned(), layer);
        Ok(())
    }
    fn secrets_available(&self) -> bool {
        true
    }
}

struct StubHost {
    tokens: DesignTokens,
}

impl ShellHostApi for StubHost {
    fn tokens(&self, _: &App) -> DesignTokens {
        self.tokens.clone()
    }
    fn hot_cwd(&self, _: &App) -> HotCwdSnapshot {
        HotCwdSnapshot {
            block_id: None,
            connection: ConnectionRef::Local,
            cwd: "/work/zenterm".into(),
            git_branch: Some("main".into()),
            source: CwdSource::Osc7,
            level: ResolutionLevel::FocusedTerm,
            shell_state: ShellState::Ready,
            seq: 1,
        }
    }
    fn publish_term_state(&self, _: TermStateUpdate, _: &mut App) {}
    fn request(&self, _: HostRequest, _: &mut Window, _: &mut App) -> Result<(), HostError> {
        Ok(())
    }
}

/// Root: the settings block filling the window.
struct Root {
    block: Box<dyn BlockView>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.block.view())
    }
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

fn about() -> AboutInfo {
    let link = |kind, label: &str, url: &str| Contact {
        kind,
        label: label.into(),
        url: Some(url.into()),
        copy_text: None,
    };
    AboutInfo {
        version: "1.1.0".into(),
        git_hash: "0123456789".into(),
        author: Some("Zen Dev".into()),
        contacts: vec![
            link(
                ContactKind::Repository,
                "github.com/weiyangzen/zenterm",
                REPOSITORY,
            ),
            link(
                ContactKind::GitHub,
                "github.com/zen-dev",
                "https://github.com/zen-dev",
            ),
            link(ContactKind::X, "x.com/zen_dev", "https://x.com/zen_dev"),
            Contact {
                kind: ContactKind::WeChat,
                label: "zen_dev01".into(),
                url: None,
                copy_text: Some("zen_dev01".into()),
            },
            link(ContactKind::Website, "zenterm.dev", "https://zenterm.dev"),
        ],
    }
}

fn build(scene: &str, theme: ThemeMode, window: &mut Window, cx: &mut App) -> Root {
    let mut tokens = DesignTokens::for_mode(theme);
    tokens.motion.reduce_motion = true;
    let host: Rc<dyn ShellHostApi> = Rc::new(StubHost { tokens });
    let ctx = SettingsContext {
        tab: Some(LayerRef {
            id: "ws-golden".into(),
            name: "zenterm".into(),
        }),
        page: Some(LayerRef {
            id: "tab-golden".into(),
            name: "main".into(),
        }),
        initial: if scene == "settings-env" {
            ScopeKind::Page
        } else {
            ScopeKind::Global
        },
    };
    let mut spec = BlockSpec::new(BlockId::new("blk-golden-settings"), zenterm_settings_view::KIND);
    spec.meta.insert(SettingsContext::META_KEY.into(), ctx.to_json());
    let options = SettingsOptions {
        config_dir: PathBuf::from("/golden/config"),
        home: PathBuf::from("/home/zen"),
        about: about(),
        eager: true,
        pointer_effects: false,
        initial_section: if scene == "settings-about" {
            Section::About
        } else {
            Section::Environment
        },
    };
    let factory = SettingsFactory::new(Arc::new(FixtureBackend::new())).with_options(options);
    let block = match factory.create(spec, host, window, cx) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("cannot create the settings view: {e:#}");
            std::process::exit(1);
        }
    };
    Root { block }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let scene = arg(&args, "--scene").unwrap_or_default();
    let theme = match arg(&args, "--theme").as_deref() {
        Some("light") => ThemeMode::Light,
        Some("dark") | None => ThemeMode::Dark,
        Some(other) => {
            eprintln!("unknown --theme {other}");
            std::process::exit(2);
        }
    };
    if !SCENES.contains(&scene.as_str()) {
        eprintln!("unknown --scene {scene:?}; expected one of {SCENES:?}");
        std::process::exit(2);
    }
    Application::new().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(format!("zenterm golden {scene}").into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            window_background: WindowBackgroundAppearance::Opaque,
            focus: true,
            show: true,
            ..Default::default()
        };
        let s = scene.clone();
        match cx.open_window(opts, move |window, cx| {
            let root = build(&s, theme, window, cx);
            cx.new(|_| root)
        }) {
            Ok(handle) => {
                let _ = handle.update(cx, |_, window, _| {
                    window.on_next_frame(|window, _| {
                        window.on_next_frame(|_, _| {
                            println!("ZT_GOLDEN_READY");
                            let _ = std::io::stdout().flush();
                        });
                    });
                });
                cx.activate(true);
            }
            Err(e) => {
                eprintln!("cannot open window: {e}");
                std::process::exit(1);
            }
        }
    });
}
