//! Writing the rc files and building the shell's argv/environment.

use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use crate::scripts::{self, ZSH_INTEGRATION_FILE, ZSH_WRAPPER_FILES};
use crate::{ShellKind, quote_arg, rc_file_text};

/// How to start an integrated shell: extra arguments (after the program) and
/// extra environment variables (on top of the inherited environment).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShellLaunch {
    /// Arguments to pass after the shell program.
    pub args: Vec<String>,
    /// Environment variables to set for the shell.
    pub env: Vec<(String, String)>,
}

/// Knobs for [`prepare_with`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrepareOptions {
    /// Start a login shell (`-l`, or the bash login-file emulation). macOS
    /// terminals conventionally start login shells; Linux ones do not.
    pub login: bool,
}

#[allow(clippy::derivable_impls)]
impl Default for PrepareOptions {
    fn default() -> Self {
        Self {
            login: cfg!(target_os = "macos"),
        }
    }
}

/// Environment variable carrying the user's original `ZDOTDIR` ("" = unset).
pub(crate) const ENV_USER_ZDOTDIR: &str = "ZENTERM_USER_ZDOTDIR";
/// Environment variable asking the bash rc file to emulate a login shell.
pub(crate) const ENV_BASH_LOGIN: &str = "ZENTERM_BASH_LOGIN";

/// Write the integration files for `shell` into `runtime_dir` and return how
/// to launch it, with the platform's default [`PrepareOptions`].
///
/// Files are owner-only (`0600`) inside owner-only (`0700`) directories:
/// `runtime_dir` itself is created (or tightened) to `0700` and must be a real
/// directory owned by the current user. Rewriting is atomic (temp file +
/// rename), so shells that are starting concurrently never read a torn file.
pub fn prepare(shell: ShellKind, runtime_dir: &Path) -> io::Result<ShellLaunch> {
    prepare_with(shell, runtime_dir, PrepareOptions::default())
}

/// [`prepare`] with explicit options.
pub fn prepare_with(shell: ShellKind, runtime_dir: &Path, opts: PrepareOptions) -> io::Result<ShellLaunch> {
    let mut env = vec![("TERM_PROGRAM".to_owned(), "zenterm".to_owned())];
    env.push((
        "TERM_PROGRAM_VERSION".to_owned(),
        env!("CARGO_PKG_VERSION").to_owned(),
    ));
    if matches!(shell, ShellKind::Other | ShellKind::Cmd) {
        return Ok(ShellLaunch {
            args: Vec::new(),
            env,
        });
    }
    ensure_private_dir(runtime_dir)?;
    let dir = runtime_dir.join(shell.name());
    ensure_private_dir(&dir)?;

    let mut args = Vec::new();
    match shell {
        ShellKind::Zsh => {
            for (name, text) in ZSH_WRAPPER_FILES {
                write_private(&dir.join(name), text)?;
            }
            write_private(&dir.join(ZSH_INTEGRATION_FILE), scripts::ZSH_INTEGRATION)?;
            if opts.login {
                args.push("-l".to_owned());
            }
            env.push(("ZDOTDIR".to_owned(), path_string(&dir)?));
            let user = std::env::var("ZDOTDIR").unwrap_or_default();
            env.push((ENV_USER_ZDOTDIR.to_owned(), user));
        }
        ShellKind::Bash => {
            let rc = dir.join("zenterm.bash");
            write_private(&rc, rc_file_text(shell))?;
            args.extend(["--rcfile".to_owned(), path_string(&rc)?, "-i".to_owned()]);
            env.push((
                ENV_BASH_LOGIN.to_owned(),
                if opts.login { "1" } else { "0" }.to_owned(),
            ));
        }
        ShellKind::Fish => {
            let rc = dir.join("zenterm.fish");
            write_private(&rc, rc_file_text(shell))?;
            if opts.login {
                args.push("-l".to_owned());
            }
            let source = format!("source {}", quote_arg(shell, &path_string(&rc)?));
            args.extend(["--init-command".to_owned(), source]);
        }
        ShellKind::Pwsh => {
            let rc = dir.join("zenterm.ps1");
            write_private(&rc, rc_file_text(shell))?;
            if opts.login && cfg!(unix) {
                // pwsh only honours -Login as the very first argument.
                args.push("-Login".to_owned());
            }
            let source = format!(". {}", quote_arg(shell, &path_string(&rc)?));
            args.extend(["-NoLogo".to_owned(), "-NoExit".to_owned()]);
            if cfg!(windows) {
                args.extend(["-ExecutionPolicy".to_owned(), "Bypass".to_owned()]);
            }
            args.extend(["-Command".to_owned(), source]);
        }
        ShellKind::Cmd | ShellKind::Other => {}
    }
    tracing::debug!(shell = shell.name(), dir = %dir.display(), "prepared shell integration");
    Ok(ShellLaunch { args, env })
}

fn path_string(p: &Path) -> io::Result<String> {
    p.to_str().map(str::to_owned).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("runtime path is not valid UTF-8: {}", p.display()),
        )
    })
}

/// Create `dir` if needed and make sure it is a real (non-symlink) directory,
/// owned by us, with mode `0700`.
fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        zenterm_secrets::fs_sec::ensure_private_dir(dir)
    }
    #[cfg(not(windows))]
    {
        match fs::symlink_metadata(dir) {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::create_dir_all(dir)?;
            }
            Err(e) => return Err(e),
        }
        let meta = fs::symlink_metadata(dir)?;
        if !meta.file_type().is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("not a directory (or a symlink): {}", dir.display()),
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            let me = rustix::process::geteuid().as_raw();
            if meta.uid() != me {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!("{} is owned by uid {}, not {me}", dir.display(), meta.uid()),
                ));
            }
            if meta.mode() & 0o777 != 0o700 {
                fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
            }
        }
        Ok(())
    }
}

