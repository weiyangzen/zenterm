//! Quick-edit buffer over a [`Vfs`] with dirty tracking, readonly refusal and
//! atomic, conflict-checked saves.

use std::ops::Range;
use std::sync::Arc;
use zenterm_fs::{FileStat, FsError, Vfs};

/// Largest file opened for quick-edit (same as the preview cap).
pub const MAX_EDIT_BYTES: u64 = crate::classify::MAX_PREVIEW_BYTES;

/// An editable UTF-8 text file.
///
/// Saves go through [`Vfs::write_file_atomic`] (temp + fsync + rename, never
/// through a symlink) with the modification time observed at open / last save,
/// so an external change between open and save yields [`FsError::Conflict`]
/// instead of silently clobbering it. Read-only files (no write permission, or
/// a symlink, which atomic writes refuse) reject edits and saves.
pub struct EditBuffer {
    vfs: Arc<dyn Vfs>,
    path: String,
    text: String,
    dirty: bool,
    readonly: bool,
    modified_ms: Option<i64>,
}

impl std::fmt::Debug for EditBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditBuffer")
            .field("path", &self.path)
            .field("len", &self.text.len())
            .field("dirty", &self.dirty)
            .field("readonly", &self.readonly)
            .field("modified_ms", &self.modified_ms)
            .finish_non_exhaustive()
    }
}

/// Read `path` and the stat that matches the bytes read (re-reads once if the
/// file changed mid-read, so the recorded mtime never postdates the content).
fn load(vfs: &dyn Vfs, path: &str) -> Result<(String, FileStat), FsError> {
    let mut last_err = FsError::Conflict;
    for _ in 0..3 {
        let before = vfs.stat(path)?;
        if before.is_dir {
            return Err(FsError::Io("is a directory".into()));
        }
        if before.size > MAX_EDIT_BYTES {
            return Err(FsError::TooLarge);
        }
        let bytes = vfs.read_file(path, MAX_EDIT_BYTES)?;
        let after = vfs.stat(path)?;
        if after.modified_ms != before.modified_ms || after.size != bytes.len() as u64 {
            last_err = FsError::Conflict;
            continue;
        }
        // Binary / non-UTF-8 files are not quick-editable.
        let text = String::from_utf8(bytes).map_err(|_| FsError::Unsupported)?;
        return Ok((text, after));
    }
    Err(last_err)
}

/// Largest char boundary `<= i` (clamped to `s.len()`).
fn floor_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

impl EditBuffer {
    /// Open `path` (UTF-8 text up to [`MAX_EDIT_BYTES`]).
    ///
    /// Errors: the VFS error, [`FsError::TooLarge`], [`FsError::Unsupported`]
    /// for non-UTF-8 content, or [`FsError::Conflict`] if the file kept
    /// changing while being read.
    pub fn open(vfs: Arc<dyn Vfs>, path: &str) -> Result<Self, FsError> {
        let (text, stat) = load(vfs.as_ref(), path)?;
        Ok(EditBuffer {
            vfs,
            path: path.to_owned(),
            text,
            dirty: false,
            readonly: stat.readonly || stat.is_symlink,
            modified_ms: stat.modified_ms,
        })
    }

    /// Current contents.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Path this buffer saves to.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Unsaved edits exist.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// The file cannot be written (edits and saves are refused).
    pub fn is_readonly(&self) -> bool {
        self.readonly
    }

    /// Modification time of the on-disk version this buffer is based on.
    pub fn base_modified_ms(&self) -> Option<i64> {
        self.modified_ms
    }

    /// Replace the byte `range` with `text`. Out-of-range ends are clamped and
    /// ends inside a UTF-8 sequence snap back to the previous char boundary.
    /// Ignored (with a debug log) on read-only buffers.
    pub fn replace(&mut self, range: Range<usize>, text: &str) {
        if self.readonly {
            tracing::debug!(path = %self.path, "edit refused: read-only");
            return;
        }
        let start = floor_boundary(&self.text, range.start);
        let end = floor_boundary(&self.text, range.end).max(start);
        if &self.text[start..end] == text {
            return;
        }
        self.text.replace_range(start..end, text);
        self.dirty = true;
    }

    /// Atomically write the buffer back.
    ///
    /// No-op when clean. [`FsError::ReadOnly`] for read-only buffers;
    /// [`FsError::Conflict`] when the file was modified, replaced or deleted
    /// since it was opened or last saved (resolve with [`Self::reload`] or
    /// [`Self::save_overwrite`]).
    pub fn save(&mut self) -> Result<(), FsError> {
        if self.readonly {
            return Err(FsError::ReadOnly);
        }
        if !self.dirty {
            return Ok(());
        }
        // Strict pre-check (any mtime change, including backwards), then the
        // VFS re-checks right before the rename.
        match self.vfs.stat(&self.path) {
            Ok(st) if st.modified_ms != self.modified_ms => return Err(FsError::Conflict),
            Ok(st) if st.readonly => {
                self.readonly = true;
                return Err(FsError::ReadOnly);
            }
            Ok(_) => {}
            Err(FsError::NotFound) => return Err(FsError::Conflict),
            Err(e) => return Err(e),
        }
        self.write(self.modified_ms)
    }

