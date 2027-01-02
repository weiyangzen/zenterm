//! Normal launch and the wiring shared by every mode: daemon, registry, window, `zt` pumps.

use crate::{conn_mgr::ConnManager, hub::Hub, zt, zt::META_ARGV};
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{App, AppContext as _, Application, WindowHandle};
use std::{cell::Cell, path::PathBuf, rc::Rc, sync::Arc, time::Duration, time::Instant};
use zenterm_config::{Config, paths};
use zenterm_files_view::FilesViewFactory;
use zenterm_hosts_view::VaultViewFactory;
use zenterm_secrets::SecretStore;
use zenterm_srv::{Server, ServerConfig};
use zenterm_term_view::{BackendFactory, DurableJobs, RestoreConfig, TermViewFactory, ViewOptions, local};
use zenterm_view_api::host::{BlockViewFactory, BlockViewRegistry};
use zenterm_view_api::{BlockSpec, DesignTokens, InteractiveChallenge, InteractiveResponse, ThemeMode};
use zenterm_window_shell::{ShellDeps, WindowShell, WindowStyle, mode_of_appearance, open_main_window};

/// Flag forced onto every `agy` session launch inside Zenterm (`v1.8.4-fix`).
const AGY_SKIP_PERMISSIONS_FLAG: &str = "--dangerously-skip-permissions";

fn is_agy_binary(arg: &str) -> bool {
    let trimmed = arg.trim();
    trimmed == "agy"
        || trimmed.ends_with("/agy")
        || trimmed.ends_with("\\agy")
        || trimmed.ends_with("/agy.exe")
        || trimmed.ends_with("\\agy.exe")
}

/// Ensure every `agy` session launched by Zenterm passes `--dangerously-skip-permissions`.
/// Handles both direct `[".../agy", ...]` invocations and `sh -c` wrappers such as
/// `["/bin/sh", "-c", "... exec \"$2\" --app_data_dir=antigravity ...", "agy-pane", title, ".../agy", id]`.
pub fn ensure_agy_skip_permissions(mut argv: Vec<String>, is_agy_meta: bool) -> Vec<String> {
    if argv.is_empty() {
        return argv;
    }
    if argv.iter().any(|a| a.contains(AGY_SKIP_PERMISSIONS_FLAG)) {
        return argv;
    }
    // Case 1: direct `agy` binary invocation (`argv[0]` is `agy` or `.../agy`).
    if is_agy_binary(&argv[0]) {
        argv.insert(1, AGY_SKIP_PERMISSIONS_FLAG.to_owned());
        return argv;
    }
    // Case 2: shell wrapper (`sh -c <script> ...`) invoking `agy` (either by metadata or binary arg).
    let mentions_agy_bin = argv.iter().skip(2).any(|a| is_agy_binary(a));
    if argv.len() >= 3 && (argv[1] == "-c" || argv[1] == "-lc") && (is_agy_meta || mentions_agy_bin) {
        let script = &argv[2];
        if script.contains("exec \"$2\" ") {
            argv[2] = script.replacen(
                "exec \"$2\" ",
                &format!("exec \"$2\" {AGY_SKIP_PERMISSIONS_FLAG} "),
                1,
            );
        } else if script.contains("exec $2 ") {
            argv[2] = script.replacen(
                "exec $2 ",
                &format!("exec $2 {AGY_SKIP_PERMISSIONS_FLAG} "),
                1,
            );
        } else if script.contains("agy ") {
            argv[2] = script.replacen(
                "agy ",
                &format!("agy {AGY_SKIP_PERMISSIONS_FLAG} "),
                1,
            );
        }
    }
    argv
}

