//! WSL2 bridge (Windows Tier-2). On other platforms every entry point returns
//! [`ConnError::Unsupported`].

use crate::error::ConnError;
use std::process::Command;

/// Validate a WSL distribution name (no option injection, no separators).
fn valid_distro(d: &str) -> bool {
    !d.is_empty()
        && d.len() <= 64
        && !d.starts_with('-')
        && d.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// Build a `wsl.exe -d <distro> --exec <argv...>` command (no shell interpolation).
pub fn wsl_command(distro: &str, argv: &[&str]) -> Result<Command, ConnError> {
    if !valid_distro(distro) {
        return Err(ConnError::InvalidTarget(format!("wsl distro {distro:?}")));
    }
    if !cfg!(windows) {
        return Err(ConnError::Unsupported("WSL is only available on Windows".into()));
    }
    let mut cmd = Command::new("wsl.exe");
    cmd.arg("-d").arg(distro).arg("--exec").args(argv);
    Ok(cmd)
}

/// List installed WSL distributions.
pub fn wsl_list_distros() -> Result<Vec<String>, ConnError> {
    if !cfg!(windows) {
        return Err(ConnError::Unsupported("WSL is only available on Windows".into()));
    }
    let mut cmd = Command::new("wsl.exe");
    cmd.args(["--list", "--quiet"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: prevent flashing a console host window.
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(std::io::Error::other(format!(
            "wsl.exe --list --quiet exited with status {}",
            out.status
        ))
        .into());
    }
    // wsl.exe prints UTF-16LE (frequently prefixed with BOM U+FEFF).
    let units: Vec<u16> = out
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[a, b]| u16::from_le_bytes([a, b]))
        .collect();
    let units = units.strip_prefix(&[0xFEFF]).unwrap_or(&units);
    Ok(String::from_utf16_lossy(units)
        .lines()
        .map(|l| l.trim().trim_matches('\0').to_owned())
        .filter(|l| !l.is_empty())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distro_validation() {
        assert!(valid_distro("Ubuntu-22.04"));
        assert!(!valid_distro("-d"));
        assert!(!valid_distro("a b"));
        assert!(matches!(
            wsl_command("--evil", &[]),
            Err(ConnError::InvalidTarget(_))
        ));
    }

    #[cfg(not(windows))]
    #[test]
    fn unsupported_off_windows() {
        assert!(matches!(
            wsl_command("Ubuntu", &["ls"]),
            Err(ConnError::Unsupported(_))
        ));
        assert!(matches!(wsl_list_distros(), Err(ConnError::Unsupported(_))));
    }
}
