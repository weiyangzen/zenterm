//! `zt rcfiles`: print or install the shell-integration scripts.
//!
//! The scripts are compiled into the binary, so a static `zt` uploaded to a
//! remote host can self-install them without any network fetch. Install
//! target: `$XDG_DATA_HOME/zenterm/shell/` (default `~/.local/share/...`), a
//! `0700` directory holding `0644` files written atomically; any failure exits
//! non-zero so `zenterm-conn` can detect a broken remote install.

#[cfg(any(unix, test))]
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::json;

use super::Command;
use crate::cli::{Flag, Matches, Spec};
use crate::error::{CliError, Result};
use crate::fsops;
use crate::output::{self, sanitize};
use crate::shellint;
use crate::transport::Ctx;

pub const RCFILES: Command = Command {
    name: "rcfiles",
    summary: "print or install the shell-integration scripts (zsh, bash, fish, pwsh)",
    help: "Usage: zt rcfiles --shell <zsh|bash|fish|pwsh>   print one script\n       \
           zt rcfiles [--dir <dir>]                    install all scripts\n\n\
           Installs into $XDG_DATA_HOME/zenterm/shell (default ~/.local/share/zenterm/shell)\n\
           unless --dir is given.\n\n  \
           -s, --shell <name>  print the script for this shell to stdout\n      \
           --dir <dir>     install directory\n",
    spec: Spec::new(&[Flag::value("shell", Some('s')), Flag::value("dir", None)]),
    run: rcfiles,
    hidden: false,
};

fn script(name: &str) -> Result<(&'static str, &'static str)> {
    shellint::rc_text(name).ok_or_else(|| {
        CliError::Invalid(format!(
            "rcfiles: no integration script for shell {:?} (supported: {})",
            sanitize(name),
            shellint::SHELLS.join(", ")
        ))
    })
}

/// `$XDG_DATA_HOME/zenterm/shell`, else `~/.local/share/zenterm/shell`.
fn default_dir() -> Result<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if let Some(d) = env("XDG_DATA_HOME").filter(|p| p.is_absolute()) {
        d
    } else if let Some(home) = env("HOME") {
        home.join(".local/share")
    } else {
        #[cfg(windows)]
        {
            env("LOCALAPPDATA")
                .or_else(|| env("USERPROFILE").map(|h| h.join("AppData").join("Local")))
                .or_else(dirs::data_local_dir)
                .ok_or_else(|| {
                    CliError::Invalid("rcfiles: LOCALAPPDATA/USERPROFILE is not set; pass --dir".into())
                })?
        }
        #[cfg(not(windows))]
        {
            return Err(CliError::Invalid("rcfiles: HOME is not set; pass --dir".into()));
        }
    };
    Ok(base.join("zenterm").join("shell"))
}

/// Writes every script into `dir`; returns the installed paths.
fn install(dir: &Path) -> Result<Vec<PathBuf>> {
    zenterm_config::paths::ensure_private_dir(dir)
        .map_err(|e| CliError::io(format!("create {}", dir.display()), e))?;
    let mut written = Vec::new();
    for name in shellint::SHELLS {
        let (canonical, text) = script(name)?;
        let path = dir.join(shellint::file_name(canonical));
        fsops::atomic_write(&path, &mut text.as_bytes())
            .and_then(|_| {
                #[cfg(unix)]
                fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
                Ok(())
            })
            .map_err(|e| CliError::io(format!("write {}", path.display()), e))?;
        written.push(path);
    }
    Ok(written)
}

fn rcfiles(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(0, "rcfiles")?;
    if let Some(shell) = m.value("shell") {
        if m.value("dir").is_some() {
            return Err(CliError::Usage("rcfiles: --shell prints; omit --dir".into()));
        }
        let (canonical, text) = script(shell)?;
        if ctx.json {
            return output::json(&json!({ "shell": canonical, "script": text }));
        }
        return output::out(text);
    }
    let dir = match m.value("dir") {
        Some(d) => PathBuf::from(d),
        None => default_dir()?,
    };
    let written = install(&dir)?;
    if ctx.json {
        let paths: Vec<String> = written.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        return output::json(&json!({ "ok": true, "dir": dir.to_string_lossy(), "files": paths }));
    }
    let text: String = written
        .iter()
        .map(|p| format!("installed {}\n", sanitize(&p.to_string_lossy())))
        .collect();
    output::out(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names() {
        assert_eq!(shellint::file_name("zsh"), "zenterm.zsh");
        assert_eq!(shellint::file_name("pwsh"), "zenterm.ps1");
    }

    #[test]
    fn unknown_shell_is_rejected() {
        let e = script("tcsh").expect_err("tcsh");
        assert!(e.to_string().contains("zsh"));
    }

    #[test]
    fn install_writes_all_scripts_with_safe_modes() {
        let d = tempfile::tempdir().expect("tmp");
        let dir = d.path().join("zenterm/shell");
        let written = install(&dir).expect("install");
        assert_eq!(written.len(), shellint::SHELLS.len());
        #[cfg(unix)]
        let mode = |p: &Path| fs::metadata(p).expect("md").permissions().mode() & 0o777;
        #[cfg(unix)]
        assert_eq!(mode(&dir), 0o700);
        for p in &written {
            #[cfg(unix)]
            assert_eq!(mode(p), 0o644, "{}", p.display());
            assert!(fs::read_to_string(p).expect("read").contains("16162"));
        }
        // Re-install is idempotent and leaves no temp files behind.
        install(&dir).expect("reinstall");
        assert_eq!(fs::read_dir(&dir).expect("ls").count(), shellint::SHELLS.len());
    }
}
