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
    let factory = factory.with_backend(spawn_argv(argv.clone(), started.clone())).with_zt_handler(
        move |_, req, _, _| {
            if req["body"].as_str() == Some(FLOOD_DONE) {
                p.set(Some(Instant::now()));
            }
        },
    );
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

/// Seed 256 L1 workspaces × 256 L2 pages (65,536 pages in SQLite!) + a 206-block single page
/// as the active page of `ws-0` + 16-block sampled pages (`MST-018`).
fn seed_extreme_scale(server: &Server, root: &std::path::Path) -> anyhow::Result<()> {
    let store = &server.store;
    let mut win = store.get_window()?;
    let shared_dir = root.join("extreme");
    std::fs::create_dir_all(&shared_dir)?;
    let raw_base = std::fs::canonicalize(&shared_dir)?.to_string_lossy().into_owned();
    let base_path = zenterm_view_api::platform::strip_verbatim_str(&raw_base);

    const WORKSPACES: usize = 256;
    const PAGES_PER_WS: usize = 256;
    const DENSE_BLOCKS: usize = 206;

    for w in 0..WORKSPACES {
        let path = format!("{base_path}/ws-{w:03}");
        let mut ws = Workspace::new(&path, ConnectionRef::Local, AccentToken::Cobalt);
        ws.id = WorkspaceId::new(format!("ws-{w:03}"));
        ws.order = w as i64;
        ws.tab_order = (0..PAGES_PER_WS).map(|t| TabId::new(format!("tab-{w:03}-{t:03}"))).collect();
        ws.active_tab = ws.tab_order.first().cloned();
        store.put_workspace(&ws)?;
        let tabs: Vec<Tab> = ws
            .tab_order
            .iter()
            .enumerate()
            .map(|(t, id)| {
                let kind = if t == 0 { TabKind::Main } else { TabKind::TermTab };
                let mut tab = Tab::new(ws.id.clone(), kind, format!("p{t}"), &path);
                tab.id = id.clone();
                tab.order = t as i64;
                tab
            })
            .collect();
        store.put_tabs_batch(&tabs)?;
        win.workspace_order.push(ws.id);
    }

    // Seed the 206-block deep split layout on ws-000's active page (tab-000-000).
    let active_tab = TabId::new("tab-000-000");
    let mut dense_layout = zenterm_layout::LayoutState::default();
    for i in 0..DENSE_BLOCKS {
        let bid = zenterm_view_api::BlockId::new(format!("blk-206-{i:04}"));
        let mut b = zenterm_core::Block::new(active_tab.clone(), view_kind::TERM);
        b.id = bid.clone();
        b.cwd = Some(base_path.clone());
        store.put_block(&b)?;
        dense_layout.apply(&zenterm_layout::LayoutAction::Insert {
            block: bid,
            target: None,
            dir: if i % 2 == 0 { zenterm_layout::Direction::Right } else { zenterm_layout::Direction::Down },
        })?;
    }
    store.put_layout(&zenterm_core::LayoutRecord::new(active_tab, dense_layout.to_json()))?;

    // Seed 16-block grids on sampled L2 tabs and sibling L1 workspaces so switching exercises real panes.
    for (w, t) in [(0, 1), (0, 2), (0, 3), (1, 0), (2, 0), (3, 0)] {
        let tid = TabId::new(format!("tab-{w:03}-{t:03}"));
        let mut layout = zenterm_layout::LayoutState::default();
        let mut block_ids = Vec::with_capacity(16);
        for i in 0..16 {
            let bid = zenterm_view_api::BlockId::new(format!("blk-{w:03}-{t:03}-{i:02}"));
            let mut b = zenterm_core::Block::new(tid.clone(), view_kind::TERM);
            b.id = bid.clone();
            b.cwd = Some(base_path.clone());
            store.put_block(&b)?;
            block_ids.push(bid);
        }
        layout.apply(&zenterm_layout::LayoutAction::TileGrid { blocks: block_ids, rows: 4, cols: 4 })?;
        store.put_layout(&zenterm_core::LayoutRecord::new(tid, layout.to_json()))?;
    }

    win.active_workspace = Some(WorkspaceId::new("ws-000"));
    Ok(store.put_window(&win)?)
}

