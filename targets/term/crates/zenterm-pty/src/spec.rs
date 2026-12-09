//! Launch description types: [`PtySize`] and [`SpawnSpec`].

use std::io;
use std::path::PathBuf;

/// Terminal dimensions in character cells (and optionally pixels).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PtySize {
    /// Number of text rows.
    pub rows: u16,
    /// Number of text columns.
    pub cols: u16,
    /// Width of the whole grid in pixels (0 when unknown).
    pub pixel_width: u16,
    /// Height of the whole grid in pixels (0 when unknown).
    pub pixel_height: u16,
}

impl PtySize {
    /// A size with the given cell dimensions and unknown pixel dimensions.
    pub const fn cells(rows: u16, cols: u16) -> Self {
        Self {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        }
    }
}

impl Default for PtySize {
    fn default() -> Self {
        Self::cells(24, 80)
    }
}

impl From<PtySize> for portable_pty::PtySize {
    fn from(s: PtySize) -> Self {
        portable_pty::PtySize {
            rows: s.rows,
            cols: s.cols,
            pixel_width: s.pixel_width,
            pixel_height: s.pixel_height,
        }
    }
}

/// Everything needed to start a process on a new PTY.
#[derive(Clone, Debug)]
pub struct SpawnSpec {
    /// Program to run (absolute path, or a name resolved through `PATH`).
    pub program: String,
    /// Arguments, not including `argv[0]`.
    pub args: Vec<String>,
    /// Working directory; must exist and be a directory.
    pub cwd: PathBuf,
    /// Variables removed from the child environment after the terminal
    /// identification vars are added and before [`env`](Self::env) is applied
    /// (layered `unset` entries).
    pub env_remove: Vec<String>,
    /// Extra environment, applied last and in order, so a later entry wins
    /// (overrides inherited and terminal vars).
    pub env: Vec<(String, String)>,
    /// Initial terminal size.
    pub size: PtySize,
}

impl SpawnSpec {
    /// A spec running `program` with `args` in `cwd` at the default size.
    pub fn new(program: impl Into<String>, args: Vec<String>, cwd: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            args,
            cwd: cwd.into(),
            env_remove: Vec::new(),
            env: Vec::new(),
            size: PtySize::default(),
        }
    }

    /// A spec that runs `argv` inside the WSL distribution `distro`
    /// (`wsl.exe -d <distro> --exec <argv…>`, no shell interpolation), built by
    /// [`zenterm_conn::wsl_command`].
    ///
    /// # Errors
    /// `InvalidInput` for an invalid distro name, `Unsupported` off Windows.
    #[cfg(feature = "ssh")]
    pub fn wsl(distro: &str, argv: &[&str], cwd: impl Into<PathBuf>) -> io::Result<Self> {
        let cmd = zenterm_conn::wsl_command(distro, argv).map_err(|e| match e {
            zenterm_conn::ConnError::Unsupported(m) => io::Error::new(io::ErrorKind::Unsupported, m),
            other => io::Error::new(io::ErrorKind::InvalidInput, other.to_string()),
        })?;
        let lossy = |s: &std::ffi::OsStr| s.to_string_lossy().into_owned();
        Ok(Self::new(
            lossy(cmd.get_program()),
            cmd.get_args().map(lossy).collect(),
            cwd,
        ))
    }

    /// Build a safe argv-only Mosh launch spec via [`zenterm_conn::mosh_command`] (`V15` §3.2).
    #[cfg(feature = "ssh")]
    pub fn mosh(opts: &zenterm_conn::MoshOptions, cwd: impl Into<PathBuf>) -> io::Result<Self> {
        let bin = zenterm_conn::find_mosh_binary().map_err(|e| match e {
            zenterm_conn::ConnError::Unsupported(m) => io::Error::new(io::ErrorKind::NotFound, m),
            other => io::Error::other(other.to_string()),
        })?;
        let cmd = zenterm_conn::mosh_command(opts)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
        let args = cmd.into_iter().skip(1).collect();
        Ok(Self::new(bin.to_string_lossy().into_owned(), args, cwd))
    }

    /// Rejects specs that could never be spawned safely: a missing working
    /// directory, an empty or NUL-containing program, malformed env pairs or
    /// malformed `env_remove` names.
    pub(crate) fn validate(&self) -> io::Result<()> {
        if !self.cwd.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("working directory is not a directory: {}", self.cwd.display()),
            ));
        }
        if self.program.is_empty() || self.program.contains('\0') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid program name",
            ));
        }
        if self.args.iter().any(|a| a.contains('\0')) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "argument contains NUL",
            ));
        }
        if let Some(k) = self.env_remove.iter().find(|k| !valid_env_name(k)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid environment name to remove {k:?}"),
            ));
        }
        for (k, v) in &self.env {
            if !valid_env_name(k) || v.contains('\0') {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("invalid environment entry {k:?}"),
                ));
            }
        }
        Ok(())
    }
}

/// An environment variable name the OS can carry: non-empty, no `=` and no NUL.
fn valid_env_name(k: &str) -> bool {
    !k.is_empty() && !k.contains(['=', '\0'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_rejects_bad_input() {
        let d = tempfile::tempdir().unwrap();
        let ok = SpawnSpec::new("/bin/sh", vec![], d.path());
        ok.validate().unwrap();
        let mut s = ok.clone();
        s.cwd = d.path().join("missing");
        assert_eq!(s.validate().unwrap_err().kind(), io::ErrorKind::NotFound);
        let mut s = ok.clone();
        s.program = String::new();
        assert_eq!(s.validate().unwrap_err().kind(), io::ErrorKind::InvalidInput);
        let mut s = ok.clone();
        s.args.push("a\0b".into());
        assert_eq!(s.validate().unwrap_err().kind(), io::ErrorKind::InvalidInput);
        let mut s = ok.clone();
        s.env.push(("A=B".into(), "x".into()));
        assert_eq!(s.validate().unwrap_err().kind(), io::ErrorKind::InvalidInput);
        for bad in ["", "A=B", "A\0B"] {
            let mut s = ok.clone();
            s.env_remove.push(bad.into());
            assert_eq!(
                s.validate().unwrap_err().kind(),
                io::ErrorKind::InvalidInput,
                "{bad:?}"
            );
        }
        let mut s = ok;
        s.env_remove.push("HOME".into());
        s.validate().unwrap();
    }

    #[cfg(all(feature = "ssh", not(windows)))]
    #[test]
    fn wsl_is_unsupported_off_windows() {
        let e = SpawnSpec::wsl("Ubuntu", &["bash"], "/").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::Unsupported);
        let e = SpawnSpec::wsl("-bad", &["bash"], "/").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn default_size_is_80x24() {
        assert_eq!(PtySize::default(), PtySize::cells(24, 80));
    }
}
