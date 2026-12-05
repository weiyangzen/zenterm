//! Normal launch and the wiring shared by every mode: daemon, registry, window, `zt` pumps.

use crate::hub::Hub;
use crate::zt::{self, META_ARGV};
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{App, AppContext as _, Application, Menu, MenuItem, SystemMenuType, WindowAppearance, WindowHandle};
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use zenterm_config::{Config, paths};
use zenterm_pty::{Pty, PtySize};
use zenterm_srv::{Server, ServerConfig};
use zenterm_term_view::shell::{ShellKind, detect_shell};
use zenterm_term_view::{BackendFactory, GridSize, PtyBackend, TermViewFactory, ViewOptions};
use zenterm_view_api::host::BlockViewFactory;
use zenterm_view_api::{BlockSpec, DesignTokens, ThemeMode};
use zenterm_window_shell::{ShellDeps, WindowShell, WindowStyle, open_main_window};
use zenterm_wps::Event;

/// A process on a local PTY started from an explicit argv (`zt run`, `zt ssh`, probes).
pub struct ProcPty {
    pty: Pty,
    shell: ShellKind,
}

impl ProcPty {
    /// Spawn `argv` in `cwd` (inheriting the scrubbed terminal environment plus `env`).
    pub fn spawn(argv: &[String], cwd: PathBuf, env: Vec<(String, String)>, size: GridSize) -> io::Result<Self> {
        let (program, args) = argv
            .split_first()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty argv"))?;
        let mut spec = zenterm_pty::SpawnSpec::new(program.clone(), args.to_vec(), cwd);
        spec.env = env;
        spec.size = PtySize {
            rows: size.rows.max(1),
            cols: size.cols.max(2),
            pixel_width: size.pixel_width,
            pixel_height: size.pixel_height,
        };
        Ok(Self {
            pty: Pty::spawn(&spec)?,
            shell: detect_shell(program),
        })
    }
}

impl PtyBackend for ProcPty {
    fn take_reader(&mut self) -> Option<Box<dyn io::Read + Send>> {
        self.pty.take_reader()
    }
    fn take_writer(&mut self) -> Option<Box<dyn io::Write + Send>> {
        self.pty.take_writer()
    }
    fn resize(&self, s: GridSize) -> io::Result<()> {
        self.pty.resize(PtySize {
            rows: s.rows.max(1),
            cols: s.cols.max(2),
            pixel_width: s.pixel_width,
            pixel_height: s.pixel_height,
        })
    }
    fn shell(&self) -> ShellKind {
        self.shell
    }
    fn foreground_name(&self) -> Option<String> {
        self.pty.foreground_name()
    }
    fn try_wait(&mut self) -> Option<i32> {
        self.pty.try_wait().ok().flatten()
    }
    fn kill(&mut self) {
        let _ = self.pty.kill();
    }
}

/// The argv stored in a spec's meta by `zt run` / `zt ssh`.
fn spec_argv(spec: &BlockSpec) -> Option<Vec<String>> {
    let v = spec.meta.get(META_ARGV)?.as_array()?;
    let argv: Option<Vec<String>> = v.iter().map(|a| a.as_str().map(str::to_owned)).collect();
    argv.filter(|a| !a.is_empty())
}

/// Terminal backends: the login shell with integration, or an explicit argv from the spec.
pub fn term_backend() -> BackendFactory {
    let shell = zenterm_term_view::local::local_backend();
    Arc::new(move |spec: &BlockSpec, size: GridSize| match spec_argv(spec) {
        Some(argv) => {
            let cwd = spec
                .cwd
                .as_deref()
                .map(PathBuf::from)
                .filter(|p| p.is_dir())
                .or_else(dirs::home_dir)
                .unwrap_or_else(|| "/".into());
            let env = vec![
                ("ZENTERM_BLOCK".to_owned(), spec.block_id.to_string()),
                ("ZENTERM_SOCK".to_owned(), paths::socket_path().to_string_lossy().into_owned()),
            ];
            Ok(Box::new(ProcPty::spawn(&argv, cwd, env, size)?) as Box<dyn PtyBackend>)
        }
        None => shell(spec, size),
    })
}

/// A term factory whose in-band `zt` requests are routed like daemon events.
pub fn term_factory(hub: &Rc<Hub>, backend: BackendFactory, opts: ViewOptions) -> TermViewFactory {
    let hub = Rc::downgrade(hub);
    TermViewFactory::default()
        .with_options(opts)
        .with_backend(backend)
        .with_zt_handler(move |_block, req, window, cx| {
            if let Some(hub) = hub.upgrade()
                && let Err(e) = zt::route(&hub, &req, window, cx)
            {
                tracing::debug!(error = %e, "in-band zt request refused");
            }
        })
}

/// The production factory set (term, files, preview, sysinfo, processes).
pub fn factories(hub: &Rc<Hub>, server: &Server, opts: ViewOptions) -> Vec<Rc<dyn BlockViewFactory>> {
    vec![
        Rc::new(term_factory(hub, term_backend(), opts)),
        Rc::new(zenterm_files_view::FilesViewFactory::default().with_bus(server.cwd.clone())),
        Rc::new(zenterm_files_view::PreviewViewFactory::default()),
        Rc::new(zenterm_side_widgets::SysinfoFactory),
        Rc::new(zenterm_side_widgets::ProcessesFactory),
    ]
}

