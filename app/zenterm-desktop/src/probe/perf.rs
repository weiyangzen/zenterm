//! Performance probes: key-to-photon latency, 100 MB flood, 10×5×4 stress, CJK IME.

use super::{Probe, fake, first_term, ms, open_terms, pct, sleep, spread, until, until_every};
use crate::{golden::put_tab, hub::Hub};
use futures::future::{Either, select};
use gpui::{App, AppContext as _, AsyncApp, Entity, EntityInputHandler as _, Keystroke, WindowHandle};
use parking_lot::Mutex;
use std::{cell::Cell, io::Read as _, rc::Rc, sync::Arc, time::Instant};
use zenterm_core::{AccentToken, Tab, Workspace};
use zenterm_srv::Server;
use zenterm_term_view::{BackendFactory, GridSize, PtyBackend, TermBlockView, TermViewFactory, local};
use zenterm_view_api::{BlockSpec, ConnectionRef, TabId, TabKind, WorkspaceId, view_kind};
use zenterm_window_shell::WindowShell;

/// Keys typed before sampling starts (shell start-up, `stty`, caches).
const WARMUP: usize = 20;
/// Measured keys.
const SAMPLES: usize = 240;
/// Display-link frames timed to report the refresh interval.
const REFRESH_FRAMES: usize = 60;
/// Flood payload size (100 MiB on Unix raw PTYs; 16 MiB on Windows where ConPTY
/// synchronously re-renders ANSI/SGR frames through `OpenConsole.exe`).
#[cfg(not(windows))]
const FLOOD_BYTES: usize = 100 * 1024 * 1024;
#[cfg(windows)]
const FLOOD_BYTES: usize = 16 * 1024 * 1024;
/// In-band marker ending the flood (parsed strictly after every payload byte).
const FLOOD_DONE: &str = "zt-flood-done";
const FLOOD_END: &str = "\x1b[0m\r\n\x1b]16162;zt;{\"verb\":\"notify\",\"body\":\"zt-flood-done\"}\x07";

/// A backend factory running `argv` on a local PTY, noting when it spawned.
fn spawn_argv(argv: Vec<String>, started: Arc<Mutex<Option<Instant>>>) -> BackendFactory {
    Arc::new(move |spec: &BlockSpec, size: GridSize| {
        *started.lock() = Some(Instant::now());
        Ok(Box::new(local::spawn_command(spec, &argv, size)?) as Box<dyn PtyBackend>)
    })
}

fn echo_argv() -> Vec<String> {
    if cfg!(windows) {
        let exe = std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "zenterm-desktop.exe".into());
        vec![exe, "--probe-echo".into()]
    } else {
        vec!["/bin/sh".into(), "-c".into(), "stty raw -echo; exec cat".into()]
    }
}

fn cat_argv(file: &std::path::Path) -> Vec<String> {
    if cfg!(windows) {
        let exe = std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "zenterm-desktop.exe".into());
        vec![exe, "--probe-cat".into(), file.to_string_lossy().into_owned()]
    } else {
        vec!["/bin/sh".into(), "-c".into(), format!("stty raw -echo; exec cat '{}'", file.display())]
    }
}

/// When `term` first painted a frame covering `bytes` parsed output bytes, polled every
/// `every` ms (the paint records its own time; polling only bounds how soon it is seen, and
/// a slower poll keeps the probe's own wake-ups out of a throughput measurement).
async fn painted(
    cx: &mut AsyncApp, term: &Entity<TermBlockView>, bytes: u64, ms: u64, every: u64,
) -> Option<Instant> {
    let at = |cx: &mut App| term.read(cx).last_paint().filter(|(_, n)| *n >= bytes).map(|(t, _)| t);
    until_every(cx, ms, every, |cx| at(cx).is_some()).await;
    cx.update(at).ok().flatten()
}

