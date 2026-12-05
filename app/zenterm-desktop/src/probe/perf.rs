//! Performance probes: key-to-photon latency, 100 MB flood, 10×5×4 stress, CJK IME.

use super::{Probe, first_term, ms, open, pct, quiet_opts, sh, sleep, until};
use crate::app::{Proc, spawn_argv, term_factory};
use crate::golden::put_tab;
use crate::hub::Hub;
use gpui::{App, AppContext as _, EntityInputHandler as _, Keystroke};
use parking_lot::Mutex;
use std::cell::{Cell, RefCell};
use std::io::Write as _;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use zenterm_core::{AccentToken, Tab, Workspace};
use zenterm_srv::Server;
use zenterm_term_view::shell::ShellKind;
use zenterm_term_view::{BackendFactory, FakeBackend, GridSize, PtyBackend, TermViewFactory};
use zenterm_view_api::{BlockSpec, ConnectionRef, TabId, TabKind, WorkspaceId, view_kind};

/// Keys typed before sampling starts (shell start-up, `stty`, caches).
const WARMUP: usize = 20;
/// Measured keys.
const SAMPLES: usize = 240;
/// Flood payload size.
const FLOOD_BYTES: usize = 100 * 1024 * 1024;
/// In-band marker ending the flood (parsed strictly after every payload byte).
const FLOOD_DONE: &str = "zt-flood-done";

