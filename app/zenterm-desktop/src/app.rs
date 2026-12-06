//! Normal launch and the wiring shared by every mode: daemon, registry, window, `zt` pumps.

use crate::{hub::Hub, zt, zt::META_ARGV};
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{App, AppContext as _, Application, WindowHandle};
use std::{cell::Cell, path::PathBuf, rc::Rc, sync::Arc, time::Duration, time::Instant};
use zenterm_config::{Config, paths};
use zenterm_files_view::FilesViewFactory;
use zenterm_srv::{Server, ServerConfig};
use zenterm_term_view::{BackendFactory, DurableJobs, RestoreConfig, TermViewFactory, ViewOptions, local};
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

/// Crash restore for local terminals (`V12_FIXES_SPEC.md` §4): durable jobs of `jobs` unless
/// `term.durable = false`, the captured cwd / env delta / agent resume either way. Pane meta
/// (`term:job`, `term:env`, `term:agent`) persists through the zt `meta.set` route.
pub fn restore_config(config: &Config, jobs: Option<Arc<DurableJobs>>) -> RestoreConfig {
    let term = &config.settings.term;
    RestoreConfig {
        durable: jobs.filter(|_| term.durable),
        shell: config.settings.default_shell.clone(),
        argv_of: Some(Arc::new(spec_argv)),
        resume_agents: term.resume_agents,
    }
}

/// The production factory set (term over `backend`, files, preview, sysinfo, processes). With
/// `restore`, local terminals reattach-or-respawn instead of using `backend`.
pub fn factories(
    hub: &Rc<Hub>, server: &Server, opts: ViewOptions, backend: BackendFactory,
    restore: Option<RestoreConfig>,
) -> Vec<Rc<dyn BlockViewFactory>> {
    let term = term_factory(hub, backend, opts);
    let term = match restore {
        Some(cfg) => term.with_restore(cfg),
        None => term,
    };
    vec![
        Rc::new(term),
        Rc::new(files_factory(hub, server)),
        Rc::new(zenterm_files_view::PreviewViewFactory::default()),
        Rc::new(zenterm_side_widgets::SysinfoFactory),
        Rc::new(zenterm_side_widgets::ProcessesFactory),
        Rc::new(settings_factory(server)),
    ]
}

/// The Settings page (layered environment variables + About), talking to `server` over its socket.
pub fn settings_factory(server: &Server) -> zenterm_settings_view::SettingsFactory {
    let backend = zenterm_settings_view::model::RpcEnvBackend::new(server.socket_path().to_path_buf());
    zenterm_settings_view::SettingsFactory::new(Arc::new(backend))
}

/// Ask the daemon to drop env secrets whose TAB/PAGE no longer exists (`env.gc`).
fn env_gc(socket: &std::path::Path) {
    let deleted = zenterm_rpc::RpcClient::connect(socket)
        .map_err(anyhow::Error::from)
        .and_then(|mut c| c.call("env.gc", serde_json::json!({})).map_err(|e| anyhow::anyhow!("{e}")));
    if let Err(e) = deleted {
        tracing::debug!(error = %e, "env.gc failed");
    }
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

/// An idempotent "wire the daemon event pumps" action: the first call wires them, later
/// calls do nothing (it is invoked from both the first frame and a start-up timer).
fn wire_daemon_once(hub: Rc<Hub>, handle: WindowHandle<WindowShell>) -> Rc<dyn Fn(&mut App)> {
    let done = Rc::new(Cell::new(false));
    Rc::new(move |cx: &mut App| {
        if done.replace(true) {
            return;
        }
        if let Some(server) =
            cx.try_global::<Daemon>().is_some().then(|| cx.global_mut::<Daemon>().0.take()).flatten()
        {
            pump_daemon(&server, &hub, handle, cx);
            cx.global_mut::<Daemon>().0 = Some(server);
        } else {
            done.set(false);
        }
    })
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
        if cx.try_global::<Daemon>().and_then(|d| d.0.as_ref()).is_none() {
            return;
        }
        let pin = pinned_theme();
        let _ = handle.update(cx, |s, _, cx| s.set_theme_override(pin, w, cx));
    });
}