/// Forward broker events matching `pattern` to the UI thread (a pump thread per pattern
/// that exits once the receiver is gone).
pub fn forward(server: &Server, pattern: &str) -> UnboundedReceiver<Event> {
    let sub = server.broker.subscribe(pattern, 256);
    let (tx, rx) = unbounded();
    let spawned = std::thread::Builder::new()
        .name(format!("zenterm-pump-{pattern}"))
        .spawn(move || {
            while !tx.is_closed() {
                if let Some(ev) = sub.recv_timeout(Duration::from_millis(250))
                    && tx.unbounded_send(ev).is_err()
                {
                    break;
                }
            }
        });
    if let Err(e) = spawned {
        tracing::error!(error = %e, "cannot start broker pump");
    }
    rx
}

/// Route daemon `zt:**` events through the shell host.
pub fn pump_zt(server: &Server, hub: &Rc<Hub>, handle: WindowHandle<WindowShell>, cx: &mut App) {
    let mut rx = forward(server, "zt:**");
    let hub = hub.clone();
    cx.spawn(async move |cx| {
        while let Some(ev) = rx.next().await {
            let r = cx.update_window(handle.into(), |_, window, cx| zt::route(&hub, &ev.data, window, cx));
            match r {
                Ok(Err(e)) => tracing::debug!(topic = %ev.topic, error = %e, "zt event refused"),
                Err(_) => break,
                Ok(Ok(())) => {}
            }
        }
    })
    .detach();
}

/// `true` when `settings.toml` pins a theme (otherwise the theme follows the OS).
fn theme_pinned() -> bool {
    std::fs::read_to_string(paths::config_dir().join(zenterm_config::SETTINGS_FILE))
        .is_ok_and(|s| s.lines().any(|l| l.trim_start().starts_with("theme")))
}

fn mode_of(a: WindowAppearance) -> ThemeMode {
    match a {
        WindowAppearance::Light | WindowAppearance::VibrantLight => ThemeMode::Light,
        WindowAppearance::Dark | WindowAppearance::VibrantDark => ThemeMode::Dark,
    }
}

/// The running daemon, owned by the app (shut down on quit).
pub struct Daemon(pub Option<Server>);
impl gpui::Global for Daemon {}

/// Keep the shell's tokens on the configured theme, or on the OS appearance when unpinned.
fn follow_theme(server: &Server, handle: WindowHandle<WindowShell>, cx: &mut App) {
    fn apply(shell: &mut WindowShell, window: &mut gpui::Window, cx: &mut gpui::Context<WindowShell>) {
        let pinned = theme_pinned()
            .then(|| cx.try_global::<Daemon>().and_then(|d| d.0.as_ref()))
            .flatten()
            .map(|s| s.config().settings.theme);
        let mode = pinned.unwrap_or_else(|| mode_of(window.appearance()));
        if shell.tokens().mode != mode {
            shell.set_tokens(DesignTokens::for_mode(mode), cx);
        }
    }
    let _ = handle.update(cx, |shell, window, cx| {
        apply(shell, window, cx);
        cx.observe_window_appearance(window, apply).detach();
    });
    let mut rx = forward(server, zenterm_srv::TOPIC_CONFIG_CHANGED);
    cx.spawn(async move |cx| {
        while rx.next().await.is_some() {
            if handle.update(cx, apply).is_err() {
                break;
            }
        }
    })
    .detach();
}

/// App / Edit / Shell / View / Window menus (Edit routes to the focused terminal).
fn install_menus(cx: &mut App) {
    use zenterm_term_view::view::{Copy, Find, Paste, SelectAll};
    use zenterm_window_shell as ws;
    cx.set_menus(vec![
        Menu {
            name: "zenterm".into(),
            items: vec![
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action("Hide zenterm", ws::Hide),
                MenuItem::action("Hide Others", ws::HideOthers),
                MenuItem::action("Show All", ws::ShowAll),
                MenuItem::separator(),
                MenuItem::action("Quit zenterm", ws::Quit),
            ],
        },
        Menu {
            name: "Edit".into(),
            items: vec![
                MenuItem::action("Copy", Copy),
                MenuItem::action("Paste", Paste),
                MenuItem::action("Select All", SelectAll),
                MenuItem::separator(),
                MenuItem::action("Find…", Find),
            ],
        },
        Menu {
            name: "Shell".into(),
            items: vec![
                MenuItem::action("Open Folder…", ws::OpenFolder),
                MenuItem::separator(),
                MenuItem::action("New Terminal Tab", ws::NewTermTab),
                MenuItem::action("New Worktree Tab", ws::NewWorktreeTab),
                MenuItem::separator(),
                MenuItem::action("Split Right", ws::SplitRight),
                MenuItem::action("Split Down", ws::SplitDown),
                MenuItem::action("Close Pane", ws::ClosePane),
            ],
        },
        Menu {
            name: "View".into(),
            items: vec![
                MenuItem::action("Zoom Pane", ws::ToggleZoom),
                MenuItem::action("Toggle Widget Rail", ws::ToggleRail),
                MenuItem::separator(),
                MenuItem::action("Enter Full Screen", ws::ToggleFullScreen),
            ],
        },
        Menu {
            name: "Window".into(),
            items: vec![
                MenuItem::action("Minimize", ws::Minimize),
                MenuItem::action("Zoom", ws::ZoomWindow),
            ],
        },
    ]);
}

