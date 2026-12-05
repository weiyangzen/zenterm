//! Normal launch and the wiring shared by every mode: daemon, registry, window, `zt` pumps.

use crate::hub::Hub;
use crate::zt::{self, META_ARGV};
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{App, AppContext as _, Application, Menu, MenuItem, OsAction, OwnedMenu, OwnedMenuItem};
use gpui::{WindowAppearance, WindowHandle};
use std::io;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use zenterm_config::{Config, paths};
use zenterm_pty::{Pty, TerminalProcess};
use zenterm_srv::{Server, ServerConfig};
use zenterm_term_view::shell::{ShellKind, detect_shell};
use zenterm_term_view::{BackendFactory, GridSize, PtyBackend, TermViewFactory, ViewOptions, local};
use zenterm_view_api::host::BlockViewFactory;
use zenterm_view_api::{BlockSpec, DesignTokens, ThemeMode};
use zenterm_window_shell::{ShellDeps, WindowShell, WindowStyle, open_main_window};
use zenterm_wps::Event;

/// A terminal process (local PTY or SSH channel) as a term-view backend, optionally
/// counting its output bytes (probes).
pub struct Proc<T> {
    pub proc: T,
    pub shell: ShellKind,
    pub bytes: Option<Arc<AtomicU64>>,
}

struct Counting(Box<dyn io::Read + Send>, Arc<AtomicU64>);

impl io::Read for Counting {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(buf)?;
        self.1.fetch_add(n as u64, Ordering::AcqRel);
        Ok(n)
    }
}

impl<T: TerminalProcess> PtyBackend for Proc<T> {
    fn take_reader(&mut self) -> Option<Box<dyn io::Read + Send>> {
        let r = self.proc.take_reader()?;
        Some(match self.bytes.clone() {
            Some(b) => Box::new(Counting(r, b)),
            None => r,
        })
    }
    fn take_writer(&mut self) -> Option<Box<dyn io::Write + Send>> {
        self.proc.take_writer()
    }
    fn resize(&self, s: GridSize) -> io::Result<()> {
        self.proc.resize(s.into())
    }
    fn shell(&self) -> ShellKind {
        self.shell
    }
    fn foreground_name(&self) -> Option<String> {
        self.proc.foreground_name()
    }
    fn try_wait(&mut self) -> Option<i32> {
        self.proc.try_wait().ok().flatten()
    }
    fn kill(&mut self) {
        let _ = self.proc.kill();
    }
}

/// Run `argv` on a local PTY with `spec`'s start directory and block environment.
pub fn spawn_argv(spec: &BlockSpec, argv: &[String], size: GridSize) -> io::Result<Proc<Pty>> {
    let (program, args) = argv.split_first().ok_or(io::ErrorKind::InvalidInput)?;
    let run = paths::runtime_dir();
    paths::ensure_private_dir(&run)?;
    let (mut s, _) = local::spawn_spec(spec, size, program, &run)?;
    s.args = args.to_vec();
    let shell = detect_shell(program);
    Ok(Proc {
        proc: Pty::spawn(&s)?,
        shell,
        bytes: None,
    })
}

/// The argv stored in a spec's meta by `zt run` / `zt ssh`.
pub fn spec_argv(spec: &BlockSpec) -> Option<Vec<String>> {
    let v = spec.meta.get(META_ARGV)?.as_array()?;
    let argv: Option<Vec<String>> = v.iter().map(|a| a.as_str().map(str::to_owned)).collect();
    argv.filter(|a| !a.is_empty())
}

/// Terminal backends: the login shell with integration, or an explicit argv from the spec.
pub fn term_backend() -> BackendFactory {
    let shell = local::local_backend();
    Arc::new(move |spec: &BlockSpec, size: GridSize| match spec_argv(spec) {
        Some(argv) => Ok(Box::new(spawn_argv(spec, &argv, size)?) as Box<dyn PtyBackend>),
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
            let r = cx.update_window(handle.into(), |_, window, cx| {
                zt::route(&hub, &ev.data, window, cx)
            });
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

/// The theme matching an OS appearance.
pub fn mode_of(a: WindowAppearance) -> ThemeMode {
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

/// The shell's menus (App / Shell / View / Window) plus an Edit menu routed to the focused
/// terminal.
fn install_menus(cx: &mut App) {
    use zenterm_term_view::view::{Copy, Find, Paste, SelectAll};
    fn unown(m: OwnedMenu) -> Menu {
        let items = m.items.into_iter().map(|i| match i {
            OwnedMenuItem::Separator => MenuItem::Separator,
            OwnedMenuItem::Submenu(s) => MenuItem::Submenu(unown(s)),
            OwnedMenuItem::SystemMenu(o) => MenuItem::os_submenu(o.name, o.menu_type),
            OwnedMenuItem::Action {
                name,
                action,
                os_action,
            } => MenuItem::Action {
                name: name.into(),
                action,
                os_action,
            },
        });
        Menu {
            name: m.name,
            items: items.collect(),
        }
    }
    let mut menus: Vec<Menu> = cx
        .get_menus()
        .unwrap_or_default()
        .into_iter()
        .map(unown)
        .collect();
    let items = vec![
        MenuItem::os_action("Copy", Copy, OsAction::Copy),
        MenuItem::os_action("Paste", Paste, OsAction::Paste),
        MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        MenuItem::separator(),
        MenuItem::action("Find…", Find),
    ];
    menus.insert(
        menus.len().min(1),
        Menu {
            name: "Edit".into(),
            items,
        },
    );
    cx.set_menus(menus);
}

/// The folder a first run opens: the launch directory, or `$HOME` from Finder (cwd `/`).
fn launch_dir() -> Option<std::path::PathBuf> {
    std::env::current_dir()
        .ok()
        .filter(|d| d.as_os_str() != "/")
        .or_else(dirs::home_dir)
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
    let mut deps = ShellDeps::new(
        server.store.clone(),
        server.cwd.clone(),
        hub.registry(factories),
        config,
    );
    deps.launch_dir = launch_dir();
    deps.home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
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
