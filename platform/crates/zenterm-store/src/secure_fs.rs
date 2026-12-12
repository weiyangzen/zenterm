//! Owner-only filesystem preparation for the database (threat model T-15).
//!
//! * Missing parent directories are created and explicitly chmod-ed to `0700`
//!   (independent of the process umask).
//! * The database file is created by us with `O_EXCL` and chmod-ed to `0600`;
//!   an existing one must be a regular, singly-linked file and is tightened to `0600`.
//! * Symlinks at the db, `-wal` or `-shm` path are refused (no clobbering via planted links).
use crate::error::{Result, StoreError};
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
#[cfg(unix)]
use std::fs::{DirBuilder, Permissions};
use std::io::ErrorKind;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Mode of directories we create.
#[cfg(unix)]
pub(crate) const DIR_MODE: u32 = 0o700;
/// Mode of the database and its WAL sidecars.
#[cfg(unix)]
pub(crate) const FILE_MODE: u32 = 0o600;
/// SQLite sidecar suffixes in WAL mode.
pub(crate) const SIDECARS: [&str; 2] = ["-wal", "-shm"];

#[cfg(windows)]
fn strip_verbatim(p: PathBuf) -> PathBuf {
    match p.to_str() {
        Some(s) => {
            if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
                PathBuf::from(format!(r"\\{rest}"))
            } else if let Some(rest) = s.strip_prefix(r"\\?\") {
                PathBuf::from(rest)
            } else {
                p
            }
        }
        None => p,
    }
}

fn is_link(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        m.file_type().is_symlink() || zenterm_secrets::win_sec::is_reparse_point(m)
    }
    #[cfg(not(windows))]
    {
        m.file_type().is_symlink()
    }
}

/// `<db>-wal` / `<db>-shm` next to `db`.
pub(crate) fn sidecar_path(db: &Path, suffix: &str) -> PathBuf {
    let mut s: OsString = db.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Create missing parents (0700), then create or validate the db file (0600).
///
/// Returns the resolved path `realpath(parent)/file_name`: it contains no
/// symlinks, so it can be opened with `SQLITE_OPEN_NOFOLLOW` (which rejects a
/// symlink in *any* component, e.g. macOS `/var -> /private/var`), closing
/// the check-then-open race on a swapped-in link.
pub(crate) fn prepare_db_path(db: &Path) -> Result<PathBuf> {
    let Some(name) = db.file_name() else {
        return Err(StoreError::unsafe_path(db, "path has no file name"));
    };
    let parent = match db.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    ensure_private_dir(parent)?;
    let resolved = fs::canonicalize(parent)
        .map_err(|e| StoreError::io(parent, e))?
        .join(name);
    #[cfg(windows)]
    let resolved = strip_verbatim(resolved);
    for suffix in SIDECARS {
        refuse_symlink(&sidecar_path(&resolved, suffix))?;
    }
    ensure_private_file(&resolved)?;
    Ok(resolved)
}

/// `mkdir -p` with every newly created component at exactly `0700` on Unix,
/// or ensured private via protected owner-only DACL on Windows (rejecting reparse points).
///
/// On Unix, pre-existing directories are never chmod-ed (the parent may be a shared
/// location such as a home directory); a group/world-accessible one is logged.
#[cfg(unix)]
fn ensure_private_dir(dir: &Path) -> Result<()> {
    let mut missing = Vec::new();
    let mut cur = Some(dir);
    while let Some(d) = cur.filter(|d| !d.as_os_str().is_empty()) {
        match fs::metadata(d) {
            Ok(m) if m.is_dir() => {
                if d == dir && m.mode() & 0o077 != 0 {
                    tracing::warn!(dir = %d.display(), mode = format_args!("{:o}", m.mode() & 0o777),
                        "database directory is accessible by group/others");
                }
                break;
            }
            Ok(_) => return Err(StoreError::unsafe_path(d, "parent is not a directory")),
            Err(e) if e.kind() == ErrorKind::NotFound => missing.push(d),
            Err(e) => return Err(StoreError::io(d, e)),
        }
        cur = d.parent();
    }
    for d in missing.into_iter().rev() {
        match DirBuilder::new().mode(DIR_MODE).create(d) {
            Ok(()) => set_mode(d, DIR_MODE)?,
            // Lost a race with another creator: accept only a real directory.
            Err(e) if e.kind() == ErrorKind::AlreadyExists && d.is_dir() => {}
            Err(e) => return Err(StoreError::io(d, e)),
        }
    }
    Ok(())
}

#[cfg(windows)]
fn ensure_private_dir(dir: &Path) -> Result<()> {
    match fs::symlink_metadata(dir) {
        Ok(m) if zenterm_secrets::win_sec::is_reparse_point(&m) => {
            return Err(StoreError::unsafe_path(
                dir,
                "parent directory is a reparse point",
            ));
        }
        Ok(m) if !m.is_dir() => {
            return Err(StoreError::unsafe_path(dir, "parent is not a directory"));
        }
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let mut cur = dir.parent();
            while let Some(anc) = cur.filter(|d| !d.as_os_str().is_empty()) {
                match fs::symlink_metadata(anc) {
                    Ok(m) if !m.is_dir() && !zenterm_secrets::win_sec::is_reparse_point(&m) => {
                        return Err(StoreError::unsafe_path(anc, "parent is not a directory"));
                    }
                    Ok(_) => break,
                    Err(err) if err.kind() == ErrorKind::NotFound => cur = anc.parent(),
                    Err(err) => return Err(StoreError::io(anc, err)),
                }
            }
        }
        Err(e) => return Err(StoreError::io(dir, e)),
    }
    zenterm_secrets::fs_sec::ensure_private_dir(dir).map_err(|e| StoreError::io(dir, e))
}

