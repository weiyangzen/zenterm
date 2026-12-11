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
pub mod conn_mgr;
pub mod golden;
pub mod hub;
pub mod jobs;
pub mod prespawn;
pub mod probe;
pub mod zt;

use std::io::Write as _;

/// What the process was asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Probe(String),
    Golden { dark: bool },
    ProbeEcho,
    ProbeCat(String),
}

/// Parse the command line (`args` excludes the program name).
pub fn parse_mode(args: &[String]) -> Result<Mode, String> {
    if args.first().map(String::as_str) == Some("--probe-echo") {
        return Ok(Mode::ProbeEcho);
    }
    if args.first().map(String::as_str) == Some("--probe-cat")
        && let Some(path) = args.get(1)
    {
        return Ok(Mode::ProbeCat(path.clone()));
    }
    let value = |flag: &str| args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone());
    match (value("--probe"), value("--golden"), value("--theme").as_deref(), args.first()) {
        (Some(p), ..) if probe::NAMES.contains(&p.as_str()) => Ok(Mode::Probe(p)),
        (Some(p), ..) => Err(format!("unknown probe {p:?}; expected one of {:?}", probe::NAMES)),
        (_, Some(s), ..) if s != "main" => Err(format!("unknown golden scene {s:?}; expected \"main\"")),
        (_, Some(_), None | Some("dark"), _) => Ok(Mode::Golden { dark: true }),
        (_, Some(_), Some("light"), _) => Ok(Mode::Golden { dark: false }),
        (_, Some(_), Some(t), _) => Err(format!("unknown theme {t:?}; expected dark|light")),
        // Finder / `open` may pass `-psn_*` process serial numbers.
        (.., None) => Ok(Mode::Normal),
        (.., Some(a)) if a.starts_with("-psn") => Ok(Mode::Normal),
        (.., Some(a)) => Err(format!("unknown argument {a:?}")),
    }
}

/// Print one protocol line on stdout and flush it immediately.
pub fn emit(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

/// Entry point of the `zenterm-desktop` binary.
pub fn run() {
    if std::env::var_os("RUST_LOG").is_some() {
        let filter = tracing_subscriber::EnvFilter::from_default_env();
        tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).init();
    }
    match parse_mode(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(Mode::Normal) => app::run_normal(),
        Ok(Mode::Probe(name)) => probe::run(&name),
        Ok(Mode::Golden { dark }) => golden::run(dark),
        Ok(Mode::ProbeEcho) => {
            use std::io::Read as _;
            let (mut inp, mut out) = (std::io::stdin().lock(), std::io::stdout().lock());
            let mut buf = [0u8; 4096];
            while let Ok(n @ 1..) = inp.read(&mut buf) {
                if out.write_all(&buf[..n]).and_then(|()| out.flush()).is_err() {
                    break;
                }
            }
        }
        Ok(Mode::ProbeCat(path)) => {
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
        Err(e) => {
            eprintln!("zenterm-desktop: {e}");
            std::process::exit(2);
        }
    }
}
