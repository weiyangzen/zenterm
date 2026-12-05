//! URL safety policy shared by Markdown links/images (threat model T-03/T-09).

/// Longest URL that may ever be activated.
pub const MAX_URL_BYTES: usize = 2048;

/// Bidi / directional formatting characters that can disguise a URL.
fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Whether a link/image target may be activated (Cmd+click) or loaded.
///
/// Allowlist, never a denylist: `http:`, `https:` and `mailto:` URLs, plus
/// scheme-less relative references (`docs/a.md`, `#section`, `?q`), which the
/// view resolves inside the canonical files root. Everything else is inert —
/// `javascript:`, `vbscript:`, `data:`, `file:` and any custom scheme — as are
/// URLs containing C0/C1 controls, DEL or bidi overrides, URLs longer than
/// [`MAX_URL_BYTES`], empty targets and network-path references (`//host/x`).
pub fn is_safe_url(url: &str) -> bool {
    if url.len() > MAX_URL_BYTES || url.chars().any(|c| c.is_control() || is_bidi_control(c)) {
        return false;
    }
    let t = url.trim();
    if t.is_empty() || t.starts_with("//") || t.starts_with("\\\\") {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    if !lower.contains(':') {
        return true;
    }
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist() {
        for ok in [
            "https://ok.dev",
            "HTTP://x",
            "mailto:a@b.c",
            "docs/a.md",
            "#toc",
            "?q=1",
            " https://x ",
        ] {
            assert!(is_safe_url(ok), "{ok}");
        }
        for bad in [
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            " javascript:alert(1)",
            "java\tscript:alert(1)",
            "\u{1}javascript:x",
            "data:text/html;base64,AAA",
            "vbscript:msgbox",
            "file:///etc/passwd",
            "ftp://x",
            "zenterm://open",
            "https://bank\u{202E}moc.evil",
            "//evil.example/x",
            "\\\\host\\share",
            "",
            "./a:b",
        ] {
            assert!(!is_safe_url(bad), "{bad:?}");
        }
        assert!(!is_safe_url(&format!("https://x/{}", "a".repeat(MAX_URL_BYTES))));
    }
}
