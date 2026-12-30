//! `zenterm-desktop` — the zenterm desktop app.
//!
//! A thin assembly: the in-process daemon ([`zenterm_srv::Server`]), the window shell
//! ([`zenterm_window_shell::open_main_window`]) and the block factories of the term, files
//! and widget leaves, wired through one [`BlockViewRegistry`](zenterm_view_api::host::BlockViewRegistry).
//!
//! ```text
//! zenterm-desktop                                   normal launch (extreme-scale defaults on)
//! zenterm-desktop [--max-mounted-panes N] [--max-visible-tiles N]
//!                 [--nofile-limit N] [--ring-bytes N]
//! zenterm-desktop --probe latency|flood|stress|extreme-scale|hotcwd|security|ime|zenpi-models
//! zenterm-desktop --golden main --theme dark|light
//! ```
#![forbid(unsafe_code)]

pub mod app;
pub mod conn_mgr;
pub mod golden;
pub mod hub;
pub mod jobs;
pub mod prespawn;
pub mod probe;
pub mod zenpi_bridge;
pub mod zt;

use std::io::Write as _;

/// Optional CLI overrides for `[scale]` runtime limits (`MST-018`).
/// Normal zero-flag launch uses [`zenterm_config::ScaleSettings::default()`] automatically.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartupOverrides {
    pub max_mounted_panes: Option<usize>,
    pub max_visible_tiles: Option<usize>,
    pub nofile_limit: Option<u64>,
    pub ring_bytes: Option<usize>,
}

impl StartupOverrides {
    /// Apply any explicitly passed CLI overrides onto `scale`.
    pub fn apply_to(&self, scale: &mut zenterm_config::ScaleSettings) {
        if let Some(n) = self.max_mounted_panes {
            scale.max_mounted_panes = n.clamp(4, 512);
        }
        if let Some(n) = self.max_visible_tiles {
            scale.max_visible_tiles = n.clamp(4, 256);
        }
        if let Some(n) = self.nofile_limit {
            scale.nofile_limit = n.clamp(256, 1_048_576);
        }
        if let Some(n) = self.ring_bytes {
            let clamped = n.clamp(65_536, 16_777_216);
            scale.vt_ring_bytes = clamped;
            scale.job_ring_bytes = clamped;
        }
    }
}

/// What the process was asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Probe(String),
    Golden { dark: bool },
    ProbeEcho,
    ProbeCat(String),
}

/// Parse the command line (`args` excludes the program name) into mode + scale overrides.
pub fn parse_cli(args: &[String]) -> Result<(Mode, StartupOverrides), String> {
    if args.first().map(String::as_str) == Some("--probe-echo") {
        return Ok((Mode::ProbeEcho, StartupOverrides::default()));
    }
    if args.first().map(String::as_str) == Some("--probe-cat")
        && let Some(path) = args.get(1)
    {
        return Ok((Mode::ProbeCat(path.clone()), StartupOverrides::default()));
    }
    let mut probe: Option<String> = None;
    let mut golden: Option<String> = None;
    let mut theme: Option<String> = None;
    let mut overrides = StartupOverrides::default();
    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        let next = |idx: &mut usize, flag: &str| -> Result<String, String> {
            *idx += 1;
            args.get(*idx).cloned().ok_or_else(|| format!("missing value for {flag}"))
        };
        match arg {
            "--probe" => probe = Some(next(&mut i, "--probe")?),
            "--golden" => golden = Some(next(&mut i, "--golden")?),
            "--theme" => theme = Some(next(&mut i, "--theme")?),
            "--max-mounted-panes" => {
                let raw = next(&mut i, "--max-mounted-panes")?;
                let n: usize = raw.parse().map_err(|_| format!("invalid --max-mounted-panes {raw:?}"))?;
                if !(4..=512).contains(&n) {
                    return Err(format!("--max-mounted-panes must be in 4..=512 (got {n})"));
                }
                overrides.max_mounted_panes = Some(n);
            }
            "--max-visible-tiles" => {
                let raw = next(&mut i, "--max-visible-tiles")?;
                let n: usize = raw.parse().map_err(|_| format!("invalid --max-visible-tiles {raw:?}"))?;
                if !(4..=256).contains(&n) {
                    return Err(format!("--max-visible-tiles must be in 4..=256 (got {n})"));
                }
                overrides.max_visible_tiles = Some(n);
            }
            "--nofile-limit" => {
                let raw = next(&mut i, "--nofile-limit")?;
                let n: u64 = raw.parse().map_err(|_| format!("invalid --nofile-limit {raw:?}"))?;
                if !(256..=1_048_576).contains(&n) {
                    return Err(format!("--nofile-limit must be in 256..=1048576 (got {n})"));
                }
                overrides.nofile_limit = Some(n);
            }
            "--ring-bytes" => {
                let raw = next(&mut i, "--ring-bytes")?;
                let n: usize = raw.parse().map_err(|_| format!("invalid --ring-bytes {raw:?}"))?;
                if !(65_536..=16_777_216).contains(&n) {
                    return Err(format!("--ring-bytes must be in 65536..=16777216 (got {n})"));
                }
                overrides.ring_bytes = Some(n);
            }
            // Finder / `open` may pass `-psn_*` process serial numbers.
            a if a.starts_with("-psn") => {}
            a => return Err(format!("unknown argument {a:?}")),
        }
        i += 1;
    }
    let mode = match (probe, golden, theme.as_deref()) {
        (Some(p), ..) if probe::NAMES.contains(&p.as_str()) => Mode::Probe(p),
        (Some(p), ..) => return Err(format!("unknown probe {p:?}; expected one of {:?}", probe::NAMES)),
        (_, Some(s), ..) if s != "main" => {
            return Err(format!("unknown golden scene {s:?}; expected \"main\""));
        }
        (_, Some(_), None | Some("dark")) => Mode::Golden { dark: true },
        (_, Some(_), Some("light")) => Mode::Golden { dark: false },
        (_, Some(_), Some(t)) => return Err(format!("unknown theme {t:?}; expected dark|light")),
        (None, None, Some(t)) => return Err(format!("--theme {t:?} requires --golden main")),
        (None, None, None) => Mode::Normal,
    };
    Ok((mode, overrides))
}

