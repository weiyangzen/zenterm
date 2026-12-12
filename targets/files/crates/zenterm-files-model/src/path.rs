//! Cross-platform path helpers for explorer locations (POSIX, Windows drive, and UNC).
//!
//! Locations are absolute strings on some [`ConnectionRef`](zenterm_view_api::ConnectionRef):
//! - POSIX: `/...` (root `/`)
//! - Windows drive-letter: `C:/...` (canonicalized with forward slashes from `C:\...`, root `C:/`)
//! - Windows UNC: `//server/share/...` (normalized from `\\server\share\...`, root `//server/share`)
//!
//! Leading Windows verbatim prefixes (`\\?\` and `\\?\UNC\`) are stripped first. Inputs are
//! validated (absolute, no NUL, no control characters) and lexically normalized (`.`/`..` folded,
//! duplicate and trailing slashes removed, never escaping above the filesystem root). Filesystem
//! containment (symlinks) is enforced by the VFS.
use zenterm_fs::FsError;
use zenterm_view_api::platform::strip_verbatim_str;

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
    "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn parse_drive_prefix(s: &str) -> Option<(char, &str)> {
    let b = s.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\') {
        Some((b[0].to_ascii_uppercase() as char, &s[3..]))
    } else {
        None
    }
}

fn parse_unc_after_slashes<'a>(after: &'a str, allow_backslash: bool) -> Option<(&'a str, &'a str, &'a str)> {
    let split = |input: &'a str| -> Option<(&'a str, &'a str)> {
        if allow_backslash {
            input.split_once(['/', '\\'])
        } else {
            input.split_once('/')
        }
    };
    let starts_sep = |input: &str| {
        if allow_backslash {
            input.starts_with(['/', '\\'])
        } else {
            input.starts_with('/')
        }
    };
    if starts_sep(after) {
        return None;
    }
    let (server, rest) = split(after)?;
    if server.is_empty() || matches!(server, "." | "..") || starts_sep(rest) {
        return None;
    }
    let (share, tail) = split(rest).unwrap_or((rest, ""));
    if share.is_empty() || matches!(share, "." | "..") {
        return None;
    }
    Some((server, share, tail))
}

fn parse_unc(s: &str) -> Option<(&str, &str, &str)> {
    if let Some(after) = s.strip_prefix(r"\\") {
        parse_unc_after_slashes(after, true)
    } else if let Some(after) = s.strip_prefix("//") {
        parse_unc_after_slashes(after, false)
    } else {
        None
    }
}

fn fold_components(rest: &str, allow_backslash: bool) -> Vec<&str> {
    let mut parts: Vec<&str> = Vec::new();
    for comp in rest.split(|c| c == '/' || (allow_backslash && c == '\\')) {
        match comp {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            name => parts.push(name),
        }
    }
    parts
}

/// Validate and normalize an absolute POSIX, Windows drive, or Windows UNC location.
/// Verbatim prefixes (`\\?\`, `\\?\UNC\`) are stripped, Windows separators are canonicalized to
/// `/`, relative paths (including drive-relative paths like `C:foo`) are rejected with
/// [`FsError::Escape`], NUL bytes and control characters are rejected, and `..` cannot traverse
/// above the root (`/`, `C:/`, or `//server/share`).
pub fn normalize_location(path: &str) -> Result<String, FsError> {
    if path.contains('\0') {
        return Err(FsError::Io("path contains a NUL byte".into()));
    }
    if path.chars().any(char::is_control) {
        return Err(FsError::Io("path contains a control character".into()));
    }
    let stripped = strip_verbatim_str(path);
    if let Some((drive, rest)) = parse_drive_prefix(&stripped) {
        let parts = fold_components(rest, true);
        return if parts.is_empty() {
            Ok(format!("{drive}:/"))
        } else {
            Ok(format!("{drive}:/{}", parts.join("/")))
        };
    }
    if let Some(after) = stripped.strip_prefix(r"\\") {
        let (server, share, tail) = parse_unc_after_slashes(after, true).ok_or(FsError::Escape)?;
        let parts = fold_components(tail, true);
        return if parts.is_empty() {
            Ok(format!("//{server}/{share}"))
        } else {
            Ok(format!("//{server}/{share}/{}", parts.join("/")))
        };
    }
    if let Some(after) = stripped.strip_prefix("//")
        && let Some((server, share, tail)) = parse_unc_after_slashes(after, false)
    {
        let parts = fold_components(tail, false);
        return if parts.is_empty() {
            Ok(format!("//{server}/{share}"))
        } else {
            Ok(format!("//{server}/{share}/{}", parts.join("/")))
        };
    }
    if !stripped.starts_with('/') {
        return Err(FsError::Escape);
    }
    let parts = fold_components(&stripped, false);
    if parts.is_empty() {
        return Ok("/".into());
    }
    let mut out = String::with_capacity(stripped.len());
    for p in parts {
        out.push('/');
        out.push_str(p);
    }
    Ok(out)
}

