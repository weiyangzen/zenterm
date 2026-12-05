//! The local backend: the user's login shell on a `zenterm-pty` PTY, launched with
//! zenterm shell integration (rc files written by `zenterm_shell_integration::prepare` into a
//! private `0700` run directory) so it reports OSC 7 / OSC 16162.
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zenterm_pty::{Pty, PtySize, SpawnSpec, TerminalProcess};
use zenterm_shell_integration::{ShellKind, detect_shell, prepare};
use zenterm_view_api::BlockSpec;

use crate::backend::{BackendFactory, GridSize, PtyBackend};

/// Environment variable naming the pane for `zt` (`--block` default).
pub const ENV_BLOCK: &str = "ZENTERM_BLOCK";
/// Environment variable pointing `zt` at the app socket.
pub const ENV_SOCK: &str = "ZENTERM_SOCK";

impl From<GridSize> for PtySize {
    fn from(s: GridSize) -> Self {
        PtySize {
            rows: s.rows.max(1),
            cols: s.cols.max(2),
            pixel_width: s.pixel_width,
            pixel_height: s.pixel_height,
        }
    }
}

/// A local PTY process.
pub struct LocalPty {
    pty: Pty,
    shell: ShellKind,
}

impl PtyBackend for LocalPty {
    fn take_reader(&mut self) -> Option<Box<dyn Read + Send>> {
        self.pty.take_reader()
    }
    fn take_writer(&mut self) -> Option<Box<dyn Write + Send>> {
        self.pty.take_writer()
    }
    fn resize(&self, size: GridSize) -> io::Result<()> {
        self.pty.resize(size.into())
    }
    fn shell(&self) -> ShellKind {
        self.shell
    }
    fn foreground_name(&self) -> Option<String> {
        self.pty.foreground_name()
    }
    fn process_cwd(&self) -> Option<PathBuf> {
        let pid = self.pty.foreground_pid().unwrap_or_else(|| self.pty.pid());
        zenterm_pty::process_cwd(pid).or_else(|| zenterm_pty::process_cwd(self.pty.pid()))
    }
    fn try_wait(&mut self) -> Option<i32> {
        self.pty.try_wait().ok().flatten()
    }
    fn kill(&mut self) {
        if let Err(e) = self.pty.kill() {
            tracing::debug!(error = %e, "PTY kill failed");
        }
    }
}

/// Any [`TerminalProcess`] (e.g. a `zenterm_pty::RemoteSession` on an SSH connection) as
/// a pane backend; `shell` names the shell it runs (for integration-aware behaviour).
pub struct ProcessBackend<T> {
    proc: T,
    shell: ShellKind,
}

impl<T: TerminalProcess> ProcessBackend<T> {
    /// Wrap `proc`, which runs a `shell`.
    pub fn new(proc: T, shell: ShellKind) -> Self {
        Self { proc, shell }
    }
}

impl<T: TerminalProcess + Send> PtyBackend for ProcessBackend<T> {
    fn take_reader(&mut self) -> Option<Box<dyn Read + Send>> {
        self.proc.take_reader()
    }
    fn take_writer(&mut self) -> Option<Box<dyn Write + Send>> {
        self.proc.take_writer()
    }
    fn resize(&self, size: GridSize) -> io::Result<()> {
        self.proc.resize(size.into())
    }
    fn shell(&self) -> ShellKind {
        self.shell
    }
    fn foreground_name(&self) -> Option<String> {
        self.proc.foreground_name()
    }
    fn try_wait(&mut self) -> Option<i32> {
        self.proc.try_wait().ok().flatten()
    }
    fn kill(&mut self) {
        if let Err(e) = self.proc.kill() {
            tracing::debug!(error = %e, "terminal process kill failed");
        }
    }
}

/// Run `argv` (program, then its arguments) on a local PTY in `spec`'s start directory
/// with the pane environment (`ZENTERM_BLOCK`, `ZENTERM_SOCK`).
pub fn spawn_command(spec: &BlockSpec, argv: &[String], size: GridSize) -> io::Result<LocalPty> {
    let (program, args) = argv.split_first().ok_or(io::ErrorKind::InvalidInput)?;
    let run_dir = zenterm_config::paths::runtime_dir();
    zenterm_config::paths::ensure_private_dir(&run_dir)?;
    let (mut spawn, shell) = spawn_spec(spec, size, program, &run_dir)?;
    spawn.args = args.to_vec();
    Ok(LocalPty {
        pty: Pty::spawn(&spawn)?,
        shell,
    })
}

/// A local backend factory running the explicit command `argv_of` returns for a spec
/// (e.g. one stored in its meta by `zt run`), else the user's shell like
/// [`local_backend`].
pub fn command_backend(
    argv_of: impl Fn(&BlockSpec) -> Option<Vec<String>> + Send + Sync + 'static,
) -> BackendFactory {
    let shell = local_backend();
    Arc::new(move |spec: &BlockSpec, size: GridSize| match argv_of(spec) {
        Some(argv) => Ok(Box::new(spawn_command(spec, &argv, size)?) as Box<dyn PtyBackend>),
        None => shell(spec, size),
    })
}

/// The user's shell: `$SHELL`, else the platform default.
pub fn user_shell() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if cfg!(target_os = "macos") {
                "/bin/zsh"
            } else {
                "/bin/bash"
            }
            .into()
        })
}

