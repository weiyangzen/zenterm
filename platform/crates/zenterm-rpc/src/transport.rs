//! Cross-platform zero-TCP local IPC stream and wakeable listener.
//!
//! * **Unix**: delegates directly to `std::os::unix::net::{UnixListener, UnixStream}` with
//!   `0700` parent directory, `0600` socket file, and `nix::poll` wakeup.
//! * **Windows**: owner-only local Named Pipes (`PIPE_REJECT_REMOTE_CLIENTS`,
//!   `FILE_FLAG_FIRST_PIPE_INSTANCE` on initial bind, protected current-user-SID DACL,
//!   overlapped full-duplex I/O, and mutual PID token-SID equality checks via `EqualSid`).

use std::io;
use std::net::Shutdown;
use std::path::Path;
use std::time::Duration;

use crate::peer::PeerCred;

#[cfg(unix)]
mod imp {
    use std::io::{self, Read, Write};
    use std::net::Shutdown;
    use std::os::fd::{AsFd, BorrowedFd};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use nix::errno::Errno;
    use nix::poll::{PollFd, PollFlags, PollTimeout, poll};

    use crate::peer::{PeerCred, peer_cred};
    use crate::sockfile::{self, FileIdent};

    #[derive(Debug)]
    pub struct IpcStream(UnixStream);

    impl IpcStream {
        pub fn connect(path: &Path) -> io::Result<Self> {
            Ok(Self(UnixStream::connect(path)?))
        }

        pub fn from_unix(stream: UnixStream) -> Self {
            Self(stream)
        }

        pub fn try_clone(&self) -> io::Result<Self> {
            Ok(Self(self.0.try_clone()?))
        }

        pub fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
            self.0.set_read_timeout(dur)
        }

