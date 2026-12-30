//! Probe mode: `zenterm-desktop --probe <name>` runs the real app (window, in-process daemon,
//! production factories) under `ZENTERM_HOME`, performs one measurement and prints its
//! `ZT_*` lines. Exit 0 = measured (the gate judges the numbers), non-zero = probe failed.

mod hotcwd;
mod perf;
mod security;
pub mod zenpi_models;

use crate::{app, app::Daemon, hub::Hub};
use gpui::{App, Application, AsyncApp, Task, WindowHandle};
use std::{rc::Rc, sync::Arc, time::Duration, time::Instant};
use zenterm_fs::{FsError, LocalVfs, Vfs};
use zenterm_srv::Server;
use zenterm_term_view::{BackendFactory, FakeBackend, GridSize, PtyBackend, TermBlockView};
use zenterm_view_api::{BlockSpec, host::BlockViewFactory};
use zenterm_window_shell::{WindowShell, WindowStyle};

/// Every probe name.
pub const NAMES: [&str; 8] =
    ["latency", "flood", "stress", "extreme-scale", "hotcwd", "security", "ime", "zenpi-models"];
/// Hard deadline for any probe (never hang a gate).
const DEADLINE: Duration = Duration::from_secs(180);
/// Extended deadline for live network `50.168` multi-model probes.
const LIVE_MODEL_DEADLINE: Duration = Duration::from_secs(360);

/// A running probe: resolves to its `ZT_*` lines (or the failure).
pub type Probe = Task<anyhow::Result<Vec<String>>>;

/// Run probe `name` with default startup parameters and exit the process with its outcome.
pub fn run(name: &str) {
    run_with_overrides(name, crate::StartupOverrides::default());
}

/// Run probe `name` with optional CLI [`crate::StartupOverrides`] and exit with its outcome.
pub fn run_with_overrides(name: &str, overrides: crate::StartupOverrides) {
    // Never touch the user's data: probes write to the store.
    if std::env::var_os(zenterm_config::paths::ENV_HOME).is_none() {
        app::fatal("probes need ZENTERM_HOME (a scratch directory)");
    }
    let deadline =
        if name == "zenpi-models" && std::env::var("ZT_ZENPI_50168_LIVE").ok().as_deref() == Some("1") {
            LIVE_MODEL_DEADLINE
        } else {
            DEADLINE
        };
    std::thread::spawn(move || {
        std::thread::sleep(deadline);
        eprintln!("zenterm-desktop: probe exceeded {deadline:?}");
        std::process::exit(3);
    });
    let server = app::start_server();
    let name = name.to_owned();
    Application::new().run(move |cx: &mut App| {
        let server = server();
        // Every probe starts from an empty store (a reused ZENTERM_HOME would restore the
        // workspaces of earlier runs); the shell then opens one terminal at the launch dir.
        for ws in server.store.list_workspaces().unwrap_or_default() {
            let _ = server.store.delete_workspace(&ws.id);
        }
        let hub = Rc::new(Hub::default());
        let probe = match name.as_str() {
            "latency" => perf::latency(&server, &hub, cx),
            "flood" => perf::flood(&server, &hub, cx),
            "stress" => perf::stress(&server, &hub, cx),
            "extreme-scale" => perf::extreme_scale(&server, &hub, overrides, cx),
            "hotcwd" => hotcwd::run(&server, &hub, cx),
            "security" => security::run(&server, &hub, cx),
            "zenpi-models" => zenpi_models::run(&server, &hub, cx),
            _ => perf::ime(&server, &hub, cx),
        };
        cx.set_global(Daemon(Some(server)));
        match probe {
            Ok(task) => cx
                .spawn(async move |cx| {
                    let r = task.await;
                    let _ = cx.update(|cx| finish(r, cx));
                })
                .detach(),
            Err(e) => finish(Err(e), cx),
        }
    });
}

/// Print the result, stop the daemon and exit.
fn finish(r: anyhow::Result<Vec<String>>, cx: &mut App) {
    if let Some(s) = cx.global_mut::<Daemon>().0.take() {
        s.shutdown();
    }
    match r {
        Ok(lines) => {
            let failed = lines.iter().any(|l| l.starts_with("ZT_PROBE_FAILED"));
            lines.iter().for_each(|l| crate::emit(l));
            std::process::exit(i32::from(failed));
        }
        Err(e) => {
            eprintln!("zenterm-desktop: probe failed: {e:#}");
            std::process::exit(1);
        }
    }
}

