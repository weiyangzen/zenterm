//! Argv-only `mosh` roaming shell launcher (`V15` §3.1, `DEC-14`).
//!
//! Zero shell interpolation; strict option-injection validation matching `zenterm-conn`.
use crate::error::ConnError;
use std::path::PathBuf;

/// Parameters for launching a Mosh session via local `mosh`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoshOptions {
    pub user: Option<String>,
    pub host: String,
    pub ssh_port: Option<u16>,
    pub udp_port: Option<u16>,
    pub identity_file: Option<PathBuf>,
}

fn valid_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && !s.starts_with('-')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// Locate `mosh` on `PATH`, returning an actionable install hint if absent.
pub fn find_mosh_binary() -> Result<PathBuf, ConnError> {
    let path_env = std::env::var_os("PATH").unwrap_or_default();
    let suffix = std::env::consts::EXE_SUFFIX;
    let primary_name = format!("mosh{suffix}");
    for dir in std::env::split_paths(&path_env) {
        let primary = dir.join(&primary_name);
        if primary.is_file() {
            return Ok(primary);
        }
        if !suffix.is_empty() {
            let fallback = dir.join("mosh");
            if fallback.is_file() {
                return Ok(fallback);
            }
        }
    }
    Err(ConnError::Unsupported(
        "mosh is not installed on PATH (install via `brew install mosh` on macOS, `apt install mosh` on Linux, or run inside WSL2 on Windows)".into(),
    ))
}

/// Build an argv-only `mosh` command vector (zero shell interpolation, strict validation).
pub fn mosh_command(opts: &MoshOptions) -> Result<Vec<String>, ConnError> {
    if !valid_token(&opts.host) {
        return Err(ConnError::InvalidTarget("invalid mosh hostname".into()));
    }
    if let Some(u) = &opts.user
        && !valid_token(u)
    {
        return Err(ConnError::InvalidTarget("invalid mosh user".into()));
    }
    let mut argv = vec!["mosh".to_string()];
    if let Some(p) = opts.udp_port
        && p != 0
    {
        argv.push(format!("--port={p}"));
    }
    let mut ssh_parts = vec!["ssh".to_string()];
    if let Some(sp) = opts.ssh_port
        && sp != 0
        && sp != 22
    {
        ssh_parts.push("-p".into());
        ssh_parts.push(sp.to_string());
    }
    if let Some(id) = &opts.identity_file {
        let s = id.to_string_lossy();
        if s.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(ConnError::InvalidTarget(
                "unsafe identity_file path for mosh".into(),
            ));
        }
        ssh_parts.push("-i".into());
        ssh_parts.push(s.into_owned());
    }
    if ssh_parts.len() > 1 {
        argv.push(format!("--ssh={}", ssh_parts.join(" ")));
    }
    argv.push("--".into());
    match &opts.user {
        Some(u) => argv.push(format!("{u}@{}", opts.host)),
        None => argv.push(opts.host.clone()),
    }
    Ok(argv)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_safe_argv_and_rejects_injection() {
        let ok = mosh_command(&MoshOptions {
            user: Some("ops".into()),
            host: "edge-1.lan".into(),
            ssh_port: Some(2222),
            udp_port: Some(60005),
            identity_file: None,
        })
        .unwrap();
        assert_eq!(
            ok,
            vec![
                "mosh",
                "--port=60005",
                "--ssh=ssh -p 2222",
                "--",
                "ops@edge-1.lan"
            ]
        );

        assert!(
            mosh_command(&MoshOptions {
                user: None,
                host: "-oProxyCommand=evil".into(),
                ssh_port: None,
                udp_port: None,
                identity_file: None,
            })
            .is_err()
        );
    }
}