fn validate_common_name(name: &str) -> Result<(), FsError> {
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        || name.len() > 255
        || name.contains('\0')
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(char::is_control);
    if bad {
        return Err(FsError::Escape);
    }
    Ok(())
}

/// Validate a single entry name against both cross-platform and Windows filename rules
/// (disallowing `:`, `<`, `>`, `"`, `|`, `?`, `*`, trailing dots/spaces, and reserved DOS device
/// names such as `CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, and `LPT1`–`LPT9`).
pub fn validate_windows_name(name: &str) -> Result<(), FsError> {
    validate_common_name(name)?;
    if name.ends_with('.') || name.ends_with(' ') || name.contains([':', '<', '>', '"', '|', '?', '*']) {
        return Err(FsError::Escape);
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    if WINDOWS_RESERVED_NAMES
        .iter()
        .any(|reserved| stem.eq_ignore_ascii_case(reserved))
    {
        return Err(FsError::Escape);
    }
    Ok(())
}

/// Validate a single entry name used for a mutation (create/rename/remove): non-empty,
/// not `.`/`..`, no `/` or `\`, no NUL or control characters, at most 255 bytes. On Windows,
/// forbidden path characters, trailing dots/spaces, and reserved device names are also rejected.
pub fn validate_name(name: &str) -> Result<(), FsError> {
    #[cfg(windows)]
    {
        validate_windows_name(name)
    }
    #[cfg(not(windows))]
    {
        validate_common_name(name)
    }
}

/// Join a validated entry name under directory `dir`.
pub fn join_name(dir: &str, name: &str) -> Result<String, FsError> {
    validate_name(name)?;
    Ok(if dir.ends_with('/') || dir.ends_with('\\') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    })
}

/// Parent of a normalized absolute location (`None` at `/`, `C:/`, or `//server/share`).
pub fn parent(path: &str) -> Option<String> {
    if let Some((drive, rest)) = parse_drive_prefix(path) {
        let trimmed = rest.trim_end_matches(['/', '\\']);
        if trimmed.is_empty() {
            return None;
        }
        return match trimmed.rfind(['/', '\\']) {
            Some(i) => Some(format!("{drive}:/{}", trimmed[..i].replace('\\', "/"))),
            None => Some(format!("{drive}:/")),
        };
    }
    if let Some((server, share, tail)) = parse_unc(path) {
        let trimmed = tail.trim_end_matches(['/', '\\']);
        if trimmed.is_empty() {
            return None;
        }
        return match trimmed.rfind(['/', '\\']) {
            Some(i) => Some(format!("//{server}/{share}/{}", trimmed[..i].replace('\\', "/"))),
            None => Some(format!("//{server}/{share}")),
        };
    }
    if path == "/" {
        return None;
    }
    match path.rfind('/') {
        Some(0) => Some("/".into()),
        Some(i) => Some(path[..i].to_string()),
        None => None,
    }
}

/// Returns `true` when `loc` is a filesystem root (`/`, `C:/`, or `//server/share`).
pub fn is_root_location(loc: &str) -> bool {
    parent(loc).is_none()
}