/// The theme `settings.toml` pins (`theme = "dark"` / `"light"`), if any; else the OS
/// appearance is followed (V131 §2.3: the parsed key, not a line scan).
fn pinned_theme() -> Option<ThemeMode> {
    zenterm_config::read_theme_pin(&paths::config_dir())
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
    let pin = pinned_theme();
    let mut deps = ShellDeps::new(server.store.clone(), server.cwd.clone(), registry, config);
    deps.launch_dir = launch_dir();
    deps.home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
    deps.tokens = DesignTokens::for_mode(pin.unwrap_or_else(|| mode_of_appearance(cx.window_appearance())));
    (deps.style, deps.follow_appearance) = (style, true);
    // Layered env (GLOBAL / TAB / PAGE) for newly mounted terminals; secrets via the keychain.
    deps.env_secrets = Some(Arc::new(zenterm_secrets::KeychainStore::new()));
    deps.config_dir = Some(paths::config_dir());
    // Rail and window bounds, written as they change so a crash keeps them (V131 §2.3).
    deps.state_file = Some(paths::data_dir().join("ui-state.json"));
    let socket = server.socket_path().to_path_buf();
    deps.on_layer_closed = Some(Arc::new(move || env_gc(&socket)));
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
    let jobs = DurableJobs::new(zenterm_durable_job_socket());
    let early_jobs = jobs.clone();
    // Overlaps GPUI start-up: with durable terminals, make sure the job holder answers (it may
    // still hold the panes of a crashed session); otherwise pre-spawn the first shells.
    let server = start_server_then(move |s| {
        if s.config().settings.term.durable && crate::jobs::ensure_holder(&early_jobs) {
            return;
        }
        spawn_early(s, launch_dir())
    });
    Application::new().run(move |cx: &mut App| {
        let (t_run, server) = (ms(), server());
        let (t_srv, hub, config) = (ms(), Rc::new(Hub::default()), server.config());
        let opts = ViewOptions { scrollback: config.settings.scrollback_lines, ..ViewOptions::default() };
        let durable = config.settings.term.durable && crate::jobs::holder_alive(&jobs);
        let restore = restore_config(&config, durable.then(|| jobs.clone()));
        if durable {
            crate::jobs::start_reaper(jobs.clone(), server.store.clone());
        }
        let facs = factories(&hub, &server, opts, backend, Some(restore));
        let handle = open_shell(cx, &server, &hub, facs, config, WindowStyle::default())
            .unwrap_or_else(|e| fatal(&format!("cannot open the main window: {e:#}")));
        let t_open = ms();
        // The daemon event pumps are wired on the first frame or 500 ms after the window opens,
        // whichever comes first: on some displays (e.g. a bare X server) frames may never come.
        let wire = wire_daemon_once(hub, handle);
        let on_frame = wire.clone();
        let _ = handle.update(cx, |_, window, _| {
            window.on_next_frame(move |_, cx| {
                crate::emit("ZT_FIRST_FRAME");
                crate::emit(&format!(
                    "ZT_STARTUP_DETAIL main_to_run_ms={t_run:.1} server_ready_ms={t_srv:.1} \
                     window_open_ms={t_open:.1} first_frame_ms={:.1}",
                    ms()
                ));
                on_frame(cx);
            });
        });
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let _ = cx.update(|cx| wire(cx));
        })
        .detach();
        cx.set_global(Daemon(Some(server)));
        let quit_jobs = jobs.clone();
        cx.on_app_quit(move |cx| {
            // A normal quit ends every terminal; a crash never reaches this, so the holder keeps
            // the panes for the next launch.
            if durable {
                crate::jobs::on_quit(&quit_jobs);
            }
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

/// The job holder socket (`$ZENTERM_JOBS_SOCK`, else `<tmp>/zenterm-<uid>/jobs.sock`).
pub fn zenterm_durable_job_socket() -> PathBuf {
    zenterm_durable_job::default_socket_path()
}
