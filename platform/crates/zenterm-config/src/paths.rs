//! Filesystem locations.
//!
//! Default layout (contract):
//!
//! | item      | default                          | with `ZENTERM_HOME=<h>` |
//! |-----------|----------------------------------|-------------------------|
//! | config    | `~/.config/zenterm`              | `<h>/config`            |
//! | data      | `~/.config/zenterm/data`         | `<h>/data`              |
//! | runtime   | `~/.config/zenterm/run` (`0700`) | `<h>/run`               |
//! | database  | `<data>/zenterm.db`              |                         |
//! | socket    | `$ZENTERM_SOCK` else `<run>/srv.sock` |                    |
//!
//! Environment variables are read on every call (never cached), so a process
//! may change them and child processes inherit consistent locations.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

/// Relocates the whole tree (tests, portable installs).
pub const ENV_HOME: &str = "ZENTERM_HOME";
/// Overrides the server socket path.
pub const ENV_SOCK: &str = "ZENTERM_SOCK";
/// `sun_path` is 104 bytes on macOS (108 on Linux); stay comfortably below.
pub const MAX_SOCKET_PATH_BYTES: usize = 100;
/// Socket file name inside the runtime dir.
pub const SOCKET_FILE: &str = "srv.sock";
/// Database file name inside the data dir.
pub const DB_FILE: &str = "zenterm.db";

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|v: &OsString| !v.is_empty())
        .map(PathBuf::from)
}

fn zenterm_home() -> Option<PathBuf> {
    env_path(ENV_HOME)
}

/// `~/.config/zenterm`, or `<ZENTERM_HOME>/config`.
pub fn config_dir() -> PathBuf {
    if let Some(h) = zenterm_home() {
        return h.join("config");
    }
    match dirs::home_dir() {
        Some(home) => home.join(".config").join("zenterm"),
        None => {
            tracing::warn!("no home directory; using a temporary config dir");
            std::env::temp_dir().join("zenterm")
        }
    }
}

/// `~/.config/zenterm/data`, or `<ZENTERM_HOME>/data`.
pub fn data_dir() -> PathBuf {
    match zenterm_home() {
        Some(h) => h.join("data"),
        None => config_dir().join("data"),
    }
}

/// `~/.config/zenterm/run`, or `<ZENTERM_HOME>/run`. Must be `0700`; see
/// [`ensure_private_dir`].
pub fn runtime_dir() -> PathBuf {
    match zenterm_home() {
        Some(h) => h.join("run"),
        None => config_dir().join("run"),
    }
}

/// `data_dir()/zenterm.db`.
pub fn db_path() -> PathBuf {
    data_dir().join(DB_FILE)
}

/// `$ZENTERM_SOCK`, else `runtime_dir()/srv.sock`.
///
/// If the default would exceed [`MAX_SOCKET_PATH_BYTES`] (very deep home), a
/// short, deterministic per-runtime-dir path under the temp dir is used instead
/// so client and server still agree.
pub fn socket_path() -> PathBuf {
    if let Some(p) = env_path(ENV_SOCK) {
        return p;
    }
    let run = runtime_dir();
    let preferred = run.join(SOCKET_FILE);
    if fits(&preferred) {
        return preferred;
    }
    let tag = format!("zt-{:016x}", fnv1a64(run.as_os_str().as_encoded_bytes()));
    let mut bases = Vec::with_capacity(3);
    #[cfg(unix)]
    if let Some(xdg) = env_path("XDG_RUNTIME_DIR").filter(|p| p.is_absolute()) {
        bases.push(xdg);
    }
    bases.push(std::env::temp_dir());
    #[cfg(unix)]
    bases.push(PathBuf::from("/tmp"));
    bases
        .into_iter()
        .map(|base| base.join(&tag).join(SOCKET_FILE))
        .find(|p| fits(p))
        .unwrap_or(preferred)
}

