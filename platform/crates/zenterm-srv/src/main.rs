//! `zenterm-srv` — headless zenterm daemon.
//!
//! Starts a [`Server`] from the environment (`ZENTERM_HOME`, `ZENTERM_SOCK`, `HOME`, and the
//! `ZENTERM_TEST_EXPECT_UID` test hook), logs to `data_dir()/srv.log` (`0600`, secrets
//! redacted) and shuts down gracefully — socket removed, exit code 0 — on SIGTERM or SIGINT.
#![forbid(unsafe_code)]

use std::process::ExitCode;

use anyhow::Context;
use nix::sys::signal::{SigSet, Signal};
use zenterm_config::paths;
use zenterm_srv::logging::{self, LOG_FILE, SecretRegistry};
use zenterm_srv::{Server, ServerConfig, StartOptions, expected_uid_from_env};

fn main() -> ExitCode {
    // Block the termination signals before any thread exists so every thread inherits the
    // mask and the main thread can receive them synchronously with `sigwait`.
    let mut signals = SigSet::empty();
    signals.add(Signal::SIGTERM);
    signals.add(Signal::SIGINT);
    if let Err(e) = signals.thread_block() {
        eprintln!("zenterm-srv: cannot block termination signals: {e}");
        return ExitCode::FAILURE;
    }

    let registry = SecretRegistry::new();
    match run(&signals, &registry) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let msg = logging::scrub(&format!("{e:#}"), &registry);
            tracing::error!(error = %msg, "zenterm-srv failed");
            eprintln!("zenterm-srv: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run(signals: &SigSet, registry: &SecretRegistry) -> anyhow::Result<()> {
    let data_dir = paths::data_dir();
    paths::ensure_private_dir(&data_dir)
        .with_context(|| format!("create data dir {}", data_dir.display()))?;
    logging::init_file_logging(&data_dir.join(LOG_FILE), registry.clone())?;

    let opts = StartOptions {
        expected_uid: expected_uid_from_env()?,
        secret_registry: Some(registry.clone()),
        ..StartOptions::default()
    };
    let server = Server::start_with(ServerConfig::from_env(), opts)?;

    let signal = signals.wait().context("wait for termination signal")?;
    tracing::info!(signal = %signal, "termination signal received; shutting down");
    server.shutdown();
    Ok(())
}
