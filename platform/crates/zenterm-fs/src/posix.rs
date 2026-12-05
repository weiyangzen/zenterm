//! POSIX path helpers for remote (SFTP) paths, independent of the host OS.

use crate::types::FsError;

/// Normalize an absolute POSIX path: collapse `//`, fold `.` and `..`
/// (`..` at `/` stays at `/`). Relative input or NUL bytes are rejected.
pub(crate) fn normalize(path: &str) -> Result<String, FsError> {
    if path.contains('\0') {
        return Err(FsError::Io("path contains a NUL byte".into()));
    }
    if !path.starts_with('/') {
        return Err(FsError::Escape);
    }
    let mut parts: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    Ok(format!("/{}", parts.join("/")))
}

/// Join `rel` onto absolute `base` and normalize.
pub(crate) fn join(base: &str, rel: &str) -> Result<String, FsError> {
    if rel.starts_with('/') {
        return normalize(rel);
    }
    normalize(&format!("{base}/{rel}"))
}

/// `true` if normalized `p` equals `root` or lies below it.
pub(crate) fn within(root: &str, p: &str) -> bool {
    root == "/" || p == root || p.strip_prefix(root).is_some_and(|r| r.starts_with('/'))
}

/// Split a normalized path into (parent, name); `None` for `/`.
pub(crate) fn split(p: &str) -> Option<(&str, &str)> {
    let idx = p.rfind('/')?;
    let name = &p[idx + 1..];
    if name.is_empty() {
        return None;
    }
    Some((if idx == 0 { "/" } else { &p[..idx] }, name))
}

/// Every strict prefix of normalized `p` below `root`, then `p` itself, in order.
pub(crate) fn prefixes_below<'a>(root: &str, p: &'a str) -> Vec<&'a str> {
    let start = if root == "/" { 0 } else { root.len() };
    p.char_indices()
        .filter(|&(i, c)| c == '/' && i > start)
        .map(|(i, _)| &p[..i])
        .chain((p.len() > start).then_some(p))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization() {
        assert_eq!(normalize("/a//b/./c/../d").unwrap(), "/a/b/d");
        assert_eq!(normalize("/../..").unwrap(), "/");
        assert_eq!(normalize("/").unwrap(), "/");
        assert_eq!(normalize("rel"), Err(FsError::Escape));
        assert!(normalize("/a\0b").is_err());
        assert_eq!(join("/home/u", "x/../y").unwrap(), "/home/u/y");
        assert_eq!(join("/home/u", "/etc").unwrap(), "/etc");
    }

    #[test]
    fn containment() {
        assert!(within("/srv/app", "/srv/app"));
        assert!(within("/srv/app", "/srv/app/x"));
        assert!(!within("/srv/app", "/srv/apple"));
        assert!(!within("/srv/app", "/srv"));
        assert!(within("/", "/anything"));
    }

    #[test]
    fn splitting_and_prefixes() {
        assert_eq!(split("/a/b"), Some(("/a", "b")));
        assert_eq!(split("/a"), Some(("/", "a")));
        assert_eq!(split("/"), None);
        assert_eq!(prefixes_below("/srv", "/srv/a/b"), vec!["/srv/a", "/srv/a/b"]);
        assert_eq!(prefixes_below("/", "/a/b"), vec!["/a", "/a/b"]);
        assert!(prefixes_below("/srv", "/srv").is_empty());
    }
}