/// A backend factory running `argv` on a local PTY with counted output.
fn counted_proc(
    argv: Vec<String>,
    bytes: Arc<AtomicU64>,
    started: Arc<Mutex<Option<Instant>>>,
) -> BackendFactory {
    Arc::new(move |spec: &BlockSpec, size: GridSize| {
        *started.lock() = Some(Instant::now());
        let p = spawn_argv(spec, &argv, size)?;
        Ok(Box::new(Proc {
            bytes: Some(bytes.clone()),
            ..p
        }) as Box<dyn PtyBackend>)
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
/// sample runs from dispatch to the paint of the terminal frame that holds the echo.
pub fn latency(server: &Server, hub: &Rc<Hub>, cx: &mut App) -> anyhow::Result<Probe> {
    let bytes = Arc::new(AtomicU64::new(0));
    let backend = counted_proc(sh("stty raw -echo; exec cat"), bytes.clone(), Arc::default());
    let lat = Rc::new(Lat::default());
    let l = lat.clone();
    hub.set_paint_hook(Rc::new(move |_, _| {
        if let (Some(d), Some(t)) = (l.drained_at.get(), l.sent.get()) {
            l.total.borrow_mut().push(t.elapsed().as_secs_f64() * 1e6);
            l.to_drain.borrow_mut().push((d - t).as_secs_f64() * 1e6);
            l.sent.set(None);
            l.drained_at.set(None);
        }
    }));
    let handle = open(
        cx,
        server,
        hub,
        vec![Rc::new(term_factory(hub, backend, quiet_opts()))],
    )?;
    let hub = hub.clone();
    Ok(cx.spawn(async move |cx| {
        let term = first_term(cx, &hub).await?;
        let (l, b) = (lat.clone(), bytes.clone());
        let _sub = cx.update(|cx| {
            cx.observe(&term, move |_, _| {
                if l.sent.get().is_some() && l.drained_at.get().is_none() && b.load(Ordering::Acquire) >= l.expect.get() {
                    l.drained_at.set(Some(Instant::now()));
                }
            })
        })?;
        sleep(cx, 400).await;
        let mut rng = 0x9E37_79B9_7F4A_7C15u64;
        for i in 0..WARMUP + SAMPLES {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            sleep(cx, 3 + rng % 11).await;
            let key = Keystroke::parse(&((b'a' + (i % 26) as u8) as char).to_string())?;
            lat.expect.set(bytes.load(Ordering::Acquire) + 1);
            lat.sent.set(Some(Instant::now()));
            cx.update_window(handle.into(), |_, window, cx| window.dispatch_keystroke(key, cx))?;
            if !until(cx, 3000, |_| lat.sent.get().is_none()).await {
                anyhow::bail!(
                    "echo of key {i} was never painted (read {} of {} bytes, drained {})",
                    bytes.load(Ordering::Acquire),
                    lat.expect.get(),
                    lat.drained_at.get().is_some()
                );
            }
            if i + 1 == WARMUP {
                lat.total.borrow_mut().clear();
                lat.to_drain.borrow_mut().clear();
            }
        }
        let (mut total, mut drain) = (lat.total.take(), lat.to_drain.take());
        let n = total.len();
        Ok(vec![
            format!("ZT_P95_US={:.0}", pct(&mut total, 0.95)),
            format!(
                "ZT_LATENCY_DETAIL n={n} p50_us={:.0} p99_us={:.0} max_us={:.0} dispatch_to_drain_p50_us={:.0} dispatch_to_drain_p95_us={:.0}",
                pct(&mut total, 0.5),
                pct(&mut total, 0.99),
                pct(&mut total, 1.0),
                pct(&mut drain, 0.5),
                pct(&mut drain, 0.95)
            ),
        ])
    }))
}

/// Write `FLOOD_BYTES` of coloured log lines plus the in-band end marker.
fn flood_file(path: &std::path::Path) -> std::io::Result<()> {
    let line = "\x1b[32m2026-12-05T10:00:00Z\x1b[0m \x1b[1mINFO\x1b[0m zenterm::flood worker=7 bytes=4096 \u{2502} ok \u{2714}\r\n";
    let chunk = line.repeat(1024 * 1024 / line.len() + 1);
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut left = FLOOD_BYTES;
    while left > 0 {
        let n = left.min(chunk.len());
        f.write_all(&chunk.as_bytes()[..n])?;
        left -= n;
    }
    write!(
        f,
        "\x1b[0m\r\n\x1b]16162;zt;{{\"verb\":\"notify\",\"body\":\"{FLOOD_DONE}\"}}\x07"
    )?;
    f.flush()
}

/// `flood`: the terminal `cat`s a pre-generated 100 MiB file; measured from spawn until the
/// end marker was parsed and the next terminal frame painted.
pub fn flood(server: &Server, hub: &Rc<Hub>, cx: &mut App) -> anyhow::Result<Probe> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("flood.log");
    flood_file(&file)?;
    let (bytes, started) = (Arc::new(AtomicU64::new(0)), Arc::new(Mutex::new(None)));
    let script = format!("stty raw -echo; exec cat '{}'", file.display());
    let backend = counted_proc(sh(&script), bytes.clone(), started.clone());
    let (parsed, painted) = (
        Rc::new(Cell::new(None::<Instant>)),
        Rc::new(Cell::new(None::<Instant>)),
    );
    let p = parsed.clone();
    let factory = TermViewFactory::default()
        .with_options(quiet_opts())
        .with_backend(backend)
        .with_zt_handler(move |_, req, _, _| {
            if req.get("body").and_then(|b| b.as_str()) == Some(FLOOD_DONE) {
                p.set(Some(Instant::now()));
            }
        });
    let (p, d) = (parsed.clone(), painted.clone());
    hub.set_paint_hook(Rc::new(move |_, _| {
        if p.get().is_some() && d.get().is_none() {
            d.set(Some(Instant::now()));
        }
    }));
    open(cx, server, hub, vec![Rc::new(factory)])?;
    Ok(cx.spawn(async move |cx| {
        let _dir = dir;
        if !until(cx, 60_000, |_| painted.get().is_some()).await {
            anyhow::bail!(
                "flood did not finish (read {} bytes)",
                bytes.load(Ordering::Acquire)
            );
        }
        let t0 = started
            .lock()
            .ok_or_else(|| anyhow::anyhow!("flood process never started"))?;
        let (parse, paint) = (parsed.get(), painted.get());
        let since = |t: Option<Instant>| t.map_or(0.0, |t| (t - t0).as_secs_f64() * 1e3);
        let total = since(paint);
        Ok(vec![
            format!("ZT_FLOOD_MS={total:.0}"),
            format!(
                "ZT_FLOOD_DETAIL bytes={} parsed_ms={:.0} painted_ms={total:.0} mib_per_s={:.0}",
                bytes.load(Ordering::Acquire),
                since(parse),
                FLOOD_BYTES as f64 / 1048576.0 / (total / 1e3)
            ),
        ])
    }))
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
        ws.id = WorkspaceId::new(format!("ws-{w}"));
        ws.order = w;
        let tabs: Vec<Tab> = (0..5)
            .map(|t| {
                let kind = if t == 0 { TabKind::Main } else { TabKind::TermTab };
                let mut tab = Tab::new(ws.id.clone(), kind, format!("t{t}"), &path);
                tab.id = TabId::new(format!("tab-{w}-{t}"));
                tab.order = t;
                tab
            })
            .collect();
        ws.tab_order = tabs.iter().map(|t| t.id.clone()).collect();
        ws.active_tab = Some(tabs[0].id.clone());
        store.put_workspace(&ws)?;
        for tab in tabs {
            let ids: Vec<String> = (0..4).map(|p| format!("blk-{}-{p}", tab.id)).collect();
            let panes: Vec<_> = ids
                .iter()
                .map(|id| (id.as_str(), view_kind::TERM, "zsh"))
                .collect();
            put_tab(store, &ws, tab, &panes, 0.5)?;
        }
        win.workspace_order.push(ws.id);
    }
    win.active_workspace = Some(WorkspaceId::new("ws-0"));
    store.put_window(&win)?;
    Ok(())
}

/// Await the next frame callback (fires at the display's frame cadence; fails after 5 s,
/// e.g. when the window is occluded and the display link stopped).
async fn next_frame(
    cx: &mut gpui::AsyncApp,
    handle: gpui::WindowHandle<zenterm_window_shell::WindowShell>,
) -> anyhow::Result<Instant> {
    let (tx, rx) = futures::channel::oneshot::channel();
    handle.update(cx, |_, window, _| {
        window.on_next_frame(move |_, _| {
            let _ = tx.send(Instant::now());
        })
    })?;
    let timeout = sleep(cx, 5_000);
    match futures::future::select(rx, std::pin::pin!(timeout)).await {
        futures::future::Either::Left((t, _)) => Ok(t?),
        futures::future::Either::Right(_) => anyhow::bail!("no frame for 5 s (window occluded?)"),
    }
}

/// `stress`: 10×5×4 terminals; every frame switches tab (and workspace after the fifth tab)
/// through the chrome key chords, measuring frame-to-frame times for ≥ 2 s after one full
/// warm-up pass that mounts every pane.
pub fn stress(server: &Server, hub: &Rc<Hub>, cx: &mut App) -> anyhow::Result<Probe> {
    let dir = tempfile::tempdir()?;
    seed_stress(server, dir.path())?;
    let prompt = b"\x1b]16162;ready\x07\x1b[34;7m ~/ws \x1b[0m\x1b[32m\xee\x82\xb0\x1b[0m htop  \x1b[2m# idle\x1b[0m\r\n$ ".to_vec();
    let backend: BackendFactory = Arc::new(move |_: &BlockSpec, _: GridSize| {
        Ok(Box::new(FakeBackend::replay(prompt.clone(), ShellKind::Zsh)) as Box<dyn PtyBackend>)
    });
    let painted = Rc::new(Cell::new(Instant::now()));
    let p = painted.clone();
    hub.set_paint_hook(Rc::new(move |_, _| p.set(Instant::now())));
    let handle = open(
        cx,
        server,
        hub,
        vec![Rc::new(term_factory(hub, backend, quiet_opts()))],
    )?;
    let hub = hub.clone();
    Ok(cx.spawn(async move |cx| {
        let _dir = dir;
        let (mut work, mut render) = (Vec::new(), Vec::new());
        let next_tab = Keystroke::parse("cmd-shift-]")?;
        let next_ws = Keystroke::parse("cmd-alt-]")?;
        let (mut frames, mut step) = (Vec::new(), 0usize);
        let mut last = next_frame(cx, handle).await?;
        let mut measure_from = None;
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
        let mounted = hub.len();
        let n = frames.len();
        let max = pct(&mut frames, 1.0);
        Ok(vec![
            "ZT_STRESS_LAYOUT=10x5x4".into(),
            format!("ZT_STRESS_P95_FRAME_MS={:.1}", pct(&mut frames, 0.95)),
            format!(
                "ZT_STRESS_DETAIL frames={n} p50_ms={:.1} max_ms={max:.1} mounted_panes={mounted} switch_p95_ms={:.1} draw_p95_ms={:.1}",
                pct(&mut frames, 0.5),
                pct(&mut work, 0.95),
                pct(&mut render, 0.95)
            ),
        ])
    }))
}

/// `ime`: marked text `你` then commit `你好` through the term block's `EntityInputHandler`;
/// reports what reached the PTY.
pub fn ime(server: &Server, hub: &Rc<Hub>, cx: &mut App) -> anyhow::Result<Probe> {
    let written = Arc::new(Mutex::new(None));
    let w = written.clone();
    let backend: BackendFactory = Arc::new(move |_: &BlockSpec, _: GridSize| {
        let fake = FakeBackend::replay(b"\x1b]16162;ready\x07$ ".to_vec(), ShellKind::Zsh);
        *w.lock() = Some(fake.written());
        Ok(Box::new(fake) as Box<dyn PtyBackend>)
    });
    let handle = open(
        cx,
        server,
        hub,
        vec![Rc::new(term_factory(hub, backend, quiet_opts()))],
    )?;
    let hub = hub.clone();
    Ok(cx.spawn(async move |cx| {
        let term = first_term(cx, &hub).await?;
        sleep(cx, 100).await;
        let pty = written.lock().clone().ok_or_else(|| anyhow::anyhow!("no PTY"))?;
        cx.update_window(handle.into(), |_, window, cx| {
            term.update(cx, |v, cx| {
                v.replace_and_mark_text_in_range(None, "你", Some(1..1), window, cx)
            });
        })?;
        let marked = pty.lock().clone();
        cx.update_window(handle.into(), |_, window, cx| {
            term.update(cx, |v, cx| v.replace_text_in_range(None, "你好", window, cx));
        })?;
        until(cx, 2000, |_| !pty.lock().is_empty()).await;
        let committed = String::from_utf8_lossy(&pty.lock()).into_owned();
        let ok = marked.is_empty() && committed == "你好";
        let mut lines = vec![format!("ZT_IME_COMMIT={committed}")];
        if !ok {
            lines.push(format!(
                "ZT_PROBE_FAILED marked_bytes={} committed={committed:?}",
                marked.len()
            ));
        }
        Ok(lines)
    }))
}
