//! Normal launch and the wiring shared by every mode: daemon, registry, window, `zt` pumps.

use crate::{hub::Hub, zt, zt::META_ARGV};
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{App, AppContext as _, Application, Menu, MenuItem, OsAction, OwnedMenu, OwnedMenuItem};
use gpui::{Context, Window, WindowAppearance, WindowHandle};
use std::sync::atomic::{AtomicU64, Ordering};
use std::{io, rc::Rc, sync::Arc, time::Duration, time::Instant};
use zenterm_config::{Config, paths};
use zenterm_pty::{Pty, TerminalProcess};
use zenterm_srv::{Server, ServerConfig};
use zenterm_term_view::shell::{ShellKind, detect_shell};
use zenterm_term_view::{
    BackendFactory, GridSize, PtyBackend, TermBlockView, TermViewFactory, ViewOptions, local,
};
use zenterm_view_api::{BlockSpec, DesignTokens, ThemeMode, host::BlockViewFactory};
use zenterm_window_shell::{ShellDeps, WindowShell, WindowStyle, open_main_window};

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
    Ok(Proc { proc: Pty::spawn(&s)?, shell, bytes: None })
}

/// The argv stored in a spec's meta by `zt run` / `zt ssh`.
pub fn spec_argv(spec: &BlockSpec) -> Option<Vec<String>> {
    zt::strings(spec.meta.get(META_ARGV)?)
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
    TermViewFactory::default().with_options(opts).with_backend(backend).with_zt_handler(
        move |_, req, w, cx| {
            let Some(hub) = hub.upgrade() else { return };
            if let Err(e) = zt::route(&hub, &req, w, cx) {
                tracing::debug!(error = %e, "in-band zt request refused");
            }
        },
    )
}