/// Creates `dir` (with parents) and enforces owner-only permissions (`0700` on Unix,
/// protected current-user DACL on Windows), rejecting symlink/reparse directories.
pub fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
        if let Ok(meta) = std::fs::symlink_metadata(dir) {
            if meta.file_type().is_symlink() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!("refusing symlink directory {}", dir.display()),
                ));
            }
        } else {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
        }
        let meta = std::fs::symlink_metadata(dir)?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} is not a regular directory", dir.display()),
            ));
        }
        let me = rustix::process::geteuid().as_raw();
        if meta.uid() != me {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("directory {} is owned by uid {}", dir.display(), meta.uid()),
            ));
        }
        if meta.permissions().mode() & 0o777 != 0o700 {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        zenterm_secrets::fs_sec::ensure_private_dir(dir)
    }
    #[cfg(not(any(unix, windows)))]
    {
        std::fs::create_dir_all(dir)
    }
}

fn fits(p: &Path) -> bool {
    p.as_os_str().len() < MAX_SOCKET_PATH_BYTES
}

/// Stable (toolchain-independent) 64-bit FNV-1a, so separately built client
/// and server binaries derive the same fallback socket path.
fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Re-runs `child` in a subprocess with the given env (edition 2024 makes
    /// `set_var` unsafe, and this crate forbids unsafe).
    fn in_child(test: &str, envs: &[(&str, &Path)]) {
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", test, "--nocapture"])
            .env("ZT_PATHS_CHILD", "1")
            .env_remove(ENV_HOME)
            .env_remove(ENV_SOCK);
        for (k, v) in envs {
            cmd.env(k, v);
        }
        assert!(cmd.status().unwrap().success(), "child {test} failed");
    }

    fn is_child() -> bool {
        std::env::var_os("ZT_PATHS_CHILD").is_some()
    }

    #[test]
    fn honors_zenterm_home() {
        let d = tempfile::tempdir().unwrap();
        in_child(
            "paths::tests::child_home",
            &[("ZT_EXPECT_HOME", d.path()), (ENV_HOME, d.path())],
        );
    }

    #[test]
    fn child_home() {
        if !is_child() {
            return;
        }
        let h = PathBuf::from(std::env::var_os("ZT_EXPECT_HOME").unwrap());
        assert_eq!(config_dir(), h.join("config"));
        assert_eq!(data_dir(), h.join("data"));
        assert_eq!(runtime_dir(), h.join("run"));
        assert_eq!(db_path(), h.join("data").join(DB_FILE));
        assert_eq!(socket_path(), h.join("run").join(SOCKET_FILE));
        assert!(socket_path().as_os_str().len() < MAX_SOCKET_PATH_BYTES);
    }

    #[test]
    fn honors_zenterm_sock() {
        let d = tempfile::tempdir().unwrap();
        let s = d.path().join("custom.sock");
        in_child(
            "paths::tests::child_sock",
            &[("ZT_EXPECT_SOCK", &s), (ENV_SOCK, &s)],
        );
    }

    #[test]
    fn child_sock() {
        if !is_child() {
            return;
        }
        let s = PathBuf::from(std::env::var_os("ZT_EXPECT_SOCK").unwrap());
        assert_eq!(socket_path(), s);
    }

    #[test]
    fn long_home_falls_back_to_short_socket() {
        let d = tempfile::tempdir().unwrap();
        let deep = d.path().join("x".repeat(120));
        in_child("paths::tests::child_long", &[(ENV_HOME, &deep)]);
    }

    #[test]
    fn child_long() {
        if !is_child() {
            return;
        }
        let s = socket_path();
        assert!(s.as_os_str().len() < MAX_SOCKET_PATH_BYTES, "{s:?}");
        assert_eq!(s, socket_path(), "deterministic");
    }

    #[test]
    fn defaults_live_under_dot_config() {
        if is_child() || std::env::var_os(ENV_HOME).is_some() {
            return;
        }
        if let Some(home) = dirs::home_dir() {
            assert_eq!(config_dir(), home.join(".config/zenterm"));
            assert_eq!(runtime_dir(), home.join(".config/zenterm/run"));
            assert_eq!(db_path(), home.join(".config/zenterm/data/zenterm.db"));
        }
    }

    #[test]
    fn private_dir_mode() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a/run");
        ensure_private_dir(&p).unwrap();
        assert!(p.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o700);
        }
    }

    #[test]
    fn fnv_is_stable() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    }
}