/// Atomically write `text` to `path` as an owner-only (`0600`) file.
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    let tmp = temp_sibling(path);
    let result = (|| {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        // Close the file handle before renaming (required on Windows NTFS).
        drop(f);
        #[cfg(windows)]
        zenterm_secrets::fs_sec::set_private_file_permissions(&tmp)?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn temp_sibling(path: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!(".{name}.{}.{n}.tmp", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of<'a>(l: &'a ShellLaunch, k: &str) -> Option<&'a str> {
        l.env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
    }

    #[test]
    fn zsh_gets_a_zdotdir_wrapper() {
        let d = tempfile::tempdir().unwrap();
        let rt = d.path().join("rt");
        let l = prepare_with(ShellKind::Zsh, &rt, PrepareOptions { login: true }).unwrap();
        assert_eq!(l.args, ["-l"]);
        let zdot = PathBuf::from(env_of(&l, "ZDOTDIR").unwrap());
        assert_eq!(zdot, rt.join("zsh"));
        for f in [".zshenv", ".zprofile", ".zshrc", ".zlogin", ZSH_INTEGRATION_FILE] {
            assert!(zdot.join(f).is_file(), "{f}");
        }
        assert!(env_of(&l, ENV_USER_ZDOTDIR).is_some());
        assert_eq!(env_of(&l, "TERM_PROGRAM"), Some("zenterm"));
        let l = prepare_with(ShellKind::Zsh, &rt, PrepareOptions { login: false }).unwrap();
        assert!(l.args.is_empty());
    }

    #[test]
    fn bash_fish_pwsh_args() {
        let d = tempfile::tempdir().unwrap();
        let rt = d.path();
        let b = prepare_with(ShellKind::Bash, rt, PrepareOptions { login: false }).unwrap();
        assert_eq!(b.args[0], "--rcfile");
        assert_eq!(b.args[2], "-i");
        assert_eq!(
            fs::read_to_string(&b.args[1]).unwrap(),
            rc_file_text(ShellKind::Bash)
        );
        assert_eq!(env_of(&b, ENV_BASH_LOGIN), Some("0"));
        let b = prepare_with(ShellKind::Bash, rt, PrepareOptions { login: true }).unwrap();
        assert_eq!(env_of(&b, ENV_BASH_LOGIN), Some("1"));

        let f = prepare_with(ShellKind::Fish, rt, PrepareOptions { login: false }).unwrap();
        assert_eq!(f.args[0], "--init-command");
        assert!(f.args[1].starts_with("source '"));
        assert!(f.args[1].ends_with("zenterm.fish'"));

        let p = prepare_with(ShellKind::Pwsh, rt, PrepareOptions { login: false }).unwrap();
        if cfg!(windows) {
            assert_eq!(
                &p.args[..5],
                ["-NoLogo", "-NoExit", "-ExecutionPolicy", "Bypass", "-Command"]
            );
            assert!(p.args[5].starts_with(". '") && p.args[5].ends_with("zenterm.ps1'"));
        } else {
            assert_eq!(&p.args[..3], ["-NoLogo", "-NoExit", "-Command"]);
            assert!(p.args[3].starts_with(". '") && p.args[3].ends_with("zenterm.ps1'"));
            let p = prepare_with(ShellKind::Pwsh, rt, PrepareOptions { login: true }).unwrap();
            assert_eq!(p.args[0], "-Login");
        }
    }

    #[test]
    fn other_shells_get_no_files() {
        let d = tempfile::tempdir().unwrap();
        let rt = d.path().join("rt");
        let l = prepare(ShellKind::Other, &rt).unwrap();
        assert!(l.args.is_empty());
        assert!(!rt.exists());
    }

    #[cfg(unix)]
    #[test]
    fn files_are_owner_only_and_rewrites_are_idempotent() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let rt = d.path().join("rt");
        fs::create_dir(&rt).unwrap();
        fs::set_permissions(&rt, fs::Permissions::from_mode(0o755)).unwrap();
        for k in [ShellKind::Zsh, ShellKind::Bash, ShellKind::Fish, ShellKind::Pwsh] {
            prepare(k, &rt).unwrap();
            prepare(k, &rt).unwrap();
        }
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&rt), 0o700);
        let mut files = 0;
        for sub in fs::read_dir(&rt).unwrap() {
            let sub = sub.unwrap().path();
            assert_eq!(mode(&sub), 0o700, "{sub:?}");
            for f in fs::read_dir(&sub).unwrap() {
                let f = f.unwrap().path();
                assert!(!f.to_string_lossy().ends_with(".tmp"), "leftover {f:?}");
                assert_eq!(mode(&f), 0o600, "{f:?}");
                files += 1;
            }
        }
        assert_eq!(files, 5 + 1 + 1 + 1);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinked_runtime_dir() {
        let d = tempfile::tempdir().unwrap();
        let real = d.path().join("real");
        fs::create_dir(&real).unwrap();
        let link = d.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let e = prepare(ShellKind::Bash, &link).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
        // A planted symlink in place of an rc file is replaced, not followed.
        let victim = d.path().join("victim");
        fs::write(&victim, "keep").unwrap();
        let rt = d.path().join("rt");
        fs::create_dir_all(rt.join("bash")).unwrap();
        std::os::unix::fs::symlink(&victim, rt.join("bash/zenterm.bash")).unwrap();
        prepare(ShellKind::Bash, &rt).unwrap();
        assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
        assert!(
            !fs::symlink_metadata(rt.join("bash/zenterm.bash"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }
}
