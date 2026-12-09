//! Shared VFS types and the [`Vfs`] trait.

use zenterm_view_api::ConnectionRef;

/// One directory entry (symlinks are reported, not followed, except that
/// `is_dir` reflects a symlink's target when that target is permitted).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirEntry {
    /// File name (last path component).
    pub name: String,
    /// Full path in the VFS's path syntax.
    pub path: String,
    /// Directory (or symlink to a permitted directory).
    pub is_dir: bool,
    /// The entry itself is a symbolic link.
    pub is_symlink: bool,
    /// Size in bytes (of the entry itself).
    pub size: u64,
    /// Modification time, milliseconds since the Unix epoch.
    pub modified_ms: Option<i64>,
    /// Unix mode bits (`st_mode`), 0 when unknown.
    pub mode: u32,
    /// Hidden: dot-file (or the macOS `UF_HIDDEN` flag for local entries).
    pub hidden: bool,
}

/// Metadata for a single path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileStat {
    /// The path that was queried.
    pub path: String,
    /// Directory (or symlink to a permitted directory).
    pub is_dir: bool,
    /// The path itself is a symbolic link.
    pub is_symlink: bool,
    /// Size in bytes.
    pub size: u64,
    /// Modification time, milliseconds since the Unix epoch.
    pub modified_ms: Option<i64>,
    /// No write permission bits set.
    pub readonly: bool,
}

/// VFS errors.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FsError {
    /// The path does not exist.
    #[error("not found")]
    NotFound,
    /// The OS denied access.
    #[error("permission denied")]
    PermissionDenied,
    /// The path leaves the VFS root (absolute outside root, `..` escape).
    #[error("path escapes the root")]
    Escape,
    /// A symlink resolves outside the root, or a write would follow a symlink.
    #[error("symlink escapes the root or would be followed")]
    SymlinkEscape,
    /// The file changed on disk since the caller last read it.
    #[error("file was modified externally")]
    Conflict,
    /// The file exceeds the caller's size limit.
    #[error("file too large")]
    TooLarge,
    /// The filesystem is read-only.
    #[error("read-only filesystem")]
    ReadOnly,
    /// Any other I/O failure (message only; never contains file contents).
    #[error("i/o error: {0}")]
    Io(String),
    /// The operation is not supported by this backend.
    #[error("unsupported operation")]
    Unsupported,
}

impl From<std::io::Error> for FsError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        match e.kind() {
            K::NotFound => FsError::NotFound,
            K::PermissionDenied => FsError::PermissionDenied,
            K::ReadOnlyFilesystem => FsError::ReadOnly,
            K::FileTooLarge => FsError::TooLarge,
            K::Unsupported => FsError::Unsupported,
            _ => FsError::Io(e.to_string()),
        }
    }
}

/// A synchronous virtual filesystem. Implementations are blocking; callers run
/// them on background threads.
pub trait Vfs: Send + Sync {
    /// Where this filesystem lives.
    fn connection(&self) -> ConnectionRef;
    /// Metadata for `path` (a final symlink is reported as such).
    fn stat(&self, path: &str) -> Result<FileStat, FsError>;
    /// List a directory, sorted by name. `.` and `..` are omitted.
    fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>, FsError>;
    /// Read a whole file; [`FsError::TooLarge`] if it exceeds `max_bytes`.
    fn read_file(&self, path: &str, max_bytes: u64) -> Result<Vec<u8>, FsError>;
    /// Atomically replace `path` (temp file + fsync + rename). Fails with
    /// [`FsError::Conflict`] if the file's mtime is newer than
    /// `expected_modified_ms`, and refuses to write through a symlink.
    fn write_file_atomic(
        &self,
        path: &str,
        data: &[u8],
        expected_modified_ms: Option<i64>,
    ) -> Result<FileStat, FsError>;
    /// Rename/move without overwriting an existing destination.
    fn rename(&self, from: &str, to: &str) -> Result<(), FsError>;
    /// Move to the trash (`to_trash`) or delete permanently (directories
    /// recursively, never following symlinks).
    fn remove(&self, path: &str, to_trash: bool) -> Result<(), FsError>;
    /// Create one directory.
    fn mkdir(&self, path: &str) -> Result<(), FsError>;
    /// Canonical absolute path (symlinks resolved, must stay permitted).
    fn realpath(&self, path: &str) -> Result<String, FsError>;
    /// Change POSIX permission bits (`mode & 0o7777`) on `path` without following symlinks (`V15` §2.2).
    fn chmod(&self, _path: &str, _mode: u32) -> Result<(), FsError> {
        Err(FsError::Unsupported)
    }
    /// Stream-read `path` in chunks of up to `chunk_size` bytes, invoking `on_chunk` for each chunk.
    /// Zero whole-file RAM buffering on `LocalVfs` and `SftpVfs` (`V15` §2.2).
    fn read_stream(
        &self,
        path: &str,
        chunk_size: usize,
        on_chunk: &mut dyn FnMut(&[u8]) -> Result<(), FsError>,
    ) -> Result<u64, FsError> {
        let data = self.read_file(path, 64 * 1024 * 1024)?;
        let step = chunk_size.max(1);
        for chunk in data.chunks(step) {
            on_chunk(chunk)?;
        }
        Ok(data.len() as u64)
    }
    /// Stream-write `path` atomically from `next_chunk` until it returns `Ok(None)`.
    /// Zero whole-file RAM buffering on `LocalVfs` and `SftpVfs` (`V15` §2.2).
    fn write_stream(
        &self,
        path: &str,
        next_chunk: &mut dyn FnMut() -> Result<Option<Vec<u8>>, FsError>,
    ) -> Result<FileStat, FsError> {
        let mut buf = Vec::new();
        while let Some(chunk) = next_chunk()? {
            buf.extend_from_slice(&chunk);
        }
        self.write_file_atomic(path, &buf, None)
    }
}

/// Hidden-name rule shared by all backends.
pub(crate) fn is_dot_hidden(name: &str) -> bool {
    name.starts_with('.') && name != "." && name != ".."
}

/// Temp-file name for atomic writes: `.zt-<name>.<rand>.tmp`.
pub(crate) fn temp_name(name: &str) -> String {
    let rand = uuid::Uuid::new_v4().simple().to_string();
    // Keep the temp name within NAME_MAX (255 bytes) even for long targets.
    let mut short = String::new();
    for c in name.chars() {
        if short.len() + c.len_utf8() > 200 {
            break;
        }
        short.push(c);
    }
    format!(".zt-{short}.{}.tmp", &rand[..12])
}