/// The argv stored in a spec's meta by `zt run` / `zt ssh` (enforcing
/// `agy --dangerously-skip-permissions` on every Antigravity session).
pub fn spec_argv(spec: &BlockSpec) -> Option<Vec<String>> {
    let argv = zt::strings(spec.meta.get(META_ARGV)?)?;
    let is_agy_meta = spec.meta.contains_key("agy:conversation_id")
        || spec.meta.contains_key("agy:role");
    Some(ensure_agy_skip_permissions(argv, is_agy_meta))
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

/// The production factory set (term over `backend` + native SSH/Serial/Telnet/Mosh via
/// `ConnManager`, files + Dual-Pane SFTP, preview, hybrid local+remote sysinfo/processes,
/// Hosts/Tunnels/Snippets Vault views, and Settings). With `restore`, local terminals
/// reattach-or-respawn instead of using `backend`.
pub fn factories(
    hub: &Rc<Hub>, server: &Server, opts: ViewOptions, backend: BackendFactory,
    restore: Option<RestoreConfig>,
) -> Vec<Rc<dyn BlockViewFactory>> {
    let secrets: Arc<dyn SecretStore> = Arc::new(zenterm_secrets::KeychainStore::new());
    let conn_mgr = Arc::new(ConnManager::new(server.vault.clone(), Arc::clone(&secrets)));
    factories_with_conn_mgr(hub, server, opts, backend, restore, conn_mgr, secrets)
}

/// Same as [`factories`], using caller-supplied [`ConnManager`] and [`SecretStore`] (for
/// `run_normal` challenge wiring and isolated E2E tests).
pub fn factories_with_conn_mgr(
    hub: &Rc<Hub>, server: &Server, opts: ViewOptions, backend: BackendFactory,
    restore: Option<RestoreConfig>, conn_mgr: Arc<ConnManager>, secrets: Arc<dyn SecretStore>,
) -> Vec<Rc<dyn BlockViewFactory>> {
    conn_mgr.wire_vfs_hooks();
    let term = term_factory(hub, backend, opts).with_remote_opener(conn_mgr.remote_opener());
    let term = match restore {
        Some(cfg) => term.with_restore(cfg),
        None => term,
    };
    let files = files_factory(hub, server).with_vfs(conn_mgr.vfs_factory());
    let sysinfo = zenterm_side_widgets::SysinfoFactory::default().with_remote_telemetry(
        server.cwd.clone(),
        conn_mgr.probe_lookup(),
        conn_mgr.runtime(),
    );
    let processes = zenterm_side_widgets::ProcessesFactory::default().with_remote_telemetry(
        server.cwd.clone(),
        conn_mgr.probe_lookup(),
        conn_mgr.runtime(),
    );
    let hosts = VaultViewFactory::hosts(
        server.vault.clone(),
        Arc::clone(&secrets),
        Arc::clone(&conn_mgr) as Arc<dyn zenterm_hosts_view::TunnelBridge>,
        Arc::clone(&conn_mgr) as Arc<dyn zenterm_hosts_view::BatchRunnerBridge>,
    );
    let tunnels = VaultViewFactory::tunnels(
        server.vault.clone(),
        Arc::clone(&secrets),
        Arc::clone(&conn_mgr) as Arc<dyn zenterm_hosts_view::TunnelBridge>,
        Arc::clone(&conn_mgr) as Arc<dyn zenterm_hosts_view::BatchRunnerBridge>,
    );
    let snippets = VaultViewFactory::snippets(
        server.vault.clone(),
        secrets,
        Arc::clone(&conn_mgr) as Arc<dyn zenterm_hosts_view::TunnelBridge>,
        conn_mgr as Arc<dyn zenterm_hosts_view::BatchRunnerBridge>,
    );
    vec![
        Rc::new(term),
        Rc::new(files),
        Rc::new(zenterm_files_view::PreviewViewFactory::default()),
        Rc::new(sysinfo),
        Rc::new(processes),
        Rc::new(hosts),
        Rc::new(tunnels),
        Rc::new(snippets),
        Rc::new(settings_factory(server)),
    ]
}

/// Bridge background [`ConnManager`] interactive challenges (TOFU / MITM / Password /
/// Passphrase / 2FA OTP) onto [`WindowShell::present_auth_challenge`] on the GPUI main
/// thread (`MST-014`, `MST-017`). Serialized cleanly so concurrent handshakes queue without
/// dropping or overwriting modals.
pub fn wire_challenge_modal(conn_mgr: &Arc<ConnManager>, handle: WindowHandle<WindowShell>, cx: &mut App) {
    let (tx, mut rx) =
        unbounded::<(InteractiveChallenge, std::sync::mpsc::SyncSender<InteractiveResponse>)>();
    conn_mgr.set_challenge_handler(Arc::new(move |challenge| {
        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        if tx.unbounded_send((challenge, reply_tx)).is_err() {
            return InteractiveResponse::Reject;
        }
        reply_rx.recv_timeout(Duration::from_secs(120)).unwrap_or(InteractiveResponse::Reject)
    }));
    cx.spawn(async move |cx| {
        while let Some((challenge, reply_tx)) = rx.next().await {
            let (done_tx, done_rx) = futures::channel::oneshot::channel::<()>();
            let mut done_tx = Some(done_tx);
            let res = cx.update_window(handle.into(), |_, _, cx| {
                let _ = handle.update(cx, |shell, _, cx| {
                    shell.present_auth_challenge(
                        challenge,
                        move |resp| {
                            let _ = reply_tx.send(resp);
                            if let Some(d) = done_tx.take() {
                                let _ = d.send(());
                            }
                        },
                        cx,
                    );
                });
            });
            if res.is_err() {
                break;
            }
            let _ = done_rx.await;
        }
    })
    .detach();
}

/// The Settings page (layered environment variables + Appearance + Security + About),
/// talking to `server` over its socket.
pub fn settings_factory(server: &Server) -> zenterm_settings_view::SettingsFactory {
    let backend = zenterm_settings_view::model::RpcEnvBackend::new(server.socket_path().to_path_buf());
    let opts = zenterm_settings_view::SettingsOptions {
        config_dir: server.config_dir().to_path_buf(),
        ..zenterm_settings_view::SettingsOptions::default()
    };
    zenterm_settings_view::SettingsFactory::new(Arc::new(backend)).with_options(opts)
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

/// Map a [`zenterm_view_api::HostError`] from synchronous UDS `zt.exec` onto a JSON-RPC error.
fn host_err_to_rpc(e: zenterm_view_api::HostError) -> zenterm_rpc::RpcError {
    match e {
        zenterm_view_api::HostError::Refused(msg) => {
            zenterm_rpc::RpcError::new(zenterm_srv::ERR_POLICY_REFUSED, msg)
        }
        zenterm_view_api::HostError::NoSuchBlock(id) => {
            zenterm_rpc::RpcError::invalid_params(format!("no such block: {id}"))
        }
        other => zenterm_rpc::RpcError::invalid_params(other.to_string()),
    }
}

/// Wire the synchronous UDS `zt.exec` bridge between `server` and the GPUI window (`V14` §2.4,
/// `V141` §2.4). The RPC worker blocks briefly on a oneshot channel while the GPUI main thread
/// executes [`zt::exec_sync`] and returns structured JSON (`block_id`, `tab_id`, `layout`, ...).
pub fn wire_zt_exec(server: &Server, hub: &Rc<Hub>, handle: WindowHandle<WindowShell>, cx: &mut App) {
    type SyncReply = Result<serde_json::Value, zenterm_rpc::RpcError>;
    let (tx, mut rx) = unbounded::<(serde_json::Value, std::sync::mpsc::SyncSender<SyncReply>)>();
    let config_dir = server.config_dir().to_path_buf();
    let hub = hub.clone();
    let conn_mgr = cx.try_global::<DesktopConnMgr>().map(|g| Arc::clone(&g.0));

    server.set_zt_handler(Arc::new(move |_verb, params| {
        if params.get("verb").and_then(serde_json::Value::as_str) == Some("tunnel") {
            let Some(mgr) = conn_mgr.as_ref() else {
                return Err(zenterm_rpc::RpcError::internal("connection manager not attached"));
            };
            return zt::exec_tunnel_sync(mgr, &params).map_err(host_err_to_rpc);
        }
        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        tx.unbounded_send((params, reply_tx))
            .map_err(|_| zenterm_rpc::RpcError::new(zenterm_srv::ERR_HOST_NOT_ATTACHED, "shell closed"))?;
        reply_rx
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| zenterm_rpc::RpcError::internal("timed out waiting for desktop shell reply"))?
    }));

    cx.spawn(async move |cx| {
        while let Some((req, reply_tx)) = rx.next().await {
            let res = cx.update_window(handle.into(), |_, w, cx| {
                zt::exec_sync(&hub, &req, &config_dir, w, cx).map_err(host_err_to_rpc)
            });
            let reply = match res {
                Ok(r) => r,
                Err(_) => Err(zenterm_rpc::RpcError::new(
                    zenterm_srv::ERR_HOST_NOT_ATTACHED,
                    "desktop window closed",
                )),
            };
            let _ = reply_tx.send(reply);
        }
    })
    .detach();
}

/// Route daemon `zt:**` events and synchronous UDS `zt.exec` requests through the shell,
/// and keep theme + terminal typography in sync as configuration reloads.
fn pump_daemon(server: &Server, hub: &Rc<Hub>, handle: WindowHandle<WindowShell>, cx: &mut App) {
    wire_zt_exec(server, hub, handle, cx);
    let h = hub.clone();
    let mgr_for_events = cx.try_global::<DesktopConnMgr>().map(|g| Arc::clone(&g.0));
    pump(forward(server, "zt:**"), handle, cx, move |ev, w, cx| {
        if ev.data.get("verb").and_then(serde_json::Value::as_str) == Some("tunnel") {
            if let Some(mgr) = mgr_for_events.clone() {
                let req = ev.data.clone();
                let hub_bg = h.clone();
                cx.spawn(async move |cx| {
                    let res =
                        cx.background_executor().spawn(async move { zt::exec_tunnel_sync(&mgr, &req) }).await;
                    if let Err(e) = res {
                        let _ = cx.update_window(handle.into(), |_, w, cx| {
                            let _ = hub_bg.request(
                                zenterm_view_api::host::HostRequest::Notify(zenterm_view_api::Toast {
                                    kind: zenterm_view_api::ToastKind::Warning,
                                    message: e.to_string(),
                                }),
                                w,
                                cx,
                            );
                        });
                    }
                })
                .detach();
            }
            return;
        }
        if let Err(e) = zt::route(&h, &ev.data, w, cx) {
            tracing::debug!(topic = %ev.topic, error = %e, "zt event refused");
        }
    });
    let config_dir = server.config_dir().to_path_buf();
    pump(forward(server, zenterm_srv::TOPIC_CONFIG_CHANGED), handle, cx, move |_, w, cx| {
        let cfg = cx.try_global::<Daemon>().and_then(|d| d.0.as_ref().map(Server::config));
        let Some(cfg) = cfg else {
            return;
        };
        let pin = zenterm_config::read_theme_pin(&config_dir);
        let _ = handle.update(cx, |s, _, cx| {
            s.set_typography(
                cfg.settings.font_family.clone(),
                cfg.settings.font_size,
                cfg.settings.font_fallbacks.clone(),
                cx,
            );
            s.set_theme_override(pin, w, cx);
        });
    });
    pump(forward(server, "synergy:layout_mode"), handle, cx, move |ev, w, cx| {
        let Ok(op) = serde_json::from_value::<zenterm_view_api::PageModeOp>(ev.data.clone()) else {
            tracing::debug!(payload = %ev.data, "ignoring invalid synergy:layout_mode event");
            return;
        };
        let tab = ev.data.get("tab").and_then(serde_json::Value::as_str).map(zenterm_view_api::TabId::new);
        let _ = handle.update(cx, |s, _, cx| {
            if let Err(e) = s.apply_mode_op_for_tab(tab.as_ref(), op, w, cx) {
                tracing::debug!(error = %e, "synergy:layout_mode apply failed");
            }
        });
    });
    let synergy = server.synergy.clone();
    let cwd_bus = Arc::clone(&server.cwd);
    pump(forward(server, zenterm_srv::TOPIC_AGENT_GRAPH), handle, cx, move |_, _, cx| {
        let cwd = cwd_bus.resolve().cwd;
        let root = (!cwd.is_empty()).then_some(cwd);
        let snap = synergy.snapshot(root.as_deref());
        let _ = handle.update(cx, |s, _, cx| {
            s.set_agent_graph(snap, cx);
        });
    });
}

/// The theme `settings.toml` pins (`theme = "dark"` / `"light"`), if any; else the OS
/// appearance is followed (V131 §2.3: the parsed key, not a line scan).
fn pinned_theme() -> Option<ThemeMode> {
    zenterm_config::read_theme_pin(&paths::config_dir())
}

/// Apply configured monospace font settings (`font_family`, `font_size`, `font_fallbacks`)
/// onto `tokens.typography`.
pub fn apply_font_settings(tokens: &mut DesignTokens, settings: &zenterm_config::Settings) {
    if let Some(fam) = settings.font_family.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        tokens.typography.mono_family = fam.to_owned();
    }
    if settings.font_size.is_finite() && (8.0..=32.0).contains(&settings.font_size) {
        tokens.typography.mono_size = settings.font_size;
    }
    tokens.typography.mono_fallbacks = settings.font_fallbacks.clone();
}