/// `extreme-scale` (`MST-018`): 256 L1 workspaces × 256 L2 pages (65,536 pages in SQLite!) +
/// a 206-block active page rendered on the real GPUI macOS window with zero-flag default startup
/// parameters. Measures cold open, 206-block virtualized scroll frame p95, rapid tab/workspace
/// switch p95, bounded mounted pane count (`<= 48`), and auto-raised `RLIMIT_NOFILE`.
pub fn extreme_scale(
    server: &Server, hub: &Rc<Hub>, overrides: crate::StartupOverrides, cx: &mut App,
) -> anyhow::Result<Probe> {
    let dir = tempfile::tempdir()?;
    seed_extreme_scale(server, dir.path())?;
    let prompt = "\x1b]16162;ready\x07\x1b[34;7m ~/extreme \x1b[0m\x1b[32m\u{E0B0}\x1b[0m ok\r\n$ ";
    let style = zenterm_window_shell::WindowStyle {
        ignore_hover: true,
        ..zenterm_window_shell::WindowStyle::default()
    };
    let mut config = zenterm_config::Config::default();
    config.settings.reduce_motion = Some(true);
    overrides.apply_to(&mut config.settings.scale);
    let max_mounted_cap = config.settings.scale.max_mounted_panes;
    let opts = zenterm_term_view::ViewOptions {
        ring_bytes: config.settings.scale.vt_ring_bytes,
        ..crate::app::quiet_opts()
    };
    let factory = Rc::new(crate::app::term_factory(hub, fake(prompt, |_| ()), opts));
    let t_open = Instant::now();
    let handle = crate::app::open_shell(cx, server, hub, vec![factory], config, style)?;
    let hub = hub.clone();

    Ok(cx.spawn(async move |cx| {
        let _dir = dir;
        let first = next_frame(cx, handle).await?;
        let cold_open_ms = (first - t_open).as_secs_f64() * 1e3;

        let (virtualized, open_mounted, open_visible) = handle.update(cx, |s, window, _| {
            (s.is_canvas_virtualized(window), s.mounted_count(), s.visible_count())
        })?;

        // Scroll across the 206-block virtualized page and measure frame times.
        let mut scroll_frames = Vec::with_capacity(24);
        let mut max_mounted = open_mounted;
        let mut last = next_frame(cx, handle).await?;
        for step in 1..=24usize {
            let target = (step as f32) * 260.0;
            handle.update(cx, |s, window, cx| {
                s.scroll_canvas_to(target, window, cx);
            })?;
            let now = next_frame(cx, handle).await?;
            scroll_frames.push((now - last).as_secs_f64() * 1e3);
            last = now;
            let m = handle.update(cx, |s, _, _| s.mounted_count())?;
            max_mounted = max_mounted.max(m);
        }

        // Rapidly switch across L2 pages and L1 workspaces in the 256×256 workspace tree.
        let (next_tab, next_ws) = if cfg!(target_os = "macos") {
            (Keystroke::parse("cmd-shift-]")?, Keystroke::parse("cmd-alt-]")?)
        } else {
            (Keystroke::parse("ctrl-tab")?, Keystroke::parse("ctrl-alt-]")?)
        };
        let mut switch_work = Vec::with_capacity(30);
        let mut switch_frames = Vec::with_capacity(30);
        let mut last = next_frame(cx, handle).await?;
        for step in 0..30usize {
            let key = if step % 5 == 4 { next_ws.clone() } else { next_tab.clone() };
            let t0 = Instant::now();
            cx.update_window(handle.into(), |_, window, cx| window.dispatch_keystroke(key, cx))?;
            switch_work.push(ms(t0));
            let now = next_frame(cx, handle).await?;
            switch_frames.push((now - last).as_secs_f64() * 1e3);
            last = now;
            let m = handle.update(cx, |s, _, _| s.mounted_count())?;
            max_mounted = max_mounted.max(m);
        }

        let live_terms = hub.all::<TermBlockView>().len();
        let (nofile_soft, nofile_hard) = zenterm_config::current_nofile_limit()
            .map(|(s, h)| (s.unwrap_or(0), h.unwrap_or(0)))
            .unwrap_or((0, 0));
        let mut lines = vec![
            "ZT_EXTREME_SEED=256x256+206".into(),
            format!("ZT_EXTREME_COLD_OPEN_MS={cold_open_ms:.1}"),
            format!("ZT_EXTREME_VIRTUALIZED={}", u8::from(virtualized)),
            format!("ZT_EXTREME_206_P95_FRAME_MS={:.1}", pct(&mut scroll_frames, 0.95)),
            format!("ZT_EXTREME_SWITCH_P95_MS={:.1}", pct(&mut switch_work, 0.95)),
            format!("ZT_EXTREME_SWITCH_FRAME_P95_MS={:.1}", pct(&mut switch_frames, 0.95)),
            format!("ZT_EXTREME_MOUNTED_PANES={max_mounted}"),
            format!("ZT_EXTREME_LIVE_TERMS={live_terms}"),
            format!("ZT_EXTREME_OPEN_VISIBLE={open_visible}"),
            format!("ZT_EXTREME_NOFILE_SOFT={nofile_soft}"),
            format!("ZT_EXTREME_NOFILE_HARD={nofile_hard}"),
            format!(
                "ZT_EXTREME_DETAIL scroll_ms {} switch_ms {} switch_frame_ms {}",
                spread(&mut scroll_frames),
                spread(&mut switch_work),
                spread(&mut switch_frames)
            ),
        ];
        if !virtualized || max_mounted > max_mounted_cap {
            lines.push(format!(
                "ZT_PROBE_FAILED virtualized={virtualized} max_mounted={max_mounted} cap={max_mounted_cap}"
            ));
        }
        Ok(lines)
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
