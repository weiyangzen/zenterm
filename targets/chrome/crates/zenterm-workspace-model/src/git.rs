//! Argv-only, bounded git invocation (L2-10, L2-11, Z-7).
//!
//! * git is always `Command::new("git")` with `-C <dir>` and an argv slice — never a shell,
//!   and every path is passed after `--` where git accepts it;
//! * the child environment is cleared and only an allowlist is re-added, plus
//!   `GIT_TERMINAL_PROMPT=0`, `GIT_CONFIG_NOSYSTEM=1` and `GIT_CONFIG_GLOBAL=/dev/null`
//!   (no credential prompts, no hostile system/global aliases or hooks paths);
//! * the child runs in its own process group with stdin closed, stdout/stderr are
//!   drained concurrently and capped at [`GIT_OUTPUT_CAP`], and a [`GIT_TIMEOUT`]
//!   deadline kills it. A timeout is reported as "may need reconciliation", never success.
use std::ffi::OsStr;
use std::io::{self, Read};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Deadline for one git invocation.
pub const GIT_TIMEOUT: Duration = Duration::from_secs(15);
/// Maximum bytes captured from each of stdout / stderr.
pub const GIT_OUTPUT_CAP: usize = 256 * 1024;

/// Environment variables passed through to git (everything else is cleared).
#[cfg(not(windows))]
const ENV_ALLOWLIST: &[&str] = &["PATH", "HOME", "USER", "LOGNAME", "TMPDIR"];

/// Environment variables passed through to git on Windows (everything else is cleared).
#[cfg(windows)]
const ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "TMPDIR",
    "SYSTEMROOT",
    "SystemRoot",
    "WINDIR",
    "USERPROFILE",
    "TEMP",
    "TMP",
    "PATHEXT",
    "COMSPEC",
    "APPDATA",
    "LOCALAPPDATA",
    "HOMEDRIVE",
    "HOMEPATH",
    "PROGRAMFILES",
    "ProgramFiles",
];

/// A git invocation failure.
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    /// git could not be started.
    #[error("could not run git {op}: {source}")]
    Spawn {
        /// Operation label.
        op: &'static str,
        /// Underlying error.
        #[source]
        source: io::Error,
    },
    /// The deadline expired; the child was killed.
    #[error("git {op} timed out; the outcome may need reconciliation")]
    Timeout {
        /// Operation label.
        op: &'static str,
    },
    /// The child flooded stdout or stderr past [`GIT_OUTPUT_CAP`]; it was killed.
    #[error("git {op} produced too much output")]
    OutputTooLarge {
        /// Operation label.
        op: &'static str,
    },
    /// The output was not valid UTF-8.
    #[error("git {op} produced non-UTF-8 output")]
    NonUtf8 {
        /// Operation label.
        op: &'static str,
    },
    /// git exited unsuccessfully.
    #[error("git {op} failed (exit {code:?}): {stderr}")]
    Failed {
        /// Operation label.
        op: &'static str,
        /// Exit code (`None` if killed by a signal).
        code: Option<i32>,
        /// Trimmed stderr.
        stderr: String,
    },
}

/// Captured result of a finished child.
#[derive(Debug)]
pub(crate) struct Output {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    fn into_success(self, op: &'static str) -> Result<Output, GitError> {
        if self.code == Some(0) {
            Ok(self)
        } else {
            Err(GitError::Failed {
                op,
                code: self.code,
                stderr: self.stderr.trim().to_owned(),
            })
        }
    }
}

type Drain = JoinHandle<io::Result<Vec<u8>>>;

/// Read up to the cap, flag overflow, then keep draining so the child never blocks on a full pipe.
fn drain(mut r: impl Read + Send + 'static, over: Arc<AtomicBool>) -> Drain {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        (&mut r).take(GIT_OUTPUT_CAP as u64 + 1).read_to_end(&mut buf)?;
        if buf.len() > GIT_OUTPUT_CAP {
            over.store(true, Ordering::Release);
            buf.truncate(GIT_OUTPUT_CAP);
            io::copy(&mut r, &mut io::sink())?;
        }
        Ok(buf)
    })
}

fn join_utf8(h: Drain, op: &'static str) -> Result<String, GitError> {
    let bytes = h
        .join()
        .map_err(|_| GitError::Spawn {
            op,
            source: io::Error::other("output reader panicked"),
        })?
        .map_err(|source| GitError::Spawn { op, source })?;
    String::from_utf8(bytes).map_err(|_| GitError::NonUtf8 { op })
}