    /// Write the buffer even if the file changed externally (explicit user
    /// choice after a conflict). Still refuses read-only files and symlinks.
    pub fn save_overwrite(&mut self) -> Result<(), FsError> {
        if self.readonly {
            return Err(FsError::ReadOnly);
        }
        self.write(None)
    }

    /// Discard edits and re-read the file from disk.
    pub fn reload(&mut self) -> Result<(), FsError> {
        let (text, stat) = load(self.vfs.as_ref(), &self.path)?;
        self.text = text;
        self.dirty = false;
        self.readonly = stat.readonly || stat.is_symlink;
        self.modified_ms = stat.modified_ms;
        Ok(())
    }

    fn write(&mut self, expected: Option<i64>) -> Result<(), FsError> {
        let stat = self
            .vfs
            .write_file_atomic(&self.path, self.text.as_bytes(), expected)?;
        self.modified_ms = stat.modified_ms;
        self.dirty = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use zenterm_fs::LocalVfs;

    fn setup(content: &[u8]) -> (tempfile::TempDir, String, Arc<dyn Vfs>) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.txt");
        std::fs::write(&p, content).unwrap();
        let s = p.to_str().unwrap().to_owned();
        (d, s, Arc::new(LocalVfs::new()))
    }

    /// Set the file's mtime to now ± `secs`.
    fn bump_mtime(p: &str, secs: i64) {
        let now = std::time::SystemTime::now();
        let d = std::time::Duration::from_secs(secs.unsigned_abs());
        let t = if secs < 0 { now - d } else { now + d };
        std::fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(t)
            .unwrap();
    }

    #[test]
    fn edit_save_roundtrip() {
        let (_d, p, vfs) = setup(b"hello");
        let mut b = EditBuffer::open(vfs, &p).unwrap();
        assert_eq!(b.text(), "hello");
        b.replace(0..5, "hello");
        assert!(!b.is_dirty(), "no-op edit is not dirty");
        b.replace(5..5, " world");
        b.replace(0..1, "H");
        assert!(b.is_dirty());
        b.save().unwrap();
        assert!(!b.is_dirty());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "Hello world");
        // A second save after another edit works with the updated mtime.
        b.replace(0..0, ">");
        b.save().unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), ">Hello world");
    }

    #[test]
    fn conflict_on_external_change_even_backwards() {
        let (_d, p, vfs) = setup(b"one");
        let mut b = EditBuffer::open(vfs, &p).unwrap();
        std::fs::write(&p, "external").unwrap();
        bump_mtime(&p, -3600);
        b.replace(0..0, "x");
        assert_eq!(b.save(), Err(FsError::Conflict));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "external");
        assert!(b.is_dirty());
        b.save_overwrite().unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "xone");
    }

    #[test]
    fn conflict_when_deleted_and_reload() {
        let (_d, p, vfs) = setup(b"one");
        let mut b = EditBuffer::open(vfs, &p).unwrap();
        b.replace(0..3, "two");
        std::fs::write(&p, "three").unwrap();
        bump_mtime(&p, 10);
        assert_eq!(b.save(), Err(FsError::Conflict));
        b.reload().unwrap();
        assert_eq!(b.text(), "three");
        assert!(!b.is_dirty());
        std::fs::remove_file(&p).unwrap();
        b.replace(0..0, "x");
        assert_eq!(b.save(), Err(FsError::Conflict));
    }

    #[cfg(unix)]
    #[test]
    fn readonly_refuses() {
        let (_d, p, vfs) = setup(b"x");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o444)).unwrap();
        let mut b = EditBuffer::open(vfs, &p).unwrap();
        assert!(b.is_readonly());
        b.replace(0..1, "y");
        assert_eq!(b.text(), "x");
        assert_eq!(b.save(), Err(FsError::ReadOnly));
        assert_eq!(b.save_overwrite(), Err(FsError::ReadOnly));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "x");
    }

    #[cfg(unix)]
    #[test]
    fn symlink_is_readonly() {
        let (d, p, vfs) = setup(b"target");
        let link = d.path().join("link.txt");
        std::os::unix::fs::symlink(&p, &link).unwrap();
        let b = EditBuffer::open(vfs, link.to_str().unwrap()).unwrap();
        assert!(b.is_readonly());
        assert_eq!(b.text(), "target");
    }

    #[test]
    fn rejects_binary_dirs_and_missing() {
        let (d, p, vfs) = setup(b"\xff\xfe\x00");
        assert_eq!(
            EditBuffer::open(vfs.clone(), &p).unwrap_err(),
            FsError::Unsupported
        );
        assert!(EditBuffer::open(vfs.clone(), d.path().to_str().unwrap()).is_err());
        assert_eq!(
            EditBuffer::open(vfs, d.path().join("nope").to_str().unwrap()).unwrap_err(),
            FsError::NotFound
        );
    }

    #[test]
    fn replace_clamps_and_respects_char_boundaries() {
        let (_d, p, vfs) = setup("héllo".as_bytes());
        let mut b = EditBuffer::open(vfs, &p).unwrap();
        b.replace(2..100, "!"); // 2 is inside 'é' → snaps to 1
        assert_eq!(b.text(), "h!");
        b.replace(50..60, "?");
        assert_eq!(b.text(), "h!?");
        #[allow(clippy::reversed_empty_ranges)]
        b.replace(3..1, "");
        assert_eq!(b.text(), "h!?");
    }
}