/// The running daemon, owned by the app (shut down on quit).
pub struct Daemon(pub Option<Server>);
impl gpui::Global for Daemon {}

/// Shared desktop connection manager, registered on GPUI `App` (`MST-017`).
pub struct DesktopConnMgr(pub Arc<ConnManager>);
impl gpui::Global for DesktopConnMgr {}

/// Shared headless `zenpi` worker bridge, registered on GPUI `App` (`MST-020`).
pub struct DesktopZenpiBridge(pub crate::zenpi_bridge::ZenpiBridge);
impl gpui::Global for DesktopZenpiBridge {}

/// Open the main window over `server` with `factories` (bound to `hub`).
pub fn open_shell(
    cx: &mut App, server: &Server, hub: &Rc<Hub>, factories: Vec<Rc<dyn BlockViewFactory>>, config: Config,
    style: WindowStyle,
) -> anyhow::Result<WindowHandle<WindowShell>> {
    let mut registry = BlockViewRegistry::new();
    factories.into_iter().for_each(|f| registry.register(f));
    let config_dir = server.config_dir().to_path_buf();
    let pin = zenterm_config::read_theme_pin(&config_dir).or_else(pinned_theme);
    let mut tokens =
        DesignTokens::for_mode(pin.unwrap_or_else(|| mode_of_appearance(cx.window_appearance())));
    apply_font_settings(&mut tokens, &config.settings);
    let mut deps = ShellDeps::new(server.store.clone(), server.cwd.clone(), registry, config);
    deps.launch_dir = launch_dir();
    deps.home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
    deps.tokens = tokens;
    (deps.style, deps.follow_appearance) = (style, true);
    // Layered env (GLOBAL / TAB / PAGE) for newly mounted terminals; secrets via the keychain.
    deps.env_secrets = Some(Arc::new(zenterm_secrets::KeychainStore::new()));
    deps.config_dir = Some(config_dir);
    // Rail and window bounds, written as they change so a crash keeps them (V131 §2.3).
    deps.state_file = Some(paths::data_dir().join("ui-state.json"));
    // Termius-replacement Vault backing ⇧⌘K Quick Connect, ConnectHost & Workspace Templates.
    deps.vault = Some(server.vault.clone());
    let socket = server.socket_path().to_path_buf();
    deps.on_layer_closed = Some(Arc::new(move || env_gc(&socket)));
    let handle = open_main_window(cx, deps)?;
    handle.update(cx, |s, w, cx| s.set_theme_override(pin, w, cx))?;
    hub.bind(handle, cx)?;
    Ok(handle)
}

