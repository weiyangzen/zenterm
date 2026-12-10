//! Layer-1 path identity (L1-02, L1-03, Z-2): canonical roots and deterministic workspace ids.
use crate::error::ModelError;
use sha2::{Digest, Sha256};
use std::path::{Component, Path, PathBuf};
use zenterm_core::{ConnectionRef, WorkspaceId};

/// Longest accepted root path, in bytes (L1-01).
pub const MAX_PATH_BYTES: usize = 4096;

/// Domain-separation tag for workspace identity hashes (Z-2).
const ID_DOMAIN: &[u8] = b"zenterm-workspace-v1\0";

/// Normalize a user-selected folder into the canonical root text used for identity.
///
/// * Local: must be absolute (never resolved against the process cwd), is
///   `canonicalize`d (symlinks, `.`, `..`, trailing `/`), and must be a directory.
/// * Remote (SSH/WSL): must be absolute; normalized lexically (`.`/`..`/duplicate
///   slashes) because the remote filesystem cannot be consulted here.
///
/// In both cases the result must be valid UTF-8, contain no control characters and
/// be at most [`MAX_PATH_BYTES`] long.
pub fn normalize_root(path: &Path, conn: &ConnectionRef) -> Result<String, ModelError> {
    let invalid = |reason: &'static str| ModelError::InvalidPath {
        path: path.to_path_buf(),
        reason,
    };
    let raw = path.to_str().ok_or_else(|| invalid("not valid UTF-8"))?;
    check_text(raw).map_err(invalid)?;
    let text = if conn.is_local() {
        if !path.is_absolute() {
            return Err(invalid("path must be absolute"));
        }
        let c = std::fs::canonicalize(path).map_err(|_| invalid("folder does not exist"))?;
        if !c.is_dir() {
            return Err(invalid("not a directory"));
        }
        zenterm_view_api::platform::strip_verbatim_path(&c)
            .into_os_string()
            .into_string()
            .map_err(|_| invalid("canonical path is not valid UTF-8"))?
    } else if raw.starts_with('/') {
        // Remote POSIX paths start with `/` even when the local host is Windows; keep `/` separators.
        lexical_normalize_posix(raw)
    } else {
        if !path.is_absolute() {
            return Err(invalid("path must be absolute"));
        }
        lexical_normalize(path)
            .into_os_string()
            .into_string()
            .map_err(|_| invalid("canonical path is not valid UTF-8"))?
    };
    check_text(&text).map_err(invalid)?;
    Ok(text)
}

/// Re-check that a stored local root still canonicalizes to itself (L1-07).
/// Remote roots are trusted as stored.
pub fn root_still_valid(root: &str, conn: &ConnectionRef) -> bool {
    if !conn.is_local() {
        return true;
    }
    std::fs::canonicalize(root).is_ok_and(|c| {
        c.is_dir() && zenterm_view_api::platform::strip_verbatim_path(&c).as_os_str() == root
    })
}

fn check_text(text: &str) -> Result<(), &'static str> {
    if text.is_empty() {
        return Err("path is empty");
    }
    if text.len() > MAX_PATH_BYTES {
        return Err("path is too long");
    }
    if text.chars().any(char::is_control) {
        return Err("path contains control characters");
    }
    Ok(())
}

/// Resolve `.`, `..`, and duplicate `/` lexically with POSIX `/` separators (`/..` stays `/`).
fn lexical_normalize_posix(raw: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in raw.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        "/".to_owned()
    } else {
        format!("/{}", parts.join("/"))
    }
}

/// Resolve `.` and `..` components without touching the filesystem (`/..` stays `/`).
fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for c in path.components() {
        match c {
            Component::Normal(s) => out.push(s),
            Component::ParentDir => {
                out.pop();
            }
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
        }
    }
    out
}

/// Deterministic workspace id: `ws-` + 128 bits of a domain-separated SHA-256 over
/// the connection and canonical root. Never derived from the alias or strip index.
pub fn workspace_id(conn: &ConnectionRef, root: &str) -> WorkspaceId {
    let mut h = Sha256::new();
    h.update(ID_DOMAIN);
    h.update(conn.to_string().as_bytes());
    h.update([0]);
    h.update(root.as_bytes());
    let digest = h.finalize();
    let mut id = String::with_capacity(WorkspaceId::PREFIX.len() + 33);
    id.push_str(WorkspaceId::PREFIX);
    id.push('-');
    for b in &digest[..16] {
        id.push(char::from_digit(u32::from(b >> 4), 16).unwrap_or('0'));
        id.push(char::from_digit(u32::from(b & 0xf), 16).unwrap_or('0'));
    }
    WorkspaceId::new(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn local_paths_canonicalize_to_one_identity() {
        let d = tempfile::tempdir().unwrap();
        let real = d.path().join("proj");
        std::fs::create_dir(&real).unwrap();
        let link = d.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let local = ConnectionRef::Local;
        let a = normalize_root(&real, &local).unwrap();
        for alias in [real.join("."), real.join("../proj"), link.clone(), real.join("")] {
            assert_eq!(normalize_root(&alias, &local).unwrap(), a, "{alias:?}");
        }
        assert_eq!(workspace_id(&local, &a), workspace_id(&local, &a));
        assert!(root_still_valid(&a, &local));
        assert!(!root_still_valid(link.to_str().unwrap(), &local));
    }

    #[test]
    fn rejects_relative_missing_files_and_control_chars() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("f");
        std::fs::write(&file, "x").unwrap();
        let local = ConnectionRef::Local;
        for bad in [
            PathBuf::from("relative/dir"),
            PathBuf::from(""),
            d.path().join("missing"),
            file,
            d.path().join("a\u{1b}b"),
            PathBuf::from(format!("/{}", "a".repeat(MAX_PATH_BYTES))),
        ] {
            assert!(normalize_root(&bad, &local).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn remote_paths_normalize_lexically() {
        let ssh: ConnectionRef = "ssh://me@box:22".parse().unwrap();
        assert_eq!(
            normalize_root(Path::new("/srv/./a/../b/"), &ssh).unwrap(),
            "/srv/b"
        );
        assert_eq!(normalize_root(Path::new("/../.."), &ssh).unwrap(), "/");
        assert!(normalize_root(Path::new("srv"), &ssh).is_err());
    }

    #[test]
    fn ids_are_domain_separated_by_connection() {
        let ssh: ConnectionRef = "ssh://box".parse().unwrap();
        let a = workspace_id(&ConnectionRef::Local, "/p");
        let b = workspace_id(&ssh, "/p");
        assert_ne!(a, b);
        assert_ne!(a, workspace_id(&ConnectionRef::Local, "/q"));
        let rest = a.as_str().strip_prefix("ws-").unwrap();
        assert_eq!(rest.len(), 32);
        assert!(rest.bytes().all(|c| c.is_ascii_hexdigit()));
    }
}
