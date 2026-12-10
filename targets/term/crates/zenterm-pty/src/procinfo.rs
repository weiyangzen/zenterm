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
        let trimmed = comm.trim_end_matches('\n');
        // Kernel TASK_COMM_LEN is 16 including NUL, so 15-byte names may be truncated.
        if trimmed.len() == 15
            && let Ok(cmdline) = std::fs::read(format!("/proc/{pid}/cmdline"))
            && let Some(argv0) = cmdline.split(|&b| b == 0).next()
            && !argv0.is_empty()
        {
            let full = String::from_utf8_lossy(argv0);
            let base = full.rsplit('/').next().unwrap_or(full.as_ref());
            if !base.is_empty() {
                return Some(base.to_owned());
            }
        }
        Some(trimmed.to_owned())
    }
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod imp {
    use std::io;
    use std::path::PathBuf;
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, HANDLE};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };

    struct ProcessHandle(HANDLE);
    impl Drop for ProcessHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: self.0 is an owned process handle returned by OpenProcess.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    pub(super) fn cwd(_pid: u32) -> Option<PathBuf> {
        // OSC 7 / 16162 is authoritative for working directories on Windows.
        None
    }

    pub(super) fn name(pid: u32) -> Option<String> {
        // SAFETY: OpenProcess returns null on error or an owned handle closed by ProcessHandle.
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if raw.is_null() {
            return None;
        }
        let handle = ProcessHandle(raw);
        let mut buf = vec![0u16; 512];
        loop {
            let mut len = u32::try_from(buf.len()).ok()?;
            // SAFETY: handle is open with PROCESS_QUERY_LIMITED_INFORMATION and buf holds `len` u16 elements.
            let ok = unsafe { QueryFullProcessImageNameW(handle.0, 0, buf.as_mut_ptr(), &mut len) };
            if ok != 0 {
                let path = String::from_utf16_lossy(&buf[..len as usize]);
                let base = path.rsplit(['\\', '/']).next().unwrap_or(path.as_str());
                return (!base.is_empty()).then(|| base.to_owned());
            }
            if io::Error::last_os_error().raw_os_error() == Some(ERROR_INSUFFICIENT_BUFFER as i32)
                && buf.len() < 32_768
            {
                buf.resize(buf.len() * 2, 0);
                continue;
            }
            return None;
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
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

    #[cfg(unix)]
    #[test]
    fn own_cwd_matches_std() {
        let me = std::process::id();
        let got = process_cwd(me).expect("own cwd");
        assert_eq!(
            got.canonicalize().unwrap(),
            std::env::current_dir().unwrap().canonicalize().unwrap()
        );
    }

    #[cfg(unix)]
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
