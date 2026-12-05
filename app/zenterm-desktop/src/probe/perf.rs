//! Performance probes: key-to-photon latency, 100 MB flood, 10×5×4 stress, CJK IME.

use super::{Probe, fake, first_term, ms, open_terms, pct, sleep, spread, until};
use crate::{app::Proc, app::spawn_argv, golden::put_tab, hub::Hub};
use futures::future::{Either, select};
use gpui::{App, AppContext as _, AsyncApp, EntityInputHandler as _, Keystroke, WindowHandle};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Acquire};
use std::{cell::Cell, cell::RefCell, io::Read as _, rc::Rc, sync::Arc, time::Instant};
use zenterm_core::{AccentToken, Tab, Workspace};
use zenterm_srv::Server;
use zenterm_term_view::{BackendFactory, GridSize, PtyBackend, TermViewFactory};
use zenterm_view_api::{BlockSpec, ConnectionRef, TabId, TabKind, WorkspaceId, view_kind};
use zenterm_window_shell::WindowShell;

/// Keys typed before sampling starts (shell start-up, `stty`, caches).
const WARMUP: usize = 20;
/// Measured keys.
const SAMPLES: usize = 240;
/// Display-link frames timed to report the refresh interval.
const REFRESH_FRAMES: usize = 60;
/// Flood payload size.
const FLOOD_BYTES: usize = 100 * 1024 * 1024;
/// In-band marker ending the flood (parsed strictly after every payload byte).
const FLOOD_DONE: &str = "zt-flood-done";
const FLOOD_END: &str = "\x1b[0m\r\n\x1b]16162;zt;{\"verb\":\"notify\",\"body\":\"zt-flood-done\"}\x07";

/// A backend factory running `script` (`/bin/sh -c`) on a local PTY with counted output.
fn counted_proc(
    script: String, bytes: Arc<AtomicU64>, started: Arc<Mutex<Option<Instant>>>,
) -> BackendFactory {
    Arc::new(move |spec: &BlockSpec, size: GridSize| {
        *started.lock() = Some(Instant::now());
        let p = spawn_argv(spec, &["/bin/sh".into(), "-c".into(), script.clone()], size)?;
        Ok(Box::new(Proc { bytes: Some(bytes.clone()), ..p }) as Box<dyn PtyBackend>)
    })
}

/// Key-to-photon state shared by the driver, the entity observer and the paint hook.
#[derive(Default)]
struct Lat {
    sent: Cell<Option<Instant>>,
    drained_at: Cell<Option<Instant>>,
    expect: Cell<u64>,
    total: RefCell<Vec<f64>>,
    to_drain: RefCell<Vec<f64>>,
}

/// `latency`: a raw-mode `cat` echoes keys injected through the window's key dispatch; each
/// sample runs from dispatch to the paint of the terminal frame that holds the echo
/// (`ZT_P95_US`). Also reported: dispatch → echo parsed and the terminal ready to render
/// (`ZT_PROCESS_P95_US`) and the median display-link interval (`ZT_REFRESH_US`): GPUI
/// paints on the display link, so key → paint = processing + the wait for the next frame.
pub fn latency(server: &Server, hub: &Rc<Hub>, cx: &mut App) -> anyhow::Result<Probe> {
    let bytes = Arc::new(AtomicU64::new(0));
    let backend = counted_proc("stty raw -echo; exec cat".into(), bytes.clone(), Arc::default());
    let lat = Rc::new(Lat::default());
    let l = lat.clone();
    hub.set_paint_hook(Rc::new(move |_, _| {
        if let (Some(d), Some(t)) = (l.drained_at.take(), l.sent.get()) {
            l.total.borrow_mut().push(t.elapsed().as_secs_f64() * 1e6);
            l.to_drain.borrow_mut().push((d - t).as_secs_f64() * 1e6);
            l.sent.set(None);
        }
    }));
    let (handle, hub) = (open_terms(cx, server, hub, backend)?, hub.clone());
    Ok(cx.spawn(async move |cx| {
        let term = first_term(cx, &hub).await?;
        let (l, b) = (lat.clone(), bytes.clone());
        let _sub = cx.update(|cx| {
            cx.observe(&term, move |_, _| {
                if l.drained_at.get().is_none() && l.sent.get().is_some() && b.load(Acquire) >= l.expect.get()
                {
                    l.drained_at.set(Some(Instant::now()));
                }
            })
        })?;
        sleep(cx, 400).await;
        for i in 0..WARMUP + SAMPLES {
            // 3..13 ms between keys, de-phased from the display's frame clock.
            sleep(cx, 3 + (i as u64 * 7) % 11).await;
            let key = Keystroke::parse(&((b'a' + (i % 26) as u8) as char).to_string())?;
            lat.expect.set(bytes.load(Acquire) + 1);
            lat.sent.set(Some(Instant::now()));
            cx.update_window(handle.into(), |_, window, cx| window.dispatch_keystroke(key, cx))?;
            anyhow::ensure!(until(cx, 3000, |_| lat.sent.get().is_none()).await, "key {i} never painted");
            if i + 1 == WARMUP {
                lat.total.take();
                lat.to_drain.take();
            }
        }
        let (mut total, mut drain) = (lat.total.take(), lat.to_drain.take());
        let mut refresh = Vec::with_capacity(REFRESH_FRAMES);
        let mut last = next_frame(cx, handle).await?;
        for _ in 0..REFRESH_FRAMES {
            let now = next_frame(cx, handle).await?;
            refresh.push((now - last).as_secs_f64() * 1e6);
            last = now;
        }
        Ok(vec![
            format!("ZT_P95_US={:.0}", pct(&mut total, 0.95)),
            format!("ZT_PROCESS_P95_US={:.0}", pct(&mut drain, 0.95)),
            format!("ZT_REFRESH_US={:.0}", pct(&mut refresh, 0.5)),
            format!(
                "ZT_LATENCY_DETAIL us key_to_paint {} key_to_ready {}",
                spread(&mut total),
                spread(&mut drain)
            ),
        ])
    }))
}

