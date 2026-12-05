//! Kernel-reported peer credentials for Unix-domain sockets (safe `nix` APIs).

use std::io;
use std::os::fd::AsFd;

/// Identity of the process on the other end of a Unix-domain socket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeerCred {
    /// Effective UID of the peer.
    pub uid: u32,
    /// PID of the peer when the platform reports it.
    pub pid: Option<i32>,
}

/// Reads the peer credentials of a connected Unix-domain socket.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn peer_cred<F: AsFd>(fd: F) -> io::Result<PeerCred> {
    use nix::sys::socket::{getsockopt, sockopt::LocalPeerPid};
    let (uid, _gid) = nix::unistd::getpeereid(fd.as_fd()).map_err(io::Error::from)?;
    let pid = getsockopt(&fd.as_fd(), LocalPeerPid).ok();
    Ok(PeerCred {
        uid: uid.as_raw(),
        pid,
    })
}

/// Reads the peer credentials of a connected Unix-domain socket.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn peer_cred<F: AsFd>(fd: F) -> io::Result<PeerCred> {
    use nix::sys::socket::{getsockopt, sockopt::PeerCredentials};
    let cred = getsockopt(&fd.as_fd(), PeerCredentials).map_err(io::Error::from)?;
    Ok(PeerCred {
        uid: cred.uid(),
        pid: Some(cred.pid()),
    })
}

/// Reads the peer credentials of a connected Unix-domain socket.
#[cfg(any(
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
pub fn peer_cred<F: AsFd>(fd: F) -> io::Result<PeerCred> {
    let (uid, _gid) = nix::unistd::getpeereid(fd.as_fd()).map_err(io::Error::from)?;
    Ok(PeerCred {
        uid: uid.as_raw(),
        pid: None,
    })
}

/// UID of the current process.
pub(crate) fn current_uid() -> u32 {
    nix::unistd::geteuid().as_raw()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socketpair_reports_own_uid_and_pid() {
        let (a, _b) = std::os::unix::net::UnixStream::pair().unwrap();
        let c = peer_cred(&a).unwrap();
        assert_eq!(c.uid, current_uid());
        if let Some(pid) = c.pid {
            assert_eq!(pid as u32, std::process::id());
        }
    }
}
