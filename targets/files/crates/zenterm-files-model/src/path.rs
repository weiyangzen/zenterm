//! POSIX path helpers for explorer locations.
//!
//! Locations are absolute POSIX strings on some [`ConnectionRef`](zenterm_view_api::ConnectionRef).
//! They are validated (absolute, no NUL, no control characters) and lexically normalized
//! (`.`/`..` folded, duplicate and trailing slashes removed) — the same "logical" semantics
//! a shell uses for `cd ..`. Filesystem containment (symlinks) is enforced by the VFS.
use zenterm_fs::FsError;

/// Validate and normalize an absolute location. Relative paths, NUL bytes and control
/// characters are rejected; `..` at the root stays at the root.
pub fn normalize_location(path: &str) -> Result<String, FsError> {
    if path.contains('\0') {
        return Err(FsError::Io("path contains a NUL byte".into()));
    }
    if path.chars().any(char::is_control) {
        return Err(FsError::Io("path contains a control character".into()));
    }
    if !path.starts_with('/') {
        return Err(FsError::Escape);
    }
    let mut parts: Vec<&str> = Vec::new();
    for comp in path.split('/') {
        match comp {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            name => parts.push(name),
        }
    }
    if parts.is_empty() {
        return Ok("/".into());
    }
    let mut out = String::with_capacity(path.len());
    for p in parts {
        out.push('/');
        out.push_str(p);
    }
    Ok(out)
}

/// Validate a single entry name used for a mutation (create/rename/remove): non-empty,
/// not `.`/`..`, no `/`, no NUL or control characters, at most 255 bytes.
pub fn validate_name(name: &str) -> Result<(), FsError> {
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        || name.len() > 255
        || name.contains('/')
        || name.chars().any(char::is_control);
    if bad {
        return Err(FsError::Escape);
    }
    Ok(())
}

/// Join a validated entry name under directory `dir`.
pub fn join_name(dir: &str, name: &str) -> Result<String, FsError> {
    validate_name(name)?;
    Ok(if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    })
}

/// Parent of a normalized absolute location (`None` at `/`).
pub fn parent(path: &str) -> Option<String> {
    if path == "/" {
        return None;
    }
    match path.rfind('/') {
        Some(0) => Some("/".into()),
        Some(i) => Some(path[..i].to_string()),
        None => None,
    }
}

/// Breadcrumb segments of a normalized absolute location: `(label, path)` from the root.
pub fn breadcrumbs(path: &str) -> Vec<(String, String)> {
    let mut out = vec![("/".to_string(), "/".to_string())];
    let mut acc = String::new();
    for comp in path.split('/').filter(|c| !c.is_empty()) {
        acc.push('/');
        acc.push_str(comp);
        out.push((comp.to_string(), acc.clone()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_logically() {
        assert_eq!(normalize_location("/a/./b/../c/").unwrap(), "/a/c");
        assert_eq!(normalize_location("//a//b").unwrap(), "/a/b");
        assert_eq!(normalize_location("/../..").unwrap(), "/");
        assert_eq!(normalize_location("/").unwrap(), "/");
    }

    #[test]
    fn rejects_bad_locations() {
        assert_eq!(normalize_location("relative/path"), Err(FsError::Escape));
        assert_eq!(normalize_location("~"), Err(FsError::Escape));
        assert_eq!(normalize_location(""), Err(FsError::Escape));
        assert!(normalize_location("/a/\0bad").is_err());
        assert!(normalize_location("/a/\nb").is_err());
    }

    #[test]
    fn names() {
        assert!(validate_name("ok.txt").is_ok());
        for bad in ["", ".", "..", "a/b", "a\0", "x\n", &"n".repeat(256)] {
            assert_eq!(validate_name(bad), Err(FsError::Escape), "{bad:?}");
        }
        assert_eq!(join_name("/", "x").unwrap(), "/x");
        assert_eq!(join_name("/a", "x").unwrap(), "/a/x");
        assert!(join_name("/a", "../x").is_err());
    }

    #[test]
    fn parents_and_crumbs() {
        assert_eq!(parent("/a/b").as_deref(), Some("/a"));
        assert_eq!(parent("/a").as_deref(), Some("/"));
        assert_eq!(parent("/"), None);
        let c = breadcrumbs("/a/b");
        assert_eq!(
            c,
            vec![
                ("/".into(), "/".into()),
                ("a".into(), "/a".into()),
                ("b".into(), "/a/b".into())
            ]
        );
        assert_eq!(breadcrumbs("/").len(), 1);
    }
}