/// Run a prepared command with the bounds described in the module docs.
pub(crate) fn run_bounded(mut cmd: Command, op: &'static str, timeout: Duration) -> Result<Output, GitError> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    {
        // CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW
        const DETACHED_FLAGS: u32 = 0x0000_0200 | 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, DETACHED_FLAGS);
    }
    let mut child = cmd.spawn().map_err(|source| GitError::Spawn { op, source })?;
    let over = Arc::new(AtomicBool::new(false));
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(GitError::Spawn {
            op,
            source: io::Error::other("missing stdio pipes"),
        });
    };
    let (out, err) = (drain(out, over.clone()), drain(err, over.clone()));
    let deadline = Instant::now() + timeout;
    let mut nap = Duration::from_millis(1);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(source) => return Err(GitError::Spawn { op, source }),
        }
        let flooded = over.load(Ordering::Acquire);
        if flooded || Instant::now() >= deadline {
            // Reader threads are detached: they finish once the pipes close.
            let _ = child.kill();
            let _ = child.wait();
            tracing::warn!(op, flooded, "git child killed");
            return Err(if flooded {
                GitError::OutputTooLarge { op }
            } else {
                GitError::Timeout { op }
            });
        }
        std::thread::sleep(nap);
        nap = (nap * 2).min(Duration::from_millis(20));
    };
    let stdout = join_utf8(out, op)?;
    let stderr = join_utf8(err, op)?;
    if over.load(Ordering::Acquire) {
        return Err(GitError::OutputTooLarge { op });
    }
    Ok(Output {
        code: status.code(),
        stdout,
        stderr,
    })
}

