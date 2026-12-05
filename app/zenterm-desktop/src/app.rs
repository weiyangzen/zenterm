//! Normal launch and the wiring shared by every mode: daemon, registry, window, `zt` pumps.

use crate::{hub::Hub, zt, zt::META_ARGV};
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{App, AppContext as _, Application, WindowHandle};
use std::{path::PathBuf, rc::Rc, time::Duration, time::Instant};
use zenterm_config::{Config, paths};
use zenterm_files_view::FilesViewFactory;
use zenterm_srv::{Server, ServerConfig};
use zenterm_term_view::{BackendFactory, TermViewFactory, ViewOptions, local};
use zenterm_view_api::host::{BlockViewFactory, BlockViewRegistry};
use zenterm_view_api::{BlockSpec, DesignTokens, ThemeMode};
use zenterm_window_shell::{ShellDeps, WindowShell, WindowStyle, mode_of_appearance, open_main_window};

/// The argv stored in a spec's meta by `zt run` / `zt ssh`.
pub fn spec_argv(spec: &BlockSpec) -> Option<Vec<String>> {
    zt::strings(spec.meta.get(META_ARGV)?)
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

/// Files panes on the shared hot-CWD bus, labelling followed terminals by their header.
pub fn files_factory(hub: &Rc<Hub>, server: &Server) -> FilesViewFactory {
    let hub = Rc::downgrade(hub);
    FilesViewFactory::default()
        .with_bus(server.cwd.clone())
        .with_term_labels(Rc::new(move |block, cx| hub.upgrade()?.title(block, cx)))
}

/// The production factory set (term over `backend`, files, preview, sysinfo, processes).
pub fn factories(
    hub: &Rc<Hub>, server: &Server, opts: ViewOptions, backend: BackendFactory,
) -> Vec<Rc<dyn BlockViewFactory>> {
    vec![
        Rc::new(term_factory(hub, backend, opts)),
        Rc::new(files_factory(hub, server)),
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

/// Run `f` on the UI thread for every event of `rx` until the window is gone.
fn pump(
    mut rx: UnboundedReceiver<zenterm_wps::Event>, handle: WindowHandle<WindowShell>, cx: &mut App,
    mut f: impl FnMut(&zenterm_wps::Event, &mut gpui::Window, &mut App) + 'static,
) {
    cx.spawn(async move |cx| {
        while let Some(ev) = rx.next().await {
            if cx.update_window(handle.into(), |_, w, cx| f(&ev, w, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
}

/// Route daemon `zt:**` events through the shell, and keep the theme on the configured
/// one (or the OS appearance, which the shell follows) as the configuration changes.
fn pump_daemon(server: &Server, hub: &Rc<Hub>, handle: WindowHandle<WindowShell>, cx: &mut App) {
    let h = hub.clone();
    pump(forward(server, "zt:**"), handle, cx, move |ev, w, cx| {
        if let Err(e) = zt::route(&h, &ev.data, w, cx) {
            tracing::debug!(topic = %ev.topic, error = %e, "zt event refused");
        }
    });
    pump(forward(server, zenterm_srv::TOPIC_CONFIG_CHANGED), handle, cx, move |_, w, cx| {
        let Some(pin) = cx.try_global::<Daemon>().and_then(|d| Some(pinned_theme(&d.0.as_ref()?.config())))
        else {
            return;
        };
        let _ = handle.update(cx, |s, _, cx| s.set_theme_override(pin, w, cx));
    });
}

/// The theme `settings.toml` pins, if it sets one (else the OS appearance is followed).
fn pinned_theme(config: &Config) -> Option<ThemeMode> {
    let settings = std::fs::read_to_string(paths::config_dir().join(zenterm_config::SETTINGS_FILE));
    let pinned = settings.is_ok_and(|s| s.lines().any(|l| l.trim_start().starts_with("theme")));
    pinned.then_some(config.settings.theme)
}

/// The running daemon, owned by the app (shut down on quit).
pub struct Daemon(pub Option<Server>);
impl gpui::Global for Daemon {}

/// Open the main window over `server` with `factories` (bound to `hub`).
pub fn open_shell(
    cx: &mut App, server: &Server, hub: &Rc<Hub>, factories: Vec<Rc<dyn BlockViewFactory>>, config: Config,
    style: WindowStyle,
) -> anyhow::Result<WindowHandle<WindowShell>> {
    let mut registry = BlockViewRegistry::new();
    factories.into_iter().for_each(|f| registry.register(f));
    let pin = pinned_theme(&config);
    let mut deps = ShellDeps::new(server.store.clone(), server.cwd.clone(), registry, config);
    deps.launch_dir = launch_dir();
    deps.home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
    deps.tokens = DesignTokens::for_mode(pin.unwrap_or_else(|| mode_of_appearance(cx.window_appearance())));
    (deps.style, deps.follow_appearance) = (style, true);
    let handle = open_main_window(cx, deps)?;
    handle.update(cx, |s, w, cx| s.set_theme_override(pin, w, cx))?;
    hub.bind(handle, cx)?;
    Ok(handle)
}

/// The folder a first run opens: the launch directory, or `$HOME` from Finder (cwd `/`).
pub fn launch_dir() -> Option<PathBuf> {
    std::env::current_dir().ok().filter(|d| d.as_os_str() != "/").or_else(dirs::home_dir)
}

/// Start the daemon on a helper thread (overlapping GPUI start-up); the returned closure
/// joins it, exiting the process on failure.
pub fn start_server() -> impl FnOnce() -> Server {
    start_server_then(|_| {})
}

/// [`start_server`], running `then` on the helper thread once the daemon is up (before the
/// UI thread can join it).
pub fn start_server_then(then: impl FnOnce(&Server) + Send + 'static) -> impl FnOnce() -> Server {
    let t = std::thread::spawn(move || {
        let server = Server::start(ServerConfig::from_env());
        if let Ok(s) = &server {
            then(s);
        }
        server
    });
    move || match t.join() {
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

/// Normal launch. The window opens as soon as the daemon's store is up (the daemon starts
/// on a helper thread while GPUI initialises); the daemon event pumps are wired after the
/// first frame. Prints `ZT_FIRST_FRAME`, then a start-up breakdown.
pub fn run_normal() {
    let t0 = Instant::now();
    let ms = move || t0.elapsed().as_secs_f64() * 1e3;
    zenterm_window_shell::motion::prefetch_os_reduce_motion();
    let (backend, spawn_early) = crate::prespawn::adopting(local::command_backend(spec_argv));
    let server = start_server_then(move |s| spawn_early(s, launch_dir()));
    Application::new().run(move |cx: &mut App| {
        let (t_run, server) = (ms(), server());
        let (t_srv, hub, config) = (ms(), Rc::new(Hub::default()), server.config());
        let opts = ViewOptions { scrollback: config.settings.scrollback_lines, ..ViewOptions::default() };
        let facs = factories(&hub, &server, opts, backend);
        let handle = open_shell(cx, &server, &hub, facs, config, WindowStyle::default())
            .unwrap_or_else(|e| fatal(&format!("cannot open the main window: {e:#}")));
        let t_open = ms();
        let _ = handle.update(cx, |_, window, _| {
            window.on_next_frame(move |_, cx| {
                crate::emit("ZT_FIRST_FRAME");
                crate::emit(&format!(
                    "ZT_STARTUP_DETAIL main_to_run_ms={t_run:.1} server_ready_ms={t_srv:.1} \
                     window_open_ms={t_open:.1} first_frame_ms={:.1}",
                    ms()
                ));
                if let Some(server) = cx.global_mut::<Daemon>().0.take() {
                    pump_daemon(&server, &hub, handle, cx);
                    cx.global_mut::<Daemon>().0 = Some(server);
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
