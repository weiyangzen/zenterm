//! Local path containment: lexical folding plus symlink-escape checks.

use crate::types::FsError;
use std::path::{Component, Path, PathBuf};

/// Whether the final path component may be a symlink that is left unresolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FinalLink {
    /// The final component is resolved too (read, list, realpath, mkdir).
    Follow,
    /// The final component is operated on itself (lstat, write-replace, remove, rename).
    NoFollow,
}

pub(crate) fn reject_nul(s: &str) -> Result<(), FsError> {
    if s.contains('\0') {
        return Err(FsError::Io("path contains a NUL byte".into()));
    }
    Ok(())
}

/// Fold `.` and `..` in a relative path. Absolute paths, drive prefixes and `..`
/// that climbs above the start are rejected with [`FsError::Escape`].
pub(crate) fn fold_relative(rel: &Path) -> Result<PathBuf, FsError> {
    let mut out = PathBuf::new();
    for c in rel.components() {
        match c {
            Component::Normal(n) => out.push(n),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return Err(FsError::Escape);
                }
            }
            Component::RootDir | Component::Prefix(_) => return Err(FsError::Escape),
        }
    }
    Ok(out)
}

/// Lexically normalize an absolute path (`..` at the filesystem root stays at the root).
pub(crate) fn normalize_abs(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => out.push(c),
            Component::CurDir => {}
            Component::ParentDir => {
                if out.parent().is_some() {
                    out.pop();
                }
            }
        }
    }
    out
}

/// Verify that walking `canon_root/folded` never passes through a symlink that
/// resolves outside `canon_root`. Only existing components are checked: a
/// non-symlink component whose parent is inside the root is inside too, so
/// only symlinks need to be canonicalized. Dangling symlinks are refused
/// because following them could create files anywhere.
pub(crate) fn check_symlinks(canon_root: &Path, folded: &Path, final_link: FinalLink) -> Result<(), FsError> {
    let comps: Vec<Component<'_>> = folded.components().collect();
    let mut cur = canon_root.to_path_buf();
    for (i, c) in comps.iter().enumerate() {
        cur.push(c);
        let is_final = i + 1 == comps.len();
        let meta = match std::fs::symlink_metadata(&cur) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        if !meta.file_type().is_symlink() || (is_final && final_link == FinalLink::NoFollow) {
            continue;
        }
        match std::fs::canonicalize(&cur) {
            Ok(target) if target.starts_with(canon_root) => {}
            Ok(_) => return Err(FsError::SymlinkEscape),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(FsError::SymlinkEscape);
            }
            Err(e) if e.raw_os_error() == Some(libc_eloop()) => return Err(FsError::SymlinkEscape),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

#[cfg(unix)]
fn libc_eloop() -> i32 {
    libc::ELOOP
}

#[cfg(windows)]
fn libc_eloop() -> i32 {
    1921 // ERROR_CANT_RESOLVE_FILENAME
}

#[cfg(not(any(unix, windows)))]
fn libc_eloop() -> i32 {
    -1
}

/// Join `rel` under `root`, rejecting absolute paths, NUL bytes, `..` escapes
/// and symlinks (at any existing level, including the final component) that
/// resolve outside the canonical root. Returns a path under the canonical root.
pub fn safe_join(root: &Path, rel: &str) -> Result<PathBuf, FsError> {
    reject_nul(rel)?;
    let folded = fold_relative(Path::new(rel))?;
    let canon_root = std::fs::canonicalize(root)?;
    check_symlinks(&canon_root, &folded, FinalLink::Follow)?;
    Ok(canon_root.join(folded))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn folding() {
        assert_eq!(
            fold_relative(Path::new("a/./b/../c")).unwrap(),
            PathBuf::from("a/c")
        );
        assert_eq!(fold_relative(Path::new("")).unwrap(), PathBuf::new());
        assert_eq!(fold_relative(Path::new("a/..")).unwrap(), PathBuf::new());
        assert_eq!(fold_relative(Path::new("..")), Err(FsError::Escape));
        assert_eq!(fold_relative(Path::new("/a")), Err(FsError::Escape));
    }

    #[test]
    fn normalize() {
        assert_eq!(normalize_abs(Path::new("/a/b/../c/./d")), PathBuf::from("/a/c/d"));
        assert_eq!(normalize_abs(Path::new("/../..")), PathBuf::from("/"));
    }

    #[test]
    fn safe_join_cases() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        std::fs::create_dir(root.join("in")).unwrap();
        symlink(root.join("in"), root.join("inner_link")).unwrap();
        symlink("/nonexistent/zt-target", root.join("dangling")).unwrap();
        symlink(root.join("loop2"), root.join("loop1")).unwrap();
        symlink(root.join("loop1"), root.join("loop2")).unwrap();
        let canon = root.canonicalize().unwrap();
        assert_eq!(safe_join(root, "in/new.txt").unwrap(), canon.join("in/new.txt"));
        assert!(safe_join(root, "inner_link/x").is_ok(), "in-root symlink allowed");
        assert_eq!(safe_join(root, "dangling"), Err(FsError::SymlinkEscape));
        assert_eq!(safe_join(root, "dangling/x"), Err(FsError::SymlinkEscape));
        assert_eq!(safe_join(root, "loop1/x"), Err(FsError::SymlinkEscape));
        assert_eq!(
            safe_join(root, "a\0b"),
            Err(FsError::Io("path contains a NUL byte".into()))
        );
        assert_eq!(safe_join(root, ""), Ok(canon.clone()));
    }

    #[test]
    fn final_component_nofollow() {
        let d = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let canon = d.path().canonicalize().unwrap();
        symlink(out.path(), canon.join("ln")).unwrap();
        assert!(check_symlinks(&canon, Path::new("ln"), FinalLink::NoFollow).is_ok());
        assert_eq!(
            check_symlinks(&canon, Path::new("ln"), FinalLink::Follow),
            Err(FsError::SymlinkEscape)
        );
        assert_eq!(
            check_symlinks(&canon, Path::new("ln/x"), FinalLink::NoFollow),
            Err(FsError::SymlinkEscape),
            "intermediate symlinks are always checked"
        );
    }
}