/// The directory a pane starts in: the spec's cwd when it is an existing directory, else
/// `$HOME`, else `/`.
fn start_dir(spec: &BlockSpec) -> PathBuf {
    spec.cwd
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// Build the spawn spec for `spec` (integration rc files go under `run_dir/shell`).
pub fn spawn_spec(
    spec: &BlockSpec,
    size: GridSize,
    program: &str,
    run_dir: &Path,
) -> io::Result<(SpawnSpec, ShellKind)> {
    let kind = detect_shell(program);
    let launch = match prepare(kind, &run_dir.join("shell")) {
        Ok(l) => l,
        Err(e) => {
            // Never refuse to open a terminal over integration files: run the plain shell.
            tracing::warn!(error = %e, "shell integration unavailable; starting a plain shell");
            zenterm_shell_integration::ShellLaunch::default()
        }
    };
    let mut env = launch.env;
    env.push((ENV_BLOCK.into(), spec.block_id.to_string()));
    env.push((
        ENV_SOCK.into(),
        zenterm_config::paths::socket_path()
            .to_string_lossy()
            .into_owned(),
    ));
    Ok((
        SpawnSpec {
            program: program.to_owned(),
            args: launch.args,
            cwd: start_dir(spec),
            env,
            size: size.into(),
        },
        kind,
    ))
}

/// The default backend factory: the user's shell on a local PTY.
pub fn local_backend() -> BackendFactory {
    Arc::new(
        |spec: &BlockSpec, size: GridSize| -> io::Result<Box<dyn PtyBackend>> {
            if !spec.connection.is_local() {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "remote terminals need a connection backend (TermViewFactory::with_backend)",
                ));
            }
            let run_dir = zenterm_config::paths::runtime_dir();
            zenterm_config::paths::ensure_private_dir(&run_dir)?;
            let (spawn, shell) = spawn_spec(spec, size, &user_shell(), &run_dir)?;
            let pty = Pty::spawn(&spawn)?;
            Ok(Box::new(LocalPty { pty, shell }))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use zenterm_view_api::view_kind;

    #[test]
    fn spawn_spec_carries_integration_and_block_env() {
        let run = tempfile::tempdir().expect("tempdir");
        let spec = BlockSpec::new("blk-7".into(), view_kind::TERM).with_cwd("/definitely/missing");
        let size = GridSize {
            rows: 30,
            cols: 100,
            ..GridSize::default()
        };
        let (s, kind) = spawn_spec(&spec, size, "/bin/zsh", run.path()).expect("spec");
        assert_eq!(kind, ShellKind::Zsh);
        assert!(s.env.iter().any(|(k, v)| k == ENV_BLOCK && v == "blk-7"));
        assert!(
            s.env.iter().any(|(k, _)| k == "ZDOTDIR"),
            "zsh integration via ZDOTDIR"
        );
        assert!(s.cwd.is_dir(), "missing cwd falls back to an existing dir");
        assert_eq!((s.size.rows, s.size.cols), (30, 100));
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(run.path().join("shell"))
            .expect("dir")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700, "private run dir");
    }

    #[test]
    fn command_backend_runs_the_spec_command() {
        let run = tempfile::tempdir().expect("tempdir");
        let spec = BlockSpec::new("blk-9".into(), view_kind::TERM).with_cwd(run.path().to_string_lossy());
        let factory = command_backend(|s| {
            (s.block_id.as_str() == "blk-9")
                .then(|| vec!["/bin/sh".into(), "-c".into(), "printf cmd-ok".into()])
        });
        let mut b = factory(&spec, GridSize::default()).expect("spawn");
        let mut r = b.take_reader().expect("reader");
        let (mut out, mut buf) = (Vec::new(), [0u8; 256]);
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline && !String::from_utf8_lossy(&out).contains("cmd-ok") {
            match r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => out.extend_from_slice(&buf[..n]),
            }
        }
        assert!(String::from_utf8_lossy(&out).contains("cmd-ok"));
        assert!(
            spawn_command(&spec, &[], GridSize::default()).is_err(),
            "empty argv"
        );
        // Any terminal process can back a pane.
        let mut p = ProcessBackend::new(
            spawn_command(&spec, &["/bin/sh".into()], GridSize::default())
                .expect("sh")
                .pty,
            ShellKind::Bash,
        );
        assert_eq!(p.shell(), ShellKind::Bash);
        assert!(p.take_reader().is_some() && p.take_writer().is_some());
        p.kill();
    }

    #[test]
    fn local_pty_round_trip() {
        let run = tempfile::tempdir().expect("tempdir");
        let spec = BlockSpec::new("blk-8".into(), view_kind::TERM).with_cwd(run.path().to_string_lossy());
        let (mut s, _) = spawn_spec(&spec, GridSize::default(), "/bin/sh", run.path()).expect("spec");
        s.args = vec!["-c".into(), "printf zt-ok; pwd".into()];
        let pty = Pty::spawn(&s).expect("spawn");
        let mut b = LocalPty {
            pty,
            shell: ShellKind::Bash,
        };
        let mut r = b.take_reader().expect("reader");
        let mut out = Vec::new();
        let mut buf = [0u8; 256];
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline && !String::from_utf8_lossy(&out).contains("zt-ok") {
            match r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => out.extend_from_slice(&buf[..n]),
            }
        }
        assert!(String::from_utf8_lossy(&out).contains("zt-ok"));
        b.kill();
    }
}