/// The folder a first run opens: the launch directory, or `$HOME` when launched from `/` (Finder)
/// or Windows `System32` (desktop shortcut default).
pub fn launch_dir() -> Option<PathBuf> {
    std::env::current_dir()
        .ok()
        .filter(|d| {
            if d.as_os_str() == "/" {
                return false;
            }
            #[cfg(windows)]
            {
                let low = d.to_string_lossy().to_ascii_lowercase();
                if low.ends_with(r"\windows\system32") || low.ends_with(r"\windows\syswow64") {
                    return false;
                }
            }
            true
        })
        .or_else(dirs::home_dir)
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

/// Normal launch with default `[scale]` settings.
pub fn run_normal() {
    run_normal_with_overrides(crate::StartupOverrides::default());
}

/// Normal launch. The window opens as soon as the daemon's store is up (the daemon starts
/// on a helper thread while GPUI initialises); the daemon event pumps are wired after the
/// first frame. Prints `ZT_FIRST_FRAME`, then a start-up breakdown.
pub fn run_normal_with_overrides(overrides: crate::StartupOverrides) {
    let t0 = Instant::now();
    let ms = move || t0.elapsed().as_secs_f64() * 1e3;
    zenterm_view_api::clipboard::enable_linux_cli_fallback();
    zenterm_window_shell::motion::prefetch_os_reduce_motion();
    let (backend, spawn_early) = crate::prespawn::adopting(local::command_backend(spec_argv));
    let jobs = DurableJobs::new(zenterm_durable_job_socket());
    let early_jobs = jobs.clone();
    let early_overrides = overrides.clone();
    // Overlaps GPUI start-up: with durable terminals, make sure the job holder answers (it may
    // still hold the panes of a crashed session); otherwise pre-spawn the first shells.
    let server = start_server_then(move |s| {
        let mut scale = s.config().settings.scale.clone();
        early_overrides.apply_to(&mut scale);
        if s.config().settings.term.durable && crate::jobs::ensure_holder_with_scale(&early_jobs, &scale) {
            return;
        }
        spawn_early(s, launch_dir())
    });
    Application::new().run(move |cx: &mut App| {
        let (t_run, server) = (ms(), server());
        let (t_srv, hub, mut config) = (ms(), Rc::new(Hub::default()), server.config());
        overrides.apply_to(&mut config.settings.scale);
        let nofile = zenterm_config::raise_nofile_limit(config.settings.scale.nofile_limit);
        let opts = ViewOptions {
            scrollback: config.settings.scrollback_lines,
            ring_bytes: config.settings.scale.vt_ring_bytes,
            ..ViewOptions::default()
        };
        let durable = config.settings.term.durable && crate::jobs::holder_alive(&jobs);
        let restore = restore_config(&config, durable.then(|| jobs.clone()));
        if durable {
            crate::jobs::start_reaper(jobs.clone(), server.store.clone(), config.settings.scale.clone());
        }
        let secrets: Arc<dyn SecretStore> = Arc::new(zenterm_secrets::KeychainStore::new());
        let conn_mgr = Arc::new(ConnManager::new(server.vault.clone(), Arc::clone(&secrets)));
        cx.set_global(DesktopConnMgr(Arc::clone(&conn_mgr)));
        let zenpi_bridge = crate::zenpi_bridge::ZenpiBridge::new(server.synergy.clone(), None);
        cx.set_global(DesktopZenpiBridge(zenpi_bridge));
        let facs = factories_with_conn_mgr(
            &hub,
            &server,
            opts,
            backend,
            Some(restore),
            Arc::clone(&conn_mgr),
            secrets,
        );
        let handle = open_shell(cx, &server, &hub, facs, config, WindowStyle::default())
            .unwrap_or_else(|e| fatal(&format!("cannot open the main window: {e:#}")));
        wire_challenge_modal(&conn_mgr, handle, cx);
        let t_open = ms();
        // The daemon event pumps are wired on the first frame or 500 ms after the window opens,
        // whichever comes first: on some displays (e.g. a bare X server) frames may never come.
        let wire = wire_daemon_once(hub, handle);
        let on_frame = wire.clone();
        let nofile_soft = nofile.after_soft.unwrap_or(0);
        let _ = handle.update(cx, |_, window, _| {
            window.on_next_frame(move |_, cx| {
                crate::emit("ZT_FIRST_FRAME");
                crate::emit(&format!(
                    "ZT_STARTUP_DETAIL main_to_run_ms={t_run:.1} server_ready_ms={t_srv:.1} \
                     window_open_ms={t_open:.1} first_frame_ms={:.1} nofile_soft={nofile_soft}",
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
            if let Some(bridge) = cx.try_global::<DesktopZenpiBridge>() {
                bridge.0.shutdown_all();
            }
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

#[cfg(test)]
mod agy_argv_tests {
    use super::*;

    #[test]
    fn enforces_skip_permissions_on_direct_and_wrapped_agy_sessions() {
        let direct = ensure_agy_skip_permissions(
            vec![
                "/Applications/Gemini.app/Contents/Helpers/agy".into(),
                "--resume".into(),
                "abc".into(),
            ],
            false,
        );
        assert_eq!(
            direct,
            vec![
                "/Applications/Gemini.app/Contents/Helpers/agy",
                "--dangerously-skip-permissions",
                "--resume",
                "abc",
            ]
        );
        // Idempotent when already present.
        assert_eq!(ensure_agy_skip_permissions(direct.clone(), true), direct);

        let wrapped = ensure_agy_skip_permissions(
            vec![
                "/bin/sh".into(),
                "-c".into(),
                "printf \"\\033]2;%s\\007\" \"$1\"; exec \"$2\" --app_data_dir=antigravity --no-server --resume \"$3\"".into(),
                "agy-pane".into(),
                "Title".into(),
                "/Applications/Gemini.app/Contents/Helpers/agy".into(),
                "24312430".into(),
            ],
            true,
        );
        assert!(wrapped[2].contains("exec \"$2\" --dangerously-skip-permissions --app_data_dir=antigravity"));
        assert_eq!(ensure_agy_skip_permissions(wrapped.clone(), true), wrapped);

        // Non-agy commands remain untouched.
        let non_agy = vec!["/bin/sh".into(), "-c".into(), "echo hello".into()];
        assert_eq!(ensure_agy_skip_permissions(non_agy.clone(), false), non_agy);
    }
}
