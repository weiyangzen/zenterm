//! Local filesystem backend.

use crate::path::{FinalLink, check_symlinks, fold_relative, normalize_abs, reject_nul};
use crate::types::{DirEntry, FileStat, FsError, Vfs, is_dot_hidden, temp_name};
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use zenterm_view_api::ConnectionRef;

#[derive(Clone, Debug)]
struct Root {
    /// Canonical root (symlinks resolved); every operation stays under it.
    canonical: PathBuf,
    /// The root as given by the caller (accepted as an alias prefix).
    given: PathBuf,
}

/// The local filesystem, optionally confined to a root directory.
///
/// Even unrestricted, writes never follow a symlink in the final component.
#[derive(Clone, Debug, Default)]
pub struct LocalVfs {
    root: Option<Root>,
}

pub(crate) fn system_time_ms(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_millis()).unwrap_or(i64::MAX),
        Err(e) => i64::try_from(e.duration().as_millis()).map_or(i64::MIN, |v| -v),
    }
}

fn modified_ms(m: &Metadata) -> Option<i64> {
    m.modified().ok().map(system_time_ms)
}

#[cfg(unix)]
fn mode_of(m: &Metadata) -> u32 {
    use std::os::unix::fs::MetadataExt;
    m.mode()
}

#[cfg(not(unix))]
fn mode_of(_m: &Metadata) -> u32 {
    0
}

#[cfg(target_os = "macos")]
fn os_hidden(m: &Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    m.st_flags() & libc::UF_HIDDEN != 0
}

#[cfg(windows)]
fn os_hidden(m: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    (m.file_attributes() & 0x2) != 0
}

#[cfg(not(any(target_os = "macos", windows)))]
fn os_hidden(_m: &Metadata) -> bool {
    false
}