        pub fn set_write_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
            self.0.set_write_timeout(dur)
        }

        pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
            self.0.set_nonblocking(nonblocking)
        }

        pub fn shutdown(&self, how: Shutdown) -> io::Result<()> {
            self.0.shutdown(how)
        }

        pub fn peer_cred(&self) -> io::Result<PeerCred> {
            peer_cred(&self.0)
        }

        pub fn tune_buffers(&self, bytes: usize) {
            use nix::sys::socket::{setsockopt, sockopt};
            let _ = setsockopt(&self.0, sockopt::SndBuf, &bytes);
            let _ = setsockopt(&self.0, sockopt::RcvBuf, &bytes);
        }
    }

    impl AsFd for IpcStream {
        fn as_fd(&self) -> BorrowedFd<'_> {
            self.0.as_fd()
        }
    }

    impl Read for IpcStream {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0.read(buf)
        }
    }

    impl Read for &IpcStream {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            (&self.0).read(buf)
        }
    }

    impl Write for IpcStream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.write(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }

    impl Write for &IpcStream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            (&self.0).write(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            (&self.0).flush()
        }
    }

    #[derive(Debug)]
    pub struct IpcWake(UnixStream);

    impl IpcWake {
        pub fn wake(&self) -> io::Result<()> {
            (&self.0).write_all(&[1])
        }
    }

    #[derive(Debug)]
    pub struct IpcListener {
        path: PathBuf,
        ident: FileIdent,
        listener: UnixListener,
        wake_rx: UnixStream,
        cleaned: bool,
    }

    impl IpcListener {
        pub fn bind(path: &Path, _buf_size: u32) -> io::Result<(Self, IpcWake)> {
            let parent = path.parent().unwrap_or_else(|| Path::new(""));
            sockfile::prepare_private_dir(parent)?;
            sockfile::clear_stale_socket(path)?;

            let listener = UnixListener::bind(path)?;
            let ident = FileIdent::of(path)?;
            let setup = || -> io::Result<_> {
                sockfile::restrict_socket(path)?;
                listener.set_nonblocking(true)?;
                UnixStream::pair()
            };
            let (wake_tx, wake_rx) = match setup() {
                Ok(pair) => pair,
                Err(e) => {
                    sockfile::remove_if_ours(path, ident);
                    return Err(e);
                }
            };
            let _ = wake_rx.set_nonblocking(true);
            Ok((
                Self {
                    path: path.to_path_buf(),
                    ident,
                    listener,
                    wake_rx,
                    cleaned: false,
                },
                IpcWake(wake_tx),
            ))
        }

        /// Waits until a client connects, `wake()` is signaled, or `timeout` elapses.
        /// Returns `Ok(Some(stream))` on accept, `Ok(None)` on wakeup or timeout.
        pub fn accept_wait(&mut self, timeout: Option<Duration>) -> io::Result<Option<IpcStream>> {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false)?;
                    return Ok(Some(IpcStream(stream)));
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
            let flags = PollFlags::POLLIN;
            let poll_timeout = match timeout {
                None => PollTimeout::NONE,
                Some(d) => {
                    let ms = d.as_millis().min(i32::MAX as u128) as u32;
                    PollTimeout::try_from(ms).unwrap_or(PollTimeout::MAX)
                }
            };
            let mut fds = [
                PollFd::new(self.listener.as_fd(), flags),
                PollFd::new(self.wake_rx.as_fd(), flags),
            ];
            match poll(&mut fds, poll_timeout) {
                Ok(0) => return Ok(None),
                Ok(_) => {}
                Err(Errno::EINTR) => return Ok(None),
                Err(e) => return Err(io::Error::from(e)),
            }
            if fds[1]
                .revents()
                .is_some_and(|r| r.contains(PollFlags::POLLIN) || r.contains(PollFlags::POLLHUP))
            {
                let mut drain = [0u8; 64];
                let _ = self.wake_rx.read(&mut drain);
                return Ok(None);
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false)?;
                    Ok(Some(IpcStream(stream)))
                }
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => {
                    Ok(None)
                }
                Err(e) => Err(e),
            }
        }

        pub fn cleanup(&mut self) {
            if !self.cleaned {
                self.cleaned = true;
                sockfile::remove_if_ours(&self.path, self.ident);
            }
        }
    }

    impl Drop for IpcListener {
        fn drop(&mut self) {
            self.cleanup();
        }
    }

    pub fn ipc_pair() -> io::Result<(IpcStream, IpcStream)> {
        let (a, b) = UnixStream::pair()?;
        Ok((IpcStream(a), IpcStream(b)))
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    use std::ffi::OsStr;
    use std::io::{self, Read, Write};
    use std::net::Shutdown;
    use std::path::Path;
    use std::ptr::{null, null_mut};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use sha2::{Digest, Sha256};
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_OPERATION_ABORTED,
        ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED, GENERIC_READ,
        GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FlushFileBuffers,
        OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION,
        SECURITY_SQOS_PRESENT, WriteFile,
    };
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
        GetNamedPipeServerProcessId, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
        PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT, WaitNamedPipeW,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
    };
    use zenterm_secrets::win_sec::{
        current_user_pipe_sddl, current_user_uid_hash, process_matches_current_user, to_wide_null,
    };

    use crate::peer::PeerCred;

    const NO_TIMEOUT: u64 = u64::MAX;
    const CONNECT_WAIT_BUDGET: Duration = Duration::from_secs(5);
    static PAIR_SEQ: AtomicU64 = AtomicU64::new(0);

    #[derive(Debug)]
    struct OwnedHandle(HANDLE);
    // SAFETY: Win32 kernel event and named-pipe handles are safe to transfer and share across
    // threads when overlapped I/O uses a distinct OVERLAPPED+event per operation.
    unsafe impl Send for OwnedHandle {}
    // SAFETY: see Send impl above.
    unsafe impl Sync for OwnedHandle {}

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                // SAFETY: handle is owned exclusively by this OwnedHandle (wrapped in Arc if shared).
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    struct SdGuard(PSECURITY_DESCRIPTOR);
    impl Drop for SdGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
                unsafe {
                    LocalFree(self.0.cast());
                }
            }
        }
    }

    fn make_event(manual_reset: bool) -> io::Result<OwnedHandle> {
        // SAFETY: creating an unnamed Win32 event with null security attributes.
        let h = unsafe { CreateEventW(null(), i32::from(manual_reset), 0, null()) };
        if h.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(OwnedHandle(h))
        }
    }

    /// Maps a logical socket path to a deterministic Windows local Named Pipe path.
    pub fn pipe_name_for_path(path: &Path) -> String {
        let normalized = path
            .to_string_lossy()
            .replace('\\', "/")
            .trim_start_matches("//?/")
            .to_ascii_lowercase();
        let digest = Sha256::digest(normalized.as_bytes());
        let mut hex = String::with_capacity(24);
        for b in &digest[..12] {
            use std::fmt::Write as _;
            let _ = write!(hex, "{b:02x}");
        }
        let stem: String = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("ipc")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(24)
            .collect();
        let stem = if stem.is_empty() { "ipc" } else { &stem };
        format!(r"\\.\pipe\zenterm-{stem}-{hex}")
    }

    fn create_pipe_instance(pipe_w: &[u16], buf_size: u32, first: bool) -> io::Result<OwnedHandle> {
        let sddl = current_user_pipe_sddl()?;
        let sddl_w = to_wide_null(OsStr::new(&sddl));
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: sddl_w is NUL-terminated UTF-16; sd is released by _sd_guard.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl_w.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                null_mut(),
            )
        };
        if ok == 0 || sd.is_null() {
            return Err(io::Error::last_os_error());
        }
        let _sd_guard = SdGuard(sd);
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        let mut open_mode = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
        if first {
            open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
        }
        let pipe_mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        let sz = buf_size.max(64 * 1024);
        // SAFETY: pipe_w is NUL-terminated UTF-16 and sa/sd remain valid for the duration of the call.
        let h = unsafe {
            CreateNamedPipeW(
                pipe_w.as_ptr(),
                open_mode,
                pipe_mode,
                PIPE_UNLIMITED_INSTANCES,
                sz,
                sz,
                0,
                &sa,
            )
        };
        if h == INVALID_HANDLE_VALUE {
            let err = io::Error::last_os_error();
            if first && err.kind() == io::ErrorKind::PermissionDenied {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    "a server is already listening on this named pipe",
                ));
            }
            return Err(err);
        }
        Ok(OwnedHandle(h))
    }

    #[derive(Debug)]
    struct Inner {
        handle: OwnedHandle,
        is_server: bool,
        closed: AtomicBool,
    }

    impl Inner {
        fn wait_io(&self, ov: &mut OVERLAPPED, timeout_ms: u64) -> io::Result<usize> {
            let wait_ms = if timeout_ms == NO_TIMEOUT {
                INFINITE
            } else {
                timeout_ms.min(u64::from(INFINITE - 1)) as u32
            };
            // SAFETY: ov.hEvent is a valid manual-reset event created for this operation.
            let w = unsafe { WaitForSingleObject(ov.hEvent, wait_ms) };
            if w == WAIT_TIMEOUT {
                // SAFETY: cancels only this specific overlapped I/O; we then wait via GetOverlappedResult.
                unsafe {
                    CancelIoEx(self.handle.0, ov);
                }
                let mut transferred: u32 = 0;
                // SAFETY: wait=1 guarantees the kernel is finished referencing `ov` and its buffer.
                let ok = unsafe { GetOverlappedResult(self.handle.0, ov, &mut transferred, 1) };
                if ok != 0 {
                    return Ok(transferred as usize);
                }
                return Err(io::Error::new(io::ErrorKind::TimedOut, "named pipe I/O timed out"));
            }
            if w != WAIT_OBJECT_0 {
                return Err(io::Error::last_os_error());
            }
            let mut transferred: u32 = 0;
            // SAFETY: event is signaled; wait=1 finishes retrieving result for this overlapped struct.
            let ok = unsafe { GetOverlappedResult(self.handle.0, ov, &mut transferred, 1) };
            if ok == 0 {
                Err(map_pipe_err(io::Error::last_os_error()))
            } else {
                Ok(transferred as usize)
            }
        }
    }

    impl Drop for Inner {
        fn drop(&mut self) {
            if self.is_server {
                // SAFETY: disconnecting server side before handle closes in OwnedHandle::drop.
                unsafe {
                    DisconnectNamedPipe(self.handle.0);
                }
            }
        }
    }

    fn map_pipe_err(e: io::Error) -> io::Error {
        match e.raw_os_error().map(|c| c as u32) {
            Some(ERROR_BROKEN_PIPE | ERROR_NO_DATA | ERROR_PIPE_NOT_CONNECTED) => {
                io::Error::new(io::ErrorKind::BrokenPipe, e)
            }
            Some(ERROR_OPERATION_ABORTED) => io::Error::new(io::ErrorKind::ConnectionReset, e),
            _ => e,
        }
    }

    #[derive(Debug)]
    pub struct IpcStream {
        inner: Arc<Inner>,
        read_timeout_ms: AtomicU64,
        write_timeout_ms: AtomicU64,
    }

    impl IpcStream {
        fn new(handle: OwnedHandle, is_server: bool) -> Self {
            Self {
                inner: Arc::new(Inner {
                    handle,
                    is_server,
                    closed: AtomicBool::new(false),
                }),
                read_timeout_ms: AtomicU64::new(NO_TIMEOUT),
                write_timeout_ms: AtomicU64::new(NO_TIMEOUT),
            }
        }

        pub fn connect(path: &Path) -> io::Result<Self> {
            let name = pipe_name_for_path(path);
            Self::connect_pipe_name(&name)
        }

        fn connect_pipe_name(name: &str) -> io::Result<Self> {
            let wide = to_wide_null(OsStr::new(name));
            let deadline = Instant::now() + CONNECT_WAIT_BUDGET;
            let flags = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
            loop {
                // SAFETY: wide is NUL-terminated UTF-16; SECURITY_IDENTIFICATION limits impersonation.
                let h = unsafe {
                    CreateFileW(
                        wide.as_ptr(),
                        GENERIC_READ | GENERIC_WRITE,
                        0,
                        null(),
                        OPEN_EXISTING,
                        flags,
                        null_mut(),
                    )
                };
                if h != INVALID_HANDLE_VALUE {
                    let stream = Self::new(OwnedHandle(h), false);
                    // Mutual auth: verify the pipe server process runs as our own SID.
                    let _ = stream.peer_cred()?;
                    return Ok(stream);
                }
                let err = io::Error::last_os_error();
                if err.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && Instant::now() < deadline {
                    let rem = deadline.saturating_duration_since(Instant::now());
                    let ms = rem.as_millis().clamp(1, 200) as u32;
                    // SAFETY: wide is NUL-terminated UTF-16.
                    unsafe {
                        WaitNamedPipeW(wide.as_ptr(), ms);
                    }
                    continue;
                }
                return Err(err);
            }
        }

        pub fn try_clone(&self) -> io::Result<Self> {
            Ok(Self {
                inner: Arc::clone(&self.inner),
                read_timeout_ms: AtomicU64::new(self.read_timeout_ms.load(Ordering::Relaxed)),
                write_timeout_ms: AtomicU64::new(self.write_timeout_ms.load(Ordering::Relaxed)),
            })
        }

        pub fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
            let v = dur.map_or(NO_TIMEOUT, |d| d.as_millis().min(u64::MAX as u128 - 1) as u64);
            self.read_timeout_ms.store(v, Ordering::Relaxed);
            Ok(())
        }

        pub fn set_write_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
            let v = dur.map_or(NO_TIMEOUT, |d| d.as_millis().min(u64::MAX as u128 - 1) as u64);
            self.write_timeout_ms.store(v, Ordering::Relaxed);
            Ok(())
        }

        pub fn set_nonblocking(&self, _nonblocking: bool) -> io::Result<()> {
            Ok(())
        }

        pub fn shutdown(&self, _how: Shutdown) -> io::Result<()> {
            self.inner.closed.store(true, Ordering::SeqCst);
            // SAFETY: cancels all pending overlapped operations on this pipe handle.
            unsafe {
                CancelIoEx(self.inner.handle.0, null());
            }
            if self.inner.is_server {
                // SAFETY: disconnects server end to deliver EOF/broken pipe to peer promptly.
                unsafe {
                    DisconnectNamedPipe(self.inner.handle.0);
                }
            }
            Ok(())
        }

        pub fn peer_cred(&self) -> io::Result<PeerCred> {
            let mut pid: u32 = 0;
            let ok = if self.inner.is_server {
                // SAFETY: handle is a connected server Named Pipe; pid is writable.
                unsafe { GetNamedPipeClientProcessId(self.inner.handle.0, &mut pid) }
            } else {
                // SAFETY: handle is a connected client Named Pipe; pid is writable.
                unsafe { GetNamedPipeServerProcessId(self.inner.handle.0, &mut pid) }
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            if !process_matches_current_user(pid)? {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "named pipe peer user SID does not match current user",
                ));
            }
            Ok(PeerCred {
                uid: current_user_uid_hash(),
                pid: i32::try_from(pid).ok(),
            })
        }

        pub fn tune_buffers(&self, _bytes: usize) {}

        fn read_impl(&self, buf: &mut [u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            if self.inner.closed.load(Ordering::SeqCst) {
                return Ok(0);
            }
            let ev = make_event(true)?;
            // SAFETY: OVERLAPPED is a plain Win32 POD struct valid when zero-initialized.
            let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
            ov.hEvent = ev.0;
            let len = buf.len().min(u32::MAX as usize) as u32;
            let mut read_now: u32 = 0;
            // SAFETY: buf and ov stay pinned on the stack until wait_io completes or returns.
            let ok = unsafe {
                ReadFile(
                    self.inner.handle.0,
                    buf.as_mut_ptr(),
                    len,
                    &mut read_now,
                    &mut ov,
                )
            };
            let res = if ok != 0 {
                Ok(read_now as usize)
            } else {
                let err = io::Error::last_os_error();
                if err.raw_os_error() == Some(ERROR_IO_PENDING as i32) {
                    self.inner
                        .wait_io(&mut ov, self.read_timeout_ms.load(Ordering::Relaxed))
                } else {
                    Err(map_pipe_err(err))
                }
            };
            match res {
                Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(0),
                other => other,
            }
        }

        fn write_impl(&self, buf: &[u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            if self.inner.closed.load(Ordering::SeqCst) {
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, "pipe shut down"));
            }
            let ev = make_event(true)?;
            // SAFETY: OVERLAPPED is a plain Win32 POD struct valid when zero-initialized.
            let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
            ov.hEvent = ev.0;
            let len = buf.len().min(u32::MAX as usize) as u32;
            let mut written: u32 = 0;
            // SAFETY: buf and ov remain valid until wait_io completes or finishes canceling.
            let ok = unsafe {
                WriteFile(
                    self.inner.handle.0,
                    buf.as_ptr(),
                    len,
                    &mut written,
                    &mut ov,
                )
            };
            if ok != 0 {
                Ok(written as usize)
            } else {
                let err = io::Error::last_os_error();
                if err.raw_os_error() == Some(ERROR_IO_PENDING as i32) {
                    self.inner
                        .wait_io(&mut ov, self.write_timeout_ms.load(Ordering::Relaxed))
                } else {
                    Err(map_pipe_err(err))
                }
            }
        }
    }

    impl Read for IpcStream {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.read_impl(buf)
        }
    }

    impl Read for &IpcStream {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.read_impl(buf)
        }
    }

    impl Write for IpcStream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.write_impl(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            // SAFETY: valid owned pipe handle.
            unsafe {
                FlushFileBuffers(self.inner.handle.0);
            }
            Ok(())
        }
    }

    impl Write for &IpcStream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.write_impl(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            // SAFETY: valid owned pipe handle.
            unsafe {
                FlushFileBuffers(self.inner.handle.0);
            }
            Ok(())
        }
    }

    #[derive(Debug)]
    pub struct IpcWake(Arc<OwnedHandle>);

    impl IpcWake {
        pub fn wake(&self) -> io::Result<()> {
            // SAFETY: manual-reset Win32 event shared safely through Arc.
            let ok = unsafe { SetEvent(self.0.0) };
            if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }
    }

    #[derive(Debug)]
    pub struct IpcListener {
        pipe_w: Vec<u16>,
        buf_size: u32,
        pending: Option<OwnedHandle>,
        wake_ev: Arc<OwnedHandle>,
    }

    impl IpcListener {
        pub fn bind(path: &Path, buf_size: u32) -> io::Result<(Self, IpcWake)> {
            let parent = path.parent().unwrap_or_else(|| Path::new(""));
            if parent.as_os_str().is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "socket path must include a parent directory",
                ));
            }
            zenterm_secrets::fs_sec::ensure_private_dir(parent)?;
            if let Ok(meta) = std::fs::symlink_metadata(path) {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!(
                        "refusing to replace existing filesystem entry {} (is_dir={})",
                        path.display(),
                        meta.is_dir()
                    ),
                ));
            }
            let pipe_name = pipe_name_for_path(path);
            let pipe_w = to_wide_null(OsStr::new(&pipe_name));
            let first = create_pipe_instance(&pipe_w, buf_size, true)?;
            let wake_ev = Arc::new(make_event(true)?);
            let wake = IpcWake(Arc::clone(&wake_ev));
            Ok((
                Self {
                    pipe_w,
                    buf_size,
                    pending: Some(first),
                    wake_ev,
                },
                wake,
            ))
        }

        pub fn accept_wait(&mut self, timeout: Option<Duration>) -> io::Result<Option<IpcStream>> {
            let pipe = match self.pending.take() {
                Some(h) => h,
                None => create_pipe_instance(&self.pipe_w, self.buf_size, false)?,
            };
            let ev = make_event(true)?;
            // SAFETY: OVERLAPPED is a plain Win32 POD struct valid when zero-initialized.
            let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
            ov.hEvent = ev.0;
            // SAFETY: pipe is an overlapped Named Pipe server instance; ov stays live across wait.
            let ok = unsafe { ConnectNamedPipe(pipe.0, &mut ov) };
            let connected = if ok != 0 {
                true
            } else {
                let err = io::Error::last_os_error();
                match err.raw_os_error().map(|c| c as u32) {
                    Some(ERROR_PIPE_CONNECTED) => true,
                    Some(ERROR_IO_PENDING) => {
                        let handles = [ev.0, self.wake_ev.0];
                        let wait_ms = timeout.map_or(INFINITE, |d| {
                            d.as_millis().min(u128::from(INFINITE - 1)) as u32
                        });
                        // SAFETY: handles holds 2 valid Win32 event handles.
                        let w = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, wait_ms) };
                        if w == WAIT_OBJECT_0 {
                            let mut dummy: u32 = 0;
                            // SAFETY: connect overlapped event fired.
                            let done = unsafe { GetOverlappedResult(pipe.0, &ov, &mut dummy, 1) };
                            done != 0
                        } else {
                            // SAFETY: cancel pending ConnectNamedPipe before dropping `ov`.
                            unsafe {
                                CancelIoEx(pipe.0, &ov);
                            }
                            let mut dummy: u32 = 0;
                            // SAFETY: wait=1 waits until the kernel releases `ov`.
                            let done = unsafe { GetOverlappedResult(pipe.0, &ov, &mut dummy, 1) };
                            if done != 0 {
                                true
                            } else {
                                self.pending = Some(pipe);
                                return if w == WAIT_TIMEOUT || w == WAIT_OBJECT_0 + 1 {
                                    Ok(None)
                                } else {
                                    Err(io::Error::last_os_error())
                                };
                            }
                        }
                    }
                    _ => return Err(err),
                }
            };
            if connected {
                // Pre-create next listening instance so back-to-back clients never hit FileNotFound.
                self.pending = create_pipe_instance(&self.pipe_w, self.buf_size, false).ok();
                Ok(Some(IpcStream::new(pipe, true)))
            } else {
                Ok(None)
            }
        }

        pub fn cleanup(&mut self) {
            self.pending = None;
        }
    }

    pub fn ipc_pair() -> io::Result<(IpcStream, IpcStream)> {
        let seq = PAIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let name = format!(r"\\.\pipe\zenterm-pair-{}-{seq}", std::process::id());
        let wide = to_wide_null(OsStr::new(&name));
        let srv = create_pipe_instance(&wide, 64 * 1024, true)?;
        let ev = make_event(true)?;
        // SAFETY: OVERLAPPED is valid when zero-initialized.
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = ev.0;
        // SAFETY: start overlapped connect before client CreateFileW on same thread.
        let ok = unsafe { ConnectNamedPipe(srv.0, &mut ov) };
        let pending = ok == 0
            && io::Error::last_os_error().raw_os_error() == Some(ERROR_IO_PENDING as i32);
        let cli = IpcStream::connect_pipe_name(&name)?;
        if pending {
            let mut dummy: u32 = 0;
            // SAFETY: client already connected, wait finishes overlapped transition.
            let done = unsafe { GetOverlappedResult(srv.0, &ov, &mut dummy, 1) };
            if done == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok((IpcStream::new(srv, true), cli))
    }
}

pub use imp::{IpcListener, IpcStream, IpcWake, ipc_pair};
#[cfg(windows)]
pub use imp::pipe_name_for_path;

/// Ensures `dur` compiles cleanly across re-exports.
pub const DEFAULT_PIPE_BUF_BYTES: u32 = 64 * 1024;
#[allow(dead_code)]
fn _check_sigs(_: &Path, _: Duration, _: Shutdown, _: io::Result<PeerCred>) {}
