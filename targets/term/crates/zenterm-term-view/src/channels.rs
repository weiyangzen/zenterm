//! Multi-channel terminal backend factory: SSH (`RemoteOpener`), Serial, Telnet, and Mosh
//! (`V15` §2.3 & §3.2, `DEC-12`, `DEC-14`).
use crate::backend::{GridSize, PtyBackend};
use crate::local::{LocalPty, ProcessBackend, start_dir};
use crate::session_log::{LoggingReader, TermLogWriter};
use crate::shell::ShellKind;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use zenterm_conn::{MoshOptions, SerialConfig, SerialFlow, SerialParity};
use zenterm_pty::{SerialSession, SpawnSpec, TelnetSession};
use zenterm_view_api::{BlockSpec, ConnectionRef};

/// Meta key for opt-in `0600` session output logging (`V15` §2.3).
pub const META_LOG_PATH: &str = "term:log_path";
/// Meta key for a host's opt-in Startup Snippet (`V15` §2.3).
pub const META_STARTUP_SNIPPET: &str = "term:startup_snippet";
/// Meta key indicating whether a remote session should auto-reconnect on drop.
pub const META_AUTO_RECONNECT: &str = "term:auto_reconnect";

/// Pluggable opener supplied by `app/zenterm-desktop` (or tests) to open SSH channels
/// via `ConnManager` / `RemoteSession` without coupling `term-view` to desktop state.
pub type RemoteOpener =
    Arc<dyn Fn(&ConnectionRef, &BlockSpec, GridSize) -> io::Result<Box<dyn PtyBackend>> + Send + Sync>;

/// Wraps any [`PtyBackend`] to tee output into a `0600` [`TermLogWriter`].
struct LoggedBackend {
    inner: Box<dyn PtyBackend>,
    log: TermLogWriter,
}

impl PtyBackend for LoggedBackend {
    fn take_reader(&mut self) -> Option<Box<dyn Read + Send>> {
        self.inner
            .take_reader()
            .map(|r| Box::new(LoggingReader::new(r, self.log.clone())) as Box<dyn Read + Send>)
    }
    fn take_writer(&mut self) -> Option<Box<dyn Write + Send>> {
        self.inner.take_writer()
    }
    fn resize(&self, size: GridSize) -> io::Result<()> {
        self.inner.resize(size)
    }
    fn shell(&self) -> ShellKind {
        self.inner.shell()
    }
    fn foreground_name(&self) -> Option<String> {
        self.inner.foreground_name()
    }
    fn process_cwd(&self) -> Option<PathBuf> {
        self.inner.process_cwd()
    }
    fn try_wait(&mut self) -> Option<i32> {
        self.inner.try_wait()
    }
    fn kill(&mut self) {
        self.inner.kill();
    }
}

/// Attach opt-in `0600` session logging when `spec.meta["term:log_path"]` is configured.
pub fn maybe_wrap_logging(backend: Box<dyn PtyBackend>, spec: &BlockSpec) -> Box<dyn PtyBackend> {
    let Some(path) = spec.meta.get(META_LOG_PATH).and_then(|v| v.as_str()) else {
        return backend;
    };
    let strip = spec
        .meta
        .get("term:log_strip_ansi")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    match TermLogWriter::open(std::path::Path::new(path), strip) {
        Ok(log) => Box::new(LoggedBackend { inner: backend, log }),
        Err(e) => {
            tracing::warn!(error = %e, path, "could not open session log file");
            backend
        }
    }
}

/// Open a non-local channel backend (`Ssh`, `Serial`, `Telnet`, `Mosh`).
pub fn open_channel_backend(
    spec: &BlockSpec,
    size: GridSize,
    remote_opener: Option<&RemoteOpener>,
) -> io::Result<Box<dyn PtyBackend>> {
    if let Some(opener) = remote_opener
        && matches!(spec.connection, ConnectionRef::Ssh { .. })
    {
        return opener(&spec.connection, spec, size);
    }
    match &spec.connection {
        ConnectionRef::Serial { port, baud } => {
            let mut cfg = SerialConfig::new(port.clone(), *baud);
            if let Some(bits) = spec.meta.get("serial:data_bits").and_then(|v| v.as_u64()) {
                cfg.data_bits = bits as u8;
            }
            if let Some(stop) = spec.meta.get("serial:stop_bits").and_then(|v| v.as_u64()) {
                cfg.stop_bits = stop as u8;
            }
            if let Some(p) = spec.meta.get("serial:parity").and_then(|v| v.as_str()) {
                cfg.parity = match p {
                    "odd" => SerialParity::Odd,
                    "even" => SerialParity::Even,
                    _ => SerialParity::None,
                };
            }
            if let Some(f) = spec.meta.get("serial:flow").and_then(|v| v.as_str()) {
                cfg.flow_control = match f {
                    "hardware" => SerialFlow::Hardware,
                    "software" => SerialFlow::Software,
                    _ => SerialFlow::None,
                };
            }
            let session = SerialSession::open(cfg)?;
            Ok(Box::new(ProcessBackend::new(session, ShellKind::Bash)))
        }
        ConnectionRef::Telnet { host, port } => {
            let session = TelnetSession::connect(host, *port, size.into(), Duration::from_secs(10))?;
            Ok(Box::new(ProcessBackend::new(session, ShellKind::Bash)))
        }
        ConnectionRef::Mosh { user, host, port } => {
            let cwd = start_dir(spec);
            let opts = MoshOptions {
                user: user.clone(),
                host: host.clone(),
                ssh_port: spec
                    .meta
                    .get("mosh:ssh_port")
                    .and_then(|v| v.as_u64())
                    .map(|p| p as u16),
                udp_port: *port,
                identity_file: spec
                    .meta
                    .get("mosh:identity_file")
                    .and_then(|v| v.as_str())
                    .map(PathBuf::from),
            };
            let mut spawn = SpawnSpec::mosh(&opts, cwd)?;
            spawn.size = size.into();
            Ok(Box::new(LocalPty::spawn(&spawn, ShellKind::Bash)?))
        }
        ConnectionRef::Ssh { .. } => {
            if let Some(opener) = remote_opener {
                opener(&spec.connection, spec, size)
            } else {
                Err(io::Error::new(
                    io::ErrorKind::NotConnected,
                    "no SSH RemoteOpener registered on TermViewFactory",
                ))
            }
        }
        ConnectionRef::Wsl { distro } => {
            let cwd = start_dir(spec);
            let mut spawn =
                SpawnSpec::wsl(distro, &["/bin/sh", "-lc", "exec \"${SHELL:-/bin/sh}\" -l"], cwd)?;
            spawn.size = size.into();
            Ok(Box::new(LocalPty::spawn(&spawn, ShellKind::Bash)?))
        }
        ConnectionRef::Local => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "local connections use the primary backend",
        )),
    }
}