#[cfg(not(any(unix, windows)))]
fn ensure_private_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir).map_err(|e| StoreError::io(dir, e))
}

/// Create the db file ourselves (so its mode never depends on umask) or validate an existing one.
fn ensure_private_file(db: &Path) -> Result<()> {
    match fs::symlink_metadata(db) {
        Ok(m) => validate_existing(db, &m),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            opts.mode(FILE_MODE);
            match opts.open(db) {
                Ok(file) => {
                    drop(file);
                    set_private_file(db)
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    let m = fs::symlink_metadata(db).map_err(|e| StoreError::io(db, e))?;
                    validate_existing(db, &m)
                }
                Err(e) => Err(StoreError::io(db, e)),
            }
        }
        Err(e) => Err(StoreError::io(db, e)),
    }
}

fn validate_existing(db: &Path, m: &fs::Metadata) -> Result<()> {
    let ft = m.file_type();
    if is_link(m) {
        return Err(StoreError::unsafe_path(db, "database path is a symlink"));
    }
    if !ft.is_file() {
        return Err(StoreError::unsafe_path(db, "database path is not a regular file"));
    }
    #[cfg(unix)]
    {
        if m.nlink() > 1 {
            return Err(StoreError::unsafe_path(
                db,
                "database file has multiple hard links",
            ));
        }
        if m.mode() & 0o777 != FILE_MODE {
            set_mode(db, FILE_MODE)?;
        }
    }
    #[cfg(windows)]
    {
        set_private_file(db)?;
    }
    Ok(())
}

fn refuse_symlink(p: &Path) -> Result<()> {
    match fs::symlink_metadata(p) {
        Ok(m) if is_link(&m) => Err(StoreError::unsafe_path(p, "sidecar path is a symlink")),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(StoreError::io(p, e)),
    }
}

/// Tighten existing `-wal`/`-shm` files to owner-only permissions. Returns `true` once both exist and are secured.
pub(crate) fn secure_sidecars(db: &Path) -> Result<bool> {
    let mut all = true;
    for suffix in SIDECARS {
        let p = sidecar_path(db, suffix);
        match fs::symlink_metadata(&p) {
            Ok(m) if is_link(&m) => {
                return Err(StoreError::unsafe_path(p, "sidecar path is a symlink"));
            }
            #[cfg(unix)]
            Ok(m) if m.mode() & 0o777 != FILE_MODE => set_mode(&p, FILE_MODE)?,
            #[cfg(windows)]
            Ok(_) => set_private_file(&p)?,
            #[cfg(not(windows))]
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => all = false,
            Err(e) => return Err(StoreError::io(p, e)),
        }
    }
    Ok(all)
}

