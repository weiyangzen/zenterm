//! Probe mode: `zenterm-desktop --probe <name>` runs the real app (window, in-process daemon,
//! production factories) under `ZENTERM_HOME`, performs one measurement and prints its
//! `ZT_*` lines. Exit 0 = measured (the gate judges the numbers), non-zero = probe failed.

mod hotcwd;
mod perf;
mod security;
mod ssh;

use crate::app::{self, Daemon};
use crate::hub::Hub;
use gpui::{App, Application, AsyncApp, Task, WindowHandle};
use std::io::{self, Read};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use zenterm_config::Config;
use zenterm_srv::Server;
use zenterm_term_view::shell::ShellKind;
use zenterm_term_view::{GridSize, PtyBackend, TermBlockView};
use zenterm_view_api::host::BlockViewFactory;
use zenterm_window_shell::{WindowShell, WindowStyle};

/// Every probe name.
pub const NAMES: [&str; 6] = ["latency", "flood", "stress", "hotcwd", "security", "ime"];
/// Hard deadline for any probe (never hang a gate).
const DEADLINE: Duration = Duration::from_secs(180);

/// A running probe: resolves to its `ZT_*` lines (or the failure).
pub type Probe = Task<anyhow::Result<Vec<String>>>;

/// Run probe `name` and exit the process with its outcome.
pub fn run(name: &str) {
    // Never touch the user's data: an unset ZENTERM_HOME becomes a private temp dir.
    if std::env::var_os(zenterm_config::paths::ENV_HOME).is_none() {
        {
            let t = tempfile::tempdir().unwrap_or_else(|e| app::fatal(&format!("temp home: {e}")));
            let code = reexec_with_home(t.path());
            drop(t);
            std::process::exit(code);
        }
    }
    std::thread::spawn(|| {
        std::thread::sleep(DEADLINE);
        eprintln!("zenterm-desktop: probe exceeded {DEADLINE:?}");
        std::process::exit(3);
    });
    let srv = app::start_server();
    let name = name.to_owned();
    Application::new().run(move |cx: &mut App| {
        let server = app::join_server(srv);
        let hub = Rc::new(Hub::default());
        let probe = match name.as_str() {
            "latency" => perf::latency(&server, &hub, cx),
            "flood" => perf::flood(&server, &hub, cx),
            "stress" => perf::stress(&server, &hub, cx),
            "hotcwd" => hotcwd::run(&server, &hub, cx),
            "security" => security::run(&server, &hub, cx),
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

/// Re-run this probe with `ZENTERM_HOME=dir` (mutating the process environment is not
/// allowed in this crate); returns its exit status.
fn reexec_with_home(dir: &std::path::Path) -> i32 {
    let exe = std::env::current_exe().unwrap_or_else(|e| app::fatal(&format!("current exe: {e}")));
    let status = std::process::Command::new(exe)
        .args(std::env::args_os().skip(1))
        .env(zenterm_config::paths::ENV_HOME, dir)
        .status()
        .unwrap_or_else(|e| app::fatal(&format!("re-exec probe: {e}")));
    status.code().unwrap_or(1)
}

/// Print the result, stop the daemon and exit.
fn finish(r: anyhow::Result<Vec<String>>, cx: &mut App) {
    if let Some(s) = cx.try_global::<Daemon>().is_some().then(|| cx.global_mut::<Daemon>().0.take()).flatten() {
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
    cx: &mut App,
    server: &Server,
    hub: &Rc<Hub>,
    factories: Vec<Rc<dyn BlockViewFactory>>,
) -> anyhow::Result<WindowHandle<WindowShell>> {
    let style = WindowStyle {
        ignore_hover: true,
        ..WindowStyle::default()
    };
    let mut config = Config::default();
    config.settings.reduce_motion = Some(true);
    app::open_shell(cx, server, hub, factories, config, style)
}

/// Sleep without blocking the UI thread.
pub async fn sleep(cx: &AsyncApp, ms: u64) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
}

/// Poll `f` every millisecond until it holds (`true`) or `ms` elapse (`false`).
pub async fn until(cx: &mut AsyncApp, ms: u64, mut f: impl FnMut(&mut App) -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        if cx.update(&mut f).unwrap_or(false) {
            return true;
        }
        sleep(cx, 1).await;
    }
    false
}

/// The first mounted terminal (waits up to 5 s for the shell to mount it).
pub async fn first_term(cx: &mut AsyncApp, hub: &Hub) -> anyhow::Result<gpui::Entity<TermBlockView>> {
    for _ in 0..500 {
        if let Some((_, t)) = hub.all::<TermBlockView>().into_iter().next() {
            return Ok(t);
        }
        sleep(cx, 10).await;
    }
    anyhow::bail!("no terminal was mounted")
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

/// `argv` running `script` with `/bin/sh -c`.
pub fn sh(script: &str) -> Vec<String> {
    vec!["/bin/sh".into(), "-c".into(), script.into()]
}

/// A backend whose output bytes are counted as the PTY reader receives them.
pub struct Counted {
    inner: Box<dyn PtyBackend>,
    bytes: Arc<AtomicU64>,
}

impl Counted {
    /// Count `inner`'s output into `bytes`.
    pub fn new(inner: Box<dyn PtyBackend>, bytes: Arc<AtomicU64>) -> Self {
        Self { inner, bytes }
    }
}

struct CountingReader(Box<dyn Read + Send>, Arc<AtomicU64>);

impl Read for CountingReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(buf)?;
        self.1.fetch_add(n as u64, Ordering::AcqRel);
        Ok(n)
    }
}

impl PtyBackend for Counted {
    fn take_reader(&mut self) -> Option<Box<dyn Read + Send>> {
        let r = self.inner.take_reader()?;
        Some(Box::new(CountingReader(r, self.bytes.clone())))
    }
    fn take_writer(&mut self) -> Option<Box<dyn io::Write + Send>> {
        self.inner.take_writer()
    }
    fn resize(&self, size: GridSize) -> io::Result<()> {
        self.inner.resize(size)
    }
    fn shell(&self) -> ShellKind {
        self.inner.shell()
    }
    fn try_wait(&mut self) -> Option<i32> {
        self.inner.try_wait()
    }
    fn kill(&mut self) {
        self.inner.kill();
    }
}