/// Breadcrumb segments of a normalized absolute location: `(label, path)` from the root.
pub fn breadcrumbs(path: &str) -> Vec<(String, String)> {
    if let Some((drive, rest)) = parse_drive_prefix(path) {
        let label = format!("{drive}:");
        let root = format!("{drive}:/");
        let mut out = vec![(label, root.clone())];
        let mut acc = root;
        for comp in rest.split(['/', '\\']).filter(|c| !c.is_empty()) {
            if !acc.ends_with('/') {
                acc.push('/');
            }
            acc.push_str(comp);
            out.push((comp.to_string(), acc.clone()));
        }
        return out;
    }
    if let Some((server, share, tail)) = parse_unc(path) {
        let root = format!("//{server}/{share}");
        let mut out = vec![(root.clone(), root.clone())];
        let mut acc = root;
        for comp in tail.split(['/', '\\']).filter(|c| !c.is_empty()) {
            acc.push('/');
            acc.push_str(comp);
            out.push((comp.to_string(), acc.clone()));
        }
        return out;
    }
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
    fn normalizes_windows_drive_and_unc_paths() {
        assert_eq!(
            normalize_location(r"C:\Users\me\proj").unwrap(),
            "C:/Users/me/proj"
        );
        assert_eq!(
            normalize_location(r"c:\Users\.\me\..\proj\").unwrap(),
            "C:/Users/proj"
        );
        assert_eq!(normalize_location("C:/").unwrap(), "C:/");
        assert_eq!(normalize_location(r"C:\").unwrap(), "C:/");
        assert_eq!(normalize_location(r"C:\..\..").unwrap(), "C:/");
        assert_eq!(normalize_location(r"\\?\C:\foo").unwrap(), "C:/foo");
        assert_eq!(normalize_location(r"\\?\C:\foo\..\bar\").unwrap(), "C:/bar");
        assert_eq!(
            normalize_location(r"\\server\share\dir\sub\").unwrap(),
            "//server/share/dir/sub"
        );
        assert_eq!(normalize_location(r"\\server\share").unwrap(), "//server/share");
        assert_eq!(
            normalize_location("//server/share/a/../b").unwrap(),
            "//server/share/b"
        );
        assert_eq!(
            normalize_location("//server/share/../..").unwrap(),
            "//server/share"
        );
        assert_eq!(
            normalize_location(r"\\?\UNC\server\share\dir").unwrap(),
            "//server/share/dir"
        );
    }

    #[test]
    fn rejects_bad_locations() {
        assert_eq!(normalize_location("relative/path"), Err(FsError::Escape));
        assert_eq!(normalize_location("C:relative"), Err(FsError::Escape));
        assert_eq!(normalize_location("C:"), Err(FsError::Escape));
        assert_eq!(normalize_location(r"\drive-relative"), Err(FsError::Escape));
        assert_eq!(normalize_location(r"\\server-only"), Err(FsError::Escape));
        assert_eq!(normalize_location(r"\\\triple"), Err(FsError::Escape));
        assert_eq!(normalize_location("~"), Err(FsError::Escape));
        assert_eq!(normalize_location(""), Err(FsError::Escape));
        assert!(normalize_location("/a/\0bad").is_err());
        assert!(normalize_location("/a/\nb").is_err());
    }

    #[test]
    fn names() {
        assert!(validate_name("ok.txt").is_ok());
        assert!(validate_name(".gitignore").is_ok());
        for bad in ["", ".", "..", "a/b", r"a\b", "a\0", "x\n", &"n".repeat(256)] {
            assert_eq!(validate_name(bad), Err(FsError::Escape), "{bad:?}");
        }
        for bad_win in [
            "a:b",
            "a<b",
            "a>b",
            "a\"b",
            "a|b",
            "a?b",
            "a*b",
            "trail.",
            "trail ",
            "CON",
            "con.txt",
            "Prn",
            "AUX.log",
            "nul.tar.gz",
            "COM1",
            "com9.bin",
            "LPT1",
            "lpt9.txt",
        ] {
            assert_eq!(
                validate_windows_name(bad_win),
                Err(FsError::Escape),
                "{bad_win:?}"
            );
        }
        for ok_win in ["ok.txt", ".env", "COM10", "LPT0", "console.rs", "my.file.txt"] {
            assert!(validate_windows_name(ok_win).is_ok(), "{ok_win:?}");
        }
        assert_eq!(join_name("/", "x").unwrap(), "/x");
        assert_eq!(join_name("/a", "x").unwrap(), "/a/x");
        assert_eq!(join_name("C:/", "Users").unwrap(), "C:/Users");
        assert_eq!(join_name("C:/Users", "me").unwrap(), "C:/Users/me");
        assert_eq!(join_name("//server/share", "dir").unwrap(), "//server/share/dir");
        assert!(join_name("/a", "../x").is_err());
    }

    #[test]
    fn parents_and_crumbs() {
        assert_eq!(parent("/a/b").as_deref(), Some("/a"));
        assert_eq!(parent("/a").as_deref(), Some("/"));
        assert_eq!(parent("/"), None);
        assert!(is_root_location("/"));
        assert!(!is_root_location("/a"));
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

        assert_eq!(parent("C:/"), None);
        assert!(is_root_location("C:/"));
        assert!(!is_root_location("C:/Users"));
        assert_eq!(parent("C:/Users").as_deref(), Some("C:/"));
        assert_eq!(parent("C:/Users/me").as_deref(), Some("C:/Users"));
        assert_eq!(
            breadcrumbs("C:/Users/me"),
            vec![
                ("C:".into(), "C:/".into()),
                ("Users".into(), "C:/Users".into()),
                ("me".into(), "C:/Users/me".into()),
            ]
        );
        assert_eq!(breadcrumbs("C:/"), vec![("C:".into(), "C:/".into())]);

        assert_eq!(parent("//server/share"), None);
        assert!(is_root_location("//server/share"));
        assert!(!is_root_location("//server/share/dir"));
        assert_eq!(parent("//server/share/dir").as_deref(), Some("//server/share"));
        assert_eq!(
            parent("//server/share/dir/sub").as_deref(),
            Some("//server/share/dir")
        );
        assert_eq!(
            breadcrumbs("//server/share/dir"),
            vec![
                ("//server/share".into(), "//server/share".into()),
                ("dir".into(), "//server/share/dir".into()),
            ]
        );
    }
}
