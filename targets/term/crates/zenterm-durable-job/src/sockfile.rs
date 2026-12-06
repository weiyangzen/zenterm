//! Socket-file hygiene: an owner-only `0700` parent directory, a `0600`
//! socket, stale-socket cleanup that never clobbers a live server or a
//! non-socket file, and removal on shutdown only if the file is still ours.

use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;

const DIR_MODE: u32 = 0o700;
const SOCKET_MODE: u32 = 0o600;

/// Effective UID of this process.
pub(crate) fn current_uid() -> u32 {
    nix::unistd::geteuid().as_raw()
}

/// Kernel buffer per direction on job connections. The macOS default for local stream
/// sockets is 8 KiB, which splits every batched output write into dozens of kernel round
/// trips and wake-ups; a flood then spends as much system time on the socket as on the PTY.
pub(crate) const SOCKET_BUFFER_BYTES: usize = 1024 * 1024;

/// Enlarges both kernel buffers of a job connection (best effort: the defaults still work).
pub(crate) fn tune_buffers(stream: &UnixStream) {
    use nix::sys::socket::{setsockopt, sockopt};
    for r in [
        setsockopt(stream, sockopt::SndBuf, &SOCKET_BUFFER_BYTES),
        setsockopt(stream, sockopt::RcvBuf, &SOCKET_BUFFER_BYTES),
    ] {
        if let Err(e) = r {
            tracing::debug!(error = %e, "could not enlarge job socket buffers");
        }
    }
}

/// `(dev, ino)` of the socket we bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileIdent {
    dev: u64,
    ino: u64,
}

impl FileIdent {
    fn of(path: &Path) -> io::Result<Self> {
        let m = fs::symlink_metadata(path)?;
        Ok(Self {
            dev: m.dev(),
            ino: m.ino(),
        })
    }
}

/// Binds `path` as an owner-only socket inside an owner-only directory.
///
/// # Errors
/// `AddrInUse` if a live server already listens there, `AlreadyExists` if a
/// non-socket file occupies the path, `PermissionDenied` if the parent
/// directory belongs to another user.
pub(crate) fn bind_private(path: &Path) -> io::Result<(UnixListener, FileIdent)> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "socket path needs a parent directory",
            )
        })?;
    prepare_private_dir(parent)?;
    clear_stale_socket(path)?;
    let listener = UnixListener::bind(path)?;
    let ident = FileIdent::of(path)?;
    if let Err(e) = fs::set_permissions(path, fs::Permissions::from_mode(SOCKET_MODE)) {
        remove_if_ours(path, ident);
        return Err(e);
    }
    Ok((listener, ident))
}

fn prepare_private_dir(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(DIR_MODE).create(dir)?;
    let m = fs::metadata(dir)?;
    if !m.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is not a directory", dir.display()),
        ));
    }
    if m.uid() != current_uid() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{} is owned by uid {}", dir.display(), m.uid()),
        ));
    }
    if m.permissions().mode() & 0o777 != DIR_MODE {
        fs::set_permissions(dir, fs::Permissions::from_mode(DIR_MODE))?;
    }
    Ok(())
}

fn clear_stale_socket(path: &Path) -> io::Result<()> {
    let m = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if !m.file_type().is_socket() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} exists and is not a socket", path.display()),
        ));
    }
    if UnixStream::connect(path).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            format!("a job server is already listening on {}", path.display()),
        ));
    }
    fs::remove_file(path)
}

/// Removes `path` if it is still the socket identified by `ident`.
pub(crate) fn remove_if_ours(path: &Path, ident: FileIdent) {
    if FileIdent::of(path).is_ok_and(|now| now == ident)
        && let Err(e) = fs::remove_file(path)
    {
        tracing::warn!(path = %path.display(), error = %e, "could not remove job socket");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binds_owner_only_and_cleans_up() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("run").join("jobs.sock");
        let (l, ident) = bind_private(&path).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), SOCKET_MODE);
        assert_eq!(mode(path.parent().unwrap()), DIR_MODE);
        // A live server is never clobbered.
        assert_eq!(bind_private(&path).unwrap_err().kind(), io::ErrorKind::AddrInUse);
        drop(l);
        // A dead socket is replaced.
        let (_l2, ident2) = bind_private(&path).unwrap();
        // Cleanup with a stale identity leaves the new socket alone.
        remove_if_ours(&path, ident);
        assert!(path.exists());
        remove_if_ours(&path, ident2);
        assert!(!path.exists());
    }

    #[test]
    fn refuses_to_replace_regular_file() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("jobs.sock");
        fs::write(&path, b"data").unwrap();
        assert_eq!(
            bind_private(&path).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&path).unwrap(), b"data");
    }

    #[test]
    fn tightens_loose_parent_directory() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("loose");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        let (_l, _) = bind_private(&dir.join("s.sock")).unwrap();
        assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, DIR_MODE);
    }
}