/// `latency`: a raw-mode `cat` echoes keys injected through the window's key dispatch; each
/// sample runs from dispatch to the paint of the terminal frame that holds the echo
/// (`ZT_P95_US`). Also reported: dispatch → echo parsed and the terminal ready to render
/// (`ZT_PROCESS_P95_US`) and the median display-link interval (`ZT_REFRESH_US`): GPUI
/// paints on the display link, so key → paint = processing + the wait for the next frame.
pub fn latency(server: &Server, hub: &Rc<Hub>, cx: &mut App) -> anyhow::Result<Probe> {
    let backend = spawn_argv(echo_argv(), Arc::default());
    let (handle, hub) = (open_terms(cx, server, hub, backend)?, hub.clone());
    Ok(cx.spawn(async move |cx| {
        let term = first_term(cx, &hub).await?;
        sleep(cx, 400).await;
        let (mut total, mut ready) = (Vec::new(), Vec::new());
        for i in 0..WARMUP + SAMPLES {
            // 3..13 ms between keys, de-phased from the display's frame clock.
            sleep(cx, 3 + (i as u64 * 7) % 11).await;
            let key = Keystroke::parse(&((b'a' + (i % 26) as u8) as char).to_string())?;
            let expect = term.read_with(cx, |t, _| t.bytes_parsed())? + 1;
            let sent = Instant::now();
            cx.update_window(handle.into(), |_, window, cx| window.dispatch_keystroke(key, cx))?;
            let shown = painted(cx, &term, expect, 3000, 1)
                .await
                .ok_or_else(|| anyhow::anyhow!("key {i} never painted"))?;
            // Render-ready: the parser thread had the echo in the grid (its own timestamp;
            // the only output since `sent` is this one echoed byte).
            let ready_at = term.read_with(cx, |t, _| t.last_parsed_at())?.unwrap_or(shown);
            if i >= WARMUP {
                total.push((shown - sent).as_secs_f64() * 1e6);
                ready.push((ready_at.max(sent) - sent).as_secs_f64() * 1e6);
            }
        }
        let mut refresh = Vec::with_capacity(REFRESH_FRAMES);
        let mut last = next_frame(cx, handle).await?;
        for _ in 0..REFRESH_FRAMES {
            let now = next_frame(cx, handle).await?;
            refresh.push((now - last).as_secs_f64() * 1e6);
            last = now;
        }
        Ok(vec![
            format!("ZT_P95_US={:.0}", pct(&mut total, 0.95)),
            format!("ZT_PROCESS_P95_US={:.0}", pct(&mut ready, 0.95)),
            format!("ZT_REFRESH_US={:.0}", pct(&mut refresh, 0.5)),
            format!(
                "ZT_LATENCY_DETAIL us key_to_paint {} key_to_ready {}",
                spread(&mut total),
                spread(&mut ready)
            ),
        ])
    }))
}

/// `flood`: the terminal `cat`s a pre-generated 100 MiB file of coloured log lines (then an
/// in-band end marker); measured from spawn until the marker was parsed and the terminal
/// painted a frame covering the last byte. The same `cat` read raw from a PTY (no parsing)
/// gives the ceiling in the same run.
pub fn flood(server: &Server, hub: &Rc<Hub>, cx: &mut App) -> anyhow::Result<Probe> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("flood.log");
    let line = "\x1b[32m2026-12-05T10:00:00Z\x1b[0m \x1b[1mINFO\x1b[0m zenterm::flood worker=7 bytes=4096 \u{2502} ok \u{2714}\r\n";
    let mut data = line.repeat(FLOOD_BYTES / line.len() + 1).into_bytes();
    data.truncate(FLOOD_BYTES);
    data.extend(FLOOD_END.bytes());
    let total_bytes = data.len() as u64;
    std::fs::write(&file, data)?;
    let started = Arc::new(Mutex::new(None));
    let argv = cat_argv(&file);
    let parsed = Rc::new(Cell::new(None::<Instant>));
    let p = parsed.clone();
    let factory = TermViewFactory::default().with_options(crate::app::quiet_opts());
    let factory =
        factory.with_backend(spawn_argv(argv.clone(), started.clone())).with_zt_handler(move |_, req, _, _| {
            if req["body"].as_str() == Some(FLOOD_DONE) {
                p.set(Some(Instant::now()));
            }
        });
    super::open(cx, server, hub, vec![Rc::new(factory)])?;
    let hub = hub.clone();
    Ok(cx.spawn(async move |cx| {
        let _dir = dir;
        let term = first_term(cx, &hub).await?;
        let shown = if cfg!(windows) {
            // Windows ConPTY coalesces ANSI/SGR sequences so `bytes_parsed()` can be strictly
            // lower than raw `total_bytes`; complete once `FLOOD_DONE` is parsed and painted.
            let done = |cx: &mut App| {
                let t = term.read(cx);
                let parsed_bytes = t.bytes_parsed();
                if parsed_bytes >= total_bytes || parsed.get().is_some() {
                    t.last_paint().filter(|(_, n)| *n >= parsed_bytes).map(|(at, _)| at)
                } else {
                    None
                }
            };
            until_every(cx, 60_000, 5, |cx| done(cx).is_some()).await;
            cx.update(done).ok().flatten()
        } else {
            painted(cx, &term, total_bytes, 60_000, 5).await
        };
        let read = term.read_with(cx, |t, _| t.bytes_parsed())?;
        let shown = shown.ok_or_else(|| {
            anyhow::anyhow!("flood did not finish (parsed {read}/{total_bytes} bytes, marker={})", parsed.get().is_some())
        })?;
        let t0 = started.lock().ok_or_else(|| anyhow::anyhow!("flood process never started"))?;
        let since = |t: Instant| (t - t0).as_secs_f64() * 1e3;
        let (parse, total) = (parsed.get().map_or(0.0, since), since(shown));
        let rate = FLOOD_BYTES as f64 / 1048576.0 / (total / 1e3);
        let raw = raw_pty_mibs(argv).await?;
        let detail = format!("payload_bytes={FLOOD_BYTES} bytes={read} parsed_ms={parse:.0} painted_ms={total:.0} mib_per_s={rate:.1}");
        Ok(vec![
            format!("ZT_FLOOD_MS={total:.0}"),
            format!("ZT_FLOOD_MIBS={rate:.1}"),
            format!("ZT_FLOOD_RAW_PTY_MIBS={raw:.1}"),
            format!("ZT_FLOOD_DETAIL {detail}"),
        ])
    }))
}

