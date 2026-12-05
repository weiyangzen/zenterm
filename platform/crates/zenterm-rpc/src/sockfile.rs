//! Filesystem hygiene for the socket path: private parent directory, stale
//! socket removal, refusing to clobber non-sockets, and owner-checked cleanup.

use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::Path;

use crate::peer::current_uid;

/// Mode of the directory holding the socket.
pub(crate) const DIR_MODE: u32 = 0o700;
/// Mode of the socket file itself.
pub(crate) const SOCKET_MODE: u32 = 0o600;

/// `(dev, ino)` of the socket file we created, so cleanup never removes a
/// file somebody else put at the same path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileIdent {
    dev: u64,
    ino: u64,
}

impl FileIdent {
    pub(crate) fn of(path: &Path) -> io::Result<Self> {
        let m = fs::symlink_metadata(path)?;
        Ok(Self {
            dev: m.dev(),
            ino: m.ino(),
        })
    }
}

/// Creates `dir` (and ancestors) if needed and forces it to `0700`.
///
/// Refuses directories owned by another user rather than chmod'ing them.
pub(crate) fn prepare_private_dir(dir: &Path) -> io::Result<()> {
    if dir.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "socket path must include a parent directory",
        ));
    }
    fs::DirBuilder::new().recursive(true).mode(DIR_MODE).create(dir)?;
    let m = fs::metadata(dir)?;
    if !m.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("socket parent {} is not a directory", dir.display()),
        ));
    }
    if m.uid() != current_uid() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("socket parent {} is owned by uid {}", dir.display(), m.uid()),
        ));
    }
    if m.permissions().mode() & 0o777 != DIR_MODE {
        fs::set_permissions(dir, fs::Permissions::from_mode(DIR_MODE))?;
    }
    Ok(())
}

/// Makes `path` available for `bind`: absent is fine, a dead socket is
/// removed, a live socket is `AddrInUse`, anything else is `AlreadyExists`.
pub(crate) fn clear_stale_socket(path: &Path) -> io::Result<()> {
    let m = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if !m.file_type().is_socket() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("refusing to replace non-socket path {}", path.display()),
        ));
    }
    if UnixStream::connect(path).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            format!("a server is already listening on {}", path.display()),
        ));
    }
    tracing::info!(path = %path.display(), "removing stale socket");
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Sets the socket file to `0600`.
pub(crate) fn restrict_socket(path: &Path) -> io::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(SOCKET_MODE))
}

/// Removes `path` only if it is still the socket identified by `ident`.
pub(crate) fn remove_if_ours(path: &Path, ident: FileIdent) {
    match FileIdent::of(path) {
        Ok(cur) if cur == ident => {
            if let Err(e) = fs::remove_file(path) {
                tracing::warn!(path = %path.display(), error = %e, "failed to remove socket");
            }
        }
        Ok(_) => tracing::warn!(path = %path.display(), "socket path was replaced; leaving it"),
        Err(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn private_dir_is_created_and_tightened() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("a/b");
        prepare_private_dir(&dir).unwrap();
        assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        prepare_private_dir(&dir).unwrap();
        assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    }

    #[test]
    fn empty_parent_rejected() {
        assert!(prepare_private_dir(Path::new("")).is_err());
    }

    #[test]
    fn stale_socket_removed_live_socket_kept_file_refused() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.sock");
        clear_stale_socket(&p).unwrap();

        let l = UnixListener::bind(&p).unwrap();
        assert_eq!(
            clear_stale_socket(&p).unwrap_err().kind(),
            io::ErrorKind::AddrInUse
        );
        drop(l);
        clear_stale_socket(&p).unwrap();
        assert!(!p.exists());

        fs::write(&p, b"keep").unwrap();
        assert_eq!(
            clear_stale_socket(&p).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&p).unwrap(), b"keep");
    }

    #[test]
    fn remove_if_ours_spares_replacements() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.sock");
        let l = UnixListener::bind(&p).unwrap();
        let id = FileIdent::of(&p).unwrap();
        drop(l);
        // Rename keeps the original inode alive, so the replacement cannot reuse it.
        fs::rename(&p, d.path().join("moved.sock")).unwrap();
        fs::write(&p, b"other").unwrap();
        remove_if_ours(&p, id);
        assert!(p.exists());
    }
}
