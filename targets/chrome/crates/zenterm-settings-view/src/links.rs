//! The only way the Settings page leaves the app: `https://` links, checked before they
//! reach the OS (`ENV_SETTINGS_SPEC.md` §7, threat model: no `file:`, `javascript:`, custom
//! schemes, control characters or embedded credentials).

/// `true` when `url` may be handed to the OS opener.
pub fn is_safe_https(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    url.len() <= 2048
        && !authority.is_empty()
        && !authority.contains('@')
        && !url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
}

/// Open `url` with the system browser if [`is_safe_https`]; otherwise log and refuse.
/// Returns whether it was opened.
pub fn open_https(url: &str, cx: &gpui::App) -> bool {
    if is_safe_https(url) {
        cx.open_url(url);
        true
    } else {
        tracing::warn!("refused to open a non-https link from Settings");
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_only() {
        assert!(is_safe_https("https://github.com/weiyangzen/zenterm"));
        for bad in [
            "http://github.com/x",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://",
            "https://user@evil.org/",
            "https://ok.org/a b",
            "https://ok.org/\u{7}",
            "HTTPS://ok.org",
        ] {
            assert!(!is_safe_https(bad), "{bad}");
        }
    }
}
