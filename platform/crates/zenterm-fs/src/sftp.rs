//! SFTP backend: the [`Vfs`] contract over an [`SshConnection`], made blocking
//! through an internal single-worker tokio runtime.

use crate::path::FinalLink;
use crate::posix;
use crate::types::{DirEntry, FileStat, FsError, Vfs, is_dot_hidden, temp_name};
use russh_sftp::client::SftpSession;
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::protocol::{FileAttributes, OpenFlags, StatusCode};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use zenterm_conn::SshConnection;
use zenterm_view_api::ConnectionRef;

/// Maximum directory depth for recursive deletes.
const MAX_REMOVE_DEPTH: usize = 256;

fn map_sftp(e: SftpError) -> FsError {
    match e {
        SftpError::Status(s) => match s.status_code {
            StatusCode::NoSuchFile => FsError::NotFound,
            StatusCode::PermissionDenied => FsError::PermissionDenied,
            StatusCode::OpUnsupported => FsError::Unsupported,
            _ => FsError::Io(format!("{}: {}", s.status_code, s.error_message)),
        },
        other => FsError::Io(other.to_string()),
    }
}

fn mtime_ms(a: &FileAttributes) -> Option<i64> {
    a.mtime.map(|t| i64::from(t) * 1000)
}

/// A remote entry name is only usable if it is a single, real path component.
fn valid_entry_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\0'])
}

/// Owned per-operation context, moved into the runtime.
#[derive(Clone)]
struct Ctx {
    s: Arc<SftpSession>,
    root: Option<String>,
    base: String,
}

