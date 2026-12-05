//! Golden scene protocol (`.b3/leaf_contract.md` "Golden scenes"):
//!
//! ```text
//! cargo run -p zenterm-files-view --example golden -- --scene <S> --theme dark|light
//! ```
//!
//! Opens one opaque 1280×800 window titled `zenterm golden <S>`, renders deterministic
//! fixture content (in-memory tree, fixed clock, stub host, Reduce Motion), prints
//! `ZT_GOLDEN_READY` after the first painted frame and stays open until killed.
//! Scenes: `following`, `pinned`, `preview-md`, `preview-code`, `big`.
#[path = "golden/fixture.rs"]
mod fixture;
#[path = "golden/host.rs"]
mod host;

use gpui::{
    App, Application, Bounds, Entity, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds,
    WindowOptions, px, size,
};
use std::io::Write;
use std::rc::Rc;
use std::sync::Arc;
use zenterm_files_view::fixture::SingleVfs;
use zenterm_files_view::{Clock, FilesView, FilesViewFactory, GitProvider};
use zenterm_view_api::{BlockSpec, ShellState, ThemeMode, view_kind};

const SCENES: [&str; 5] = ["following", "pinned", "preview-md", "preview-code", "big"];

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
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
        let scene2 = scene.clone();
        let opened = cx.open_window(opts, move |window, cx| build_scene(&scene2, theme, window, cx));
        match opened {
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

fn build_scene(scene: &str, mode: ThemeMode, window: &mut Window, cx: &mut App) -> Entity<FilesView> {
    let fs = fixture::build();
    let busy = ShellState::Running {
        command: Some("cargo build --release".into()),
    };
    let (hot_cwd, shell) = match scene {
        "big" => (fixture::BIG, ShellState::Ready),
        "pinned" => (fixture::ROOT, busy),
        _ => (fixture::ROOT, ShellState::Ready),
    };
    let host = Rc::new(host::StubHost::new(mode, hot_cwd, shell));
    let git: GitProvider = Arc::new(fixture::git_badges);
    let factory = FilesViewFactory::default()
        .with_vfs(Arc::new(SingleVfs(fs)))
        .with_git(git)
        .with_clock(Clock::Fixed(fixture::NOW_MS))
        .with_static_pointer();
    let spec = BlockSpec::new("blk-files-golden".into(), view_kind::FILES);
    let view = factory.build(&spec, host, window, cx);
    let src = format!("{}/src", fixture::ROOT);
    view.update(cx, |v, cx| {
        let find = |v: &FilesView, name: &str| {
            let c = v.controller();
            (0..c.len()).find(|&i| c.rows(i..i + 1)[0].name.as_ref() == name)
        };
        match scene {
            "following" => {
                let i = find(v, "README.md");
                v.update_controller(window, cx, |c| i.map(|i| c.select(i)).unwrap_or_default());
            }
            "pinned" => {
                v.update_controller(window, cx, |c| {
                    let mut fx = c.navigate(&src);
                    fx.extend(c.open_filter());
                    fx.extend(c.set_filter("rs"));
                    fx.extend(c.move_selection(1));
                    fx
                });
            }
            "preview-md" => {
                let i = find(v, "README.md");
                v.update_controller(window, cx, |c| i.map(|i| c.activate(i)).unwrap_or_default());
            }
            "preview-code" => {
                v.update_controller(window, cx, |c| c.navigate(&src));
                let i = find(v, "hot_cwd.rs");
                v.update_controller(window, cx, |c| i.map(|i| c.activate(i)).unwrap_or_default());
                if let Some(p) = v.preview().cloned() {
                    p.update(cx, |p, cx| {
                        p.start_edit(window, cx);
                        p.edit(cx, |q| {
                            q.set_cursor_line_col(29, 46);
                            q.insert(" // follow the hot term");
                        });
                    });
                }
            }
            "big" => {
                v.update_controller(window, cx, |c| {
                    let mut fx = c.select(25_000);
                    fx.retain(|e| !matches!(e, zenterm_files_view::UiEffect::ScrollTo(_)));
                    fx
                });
                v.reveal_centered(25_000);
            }
            _ => {}
        }
        if scene != "preview-code" {
            let h = gpui::Focusable::focus_handle(v, cx);
            window.focus(&h);
        }
    });
    view
}
