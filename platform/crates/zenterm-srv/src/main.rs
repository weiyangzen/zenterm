//! `zenterm-srv` — headless zenterm daemon.
//!
//! Starts a [`Server`] from the environment (`ZENTERM_HOME`, `ZENTERM_SOCK`, `HOME`, and the
//! `ZENTERM_TEST_EXPECT_UID` test hook), logs to `data_dir()/srv.log` (`0600`, secrets
//! redacted) and shuts down gracefully — socket removed, exit code 0 — on SIGTERM or SIGINT.
#![forbid(unsafe_code)]

use std::process::ExitCode;

use anyhow::Context;
#[cfg(unix)]
use nix::sys::signal::{SigSet, Signal};
use zenterm_config::paths;
use zenterm_srv::logging::{self, LOG_FILE, SecretRegistry};
use zenterm_srv::{Server, ServerConfig, StartOptions, expected_uid_from_env};

#[cfg(unix)]
struct SignalWaiter(SigSet);

#[cfg(unix)]
impl SignalWaiter {
    fn prepare() -> Result<Self, String> {
        // Block the termination signals before any thread exists so every thread inherits the
        // mask and the main thread can receive them synchronously with `sigwait`.
        let mut signals = SigSet::empty();
        signals.add(Signal::SIGTERM);
        signals.add(Signal::SIGINT);
        signals.thread_block().map_err(|e| e.to_string())?;
        Ok(Self(signals))
    }

    fn wait(&self) -> anyhow::Result<String> {
        let signal = self.0.wait().context("wait for termination signal")?;
        Ok(signal.to_string())
    }
}

#[cfg(windows)]
struct SignalWaiter;

#[cfg(windows)]
impl SignalWaiter {
    fn prepare() -> Result<Self, String> {
        Ok(Self)
    }

    fn wait(&self) -> anyhow::Result<String> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .context("build Ctrl-C signal runtime")?;
        rt.block_on(tokio::signal::ctrl_c())
            .context("wait for Ctrl-C signal")?;
        Ok("ctrl_c".to_owned())
    }
}

#[cfg(not(any(unix, windows)))]
struct SignalWaiter;

#[cfg(not(any(unix, windows)))]
impl SignalWaiter {
    fn prepare() -> Result<Self, String> {
        Ok(Self)
    }

    fn wait(&self) -> anyhow::Result<String> {
        anyhow::bail!("termination signals are unsupported on this platform")
    }
}

fn main() -> ExitCode {
    let signals = match SignalWaiter::prepare() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("zenterm-srv: cannot block termination signals: {e}");
            return ExitCode::FAILURE;
        }
    };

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

fn run(signals: &SignalWaiter, registry: &SecretRegistry) -> anyhow::Result<()> {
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

    let signal = signals.wait()?;
    tracing::info!(signal = %signal, "termination signal received; shutting down");
    server.shutdown();
    Ok(())
}
