//! The local backend: the user's login shell on a `zenterm-pty` PTY, launched with
//! zenterm shell integration (rc files written by `zenterm_shell_integration::prepare` into a
//! private `0700` run directory) so it reports OSC 7 / OSC 16162.
//!
//! Every local spawn (shell panes, `zt run` command blocks) carries the block's layered
//! GLOBAL / TAB / PAGE environment ([`layered_env`]). It is applied once, at spawn: a
//! running shell is never changed.
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zenterm_pty::{Pty, PtySize, SpawnSpec, TerminalProcess};
use zenterm_shell_integration::{ShellKind, detect_shell, prepare};
use zenterm_view_api::{BlockSpec, EnvOverride};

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

impl LocalPty {
    /// Spawn `spec` (built by [`spawn_spec`]) running a `shell`.
    pub fn spawn(spec: &SpawnSpec, shell: ShellKind) -> io::Result<Self> {
        Ok(Self {
            pty: Pty::spawn(spec)?,
            shell,
        })
    }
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
/// with the pane environment (layered env, `ZENTERM_BLOCK`, `ZENTERM_SOCK`).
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

#[cfg(windows)]
fn find_in_path(candidates: &[&str]) -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    for name in candidates {
        for dir in std::env::split_paths(&path_var) {
            let full = dir.join(name);
            if full.is_file() {
                return Some(full.to_string_lossy().into_owned());
            }
        }
    }
    None
}

/// The user's shell: `$SHELL` (when usable on Unix) or PowerShell / `COMSPEC` on Windows.
pub fn user_shell() -> String {
    #[cfg(windows)]
    {
        if let Some(found) = find_in_path(&["pwsh.exe", "powershell.exe"]) {
            return found;
        }
        if let Ok(comspec) = std::env::var("COMSPEC")
            && !comspec.is_empty()
        {
            return comspec;
        }
        "cmd.exe".to_owned()
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var("SHELL")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/bin/zsh".to_owned())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        if let Ok(shell) = std::env::var("SHELL")
            && !shell.is_empty()
        {
            let p = Path::new(&shell);
            if !p.is_absolute() || p.is_file() {
                return shell;
            }
        }
        if Path::new("/bin/bash").is_file() {
            "/bin/bash".to_owned()
        } else {
            "/bin/sh".to_owned()
        }
    }
}

/// The directory a pane starts in: the spec's cwd when it is an existing directory, else
/// the user's home directory, else the filesystem root (`C:\` on Windows, `/` on Unix).
pub(crate) fn start_dir(spec: &BlockSpec) -> PathBuf {
    spec.cwd
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| {
            if cfg!(windows) {
                PathBuf::from(r"C:\")
            } else {
                PathBuf::from("/")
            }
        })
}

/// The layered environment overrides that apply to a spawn of `spec`: `spec.env` minus
/// protected names ([`zenterm_config::env::is_protected`]) and minus entries the OS could not
/// carry (invalid names, NUL in a value), in order. Empty for every non-local connection:
/// local values (often tokens) never reach remote hosts.
pub fn layered_env(spec: &BlockSpec) -> Vec<EnvOverride> {
    if !spec.connection.is_local() {
        return Vec::new();
    }
    spec.env
        .iter()
        .filter(|o| {
            let (name, value) = match o {
                EnvOverride::Set(n, v) => (n, Some(v)),
                EnvOverride::Unset(n) => (n, None),
            };
            if zenterm_config::env::is_protected(name) {
                tracing::debug!(name = %name, "layered env: protected name dropped");
                false
            } else if !zenterm_config::env::is_valid_name(name) || value.is_some_and(|v| v.contains('\0')) {
                tracing::warn!(name = %name, "layered env: invalid entry dropped");
                false
            } else {
                true
            }
        })
        .cloned()
        .collect()
}

/// Splits `overrides` into the names to remove and the variables to set, last entry per name
/// winning; names in `reserved` (set later by the shell integration, which always wins) are
/// dropped with a debug log.
fn split_overrides(
    overrides: Vec<EnvOverride>,
    reserved: &[(String, String)],
) -> (Vec<String>, Vec<(String, String)>) {
    let (mut remove, mut set) = (Vec::<String>::new(), Vec::<(String, String)>::new());
    for o in overrides {
        let name = match &o {
            EnvOverride::Set(n, _) | EnvOverride::Unset(n) => n,
        };
        if reserved.iter().any(|(k, _)| k == name) {
            tracing::debug!(name = %name, "layered env collides with shell integration; integration wins");
            continue;
        }
        remove.retain(|k| k != name);
        set.retain(|(k, _)| k != name);
        match o {
            EnvOverride::Set(n, v) => set.push((n, v)),
            EnvOverride::Unset(n) => remove.push(n),
        }
    }
    (remove, set)
}