/// The folder a first run opens: the launch directory, or `$HOME` from Finder (cwd `/`).
fn launch_dir() -> Option<PathBuf> {
    std::env::current_dir()
        .ok()
        .filter(|d| d.as_os_str() != "/")
        .or_else(dirs::home_dir)
}

/// `$HOME` as a string.
pub fn home() -> Option<String> {
    dirs::home_dir().map(|h| h.to_string_lossy().into_owned())
}

/// Open the main window over `server` with `factories`.
pub fn open_shell(
    cx: &mut App,
    server: &Server,
    hub: &Rc<Hub>,
    factories: Vec<Rc<dyn BlockViewFactory>>,
    config: Config,
    style: WindowStyle,
) -> anyhow::Result<WindowHandle<WindowShell>> {
    let mut deps = ShellDeps::new(server.store.clone(), server.cwd.clone(), hub.registry(factories), config);
    deps.launch_dir = launch_dir();
    deps.home = home();
    deps.style = style;
    open_main_window(cx, deps)
}

/// Start the daemon on a helper thread (overlapping GPUI start-up).
pub fn start_server() -> std::thread::JoinHandle<anyhow::Result<Server>> {
    std::thread::spawn(|| Server::start(ServerConfig::from_env()))
}

/// Join the daemon thread, exiting the process on failure.
pub fn join_server(t: std::thread::JoinHandle<anyhow::Result<Server>>) -> Server {
    match t.join() {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => fatal(&format!("cannot start the zenterm daemon: {e:#}")),
        Err(_) => fatal("daemon start-up panicked"),
    }
}

/// Report an unrecoverable start-up error and exit.
pub fn fatal(msg: &str) -> ! {
    eprintln!("zenterm-desktop: {msg}");
    std::process::exit(1)
}

/// Normal launch.
pub fn run_normal() {
    let srv = start_server();
    Application::new().run(move |cx: &mut App| {
        let server = join_server(srv);
        let hub = Rc::new(Hub::default());
        let config = server.config();
        let opts = ViewOptions {
            scrollback: config.settings.scrollback_lines,
            ..ViewOptions::default()
        };
        let facs = factories(&hub, &server, opts);
        let handle = match open_shell(cx, &server, &hub, facs, config, WindowStyle::default()) {
            Ok(h) => h,
            Err(e) => fatal(&format!("cannot open the main window: {e:#}")),
        };
        let _ = handle.update(cx, |_, window, _| {
            window.on_next_frame(|_, _| crate::emit("ZT_FIRST_FRAME"));
        });
        install_menus(cx);
        follow_theme(&server, handle, cx);
        pump_zt(&server, &hub, handle, cx);
        cx.set_global(Daemon(Some(server)));
        cx.on_app_quit(|cx| {
            if let Some(s) = cx.global_mut::<Daemon>().0.take() {
                s.shutdown();
            }
            async {}
        })
        .detach();
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zenterm_view_api::{BlockId, view_kind};

    #[test]
    fn argv_meta_selects_an_explicit_process() {
        let mut spec = BlockSpec::new(BlockId::new("blk-1"), view_kind::TERM);
        assert_eq!(spec_argv(&spec), None);
        spec.meta.insert(META_ARGV.into(), json!(["echo", "hi"]));
        assert_eq!(spec_argv(&spec), Some(vec!["echo".into(), "hi".into()]));
        spec.meta.insert(META_ARGV.into(), json!([]));
        assert_eq!(spec_argv(&spec), None);
        spec.meta.insert(META_ARGV.into(), json!(["echo", 1]));
        assert_eq!(spec_argv(&spec), None);
    }

    #[test]
    fn appearance_maps_to_theme() {
        assert_eq!(mode_of(WindowAppearance::VibrantDark), ThemeMode::Dark);
        assert_eq!(mode_of(WindowAppearance::Light), ThemeMode::Light);
    }

    #[test]
    fn proc_pty_runs_argv() {
        use std::io::Read as _;
        let argv = vec!["/bin/echo".to_owned(), "zt-proc-ok".to_owned()];
        let mut p = ProcPty::spawn(&argv, std::env::temp_dir(), vec![], GridSize::default()).expect("spawn");
        let mut r = p.take_reader().expect("reader");
        let mut out = Vec::new();
        let mut buf = [0u8; 256];
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < deadline && !String::from_utf8_lossy(&out).contains("zt-proc-ok") {
            match r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => out.extend_from_slice(&buf[..n]),
            }
        }
        assert!(String::from_utf8_lossy(&out).contains("zt-proc-ok"));
        p.kill();
    }
}
