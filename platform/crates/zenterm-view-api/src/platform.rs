//! Small, pure-Rust cross-platform UI and path presentation helpers shared across leaves.

use std::path::{Path, PathBuf};

/// Returns `true` when keystroke modifiers allow inserting a printable text character.
///
/// On Windows and Linux, international `AltGr` keys arrive as `control && alt`, so only
/// `control` without `alt` (or `platform` / Cmd / Super / Win) suppresses character entry.
#[inline]
pub const fn is_text_input_char_modifier(control: bool, alt: bool, platform: bool) -> bool {
    !platform && !(control && !alt)
}

/// Returns `true` when the platform's primary text-editing modifier is held alone
/// (`Cmd` on macOS, `Ctrl` on Linux and Windows).
#[inline]
pub const fn is_primary_edit_modifier(control: bool, alt: bool, platform: bool) -> bool {
    if cfg!(target_os = "macos") {
        platform && !control && !alt
    } else {
        control && !alt && !platform
    }
}

/// Returns `true` when the clipboard-paste shortcut is pressed inside a standard UI text field
/// (`Cmd+V` on macOS; `Ctrl+V`, `Ctrl+Shift+V`, `Shift+Insert`, `Super+V`, or `XF86_Paste` on
/// Linux and Windows).
#[inline]
pub fn is_input_paste(key: &str, control: bool, alt: bool, shift: bool, platform: bool) -> bool {
    if alt {
        return false;
    }
    if cfg!(target_os = "macos") {
        key.eq_ignore_ascii_case("v") && platform && !control && !shift
    } else {
        (key.eq_ignore_ascii_case("v")
            && ((control && !platform) || (platform && !control && !shift)))
            || (key.eq_ignore_ascii_case("insert") && shift && !control && !platform)
            || (key.eq_ignore_ascii_case("paste") && !control && !platform)
    }
}

/// Returns `true` when the primary link-open modifier is held (`Cmd` on macOS, `Ctrl` elsewhere).
#[inline]
pub const fn is_link_open_modifier(control: bool, platform: bool) -> bool {
    if cfg!(target_os = "macos") {
        platform
    } else {
        control
    }
}

/// Selects a short macOS vs Linux/Windows keyboard shortcut hint string for UI chrome labels.
#[inline]
pub const fn shortcut_hint(macos: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") { macos } else { other }
}

/// Returns the platform label for the OS display name in Settings copy.
#[inline]
pub const fn os_display_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else {
        "system"
    }
}

/// Strips the Windows extended-length verbatim path prefix (`\\?\` or `\\?\UNC\`).
pub fn strip_verbatim_str(s: &str) -> String {
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        s.to_owned()
    }
}

/// Path-typed wrapper around [`strip_verbatim_str`].
pub fn strip_verbatim_path(p: &Path) -> PathBuf {
    match p.to_str() {
        Some(s) => PathBuf::from(strip_verbatim_str(s)),
        None => p.to_path_buf(),
    }
}

/// Returns the final non-empty component across both `/` and `\` path separators
/// (also turning `\\.\COM10` into `COM10`).
pub fn path_basename(s: &str) -> &str {
    let clean = s.strip_prefix(r"\\.\").unwrap_or(s);
    let trimmed = clean.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        if s.contains('\\') { r"\" } else { "/" }
    } else {
        trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed)
    }
}

/// Abbreviates a leading `home` directory as `~`, tolerating both `/` and `\` separators
/// (and ASCII case folding on Windows drive paths).
pub fn tildify_path(path: &str, home: Option<&str>) -> String {
    let display = strip_verbatim_str(path);
    let Some(raw_home) = home.filter(|h| !h.is_empty()) else {
        return display;
    };
    let h = strip_verbatim_str(raw_home);
    let h_trimmed = h.trim_end_matches(['/', '\\']);
    if h_trimmed.is_empty() {
        return display;
    }
    let eq_prefix = if cfg!(windows) {
        let d_norm = display.replace('\\', "/");
        let h_norm = h_trimmed.replace('\\', "/");
        if d_norm.eq_ignore_ascii_case(&h_norm) {
            return "~".to_owned();
        }
        d_norm
            .get(..h_norm.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(&h_norm))
            && d_norm.as_bytes().get(h_norm.len()) == Some(&b'/')
    } else {
        if display == h_trimmed {
            return "~".to_owned();
        }
        display.starts_with(h_trimmed)
            && matches!(display.as_bytes().get(h_trimmed.len()), Some(b'/' | b'\\'))
    };
    if eq_prefix {
        format!("~{}", &display[h_trimmed.len()..])
    } else {
        display
    }
}

/// Returns `true` if `s` looks like a Windows serial device name (`COM1`..`COM256` or `\\.\COM1`..).
/// Avoids false-matching SSH hostnames such as `compute-1`.
pub fn is_windows_serial_port(s: &str) -> bool {
    let core = s.strip_prefix(r"\\.\").unwrap_or(s);
    if core.len() < 4 || !core[..3].eq_ignore_ascii_case("COM") {
        return false;
    }
    core[3..].bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_paste_accepts_linux_shortcuts() {
        if !cfg!(target_os = "macos") {
            assert!(is_input_paste("v", true, false, false, false));
            assert!(is_input_paste("V", true, false, true, false));
            assert!(is_input_paste("insert", false, false, true, false));
            assert!(is_input_paste("paste", false, false, false, false));
            assert!(is_input_paste("v", false, false, false, true));
            assert!(!is_input_paste("insert", false, false, false, false));
            assert!(!is_input_paste("v", true, true, false, false));
        }
    }

    #[test]
    fn altgr_allows_text_input() {
        assert!(is_text_input_char_modifier(true, true, false));
        assert!(!is_text_input_char_modifier(true, false, false));
        assert!(!is_text_input_char_modifier(false, false, true));
        assert!(is_text_input_char_modifier(false, false, false));
    }

    #[test]
    fn serial_detection_ignores_hostnames() {
        assert!(is_windows_serial_port("COM3"));
        assert!(is_windows_serial_port("com12"));
        assert!(is_windows_serial_port(r"\\.\COM10"));
        assert!(!is_windows_serial_port("compute-1"));
        assert!(!is_windows_serial_port("COM"));
    }

    #[test]
    fn verbatim_and_basename_work() {
        assert_eq!(strip_verbatim_str(r"\\?\C:\Users\dev"), r"C:\Users\dev");
        assert_eq!(strip_verbatim_str(r"\\?\UNC\srv\share"), r"\\srv\share");
        assert_eq!(path_basename(r"C:\Users\dev\repo\"), "repo");
        assert_eq!(path_basename(r"\\.\COM10"), "COM10");
        assert_eq!(path_basename("/Users/dev/repo/"), "repo");
        assert_eq!(tildify_path("/home/u/proj", Some("/home/u")), "~/proj");
    }
}