/// `git -C <dir> <args…>` with a hardened environment.
fn git(dir: &Path, op: &'static str, args: &[&OsStr]) -> Result<Output, GitError> {
    let mut cmd = Command::new("git");
    cmd.env_clear();
    for key in ENV_ALLOWLIST {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("LC_ALL", "C")
        .arg("-C")
        .arg(dir)
        .args(args);
    run_bounded(cmd, op, GIT_TIMEOUT)
}

fn os(s: &str) -> &OsStr {
    OsStr::new(s)
}

/// `git check-ref-format --branch <name>`: `true` if git accepts `name` as a branch name.
pub(crate) fn branch_name_ok(root: &Path, name: &str) -> Result<bool, GitError> {
    let out = git(
        root,
        "check-ref-format",
        &[os("check-ref-format"), os("--branch"), os(name)],
    )?;
    Ok(out.code == Some(0))
}

/// `true` if `refs/heads/<name>` exists in the repository at `root`.
pub(crate) fn branch_exists(root: &Path, name: &str) -> Result<bool, GitError> {
    let full = format!("refs/heads/{name}");
    let out = git(
        root,
        "show-ref",
        &[os("show-ref"), os("--verify"), os("--quiet"), os(&full)],
    )?;
    match out.code {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => out.into_success("show-ref").map(|_| false),
    }
}

/// Create a worktree at `path`: on a new branch `name`, or attached to the existing branch.
pub(crate) fn worktree_add(root: &Path, path: &Path, name: &str, existing: bool) -> Result<(), GitError> {
    let args: &[&OsStr] = if existing {
        &[os("worktree"), os("add"), os("--"), path.as_os_str(), os(name)]
    } else {
        &[
            os("worktree"),
            os("add"),
            os("-b"),
            os(name),
            os("--"),
            path.as_os_str(),
        ]
    };
    git(root, "worktree add", args)?
        .into_success("worktree add")
        .map(drop)
}

/// `git worktree remove [--force] -- <path>`.
pub(crate) fn worktree_remove(root: &Path, path: &Path, force: bool) -> Result<(), GitError> {
    let args: &[&OsStr] = if force {
        &[
            os("worktree"),
            os("remove"),
            os("--force"),
            os("--"),
            path.as_os_str(),
        ]
    } else {
        &[os("worktree"), os("remove"), os("--"), path.as_os_str()]
    };
    git(root, "worktree remove", args)?
        .into_success("worktree remove")
        .map(drop)
}

/// `git worktree prune` (forget worktrees whose directories were deleted).
pub(crate) fn worktree_prune(root: &Path) -> Result<(), GitError> {
    git(root, "worktree prune", &[os("worktree"), os("prune")])?
        .into_success("worktree prune")
        .map(drop)
}

/// Paths of all worktrees registered with the repository at `root`.
pub(crate) fn registered_worktrees(root: &Path) -> Result<Vec<PathBuf>, GitError> {
    let out = git(
        root,
        "worktree list",
        &[os("worktree"), os("list"), os("--porcelain")],
    )?
    .into_success("worktree list")?;
    Ok(out
        .stdout
        .lines()
        .filter_map(|l| l.strip_prefix("worktree "))
        .map(PathBuf::from)
        .collect())
}

/// Number of changed, untracked or ignored entries in the worktree at `dir` (L2-13).
pub(crate) fn dirty_count(dir: &Path) -> Result<usize, GitError> {
    let out = git(
        dir,
        "status",
        &[
            os("status"),
            os("--porcelain"),
            os("--untracked-files=all"),
            os("--ignored"),
        ],
    )?
    .into_success("status")?;
    Ok(out.stdout.lines().filter(|l| !l.trim().is_empty()).count())
}

/// The branch checked out at `dir`, read from git (Z-9): `name`, or `<short-sha> (detached)`.
pub(crate) fn current_branch(dir: &Path) -> Result<String, GitError> {
    let sym = git(
        dir,
        "symbolic-ref",
        &[os("symbolic-ref"), os("--quiet"), os("--short"), os("HEAD")],
    )?;
    if sym.code == Some(0) {
        return Ok(sym.stdout.trim().to_owned());
    }
    let sha =
        git(dir, "rev-parse", &[os("rev-parse"), os("--short"), os("HEAD")])?.into_success("rev-parse")?;
    Ok(format!("{} (detached)", sha.stdout.trim()))
}

/// Add `/<entry>/` to the repository's `info/exclude` so the managed worktree directory
/// never shows up as untracked in the main checkout. Idempotent.
pub(crate) fn ensure_excluded(root: &Path, entry: &str) -> Result<(), GitError> {
    let out =
        git(root, "rev-parse", &[os("rev-parse"), os("--git-common-dir")])?.into_success("rev-parse")?;
    let common = PathBuf::from(out.stdout.trim());
    let common = if common.is_absolute() {
        common
    } else {
        root.join(common)
    };
    let info = common.join("info");
    let exclude = info.join("exclude");
    let line = format!("/{entry}/");
    let io_err = |source| GitError::Spawn {
        op: "info/exclude",
        source,
    };
    let current = match std::fs::read_to_string(&exclude) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(io_err(e)),
    };
    if current.lines().any(|l| l.trim() == line) {
        return Ok(());
    }
    std::fs::create_dir_all(&info).map_err(io_err)?;
    let mut next = current;
    if !next.is_empty() && !next.ends_with('\n') {
        next.push('\n');
    }
    next.push_str(&line);
    next.push('\n');
    std::fs::write(&exclude, next).map_err(io_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn timeout_kills_the_child() {
        let mut cmd = Command::new("sleep");
        cmd.arg("5");
        let t = Instant::now();
        let r = run_bounded(cmd, "sleep", Duration::from_millis(100));
        assert!(matches!(r, Err(GitError::Timeout { op: "sleep" })), "{r:?}");
        assert!(t.elapsed() < Duration::from_secs(3));
    }

    #[cfg(unix)]
    #[test]
    fn output_flood_is_capped_and_killed() {
        let cmd = Command::new("yes");
        let r = run_bounded(cmd, "yes", Duration::from_secs(10));
        assert!(matches!(r, Err(GitError::OutputTooLarge { op: "yes" })), "{r:?}");
    }

    #[cfg(unix)]
    #[test]
    fn exit_codes_and_output_are_captured() {
        let mut cmd = Command::new("git");
        cmd.arg("--version");
        let out = run_bounded(cmd, "version", GIT_TIMEOUT).unwrap();
        assert_eq!(out.code, Some(0));
        assert!(out.stdout.starts_with("git version"));
        let bad = git(Path::new("/"), "nope", &[os("definitely-not-a-git-command")]).unwrap();
        assert!(matches!(
            bad.into_success("nope"),
            Err(GitError::Failed { op: "nope", .. })
        ));
    }

    #[test]
    fn missing_binary_is_a_spawn_error() {
        let cmd = Command::new("/nonexistent/zt-git");
        assert!(matches!(
            run_bounded(cmd, "x", GIT_TIMEOUT),
            Err(GitError::Spawn { op: "x", .. })
        ));
    }
}
