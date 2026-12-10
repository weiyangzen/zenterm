//! Cross-platform private directory creation, owner-only permissions, and atomic private writes.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Creates `dir` (recursively) if absent, rejects symlink/reparse directories,
/// verifies same-user ownership on Unix, and applies owner-only permissions
/// (`0o700` on Unix, protected current-user DACL on Windows).
pub fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    if dir.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "directory path must not be empty",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
        if let Ok(meta) = fs::symlink_metadata(dir) {
            if meta.file_type().is_symlink() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!("refusing symlink directory {}", dir.display()),
                ));
            }
        } else {
            fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        }
        let meta = fs::symlink_metadata(dir)?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} is not a regular directory", dir.display()),
            ));
        }
        let me = rustix::process::geteuid().as_raw();
        if meta.uid() != me {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("directory {} is owned by uid {}", dir.display(), meta.uid()),
            ));
        }
        if meta.permissions().mode() & 0o777 != 0o700 {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        if let Ok(meta) = fs::symlink_metadata(dir) {
            if crate::win_sec::is_reparse_point(&meta) {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!("refusing reparse-point directory {}", dir.display()),
                ));
            }
        } else {
            fs::create_dir_all(dir)?;
        }
        let meta = fs::symlink_metadata(dir)?;
        if crate::win_sec::is_reparse_point(&meta) || !meta.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} is not a regular directory", dir.display()),
            ));
        }
        crate::win_sec::apply_owner_only_dacl(dir, true)
    }
}

/// Applies owner-only permissions (`0o600` on Unix, protected current-user DACL on Windows)
/// to an existing non-symlink file.
pub fn set_private_file_permissions(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.file_type().is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("refusing symlink file {}", path.display()),
            ));
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
    }
    #[cfg(windows)]
    {
        if crate::win_sec::is_reparse_point(&meta) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("refusing reparse-point file {}", path.display()),
            ));
        }
        crate::win_sec::apply_owner_only_dacl(path, false)
    }
}

/// Atomically writes `data` to `path` with owner-only permissions and zero world-readable window,
/// creating and hardening the parent directory to owner-only (`0o700` / protected DACL).
/// Always closes the temporary file handle before renaming (required on Windows NTFS).
pub fn write_private_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    write_private_atomic_inner(path, data, true)
}

/// Like [`write_private_atomic`], but does not alter the permissions or require UID ownership of
/// the parent directory (appropriate for user-chosen export folders such as `~/Downloads`,
/// iCloud Drive, or `/tmp`). The file itself is still created exclusively with `0o600` / owner-only
/// NTFS DACL before atomic rename.
pub fn write_private_export_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    write_private_atomic_inner(path, data, false)
}

fn write_private_atomic_inner(path: &Path, data: &[u8], tighten_parent: bool) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "target path has no parent directory")
    })?;
    if !parent.as_os_str().is_empty() {
        if tighten_parent {
            ensure_private_dir(parent)?;
        } else {
            fs::create_dir_all(parent)?;
        }
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        let is_link = meta.file_type().is_symlink() || {
            #[cfg(windows)]
            {
                crate::win_sec::is_reparse_point(&meta)
            }
            #[cfg(not(windows))]
            {
                false
            }
        };
        if is_link {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("refusing to overwrite symlink {}", path.display()),
            ));
        }
    }
    let tmp = unique_tmp_path(parent, path);
    let write_res = (|| -> io::Result<()> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        #[cfg(windows)]
        {
            crate::win_sec::apply_owner_only_dacl(&tmp, false)?;
        }
        fs::rename(&tmp, path)
    })();
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    #[cfg(unix)]
    if write_res.is_ok() && !parent.as_os_str().is_empty() {
        if let Ok(d) = fs::File::open(parent) {
            let _ = d.sync_all();
        }
    }
    write_res
}

fn unique_tmp_path(parent: &Path, target: &Path) -> PathBuf {
    let stem = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("zenterm");
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let cand = parent.join(format!(".{stem}.{pid}.{seq}.tmp"));
        if !cand.exists() {
            return cand;
        }
    }
    parent.join(format!(".{stem}.{pid}.fallback.tmp"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_private_write_replaces_content() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("priv/file.dat");
        write_private_atomic(&p, b"one").unwrap();
        write_private_atomic(&p, b"two").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"two");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(
                fs::metadata(p.parent().unwrap()).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
    }
}
