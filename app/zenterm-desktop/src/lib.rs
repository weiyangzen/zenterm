//! `zenterm-desktop` — the zenterm desktop app.
//!
//! A thin assembly: the in-process daemon ([`zenterm_srv::Server`]), the window shell
//! ([`zenterm_window_shell::open_main_window`]) and the block factories of the term, files
//! and widget leaves, wired through one [`BlockViewRegistry`](zenterm_view_api::host::BlockViewRegistry).
//!
//! ```text
//! zenterm-desktop                                   normal launch
//! zenterm-desktop --probe latency|flood|stress|hotcwd|security|ime
//! zenterm-desktop --golden main --theme dark|light
//! ```
#![forbid(unsafe_code)]

pub mod app;
pub mod golden;
pub mod hub;
pub mod probe;
pub mod zt;

use std::io::Write as _;

/// What the process was asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Probe(String),
    Golden { scene: String, dark: bool },
}

/// Parse the command line (`args` excludes the program name).
pub fn parse_mode(args: &[String]) -> Result<Mode, String> {
    let value = |flag: &str| args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone());
    if let Some(name) = value("--probe") {
        return probe::NAMES
            .contains(&name.as_str())
            .then_some(Mode::Probe(name.clone()))
            .ok_or_else(|| format!("unknown probe {name:?}; expected one of {:?}", probe::NAMES));
    }
    if let Some(scene) = value("--golden") {
        if scene != "main" {
            return Err(format!("unknown golden scene {scene:?}; expected \"main\""));
        }
        let dark = match value("--theme").as_deref() {
            None | Some("dark") => true,
            Some("light") => false,
            Some(t) => return Err(format!("unknown theme {t:?}; expected dark|light")),
        };
        return Ok(Mode::Golden { scene, dark });
    }
    match args.first() {
        None => Ok(Mode::Normal),
        // Finder / `open` may pass `-psn_*` process serial numbers.
        Some(a) if a.starts_with("-psn") => Ok(Mode::Normal),
        Some(a) => Err(format!("unknown argument {a:?}")),
    }
}

/// Print one protocol line on stdout and flush it immediately.
pub fn emit(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// Entry point of the `zenterm-desktop` binary.
pub fn run() {
    if std::env::var_os("RUST_LOG").is_some() {
        tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
            .with_writer(std::io::stderr)
            .init();
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_mode(&args) {
        Ok(Mode::Normal) => app::run_normal(),
        Ok(Mode::Probe(name)) => probe::run(&name),
        Ok(Mode::Golden { dark, .. }) => golden::run(dark),
        Err(e) => {
            eprintln!("zenterm-desktop: {e}");
            std::process::exit(2);
        }
    }
}