fn set_private_file(p: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        set_mode(p, FILE_MODE)
    }
    #[cfg(windows)]
    {
        zenterm_secrets::fs_sec::set_private_file_permissions(p).map_err(|e| StoreError::io(p, e))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = p;
        Ok(())
    }
}

#[cfg(unix)]
fn set_mode(p: &Path, mode: u32) -> Result<()> {
    fs::set_permissions(p, Permissions::from_mode(mode)).map_err(|e| StoreError::io(p, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn mode(p: &Path) -> u32 {
        fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn creates_private_dirs_and_file() {
        let t = tempfile::tempdir().unwrap();
        let db = t.path().join("a/b/c/z.db");
        prepare_db_path(&db).unwrap();
        #[cfg(unix)]
        {
            for d in ["a", "a/b", "a/b/c"] {
                assert_eq!(mode(&t.path().join(d)), 0o700, "{d}");
            }
            assert_eq!(mode(&db), 0o600);
        }
        assert!(db.is_file());
        // idempotent
        prepare_db_path(&db).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn tightens_existing_loose_file() {
        let t = tempfile::tempdir().unwrap();
        let db = t.path().join("z.db");
        fs::write(&db, b"").unwrap();
        fs::set_permissions(&db, Permissions::from_mode(0o644)).unwrap();
        prepare_db_path(&db).unwrap();
        assert_eq!(mode(&db), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinked_db_and_sidecars() {
        let t = tempfile::tempdir().unwrap();
        let victim = t.path().join("victim");
        fs::write(&victim, b"precious").unwrap();
        let db = t.path().join("z.db");
        std::os::unix::fs::symlink(&victim, &db).unwrap();
        assert!(matches!(prepare_db_path(&db), Err(StoreError::UnsafePath { .. })));

        let db2 = t.path().join("y.db");
        std::os::unix::fs::symlink(&victim, sidecar_path(&db2, "-wal")).unwrap();
        assert!(matches!(
            prepare_db_path(&db2),
            Err(StoreError::UnsafePath { .. })
        ));
        assert_eq!(fs::read(&victim).unwrap(), b"precious");
    }

    #[test]
    fn refuses_hardlinks_and_directories() {
        let t = tempfile::tempdir().unwrap();
        let orig = t.path().join("orig");
        fs::write(&orig, b"").unwrap();
        #[cfg(unix)]
        {
            let db = t.path().join("z.db");
            fs::hard_link(&orig, &db).unwrap();
            assert!(matches!(prepare_db_path(&db), Err(StoreError::UnsafePath { .. })));
        }
        let dir = t.path().join("d.db");
        fs::create_dir(&dir).unwrap();
        assert!(matches!(
            prepare_db_path(&dir),
            Err(StoreError::UnsafePath { .. })
        ));
        let file_parent = orig.join("x.db");
        assert!(matches!(
            prepare_db_path(&file_parent),
            Err(StoreError::UnsafePath { .. })
        ));
    }

    #[test]
    fn sidecars_are_tightened() {
        let t = tempfile::tempdir().unwrap();
        let db = t.path().join("z.db");
        assert!(!secure_sidecars(&db).unwrap());
        for s in SIDECARS {
            let p = sidecar_path(&db, s);
            fs::write(&p, b"").unwrap();
            #[cfg(unix)]
            fs::set_permissions(&p, Permissions::from_mode(0o644)).unwrap();
        }
        assert!(secure_sidecars(&db).unwrap());
        #[cfg(unix)]
        for s in SIDECARS {
            assert_eq!(mode(&sidecar_path(&db, s)), 0o600);
        }
    }
}