/// Term options without timers or pointer dependence (goldens, probes).
pub fn quiet_opts() -> ViewOptions {
    ViewOptions { blink: false, static_pointer: true, ..ViewOptions::default() }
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
pub fn forward(server: &Server, pattern: &str) -> UnboundedReceiver<zenterm_wps::Event> {
    let sub = server.broker.subscribe(pattern, 256);
    let (tx, rx) = unbounded();
    std::thread::spawn(move || {
        while !tx.is_closed() {
            if let Some(ev) = sub.recv_timeout(Duration::from_millis(250))
                && tx.unbounded_send(ev).is_err()
            {
                break;
            }
        }
    });
    rx
}

/// Route daemon `zt:**` events (`rx`, see [`forward`]) through the shell host.
pub fn pump_zt(
    mut rx: UnboundedReceiver<zenterm_wps::Event>, hub: &Rc<Hub>, handle: WindowHandle<WindowShell>,
    cx: &mut App,
) {
    let hub = hub.clone();
    cx.spawn(async move |cx| {
        while let Some(ev) = rx.next().await {
            let Ok(r) = cx.update_window(handle.into(), |_, w, cx| zt::route(&hub, &ev.data, w, cx)) else {
                break;
            };
            if let Err(e) = r {
                tracing::debug!(topic = %ev.topic, error = %e, "zt event refused");
            }
        }
    })
    .detach();
}

/// The theme to show: the configured one when `settings.toml` pins a theme, else the OS's.
fn theme_mode(config: &Config, appearance: WindowAppearance) -> ThemeMode {
    let settings = std::fs::read_to_string(paths::config_dir().join(zenterm_config::SETTINGS_FILE));
    let pinned = settings.is_ok_and(|s| s.lines().any(|l| l.trim_start().starts_with("theme")));
    if pinned { config.settings.theme } else { mode_of(appearance) }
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

/// Keep the shell's tokens (and the terminals', which only re-read them on request) on
/// [`theme_mode`] as the OS appearance or the configuration change.
fn follow_theme(
    mut rx: UnboundedReceiver<zenterm_wps::Event>, hub: &Rc<Hub>, handle: WindowHandle<WindowShell>,
    cx: &mut App,
) {
    let hub = hub.clone();
    let apply = move |shell: &mut WindowShell, window: &mut Window, cx: &mut Context<WindowShell>| {
        let Some(server) = cx.try_global::<Daemon>().and_then(|d| d.0.as_ref()) else { return };
        let mode = theme_mode(&server.config(), window.appearance());
        if shell.tokens().mode != mode {
            shell.set_tokens(DesignTokens::for_mode(mode), cx);
            hub.all::<TermBlockView>()
                .into_iter()
                .for_each(|(_, t)| t.update(cx, |t, cx| t.refresh_theme(cx)));
        }
    };
    let mut again = apply.clone();
    let _ = handle.update(cx, |_, window, cx| cx.observe_window_appearance(window, apply).detach());
    cx.spawn(async move |cx| {
        while rx.next().await.is_some() {
            if handle.update(cx, &mut again).is_err() {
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
            OwnedMenuItem::Action { name: n, action, os_action } => {
                MenuItem::Action { name: n.into(), action, os_action }
            }
        });
        Menu { name: m.name, items: items.collect() }
    }
    let mut menus: Vec<Menu> = cx.get_menus().unwrap_or_default().into_iter().map(unown).collect();
    let items = vec![
        MenuItem::os_action("Copy", Copy, OsAction::Copy),
        MenuItem::os_action("Paste", Paste, OsAction::Paste),
        MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        MenuItem::separator(),
        MenuItem::action("Find…", Find),
    ];
    menus.insert(menus.len().min(1), Menu { name: "Edit".into(), items });
    cx.set_menus(menus);
}

/// Open the main window over `server` with `factories`.
pub fn open_shell(
    cx: &mut App, server: &Server, hub: &Rc<Hub>, factories: Vec<Rc<dyn BlockViewFactory>>, config: Config,
    style: WindowStyle,
) -> anyhow::Result<WindowHandle<WindowShell>> {
    let mut deps = ShellDeps::new(server.store.clone(), server.cwd.clone(), hub.registry(factories), config);
    // A first run opens the launch directory, or `$HOME` from Finder (cwd `/`).
    deps.launch_dir = std::env::current_dir().ok().filter(|d| d.as_os_str() != "/").or_else(dirs::home_dir);
    deps.home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
    (deps.style, deps.tokens) =
        (style, DesignTokens::for_mode(theme_mode(&deps.config, cx.window_appearance())));
    open_main_window(cx, deps)
}

/// Start the daemon on a helper thread (overlapping GPUI start-up); the returned closure
/// joins it, exiting the process on failure.
pub fn start_server() -> impl FnOnce() -> Server {
    let t = std::thread::spawn(|| Server::start(ServerConfig::from_env()));
    move || match t.join() {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => fatal(&format!("cannot start the zenterm daemon: {e:#}")),
        Err(_) => fatal("daemon start-up panicked"),
    }
}

/// Milliseconds since `t`.
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

/// Report an unrecoverable start-up error and exit.
pub fn fatal(msg: &str) -> ! {
    eprintln!("zenterm-desktop: {msg}");
    std::process::exit(1)
}

/// Normal launch. The window opens as soon as the daemon's store is up (the daemon starts
/// on a helper thread while GPUI initialises); menus, theme following and the `zt` pump are
/// wired after the first frame. Prints `ZT_FIRST_FRAME`, then a start-up breakdown.
pub fn run_normal() {
    let t0 = Instant::now();
    let server = start_server();
    Application::new().run(move |cx: &mut App| {
        let t_run = ms(t0);
        let server = server();
        let t_srv = ms(t0);
        let hub = Rc::new(Hub::default());
        let config = server.config();
        let opts = ViewOptions { scrollback: config.settings.scrollback_lines, ..ViewOptions::default() };
        let facs = factories(&hub, &server, opts);
        let handle = open_shell(cx, &server, &hub, facs, config, WindowStyle::default())
            .unwrap_or_else(|e| fatal(&format!("cannot open the main window: {e:#}")));
        let t_open = ms(t0);
        let h = hub.clone();
        let _ = handle.update(cx, |_, window, _| {
            window.on_next_frame(move |_, cx| {
                crate::emit("ZT_FIRST_FRAME");
                crate::emit(&format!(
                    "ZT_STARTUP_DETAIL main_to_run_ms={t_run:.1} server_ready_ms={t_srv:.1} \
                     window_open_ms={t_open:.1} first_frame_ms={:.1}",
                    ms(t0)
                ));
                install_menus(cx);
                if let Some(server) = cx.try_global::<Daemon>().and_then(|d| d.0.as_ref()) {
                    let (zt, theme) =
                        (forward(server, "zt:**"), forward(server, zenterm_srv::TOPIC_CONFIG_CHANGED));
                    follow_theme(theme, &h, handle, cx);
                    pump_zt(zt, &h, handle, cx);
                }
            });
        });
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