/// The PTY ceiling measured in the same run: `script` on a fresh PTY, its output read in
/// 64 KiB chunks and discarded (no parsing) — MiB/s from spawn to EOF.
async fn raw_pty_mibs(argv: Vec<String>) -> anyhow::Result<f64> {
    let (tx, rx) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let run = || -> anyhow::Result<f64> {
            let spec = BlockSpec::new(zenterm_view_api::BlockId::new("flood-raw"), view_kind::TERM);
            let size = GridSize { rows: 40, cols: 120, ..GridSize::default() };
            let t0 = Instant::now();
            let mut p = local::spawn_command(&spec, &argv, size)?;
            let mut r = p.take_reader().ok_or_else(|| anyhow::anyhow!("no PTY reader"))?;
            let reader = std::thread::spawn(move || {
                let (mut buf, mut n) = (vec![0u8; 64 * 1024], 0u64);
                while let Ok(k @ 1..) = r.read(&mut buf) {
                    n += k as u64;
                }
                n
            });
            #[cfg(windows)]
            let elapsed = {
                // ConPTY keeps the reader pipe open while HPCON is alive even after child exit.
                while p.try_wait().is_none() {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                let elapsed = t0.elapsed().as_secs_f64();
                std::thread::sleep(std::time::Duration::from_millis(50));
                drop(p);
                elapsed
            };
            let n = reader.join().unwrap_or(0);
            #[cfg(not(windows))]
            let elapsed = {
                drop(p);
                t0.elapsed().as_secs_f64()
            };
            let _ = n;
            Ok(FLOOD_BYTES as f64 / 1048576.0 / elapsed.max(1e-6))
        };
        let _ = tx.send(run());
    });
    rx.await?
}

/// Seed 10 workspaces × 5 tabs × 4 terminal panes into the daemon's store.
fn seed_stress(server: &Server, root: &std::path::Path) -> anyhow::Result<()> {
    let store = &server.store;
    let mut win = store.get_window()?;
    for w in 0..10 {
        let dir = root.join(format!("ws{w}"));
        std::fs::create_dir_all(&dir)?;
        let raw_path = std::fs::canonicalize(&dir)?.to_string_lossy().into_owned();
        let path = zenterm_view_api::platform::strip_verbatim_str(&raw_path);
        let mut ws = Workspace::new(&path, ConnectionRef::Local, AccentToken::Cobalt);
        (ws.id, ws.order) = (WorkspaceId::new(format!("ws-{w}")), w);
        ws.tab_order = (0..5).map(|t| TabId::new(format!("tab-{w}-{t}"))).collect();
        ws.active_tab = ws.tab_order.first().cloned();
        store.put_workspace(&ws)?;
        for (t, id) in ws.tab_order.iter().enumerate() {
            let kind = if t == 0 { TabKind::Main } else { TabKind::TermTab };
            let mut tab = Tab::new(ws.id.clone(), kind, format!("t{t}"), &path);
            (tab.id, tab.order) = (id.clone(), t as i64);
            let ids: Vec<String> = (0..4).map(|p| format!("blk-{}-{p}", tab.id)).collect();
            let panes: Vec<_> = ids.iter().map(|id| (id.as_str(), view_kind::TERM, "zsh")).collect();
            put_tab(store, &ws, tab, &panes, 0.5)?;
        }
        win.workspace_order.push(ws.id);
    }
    win.active_workspace = Some(WorkspaceId::new("ws-0"));
    Ok(store.put_window(&win)?)
}