impl Ctx {
    async fn lstat_opt(&self, p: &str) -> Result<Option<FileAttributes>, FsError> {
        match self.s.symlink_metadata(p).await.map_err(map_sftp) {
            Ok(m) => Ok(Some(m)),
            Err(FsError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Normalize `path` (relative paths are taken from the root, or the remote
    /// home when unrestricted) and enforce containment, including symlinks.
    async fn resolve(&self, path: &str, final_link: FinalLink) -> Result<String, FsError> {
        let n = posix::join(&self.base, path)?;
        let Some(root) = &self.root else {
            return Ok(n);
        };
        if !posix::within(root, &n) {
            return Err(FsError::Escape);
        }
        let prefixes = posix::prefixes_below(root, &n);
        for (i, pre) in prefixes.iter().enumerate() {
            let is_final = i + 1 == prefixes.len();
            let Some(meta) = self.lstat_opt(pre).await? else {
                break;
            };
            if !meta.file_type().is_symlink() || (is_final && final_link == FinalLink::NoFollow) {
                continue;
            }
            let target = match self.s.canonicalize(*pre).await {
                Ok(t) => posix::normalize(&t)?,
                Err(_) => return Err(FsError::SymlinkEscape),
            };
            if !posix::within(root, &target) {
                return Err(FsError::SymlinkEscape);
            }
        }
        Ok(n)
    }

    /// Canonical target of `p` if it is permitted (inside the root when confined).
    async fn permitted_target(&self, p: &str) -> Result<String, FsError> {
        let target = posix::normalize(&self.s.canonicalize(p).await.map_err(map_sftp)?)?;
        match &self.root {
            Some(root) if !posix::within(root, &target) => Err(FsError::SymlinkEscape),
            _ => Ok(target),
        }
    }

    async fn effective_meta(&self, p: &str, lmeta: &FileAttributes) -> FileAttributes {
        if !lmeta.file_type().is_symlink() {
            return lmeta.clone();
        }
        match self.permitted_target(p).await {
            Ok(t) => self.s.metadata(t).await.unwrap_or_else(|_| lmeta.clone()),
            Err(_) => lmeta.clone(),
        }
    }

    async fn stat_resolved(&self, p: &str) -> Result<FileStat, FsError> {
        let lmeta = self.s.symlink_metadata(p).await.map_err(map_sftp)?;
        let eff = self.effective_meta(p, &lmeta).await;
        Ok(FileStat {
            path: p.to_owned(),
            is_dir: eff.is_dir(),
            is_symlink: lmeta.file_type().is_symlink(),
            size: eff.size.unwrap_or(0),
            modified_ms: mtime_ms(&eff),
            readonly: eff.permissions().is_readonly(),
        })
    }

    fn is_root(&self, p: &str) -> bool {
        p == "/" || self.root.as_deref() == Some(p)
    }

    async fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>, FsError> {
        let dir = self.resolve(path, FinalLink::Follow).await?;
        let listing = self.s.read_dir(dir.as_str()).await.map_err(map_sftp)?;
        let mut out = Vec::new();
        for e in listing {
            let name = e.file_name();
            if !valid_entry_name(&name) {
                tracing::warn!(dir = %dir, "sftp: skipping invalid entry name from server");
                continue;
            }
            let full = posix::join(&dir, &name)?;
            let lmeta = e.metadata();
            let eff = self.effective_meta(&full, &lmeta).await;
            out.push(DirEntry {
                hidden: is_dot_hidden(&name),
                name,
                path: full,
                is_dir: eff.is_dir(),
                is_symlink: lmeta.file_type().is_symlink(),
                size: eff.size.unwrap_or(0),
                modified_ms: mtime_ms(&eff),
                mode: lmeta.permissions.unwrap_or(0),
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    async fn read_file(&self, path: &str, max_bytes: u64) -> Result<Vec<u8>, FsError> {
        let p = self.resolve(path, FinalLink::Follow).await?;
        // Confined: open the verified canonical target, not the (swappable) link.
        let p = if self.root.is_some() {
            self.permitted_target(&p).await?
        } else {
            p
        };
        let meta = self.s.metadata(p.as_str()).await.map_err(map_sftp)?;
        if meta.is_dir() {
            return Err(FsError::Io("is a directory".into()));
        }
        if meta.size.unwrap_or(0) > max_bytes {
            return Err(FsError::TooLarge);
        }
        let file = self.s.open(p.as_str()).await.map_err(map_sftp)?;
        let mut buf = Vec::new();
        let mut limited = file.take(max_bytes.saturating_add(1));
        limited.read_to_end(&mut buf).await?;
        if let Err(e) = limited.into_inner().close().await {
            tracing::debug!(error = %e, "sftp close after read failed");
        }
        if buf.len() as u64 > max_bytes {
            return Err(FsError::TooLarge);
        }
        Ok(buf)
    }

    async fn write_atomic(
        &self,
        path: &str,
        data: &[u8],
        expected_ms: Option<i64>,
    ) -> Result<FileStat, FsError> {
        let p = self.resolve(path, FinalLink::NoFollow).await?;
        let (dir, name) = posix::split(&p).ok_or(FsError::Escape)?;
        let existing = self.lstat_opt(&p).await?;
        if let Some(m) = &existing {
            if m.file_type().is_symlink() {
                return Err(FsError::SymlinkEscape);
            }
            if m.is_dir() {
                return Err(FsError::Io("is a directory".into()));
            }
        }
        check_conflict(existing.as_ref(), expected_ms)?;
        let mode = existing.as_ref().and_then(|m| m.permissions).map(|m| m & 0o7777);
        let tmp = posix::join(dir, &temp_name(name))?;
        let result = self.write_temp_and_swap(&p, &tmp, data, mode, expected_ms).await;
        if result.is_err() {
            let _ = self.s.remove_file(tmp.as_str()).await;
        }
        result?;
        self.stat_resolved(&p).await
    }

    async fn write_temp_and_swap(
        &self,
        p: &str,
        tmp: &str,
        data: &[u8],
        mode: Option<u32>,
        expected_ms: Option<i64>,
    ) -> Result<(), FsError> {
        let mut attrs = FileAttributes::empty();
        if mode.is_some() {
            attrs.permissions = Some(0o600);
        }
        // EXCLUDE (O_EXCL) never opens an existing file or follows a symlink.
        let flags = OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE;
        let mut file = self
            .s
            .open_with_flags_and_attributes(tmp, flags, attrs)
            .await
            .map_err(map_sftp)?;
        file.write_all(data).await?;
        file.flush().await?;
        if let Some(mode) = mode {
            let mut a = FileAttributes::empty();
            a.permissions = Some(mode);
            file.set_metadata(a).await.map_err(map_sftp)?;
        }
        file.sync_all().await.map_err(map_sftp)?;
        file.close().await?;

        let current = self.lstat_opt(p).await?;
        if current.as_ref().is_some_and(|m| m.file_type().is_symlink()) {
            return Err(FsError::SymlinkEscape);
        }
        check_conflict(current.as_ref(), expected_ms)?;
        if self.s.posix_rename(tmp, p).await.map_err(map_sftp)? {
            return Ok(());
        }
        // Server lacks posix-rename@openssh.com: plain SFTP rename refuses to
        // overwrite, so replace in two steps (not atomic; best available).
        if current.is_some() {
            self.s.remove_file(p).await.map_err(map_sftp)?;
        }
        self.s.rename(tmp, p).await.map_err(map_sftp)
    }

    async fn chmod(&self, path: &str, mode: u32) -> Result<(), FsError> {
        let p = self.resolve(path, FinalLink::NoFollow).await?;
        let meta = self.s.symlink_metadata(p.as_str()).await.map_err(map_sftp)?;
        if meta.file_type().is_symlink() {
            return Err(FsError::SymlinkEscape);
        }
        let mut attrs = FileAttributes::empty();
        attrs.permissions = Some(mode & 0o7777);
        self.s.set_metadata(p.as_str(), attrs).await.map_err(map_sftp)
    }

    async fn read_stream_to_tx(
        &self,
        path: &str,
        chunk_size: usize,
        tx: std::sync::mpsc::SyncSender<Result<Vec<u8>, FsError>>,
    ) -> Result<u64, FsError> {
        let p = self.resolve(path, FinalLink::Follow).await?;
        let p = if self.root.is_some() {
            self.permitted_target(&p).await?
        } else {
            p
        };
        let meta = self.s.metadata(p.as_str()).await.map_err(map_sftp)?;
        if meta.is_dir() {
            return Err(FsError::Io("is a directory".into()));
        }
        let mut file = self.s.open(p.as_str()).await.map_err(map_sftp)?;
        let mut buf = vec![0u8; chunk_size.max(1024)];
        let mut total = 0u64;
        loop {
            let n = file.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            total = total.saturating_add(n as u64);
            if tx.send(Ok(buf[..n].to_vec())).is_err() {
                break;
            }
        }
        let _ = file.close().await;
        Ok(total)
    }

    async fn write_stream_from_rx(
        &self,
        path: &str,
        mut rx: tokio::sync::mpsc::Receiver<Result<Vec<u8>, FsError>>,
    ) -> Result<FileStat, FsError> {
        let p = self.resolve(path, FinalLink::NoFollow).await?;
        let (dir, name) = posix::split(&p).ok_or(FsError::Escape)?;
        let existing = self.lstat_opt(&p).await?;
        if let Some(m) = &existing {
            if m.file_type().is_symlink() {
                return Err(FsError::SymlinkEscape);
            }
            if m.is_dir() {
                return Err(FsError::Io("is a directory".into()));
            }
        }
        let mode = existing.as_ref().and_then(|m| m.permissions).map(|m| m & 0o7777);
        let tmp = posix::join(dir, &temp_name(name))?;
        let write_res: Result<(), FsError> = async {
            let mut attrs = FileAttributes::empty();
            if mode.is_some() {
                attrs.permissions = Some(0o600);
            }
            let flags = OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE;
            let mut file = self
                .s
                .open_with_flags_and_attributes(&tmp, flags, attrs)
                .await
                .map_err(map_sftp)?;
            while let Some(item) = rx.recv().await {
                let chunk = item?;
                file.write_all(&chunk).await?;
            }
            file.flush().await?;
            if let Some(m) = mode {
                let mut a = FileAttributes::empty();
                a.permissions = Some(m);
                file.set_metadata(a).await.map_err(map_sftp)?;
            }
            let _ = file.sync_all().await;
            file.close().await?;
            let current = self.lstat_opt(&p).await?;
            if current.as_ref().is_some_and(|m| m.file_type().is_symlink()) {
                return Err(FsError::SymlinkEscape);
            }
            if self.s.posix_rename(&tmp, &p).await.map_err(map_sftp)? {
                return Ok(());
            }
            if current.is_some() {
                self.s.remove_file(&p).await.map_err(map_sftp)?;
            }
            self.s.rename(&tmp, &p).await.map_err(map_sftp)
        }
        .await;
        if write_res.is_err() {
            let _ = self.s.remove_file(tmp.as_str()).await;
        }
        write_res?;
        self.stat_resolved(&p).await
    }

    async fn rename(&self, from: &str, to: &str) -> Result<(), FsError> {
        let f = self.resolve(from, FinalLink::NoFollow).await?;
        let t = self.resolve(to, FinalLink::NoFollow).await?;
        if self.is_root(&f) || self.is_root(&t) {
            return Err(FsError::PermissionDenied);
        }
        self.s.symlink_metadata(f.as_str()).await.map_err(map_sftp)?;
        if self.lstat_opt(&t).await?.is_some() {
            return Err(FsError::Io("destination already exists".into()));
        }
        self.s.rename(f, t).await.map_err(map_sftp)
    }

    async fn remove(&self, path: &str) -> Result<(), FsError> {
        let p = self.resolve(path, FinalLink::NoFollow).await?;
        if self.is_root(&p) {
            return Err(FsError::PermissionDenied);
        }
        let meta = self.s.symlink_metadata(p.as_str()).await.map_err(map_sftp)?;
        if meta.is_dir() && !meta.file_type().is_symlink() {
            remove_tree(self.s.clone(), p, 0).await
        } else {
            self.s.remove_file(p).await.map_err(map_sftp)
        }
    }

    async fn mkdir(&self, path: &str) -> Result<(), FsError> {
        let p = self.resolve(path, FinalLink::Follow).await?;
        self.s.create_dir(p).await.map_err(map_sftp)
    }

    async fn realpath(&self, path: &str) -> Result<String, FsError> {
        let p = self.resolve(path, FinalLink::Follow).await?;
        self.permitted_target(&p).await
    }
}

/// Recursive delete that never descends through symlinks (they are unlinked).
fn remove_tree(
    s: Arc<SftpSession>,
    dir: String,
    depth: usize,
) -> Pin<Box<dyn Future<Output = Result<(), FsError>> + Send>> {
    Box::pin(async move {
        if depth > MAX_REMOVE_DEPTH {
            return Err(FsError::Io("directory tree too deep".into()));
        }
        for e in s.read_dir(dir.as_str()).await.map_err(map_sftp)? {
            let name = e.file_name();
            if !valid_entry_name(&name) {
                return Err(FsError::Io("invalid entry name from server".into()));
            }
            let child = posix::join(&dir, &name)?;
            let m = e.metadata();
            if m.is_dir() && !m.file_type().is_symlink() {
                remove_tree(s.clone(), child, depth + 1).await?;
            } else {
                s.remove_file(child).await.map_err(map_sftp)?;
            }
        }
        s.remove_dir(dir).await.map_err(map_sftp)
    })
}

fn check_conflict(existing: Option<&FileAttributes>, expected_ms: Option<i64>) -> Result<(), FsError> {
    let Some(expected) = expected_ms else {
        return Ok(());
    };
    match existing.map(mtime_ms) {
        None => Err(FsError::Conflict),
        Some(Some(current)) if current > expected => Err(FsError::Conflict),
        Some(_) => Ok(()),
    }
}

/// Owns the runtime; shuts it down without blocking (safe to drop anywhere).
struct Runtime(Option<tokio::runtime::Runtime>);

impl Runtime {
    fn new() -> Result<Self, FsError> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("zt-sftp")
            .enable_all()
            .build()?;
        Ok(Self(Some(rt)))
    }

    /// Run `fut` on the runtime and block the calling thread for its result.
    /// Works from any thread, including inside another runtime's worker.
    fn block<T, F>(&self, fut: F) -> Result<T, FsError>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, FsError>> + Send + 'static,
    {
        let rt = self.0.as_ref().ok_or(FsError::Unsupported)?;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        rt.spawn(async move {
            let _ = tx.send(fut.await);
        });
        rx.recv().map_err(|_| FsError::Io("sftp worker stopped".into()))?
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        if let Some(rt) = self.0.take() {
            rt.shutdown_background();
        }
    }
}

/// [`Vfs`] over SFTP. Paths are POSIX; relative paths resolve against the root
/// (confined) or the remote home directory. `remove(_, true)` is
/// [`FsError::Unsupported`] (no remote trash).
pub struct SftpVfs {
    // Field order matters: the session is dropped before the runtime.
    ctx: Ctx,
    conn: Arc<SshConnection>,
    rt: Runtime,
}

impl SftpVfs {
    /// Unrestricted SFTP filesystem on `conn`.
    pub fn new(conn: Arc<SshConnection>) -> Result<Self, FsError> {
        Self::build(conn, None)
    }

    /// SFTP filesystem confined to remote directory `root` (canonicalized remotely).
    pub fn contained(conn: Arc<SshConnection>, root: &str) -> Result<Self, FsError> {
        Self::build(conn, Some(root))
    }

    fn build(conn: Arc<SshConnection>, root: Option<&str>) -> Result<Self, FsError> {
        let rt = Runtime::new()?;
        let c = conn.clone();
        let root = root.map(str::to_owned);
        let ctx = rt.block(async move {
            let s = Arc::new(c.sftp().await.map_err(|e| FsError::Io(e.to_string()))?);
            let home = posix::normalize(&s.canonicalize(".").await.map_err(map_sftp)?)?;
            let root = match root {
                Some(r) => {
                    let abs = posix::join(&home, &r)?;
                    let canon = posix::normalize(&s.canonicalize(abs).await.map_err(map_sftp)?)?;
                    if !s.metadata(canon.as_str()).await.map_err(map_sftp)?.is_dir() {
                        return Err(FsError::Io("root is not a directory".into()));
                    }
                    Some(canon)
                }
                None => None,
            };
            Ok(Ctx {
                base: root.clone().unwrap_or(home),
                root,
                s,
            })
        })?;
        Ok(Self { ctx, conn, rt })
    }

    /// The canonical remote root, if confined.
    pub fn root(&self) -> Option<&str> {
        self.ctx.root.as_deref()
    }

    fn run<T, F, Fut>(&self, f: F) -> Result<T, FsError>
    where
        T: Send + 'static,
        F: FnOnce(Ctx) -> Fut,
        Fut: Future<Output = Result<T, FsError>> + Send + 'static,
    {
        self.rt.block(f(self.ctx.clone()))
    }
}

impl Vfs for SftpVfs {
    fn connection(&self) -> ConnectionRef {
        self.conn.connection_ref()
    }

    fn stat(&self, path: &str) -> Result<FileStat, FsError> {
        let path = path.to_owned();
        self.run(|c| async move {
            let p = c.resolve(&path, FinalLink::NoFollow).await?;
            c.stat_resolved(&p).await
        })
    }

    fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>, FsError> {
        let path = path.to_owned();
        self.run(|c| async move { c.read_dir(&path).await })
    }

    fn read_file(&self, path: &str, max_bytes: u64) -> Result<Vec<u8>, FsError> {
        let path = path.to_owned();
        self.run(move |c| async move { c.read_file(&path, max_bytes).await })
    }

    fn write_file_atomic(
        &self,
        path: &str,
        data: &[u8],
        expected_modified_ms: Option<i64>,
    ) -> Result<FileStat, FsError> {
        let (path, data) = (path.to_owned(), data.to_vec());
        self.run(move |c| async move { c.write_atomic(&path, &data, expected_modified_ms).await })
    }

    fn rename(&self, from: &str, to: &str) -> Result<(), FsError> {
        let (from, to) = (from.to_owned(), to.to_owned());
        self.run(|c| async move { c.rename(&from, &to).await })
    }

    fn remove(&self, path: &str, to_trash: bool) -> Result<(), FsError> {
        if to_trash {
            return Err(FsError::Unsupported);
        }
        let path = path.to_owned();
        self.run(|c| async move { c.remove(&path).await })
    }

    fn mkdir(&self, path: &str) -> Result<(), FsError> {
        let path = path.to_owned();
        self.run(|c| async move { c.mkdir(&path).await })
    }

    fn realpath(&self, path: &str) -> Result<String, FsError> {
        let path = path.to_owned();
        self.run(|c| async move { c.realpath(&path).await })
    }

    fn chmod(&self, path: &str, mode: u32) -> Result<(), FsError> {
        let path = path.to_owned();
        self.run(move |c| async move { c.chmod(&path, mode).await })
    }

    fn read_stream(
        &self,
        path: &str,
        chunk_size: usize,
        on_chunk: &mut dyn FnMut(&[u8]) -> Result<(), FsError>,
    ) -> Result<u64, FsError> {
        let rt = self.rt.0.as_ref().ok_or(FsError::Unsupported)?;
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
        let ctx = self.ctx.clone();
        let path = path.to_owned();
        rt.spawn(async move {
            let res = ctx.read_stream_to_tx(&path, chunk_size, tx).await;
            let _ = done_tx.send(res);
        });
        let mut sink_err: Option<FsError> = None;
        for msg in rx {
            match msg {
                Ok(chunk) => {
                    if let Err(e) = on_chunk(&chunk) {
                        sink_err = Some(e);
                        break;
                    }
                }
                Err(e) => {
                    sink_err = Some(e);
                    break;
                }
            }
        }
        let total_res = done_rx
            .recv()
            .map_err(|_| FsError::Io("sftp stream worker stopped".into()))?;
        if let Some(e) = sink_err {
            return Err(e);
        }
        total_res
    }

    fn write_stream(
        &self,
        path: &str,
        next_chunk: &mut dyn FnMut() -> Result<Option<Vec<u8>>, FsError>,
    ) -> Result<FileStat, FsError> {
        let rt = self.rt.0.as_ref().ok_or(FsError::Unsupported)?;
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
        let ctx = self.ctx.clone();
        let path = path.to_owned();
        rt.spawn(async move {
            let res = ctx.write_stream_from_rx(&path, rx).await;
            let _ = done_tx.send(res);
        });
        loop {
            match next_chunk() {
                Ok(Some(chunk)) => {
                    if tx.blocking_send(Ok(chunk)).is_err() {
                        break;
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    let _ = tx.blocking_send(Err(e.clone()));
                    drop(tx);
                    let _ = done_rx.recv();
                    return Err(e);
                }
            }
        }
        drop(tx);
        done_rx
            .recv()
            .map_err(|_| FsError::Io("sftp write stream worker stopped".into()))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use russh_sftp::protocol::Status;

    fn status(code: StatusCode) -> SftpError {
        SftpError::Status(Status {
            id: 1,
            status_code: code,
            error_message: "m".into(),
            language_tag: "en".into(),
        })
    }

    #[test]
    fn error_mapping() {
        assert_eq!(map_sftp(status(StatusCode::NoSuchFile)), FsError::NotFound);
        assert_eq!(
            map_sftp(status(StatusCode::PermissionDenied)),
            FsError::PermissionDenied
        );
        assert_eq!(map_sftp(status(StatusCode::OpUnsupported)), FsError::Unsupported);
        assert!(matches!(map_sftp(status(StatusCode::Failure)), FsError::Io(_)));
        assert!(matches!(map_sftp(SftpError::Timeout), FsError::Io(_)));
    }

    #[test]
    fn hostile_entry_names_rejected() {
        for bad in ["", ".", "..", "a/b", "../../etc", "x\0y"] {
            assert!(!valid_entry_name(bad), "{bad:?}");
        }
        assert!(valid_entry_name(".hidden"));
    }

    #[test]
    fn conflict_uses_second_granularity_mtime() {
        let mut a = FileAttributes::empty();
        a.mtime = Some(100);
        assert!(check_conflict(Some(&a), Some(100_000)).is_ok());
        assert_eq!(check_conflict(Some(&a), Some(99_000)), Err(FsError::Conflict));
        assert_eq!(check_conflict(None, Some(1)), Err(FsError::Conflict));
        assert!(check_conflict(None, None).is_ok());
    }

    #[test]
    fn runtime_blocks_from_inside_another_runtime() {
        let rt = Runtime::new().unwrap();
        let outer = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let v = outer.block_on(async { rt.block(async { Ok::<_, FsError>(42) }) });
        assert_eq!(v, Ok(42));
        drop(outer);
        drop(rt);
    }
}