/// Parse the command line (`args` excludes the program name).
pub fn parse_mode(args: &[String]) -> Result<Mode, String> {
    parse_cli(args).map(|(m, _)| m)
}

/// Print one protocol line on stdout and flush it immediately.
pub fn emit(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

/// Entry point of the `zenterm-desktop` binary.
pub fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_cli(&args) {
        Ok((mode, overrides)) => {
            if std::env::var_os("RUST_LOG").is_some() {
                let filter = tracing_subscriber::EnvFilter::from_default_env();
                let _ =
                    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).try_init();
            } else if matches!(mode, Mode::Normal) {
                init_desktop_file_logging();
            }
            // Raise soft RLIMIT_NOFILE automatically on normal/probe/golden startup before
            // spawning zenterm-srv, zenterm-jobd, or GPUI (`MST-018`).
            if matches!(mode, Mode::Normal | Mode::Probe(_) | Mode::Golden { .. }) {
                let target = overrides
                    .nofile_limit
                    .unwrap_or_else(|| zenterm_config::ScaleSettings::default().nofile_limit);
                let rep = zenterm_config::raise_nofile_limit(target);
                tracing::info!(
                    before = ?rep.before_soft,
                    after = ?rep.after_soft,
                    hard = ?rep.hard,
                    raised = rep.raised,
                    target,
                    "startup RLIMIT_NOFILE"
                );
            }
            match mode {
                Mode::Normal => app::run_normal_with_overrides(overrides),
                Mode::Probe(name) => probe::run_with_overrides(&name, overrides),
                Mode::Golden { dark } => golden::run(dark),
                Mode::ProbeEcho => {
                    use std::io::Read as _;
                    let (mut inp, mut out) = (std::io::stdin().lock(), std::io::stdout().lock());
                    let mut buf = [0u8; 4096];
                    while let Ok(n @ 1..) = inp.read(&mut buf) {
                        if out.write_all(&buf[..n]).and_then(|()| out.flush()).is_err() {
                            break;
                        }
                    }
                }
                Mode::ProbeCat(path) => {
                    use std::io::Read as _;
                    if let Ok(mut f) = std::fs::File::open(&path) {
                        let mut out = std::io::stdout().lock();
                        let mut buf = vec![0u8; 64 * 1024];
                        loop {
                            match f.read(&mut buf) {
                                Ok(0) => break,
                                Ok(n) => {
                                    if out.write_all(&buf[..n]).is_err() {
                                        break;
                                    }
                                }
                                Err(_) => std::process::exit(1),
                            }
                        }
                        let _ = out.flush();
                    } else {
                        std::process::exit(1);
                    }
                }
            }
        }
        Err(e) => {
            eprintln!("zenterm-desktop: {e}");
            std::process::exit(2);
        }
    }
}

/// Persist owner-only (`0600`), secret-scrubbed diagnostics to `<data_dir>/desktop.log`
/// during normal GUI runs so reattach/respawn/holder warnings are always inspectable after
/// the fact (truncated on startup once > 10 MiB to keep disk usage bounded).
fn init_desktop_file_logging() {
    const MAX_LOG_BYTES: u64 = 10 * 1024 * 1024;
    let dir = zenterm_config::paths::data_dir();
    if zenterm_config::paths::ensure_private_dir(&dir).is_err() {
        return;
    }
    let path = dir.join("desktop.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        let _ = std::fs::OpenOptions::new().write(true).truncate(true).open(&path);
    }
    let Ok(file) = zenterm_srv::logging::open_log_file(&path) else {
        return;
    };
    let filter = tracing_subscriber::EnvFilter::try_from_env(zenterm_srv::logging::ENV_LOG)
        .unwrap_or_else(|_| {
            tracing_subscriber::EnvFilter::new(
                "zenterm_term_view=info,zenterm_durable_job=info,zenterm_window_shell=info,zenterm_desktop=info,warn",
            )
        });
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(zenterm_srv::logging::RedactingMakeWriter::new(
            file,
            zenterm_srv::logging::SecretRegistry::new(),
        ))
        .try_init();
}