/// Open the main window over the daemon's store with `factories` (pointer-independent).
pub fn open(
    cx: &mut App, server: &Server, hub: &Rc<Hub>, factories: Vec<Rc<dyn BlockViewFactory>>,
) -> anyhow::Result<WindowHandle<WindowShell>> {
    let style = WindowStyle { ignore_hover: true, ..WindowStyle::default() };
    let mut config = zenterm_config::Config::default();
    config.settings.reduce_motion = Some(true);
    app::open_shell(cx, server, hub, factories, config, style)
}

/// Files / preview blocks on the local disk for every connection (the loopback "remote"
/// shares this machine), contained in a jail root when one is given.
pub struct LocalFs(pub Option<std::path::PathBuf>);

impl zenterm_files_model::VfsFactory for LocalFs {
    fn vfs_for(&self, _: &zenterm_view_api::ConnectionRef) -> Result<Arc<dyn Vfs>, FsError> {
        Ok(Arc::new(self.0.as_deref().map_or_else(|| Ok(LocalVfs::new()), LocalVfs::contained)?))
    }
}

/// Sleep without blocking the UI thread.
pub async fn sleep(cx: &AsyncApp, ms: u64) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
}

/// Poll `f` every millisecond until it holds (`true`) or `ms` elapse (`false`).
pub async fn until(cx: &mut AsyncApp, ms: u64, f: impl FnMut(&mut App) -> bool) -> bool {
    until_every(cx, ms, 1, f).await
}

/// Poll `f` every `every` milliseconds until it holds (`true`) or `ms` elapse (`false`).
pub async fn until_every(
    cx: &mut AsyncApp, ms: u64, every: u64, mut f: impl FnMut(&mut App) -> bool,
) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        if cx.update(&mut f).unwrap_or(false) {
            return true;
        }
        sleep(cx, every).await;
    }
    false
}

/// The first mounted terminal (waits up to 5 s for the shell to mount it).
pub async fn first_term(cx: &mut AsyncApp, hub: &Hub) -> anyhow::Result<gpui::Entity<TermBlockView>> {
    until(cx, 5_000, |_| !hub.all::<TermBlockView>().is_empty()).await;
    hub.all::<TermBlockView>().pop().map(|(_, t)| t).ok_or_else(|| anyhow::anyhow!("no terminal was mounted"))
}

/// Milliseconds since `t`.
pub fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

/// Percentile `p` (0..=1) of `v` (sorted in place); 0 for an empty sample.
pub fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    let i = ((v.len() as f64 * p).ceil() as usize).clamp(1, v.len().max(1)) - 1;
    v.get(i).copied().unwrap_or(0.0)
}

/// Open the main window with only a term factory over `backend`.
pub fn open_terms(
    cx: &mut App, server: &Server, hub: &Rc<Hub>, backend: BackendFactory,
) -> anyhow::Result<WindowHandle<WindowShell>> {
    open(cx, server, hub, vec![Rc::new(app::term_factory(hub, backend, app::quiet_opts()))])
}

/// Replayed terminals: every pane gets `script` (`inspect` sees each new fake PTY).
pub fn fake(script: &str, inspect: impl Fn(&FakeBackend) + Send + Sync + 'static) -> BackendFactory {
    let script = script.as_bytes().to_vec();
    Arc::new(move |_: &BlockSpec, _: GridSize| {
        let f = FakeBackend::replay(script.clone(), zenterm_term_view::shell::ShellKind::Zsh);
        inspect(&f);
        Ok(Box::new(f) as Box<dyn PtyBackend>)
    })
}

/// `p50 p95 p99 max n` of a sample.
pub fn spread(v: &mut [f64]) -> String {
    let n = v.len();
    let [a, b, c, d] = [0.5, 0.95, 0.99, 1.0].map(|p| pct(v, p));
    format!("p50={a:.1} p95={b:.1} p99={c:.1} max={d:.1} n={n}")
}
