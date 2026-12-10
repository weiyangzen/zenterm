//! Socket buffer tuning shared by the job server and client (socket creation,
//! owner-only permissions, and peer credentials live in `zenterm-rpc`).

use zenterm_rpc::IpcStream;

/// Kernel buffer per direction on job connections. The macOS default for local stream
/// sockets is 8 KiB, which splits every batched output write into dozens of kernel round
/// trips and wake-ups; a flood then spends as much system time on the socket as on the PTY.
pub(crate) const SOCKET_BUFFER_BYTES: usize = 1024 * 1024;

/// Enlarges both kernel buffers of a job connection (best effort: the defaults still work).
pub(crate) fn tune_buffers(stream: &IpcStream) {
    stream.tune_buffers(SOCKET_BUFFER_BYTES);
}

#[cfg(all(unix, test))]
mod tests {
    use std::fs;
    use std::io;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use zenterm_rpc::IpcListener;

    #[test]
    fn binds_owner_only_and_cleans_up() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("run").join("jobs.sock");
        let (mut l, _w) = IpcListener::bind(&path, 64 * 1024).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        // A live server is never clobbered.
        assert_eq!(
            IpcListener::bind(&path, 64 * 1024).unwrap_err().kind(),
            io::ErrorKind::AddrInUse
        );
        l.cleanup();
        drop(l);
        assert!(!path.exists());
    }

    #[test]
    fn refuses_to_replace_regular_file() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("jobs.sock");
        fs::write(&path, b"data").unwrap();
        assert_eq!(
            IpcListener::bind(&path, 64 * 1024).unwrap_err().kind(),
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
        let (_l, _w) = IpcListener::bind(&dir.join("s.sock"), 64 * 1024).unwrap();
        assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    }
}