/// `flood`: the terminal `cat`s a pre-generated 100 MiB file of coloured log lines (then an
/// in-band end marker); measured from spawn until the marker was parsed and the next
/// terminal frame painted.
pub fn flood(server: &Server, hub: &Rc<Hub>, cx: &mut App) -> anyhow::Result<Probe> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("flood.log");
    let line = "\x1b[32m2026-12-05T10:00:00Z\x1b[0m \x1b[1mINFO\x1b[0m zenterm::flood worker=7 bytes=4096 \u{2502} ok \u{2714}\r\n";
    let mut data = line.repeat(FLOOD_BYTES / line.len() + 1).into_bytes();
    data.truncate(FLOOD_BYTES);
    data.extend(FLOOD_END.bytes());
    std::fs::write(&file, data)?;
    let (bytes, started) = (Arc::new(AtomicU64::new(0)), Arc::new(Mutex::new(None)));
    let script = format!("stty raw -echo; exec cat '{}'", file.display());
    let backend = counted_proc(script.clone(), bytes.clone(), started.clone());
    let (parsed, painted) = (Rc::new(Cell::new(None::<Instant>)), Rc::new(Cell::new(None::<Instant>)));
    let (p, d) = (parsed.clone(), painted.clone());
    let factory = TermViewFactory::default().with_options(crate::app::quiet_opts()).with_backend(backend);
    let factory = factory.with_zt_handler(move |_, req, _, _| {
        if req["body"].as_str() == Some(FLOOD_DONE) {
            p.set(Some(Instant::now()));
        }
    });
    let p = parsed.clone();
    hub.set_paint_hook(Rc::new(move |_, _| {
        if p.get().is_some() && d.get().is_none() {
            d.set(Some(Instant::now()));
        }
    }));
    super::open(cx, server, hub, vec![Rc::new(factory)])?;
    Ok(cx.spawn(async move |cx| {
        let _dir = dir;
        let done = until(cx, 60_000, |_| painted.get().is_some()).await;
        anyhow::ensure!(done, "flood did not finish (read {} bytes)", bytes.load(Acquire));
        let t0 = started.lock().ok_or_else(|| anyhow::anyhow!("flood process never started"))?;
        let since = |t: Option<Instant>| t.map_or(0.0, |t| (t - t0).as_secs_f64() * 1e3);
        let (parse, total) = (since(parsed.get()), since(painted.get()));
        let (rate, read) = (FLOOD_BYTES as f64 / 1048576.0 / (total / 1e3), bytes.load(Acquire));
        let raw = raw_pty_mibs(script).await?;
        let detail = format!("bytes={read} parsed_ms={parse:.0} painted_ms={total:.0} mib_per_s={rate:.0}");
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
async fn raw_pty_mibs(script: String) -> anyhow::Result<f64> {
    let (tx, rx) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let run = || -> anyhow::Result<f64> {
            let spec = BlockSpec::new(zenterm_view_api::BlockId::new("flood-raw"), view_kind::TERM);
            let size = GridSize { rows: 40, cols: 120, ..GridSize::default() };
            let t0 = Instant::now();
            let mut p = spawn_argv(&spec, &["/bin/sh".into(), "-c".into(), script], size)?;
            let mut r = p.take_reader().ok_or_else(|| anyhow::anyhow!("no PTY reader"))?;
            let (mut buf, mut n) = (vec![0u8; 64 * 1024], 0u64);
            while let Ok(k @ 1..) = r.read(&mut buf) {
                n += k as u64;
            }
            Ok(n as f64 / 1048576.0 / t0.elapsed().as_secs_f64())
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
        let path = std::fs::canonicalize(&dir)?.to_string_lossy().into_owned();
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
    let painted = Rc::new(Cell::new(Instant::now()));
    let p = painted.clone();
    hub.set_paint_hook(Rc::new(move |_, _| p.set(Instant::now())));
    let (handle, hub) = (open_terms(cx, server, hub, fake(prompt, |_| ()))?, hub.clone());
    Ok(cx.spawn(async move |cx| {
        let _dir = dir;
        let (next_tab, next_ws) = (Keystroke::parse("cmd-shift-]")?, Keystroke::parse("cmd-alt-]")?);
        let (mut frames, mut work, mut render) = (Vec::new(), Vec::new(), Vec::new());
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
                    render.push(painted.get().saturating_duration_since(last).as_secs_f64() * 1e3);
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
                "ZT_STRESS_DETAIL mounted_panes={} frame_ms {} switch_ms {} draw_ms {}",
                hub.all::<zenterm_term_view::TermBlockView>().len(),
                spread(&mut frames),
                spread(&mut work),
                spread(&mut render)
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