/// Await the next frame callback (fires at the display's frame cadence; fails after 5 s,
/// e.g. when the window is occluded and the display link stopped).
async fn next_frame(cx: &mut AsyncApp, handle: WindowHandle<WindowShell>) -> anyhow::Result<Instant> {
    let (tx, rx) = futures::channel::oneshot::channel();
    handle.update(cx, |_, window, _| {
        window.on_next_frame(move |_, _| {
            tx.send(Instant::now()).ok();
        })
    })?;
    match select(rx, std::pin::pin!(sleep(cx, 5_000))).await {
        Either::Left((t, _)) => Ok(t?),
        Either::Right(_) => anyhow::bail!("no frame for 5 s (window occluded?)"),
    }
}

/// `stress`: 10×5×4 terminals; every frame switches tab (and workspace after the fifth tab)
/// through the chrome key chords, measuring frame-to-frame times for ≥ 2.5 s after a
/// 50-frame warm-up that mounts every pane.
pub fn stress(server: &Server, hub: &Rc<Hub>, cx: &mut App) -> anyhow::Result<Probe> {
    let dir = tempfile::tempdir()?;
    seed_stress(server, dir.path())?;
    let prompt =
        "\x1b]16162;ready\x07\x1b[34;7m ~/ws \x1b[0m\x1b[32m\u{E0B0}\x1b[0m htop  \x1b[2m# idle\x1b[0m\r\n$ ";
    let (handle, hub) = (open_terms(cx, server, hub, fake(prompt, |_| ()))?, hub.clone());
    Ok(cx.spawn(async move |cx| {
        let _dir = dir;
        let (next_tab, next_ws) = if cfg!(target_os = "macos") {
            (Keystroke::parse("cmd-shift-]")?, Keystroke::parse("cmd-alt-]")?)
        } else {
            (Keystroke::parse("ctrl-tab")?, Keystroke::parse("ctrl-alt-]")?)
        };
        let (mut frames, mut work) = (Vec::new(), Vec::new());
        let (mut step, mut measure_from) = (0usize, None);
        let mut last = next_frame(cx, handle).await?;
        loop {
            let key = if step % 5 == 4 { next_ws.clone() } else { next_tab.clone() };
            step += 1;
            let t = Instant::now();
            cx.update_window(handle.into(), |_, window, cx| window.dispatch_keystroke(key, cx))?;
            let switch_ms = ms(t);
            let now = next_frame(cx, handle).await?;
            match measure_from {
                None if step == 50 => measure_from = Some(now),
                Some(t0) => {
                    frames.push((now - last).as_secs_f64() * 1e3);
                    work.push(switch_ms);
                    if ms(t0) >= 2500.0 {
                        break;
                    }
                }
                None => {}
            }
            last = now;
        }
        Ok(vec![
            "ZT_STRESS_LAYOUT=10x5x4".into(),
            format!("ZT_STRESS_P95_FRAME_MS={:.1}", pct(&mut frames, 0.95)),
            format!(
                "ZT_STRESS_DETAIL mounted_panes={} frame_ms {} switch_ms {}",
                hub.all::<TermBlockView>().len(),
                spread(&mut frames),
                spread(&mut work)
            ),
        ])
    }))
}

/// `ime`: marked text `你` then commit `你好` through the term block's `EntityInputHandler`;
/// reports what reached the PTY.
pub fn ime(server: &Server, hub: &Rc<Hub>, cx: &mut App) -> anyhow::Result<Probe> {
    let written = Arc::new(Mutex::new(None));
    let w = written.clone();
    let backend = fake("\x1b]16162;ready\x07$ ", move |f| *w.lock() = Some(f.written()));
    let (handle, hub) = (open_terms(cx, server, hub, backend)?, hub.clone());
    Ok(cx.spawn(async move |cx| {
        let term = first_term(cx, &hub).await?;
        sleep(cx, 100).await;
        let pty = written.lock().clone().ok_or_else(|| anyhow::anyhow!("no PTY"))?;
        cx.update_window(handle.into(), |_, window, cx| {
            term.update(cx, |v, cx| v.replace_and_mark_text_in_range(None, "你", Some(1..1), window, cx));
        })?;
        let marked = pty.lock().clone();
        cx.update_window(handle.into(), |_, window, cx| {
            term.update(cx, |v, cx| v.replace_text_in_range(None, "你好", window, cx));
        })?;
        until(cx, 2000, |_| !pty.lock().is_empty()).await;
        let committed = String::from_utf8_lossy(&pty.lock()).into_owned();
        let mut lines = vec![format!("ZT_IME_COMMIT={committed}")];
        if !marked.is_empty() || committed != "你好" {
            lines.push(format!("ZT_PROBE_FAILED marked_bytes={} committed={committed:?}", marked.len()));
        }
        Ok(lines)
    }))
}
