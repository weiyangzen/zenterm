//! Kernel-reported peer credentials for local IPC endpoints.

use std::io;

/// Identity of the process on the other end of a local IPC connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeerCred {
    /// Effective UID of the peer on Unix, or stable 32-bit hash of the verified user SID on Windows
    /// (Windows enforces exact binary SID equality via protected DACLs and `EqualSid`).
    pub uid: u32,
    /// PID of the peer when the platform reports it.
    pub pid: Option<i32>,
}

/// Reads the peer credentials of a connected Unix-domain socket (or fd).
#[cfg(unix)]
pub fn peer_cred<F: std::os::fd::AsFd>(fd: F) -> io::Result<PeerCred> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        use nix::sys::socket::{getsockopt, sockopt::LocalPeerPid};
        let (uid, _gid) = nix::unistd::getpeereid(fd.as_fd()).map_err(io::Error::from)?;
        let pid = getsockopt(&fd.as_fd(), LocalPeerPid).ok();
        Ok(PeerCred {
            uid: uid.as_raw(),
            pid,
        })
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        use nix::sys::socket::{getsockopt, sockopt::PeerCredentials};
        let cred = getsockopt(&fd.as_fd(), PeerCredentials).map_err(io::Error::from)?;
        Ok(PeerCred {
            uid: cred.uid(),
            pid: Some(cred.pid()),
        })
    }
    #[cfg(any(
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        let (uid, _gid) = nix::unistd::getpeereid(fd.as_fd()).map_err(io::Error::from)?;
        Ok(PeerCred {
            uid: uid.as_raw(),
            pid: None,
        })
    }
}

/// Reads the verified peer credentials of a connected Windows [`IpcStream`](crate::IpcStream).
#[cfg(windows)]
pub fn peer_cred(stream: &crate::transport::IpcStream) -> io::Result<PeerCred> {
    stream.peer_cred()
}

/// UID of the current process (or stable per-SID compatibility hash on Windows).
pub fn current_uid() -> u32 {
    #[cfg(unix)]
    {
        nix::unistd::geteuid().as_raw()
    }
    #[cfg(windows)]
    {
        zenterm_secrets::win_sec::current_user_uid_hash()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pair_reports_own_uid_and_pid() {
        let (a, _b) = crate::transport::ipc_pair().unwrap();
        let c = a.peer_cred().unwrap();
        assert_eq!(c.uid, current_uid());
        if let Some(pid) = c.pid {
            assert_eq!(pid as u32, std::process::id());
        }
    }
}