/// Build the spawn spec for `spec` (integration rc files go under `run_dir/shell`).
///
/// Environment order: the layered overrides ([`layered_env`]: unsets go to `env_remove`, sets
/// come first in `env`), then the shell-integration env, then `ZENTERM_BLOCK` /
/// `ZENTERM_SOCK`, so integration and zenterm variables always win.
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
    let (env_remove, mut env) = split_overrides(layered_env(spec), &launch.env);
    env.extend(launch.env);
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
            env_remove,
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
    #[cfg(unix)]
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
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(run.path().join("shell"))
                .expect("dir")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o700, "private run dir");
        }
    }

    fn set(k: &str, v: &str) -> EnvOverride {
        EnvOverride::Set(k.into(), v.into())
    }

    #[test]
    fn layered_env_drops_protected_invalid_and_remote() {
        let spec = BlockSpec::new("blk-1".into(), view_kind::TERM).with_env(vec![
            set("A", "1"),
            set("TERM_PROGRAM", "x"),
            EnvOverride::Unset("ZENTERM_SOCK".into()),
            set("BAD=NAME", "x"),
            set("NUL", "a\0b"),
            EnvOverride::Unset("B".into()),
        ]);
        assert_eq!(
            layered_env(&spec),
            vec![set("A", "1"), EnvOverride::Unset("B".into())]
        );
        let mut remote = spec;
        remote.connection = zenterm_view_api::ConnectionRef::Ssh {
            host: "h.invalid".into(),
            user: None,
            port: None,
        };
        assert!(layered_env(&remote).is_empty());
    }

    #[test]
    fn overrides_split_last_wins_and_integration_reserved() {
        let reserved = vec![("ZDOTDIR".to_owned(), "/run".to_owned())];
        let (remove, env) = split_overrides(
            vec![
                set("A", "1"),
                EnvOverride::Unset("A".into()),
                EnvOverride::Unset("B".into()),
                set("B", "2"),
                set("ZDOTDIR", "/mine"),
                EnvOverride::Unset("C".into()),
            ],
            &reserved,
        );
        assert_eq!(remove, vec!["A".to_owned(), "C".to_owned()]);
        assert_eq!(env, vec![("B".to_owned(), "2".to_owned())]);
    }

    #[test]
    fn spawn_spec_puts_layers_first() {
        let run = tempfile::tempdir().expect("tempdir");
        let spec = BlockSpec::new("blk-3".into(), view_kind::TERM)
            .with_env(vec![set("LAYER", "v"), EnvOverride::Unset("HOME".into())]);
        let (s, _) = spawn_spec(&spec, GridSize::default(), "/bin/zsh", run.path()).expect("spec");
        assert_eq!(s.env_remove, vec!["HOME".to_owned()]);
        assert_eq!(s.env.first(), Some(&("LAYER".to_owned(), "v".to_owned())));
        assert_eq!(s.env.last().map(|(k, _)| k.as_str()), Some(ENV_SOCK));
    }

    #[cfg(unix)]
    #[test]
    fn command_blocks_get_the_layered_env() {
        let run = tempfile::tempdir().expect("tempdir");
        let spec = BlockSpec::new("blk-4".into(), view_kind::TERM)
            .with_cwd(run.path().to_string_lossy())
            .with_env(vec![set("ZT_CMD_LAYER", "layered")]);
        let argv = [
            "/bin/sh".into(),
            "-c".into(),
            "printf \"got=$ZT_CMD_LAYER.\"".into(),
        ];
        let mut b = spawn_command(&spec, &argv, GridSize::default()).expect("spawn");
        let mut r = b.take_reader().expect("reader");
        let (mut out, mut buf) = (Vec::new(), [0u8; 256]);
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline && !String::from_utf8_lossy(&out).contains("got=layered.") {
            match r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => out.extend_from_slice(&buf[..n]),
            }
        }
        assert!(String::from_utf8_lossy(&out).contains("got=layered."));
        b.kill();
    }

    #[cfg(unix)]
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

    #[cfg(unix)]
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