fn path_string(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Fails with [`FsError::Conflict`] when the on-disk file is newer than the
/// caller's snapshot, or vanished since it was read.
fn check_conflict(existing: Option<&Metadata>, expected_ms: Option<i64>) -> Result<(), FsError> {
    let Some(expected) = expected_ms else {
        return Ok(());
    };
    match existing.map(modified_ms) {
        None => Err(FsError::Conflict),
        Some(Some(current)) if current > expected => Err(FsError::Conflict),
        Some(_) => Ok(()),
    }
}

/// `lstat` that maps "does not exist" to `None`.
fn lstat_opt(p: &Path) -> Result<Option<Metadata>, FsError> {
    match fs::symlink_metadata(p) {
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Removes the temp file unless the rename succeeded.
struct TempGuard(Option<PathBuf>);

impl Drop for TempGuard {
    fn drop(&mut self) {
        if let Some(p) = self.0.take()
            && let Err(e) = fs::remove_file(&p)
        {
            tracing::warn!(path = %p.display(), error = %e, "failed to remove temp file");
        }
    }
}

fn open_nofollow(opts: &mut OpenOptions) -> &mut OpenOptions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT: open the link itself rather than following it.
        opts.custom_flags(0x0020_0000);
    }
    opts
}

#[cfg(windows)]
fn reject_opened_reparse(file: &File) -> Result<(), FsError> {
    use std::os::windows::fs::MetadataExt;
    // FILE_ATTRIBUTE_REPARSE_POINT (0x0400).
    if (file.metadata()?.file_attributes() & 0x0400) != 0 {
        return Err(FsError::SymlinkEscape);
    }
    Ok(())
}

/// Create the temp file exclusively next to the target.
fn create_temp(dir: &Path, name: &str, existing_mode: Option<u32>) -> Result<(File, PathBuf), FsError> {
    for _ in 0..8 {
        let tmp = dir.join(temp_name(name));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        open_nofollow(&mut opts);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // New files get the conventional 0666 & !umask; replacements start
            // private and receive the original mode below.
            opts.mode(if existing_mode.is_some() { 0o600 } else { 0o666 });
        }
        #[cfg(not(unix))]
        let _ = existing_mode;
        match opts.open(&tmp) {
            Ok(f) => {
                #[cfg(windows)]
                reject_opened_reparse(&f)?;
                return Ok((f, tmp));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(FsError::Io("could not create a unique temp file".into()))
}

impl LocalVfs {
    /// Unrestricted local filesystem (paths are used as given; relative paths
    /// are resolved against the process working directory).
    pub fn new() -> Self {
        Self { root: None }
    }

    /// A filesystem confined to `root`: every path must resolve (lexically and
    /// through symlinks) inside the canonical root.
    pub fn contained(root: &Path) -> Result<Self, FsError> {
        let canonical = fs::canonicalize(root)?;
        if !fs::metadata(&canonical)?.is_dir() {
            return Err(FsError::Io("root is not a directory".into()));
        }
        Ok(Self {
            root: Some(Root {
                canonical,
                given: normalize_abs(&std::path::absolute(root)?),
            }),
        })
    }

    /// The canonical root, if confined.
    pub fn root(&self) -> Option<&Path> {
        self.root.as_ref().map(|r| r.canonical.as_path())
    }

    /// Map a caller path to an absolute local path that satisfies the policy.
    fn resolve(&self, path: &str, final_link: FinalLink) -> Result<PathBuf, FsError> {
        reject_nul(path)?;
        let p = Path::new(path);
        let Some(root) = &self.root else {
            return Ok(normalize_abs(&std::path::absolute(p)?));
        };
        let rel = if p.is_absolute() {
            let n = normalize_abs(p);
            n.strip_prefix(&root.canonical)
                .or_else(|_| n.strip_prefix(&root.given))
                .map_err(|_| FsError::Escape)?
                .to_path_buf()
        } else {
            p.to_path_buf()
        };
        let folded = fold_relative(&rel)?;
        check_symlinks(&root.canonical, &folded, final_link)?;
        Ok(root.canonical.join(folded))
    }

    fn is_root(&self, p: &Path) -> bool {
        match &self.root {
            Some(r) => p == r.canonical,
            None => p.parent().is_none(),
        }
    }

    /// Metadata of a symlink's target when following it is permitted.
    fn permitted_target_meta(&self, link: &Path) -> Option<Metadata> {
        match &self.root {
            None => fs::metadata(link).ok(),
            Some(r) => {
                let target = fs::canonicalize(link).ok()?;
                target
                    .starts_with(&r.canonical)
                    .then(|| fs::metadata(&target).ok())?
            }
        }
    }

    fn stat_resolved(&self, p: &Path) -> Result<FileStat, FsError> {
        let lmeta = fs::symlink_metadata(p)?;
        let is_symlink = lmeta.file_type().is_symlink();
        let eff = if is_symlink {
            self.permitted_target_meta(p).unwrap_or_else(|| lmeta.clone())
        } else {
            lmeta.clone()
        };
        Ok(FileStat {
            path: path_string(p),
            is_dir: eff.is_dir(),
            is_symlink,
            size: eff.len(),
            modified_ms: modified_ms(&eff),
            readonly: eff.permissions().readonly(),
        })
    }

    /// Open a permitted file for reading. In confined mode the canonical
    /// target is opened with `O_NOFOLLOW`, so a symlink swapped in after the
    /// containment check cannot redirect the read.
    fn open_read(&self, p: &Path) -> Result<File, FsError> {
        let Some(root) = &self.root else {
            return Ok(File::open(p)?);
        };
        let target = fs::canonicalize(p)?;
        if !target.starts_with(&root.canonical) {
            return Err(FsError::SymlinkEscape);
        }
        let mut opts = OpenOptions::new();
        opts.read(true);
        let file = open_nofollow(&mut opts).open(&target)?;
        #[cfg(windows)]
        reject_opened_reparse(&file)?;
        Ok(file)
    }
}

impl Vfs for LocalVfs {
    fn connection(&self) -> ConnectionRef {
        ConnectionRef::Local
    }

    fn stat(&self, path: &str) -> Result<FileStat, FsError> {
        let p = self.resolve(path, FinalLink::NoFollow)?;
        self.stat_resolved(&p)
    }

    fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>, FsError> {
        let dir = self.resolve(path, FinalLink::Follow)?;
        let mut out = Vec::new();
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let entry_path = entry.path();
            // DirEntry::metadata does not traverse symlinks.
            let lmeta = entry.metadata()?;
            let is_symlink = lmeta.file_type().is_symlink();
            let eff = if is_symlink {
                self.permitted_target_meta(&entry_path)
                    .unwrap_or_else(|| lmeta.clone())
            } else {
                lmeta.clone()
            };
            out.push(DirEntry {
                hidden: is_dot_hidden(&name) || os_hidden(&lmeta),
                name,
                path: path_string(&entry_path),
                is_dir: eff.is_dir(),
                is_symlink,
                size: eff.len(),
                modified_ms: modified_ms(&eff),
                mode: mode_of(&lmeta),
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn read_file(&self, path: &str, max_bytes: u64) -> Result<Vec<u8>, FsError> {
        let p = self.resolve(path, FinalLink::Follow)?;
        let file = self.open_read(&p)?;
        let meta = file.metadata()?;
        if meta.is_dir() {
            return Err(FsError::Io("is a directory".into()));
        }
        if meta.len() > max_bytes {
            return Err(FsError::TooLarge);
        }
        let cap = usize::try_from(meta.len().min(max_bytes)).unwrap_or(0);
        let mut buf = Vec::with_capacity(cap);
        file.take(max_bytes.saturating_add(1)).read_to_end(&mut buf)?;
        if buf.len() as u64 > max_bytes {
            return Err(FsError::TooLarge);
        }
        Ok(buf)
    }

    fn write_file_atomic(
        &self,
        path: &str,
        data: &[u8],
        expected_modified_ms: Option<i64>,
    ) -> Result<FileStat, FsError> {
        let p = self.resolve(path, FinalLink::NoFollow)?;
        let (Some(dir), Some(name)) = (p.parent(), p.file_name()) else {
            return Err(FsError::Escape);
        };
        let name = name.to_string_lossy().into_owned();
        let existing = lstat_opt(&p)?;
        if let Some(m) = &existing {
            if m.file_type().is_symlink() {
                return Err(FsError::SymlinkEscape);
            }
            if m.is_dir() {
                return Err(FsError::Io("is a directory".into()));
            }
        }
        check_conflict(existing.as_ref(), expected_modified_ms)?;
        let existing_mode = existing.as_ref().map(|m| mode_of(m) & 0o7777);

        let (mut file, tmp) = create_temp(dir, &name, existing_mode)?;
        let mut guard = TempGuard(Some(tmp.clone()));
        file.write_all(data)?;
        #[cfg(unix)]
        if let Some(mode) = existing_mode {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(mode))?;
        }
        file.sync_all()?;
        drop(file);

        // Re-validate right before the swap (narrows the race window).
        let current = lstat_opt(&p)?;
        if current.as_ref().is_some_and(|m| m.file_type().is_symlink()) {
            return Err(FsError::SymlinkEscape);
        }
        check_conflict(current.as_ref(), expected_modified_ms)?;
        // rename(2) replaces a destination symlink itself; it never follows it.
        fs::rename(&tmp, &p)?;
        guard.0 = None;
        match File::open(dir).and_then(|d| d.sync_all()) {
            Ok(()) => {}
            Err(e) => tracing::debug!(dir = %dir.display(), error = %e, "directory fsync failed"),
        }
        self.stat_resolved(&p)
    }

    fn rename(&self, from: &str, to: &str) -> Result<(), FsError> {
        let f = self.resolve(from, FinalLink::NoFollow)?;
        let t = self.resolve(to, FinalLink::NoFollow)?;
        if self.is_root(&f) || self.is_root(&t) {
            return Err(FsError::PermissionDenied);
        }
        fs::symlink_metadata(&f)?;
        if lstat_opt(&t)?.is_some() {
            return Err(FsError::Io("destination already exists".into()));
        }
        Ok(fs::rename(&f, &t)?)
    }

    fn remove(&self, path: &str, to_trash: bool) -> Result<(), FsError> {
        let p = self.resolve(path, FinalLink::NoFollow)?;
        if self.is_root(&p) {
            return Err(FsError::PermissionDenied);
        }
        let meta = fs::symlink_metadata(&p)?;
        if to_trash {
            return trash::delete(&p).map_err(|e| FsError::Io(format!("move to trash failed: {e}")));
        }
        // symlink_metadata: a symlink to a directory is removed as a link, and
        // remove_dir_all never follows symlinks inside the tree.
        if meta.is_dir() {
            Ok(fs::remove_dir_all(&p)?)
        } else {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                // Directory symlinks and NTFS junctions carry FILE_ATTRIBUTE_DIRECTORY (0x10)
                // and must be removed with `remove_dir` rather than `remove_file`.
                if (meta.file_attributes() & 0x10) != 0 {
                    return Ok(fs::remove_dir(&p)?);
                }
            }
            Ok(fs::remove_file(&p)?)
        }
    }

    fn mkdir(&self, path: &str) -> Result<(), FsError> {
        let p = self.resolve(path, FinalLink::Follow)?;
        match fs::create_dir(&p) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                Err(FsError::Io("already exists".into()))
            }
            Err(e) => Err(e.into()),
        }
    }

    fn realpath(&self, path: &str) -> Result<String, FsError> {
        let p = self.resolve(path, FinalLink::Follow)?;
        let c = fs::canonicalize(&p)?;
        if let Some(r) = &self.root
            && !c.starts_with(&r.canonical)
        {
            return Err(FsError::SymlinkEscape);
        }
        Ok(path_string(&c))
    }

    fn chmod(&self, path: &str, mode: u32) -> Result<(), FsError> {
        let p = self.resolve(path, FinalLink::NoFollow)?;
        let meta = fs::symlink_metadata(&p)?;
        if meta.file_type().is_symlink() {
            return Err(FsError::SymlinkEscape);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&p, fs::Permissions::from_mode(mode & 0o7777))?;
            Ok(())
        }
        #[cfg(not(unix))]
        {
            let _ = mode;
            Err(FsError::Unsupported)
        }
    }

    fn read_stream(
        &self,
        path: &str,
        chunk_size: usize,
        on_chunk: &mut dyn FnMut(&[u8]) -> Result<(), FsError>,
    ) -> Result<u64, FsError> {
        let p = self.resolve(path, FinalLink::Follow)?;
        let meta = fs::metadata(&p)?;
        if meta.is_dir() {
            return Err(FsError::Io("is a directory".into()));
        }
        let mut file = File::open(&p)?;
        let mut buf = vec![0u8; chunk_size.max(1024)];
        let mut total = 0u64;
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            on_chunk(&buf[..n])?;
            total = total.saturating_add(n as u64);
        }
        Ok(total)
    }

    fn write_stream(
        &self,
        path: &str,
        next_chunk: &mut dyn FnMut() -> Result<Option<Vec<u8>>, FsError>,
    ) -> Result<FileStat, FsError> {
        let p = self.resolve(path, FinalLink::NoFollow)?;
        let dir = p.parent().ok_or(FsError::Escape)?;
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(FsError::Escape)?
            .to_owned();
        let existing = lstat_opt(&p)?;
        if let Some(m) = &existing {
            if m.file_type().is_symlink() {
                return Err(FsError::SymlinkEscape);
            }
            if m.is_dir() {
                return Err(FsError::Io("is a directory".into()));
            }
        }
        let existing_mode = existing.as_ref().map(|m| mode_of(m) & 0o7777);
        let (mut file, tmp) = create_temp(dir, &name, existing_mode)?;
        let mut guard = TempGuard(Some(tmp.clone()));
        while let Some(chunk) = next_chunk()? {
            file.write_all(&chunk)?;
        }
        #[cfg(unix)]
        if let Some(mode) = existing_mode {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(mode))?;
        }
        file.sync_all()?;
        drop(file);

        let current = lstat_opt(&p)?;
        if current.as_ref().is_some_and(|m| m.file_type().is_symlink()) {
            return Err(FsError::SymlinkEscape);
        }
        fs::rename(&tmp, &p)?;
        guard.0 = None;
        self.stat_resolved(&p)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn setup() -> (tempfile::TempDir, PathBuf, LocalVfs) {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let v = LocalVfs::contained(&root).unwrap();
        (d, root, v)
    }

    fn s(p: &Path) -> String {
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn relative_and_alias_paths_resolve_under_root() {
        let (d, root, _) = setup();
        let v = LocalVfs::contained(d.path()).unwrap();
        v.write_file_atomic("rel.txt", b"r", None).unwrap();
        assert_eq!(fs::read(root.join("rel.txt")).unwrap(), b"r");
        // The non-canonical spelling of the root (e.g. /var vs /private/var) is accepted.
        let alias = d.path().join("rel.txt");
        assert_eq!(v.read_file(&s(&alias), 10).unwrap(), b"r");
        assert_eq!(v.read_file("../x", 10), Err(FsError::Escape));
    }

    #[test]
    fn atomic_write_preserves_mode_and_reports_stat() {
        let (_d, root, v) = setup();
        let f = root.join("script.sh");
        fs::write(&f, b"old").unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o751)).unwrap();
        let st = v.write_file_atomic(&s(&f), b"new!", None).unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"new!");
        assert_eq!(fs::metadata(&f).unwrap().permissions().mode() & 0o7777, 0o751);
        assert_eq!(st.size, 4);
        assert!(!st.is_dir && !st.is_symlink);
    }

    #[test]
    fn conflict_rules() {
        let (_d, root, v) = setup();
        let p = s(&root.join("c.txt"));
        let st = v.write_file_atomic(&p, b"1", None).unwrap();
        let m = st.modified_ms.unwrap();
        assert!(
            v.write_file_atomic(&p, b"2", Some(m)).is_ok(),
            "unchanged mtime is fine"
        );
        assert_eq!(
            v.write_file_atomic(&p, b"3", Some(m - 10_000)),
            Err(FsError::Conflict)
        );
        let gone = s(&root.join("gone.txt"));
        assert_eq!(v.write_file_atomic(&gone, b"x", Some(m)), Err(FsError::Conflict));
        assert!(!root.join("gone.txt").exists());
    }

    #[test]
    fn write_into_symlinked_dir_outside_is_refused() {
        let (_d, root, v) = setup();
        let out = tempfile::tempdir().unwrap();
        symlink(out.path(), root.join("out")).unwrap();
        assert_eq!(
            v.write_file_atomic(&s(&root.join("out/x")), b"x", None),
            Err(FsError::SymlinkEscape)
        );
        assert!(!out.path().join("x").exists());
        assert_eq!(v.read_dir(&s(&root.join("out"))), Err(FsError::SymlinkEscape));
        assert_eq!(v.mkdir(&s(&root.join("out/d"))), Err(FsError::SymlinkEscape));
    }

    #[test]
    fn in_root_symlinks_are_followed_for_reads() {
        let (_d, root, v) = setup();
        fs::create_dir(root.join("real")).unwrap();
        fs::write(root.join("real/f"), b"data").unwrap();
        symlink(root.join("real"), root.join("alias")).unwrap();
        assert_eq!(v.read_file(&s(&root.join("alias/f")), 10).unwrap(), b"data");
        let st = v.stat(&s(&root.join("alias"))).unwrap();
        assert!(st.is_symlink && st.is_dir);
        let ents = v.read_dir(&s(&root)).unwrap();
        let a = ents.iter().find(|e| e.name == "alias").unwrap();
        assert!(a.is_symlink && a.is_dir);
    }

    #[test]
    fn symlink_out_of_root_is_listed_but_not_followed() {
        let (_d, root, v) = setup();
        let out = tempfile::tempdir().unwrap();
        fs::write(out.path().join("secret"), b"s").unwrap();
        symlink(out.path().join("secret"), root.join("leak")).unwrap();
        assert_eq!(
            v.read_file(&s(&root.join("leak")), 10),
            Err(FsError::SymlinkEscape)
        );
        assert_eq!(v.realpath(&s(&root.join("leak"))), Err(FsError::SymlinkEscape));
        let st = v.stat(&s(&root.join("leak"))).unwrap();
        assert!(st.is_symlink && !st.is_dir);
        // The link itself can be removed; the target survives.
        v.remove(&s(&root.join("leak")), false).unwrap();
        assert!(out.path().join("secret").exists());
    }

    #[test]
    fn remove_dir_does_not_follow_symlinks_out() {
        let (_d, root, v) = setup();
        let out = tempfile::tempdir().unwrap();
        fs::write(out.path().join("keep"), b"k").unwrap();
        fs::create_dir(root.join("tree")).unwrap();
        symlink(out.path(), root.join("tree/outlink")).unwrap();
        v.remove(&s(&root.join("tree")), false).unwrap();
        assert!(!root.join("tree").exists());
        assert!(out.path().join("keep").exists());
        assert_eq!(v.remove(&s(&root), false), Err(FsError::PermissionDenied));
    }

    #[test]
    fn rename_rules() {
        let (_d, root, v) = setup();
        fs::write(root.join("a"), b"a").unwrap();
        fs::write(root.join("b"), b"b").unwrap();
        assert!(
            v.rename(&s(&root.join("a")), &s(&root.join("b"))).is_err(),
            "no clobber"
        );
        v.rename(&s(&root.join("a")), &s(&root.join("c"))).unwrap();
        assert!(root.join("c").exists() && !root.join("a").exists());
        assert_eq!(
            v.rename(&s(&root.join("nope")), &s(&root.join("d"))),
            Err(FsError::NotFound)
        );
    }

    #[test]
    fn read_limits_and_errors() {
        let (_d, root, v) = setup();
        fs::write(root.join("f"), b"12345").unwrap();
        assert_eq!(v.read_file(&s(&root.join("f")), 5).unwrap(), b"12345");
        assert_eq!(v.read_file(&s(&root.join("f")), 4), Err(FsError::TooLarge));
        assert_eq!(v.read_file(&s(&root.join("missing")), 4), Err(FsError::NotFound));
        assert!(v.read_file(&s(&root), 4).is_err());
        assert_eq!(v.connection(), ConnectionRef::Local);
    }

    #[test]
    fn mkdir_and_existing() {
        let (_d, root, v) = setup();
        v.mkdir(&s(&root.join("d"))).unwrap();
        assert!(v.mkdir(&s(&root.join("d"))).is_err());
        assert!(v.stat(&s(&root.join("d"))).unwrap().is_dir);
    }

    #[test]
    fn unrestricted_allows_outside_but_not_symlink_writes() {
        let d = tempfile::tempdir().unwrap();
        let v = LocalVfs::new();
        let p = s(&d.path().join("x"));
        v.write_file_atomic(&p, b"x", None).unwrap();
        assert_eq!(v.read_file(&p, 10).unwrap(), b"x");
        symlink(d.path().join("x"), d.path().join("ln")).unwrap();
        assert_eq!(
            v.write_file_atomic(&s(&d.path().join("ln")), b"y", None),
            Err(FsError::SymlinkEscape)
        );
        assert_eq!(v.remove("/", false), Err(FsError::PermissionDenied));
    }

    #[test]
    fn temp_name_shape() {
        let n = temp_name("file.txt");
        assert!(n.starts_with(".zt-file.txt.") && n.ends_with(".tmp"));
        assert!(temp_name(&"é".repeat(300)).len() < 255);
    }
}
