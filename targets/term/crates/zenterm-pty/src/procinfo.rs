//! Process introspection: current working directory and command name.
//!
//! These back the "foreground process cwd" fallback used when a shell emits no
//! OSC 7, and the foreground-name badge (`vim`, `claude`, …).

use std::path::PathBuf;

/// Current working directory of process `pid`, or `None` if the process does
/// not exist, belongs to another user, or the platform is unsupported.
pub fn process_cwd(pid: u32) -> Option<PathBuf> {
    if pid == 0 {
        return None;
    }
    imp::cwd(pid)
}

/// Short command name of process `pid` (e.g. `"zsh"`, `"vim"`), or `None`.
pub fn process_name(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    imp::name(pid).filter(|n| !n.is_empty())
}

#[cfg(target_os = "macos")]
mod imp {
    use libproc::libproc::proc_pid::{PIDInfo, PidInfoFlavor, pidinfo};
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;

    /// `struct proc_vnodepathinfo` (`PROC_PIDVNODEPATHINFO`): vnode + path of
    /// the process's current and root directories. `libproc::pidinfo` sizes the
    /// kernel buffer from this type, so it must stay layout-identical to libc's.
    #[repr(transparent)]
    struct VnodePathInfo(libc::proc_vnodepathinfo);

    impl PIDInfo for VnodePathInfo {
        fn flavor() -> PidInfoFlavor {
            PidInfoFlavor::VNodePathInfo
        }
    }

    pub(super) fn cwd(pid: u32) -> Option<PathBuf> {
        let pid = i32::try_from(pid).ok()?;
        let info: VnodePathInfo = pidinfo(pid, 0).ok()?;
        let raw = &info.0.pvi_cdir.vip_path;
        // The path is a NUL-terminated C string inside a fixed MAXPATHLEN buffer.
        let bytes: Vec<u8> = raw
            .iter()
            .flatten()
            .map(|&c| c as u8)
            .take_while(|&b| b != 0)
            .collect();
        if bytes.is_empty() || bytes.len() == raw.iter().flatten().count() {
            return None; // empty, or unterminated (truncated / layout drift)
        }
        Some(PathBuf::from(OsStr::from_bytes(&bytes)))
    }

    pub(super) fn name(pid: u32) -> Option<String> {
        let pid = i32::try_from(pid).ok()?;
        libproc::libproc::proc_pid::name(pid).ok()
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::path::PathBuf;

    pub(super) fn cwd(pid: u32) -> Option<PathBuf> {
        std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
    }

    pub(super) fn name(pid: u32) -> Option<String> {
        let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
        Some(comm.trim_end_matches('\n').to_owned())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod imp {
    use std::path::PathBuf;

    pub(super) fn cwd(_pid: u32) -> Option<PathBuf> {
        None
    }

    pub(super) fn name(_pid: u32) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_cwd_matches_std() {
        let me = std::process::id();
        let got = process_cwd(me).expect("own cwd");
        assert_eq!(
            got.canonicalize().unwrap(),
            std::env::current_dir().unwrap().canonicalize().unwrap()
        );
    }

    #[test]
    fn child_name_and_cwd() {
        let d = tempfile::tempdir().unwrap();
        let mut c = std::process::Command::new("sleep")
            .arg("5")
            .current_dir(d.path())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(process_name(c.id()).as_deref(), Some("sleep"));
        assert_eq!(
            process_cwd(c.id()).map(|p| p.canonicalize().unwrap()),
            Some(d.path().canonicalize().unwrap())
        );
        c.kill().unwrap();
        c.wait().unwrap();
    }

    #[test]
    fn missing_process_is_none() {
        assert_eq!(process_cwd(0), None);
        assert_eq!(process_name(0), None);
        // pid_max is far below this on every supported OS.
        assert_eq!(process_cwd(0x3fff_fff0), None);
        assert_eq!(process_name(0x3fff_fff0), None);
    }
}
