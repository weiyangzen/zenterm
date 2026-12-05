//! OSC 8 hyperlink target policy (threat model T-03).

/// Longest URI accepted for a hyperlink target.
pub const MAX_URI_BYTES: usize = 2048;

/// What the UI may do with a hyperlink target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LinkVerdict {
    /// Open on Cmd+click (`https`, `http`, `mailto`).
    Allow,
    /// Open only after an explicit confirmation sheet (`file:` when file links are enabled).
    Confirm,
    /// Inert: the link is dropped, its text kept.
    Deny,
}

/// `true` for Unicode bidi embedding/override/isolate controls and directional marks, which
/// can make a displayed URL read differently from its real target.
pub(crate) fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// `true` if `s` contains a character that must never appear in a link target or title
/// (C0, DEL, C1, bidi controls).
pub(crate) fn has_unsafe_chars(s: &str) -> bool {
    s.chars().any(|c| c.is_control() || is_bidi_control(c))
}

/// Classify a hyperlink target.
///
/// `https`/`http`/`mailto` are allowed; `file` needs confirmation when `allow_file_links`, else
/// it is denied; every other scheme (`javascript:`, `data:`, `vbscript:`, custom app schemes)
/// is denied. Any control or bidi character, whitespace, an over-long URI, or a missing or
/// malformed scheme is denied.
pub fn link_verdict(url: &str, allow_file_links: bool) -> LinkVerdict {
    if url.is_empty() || url.len() > MAX_URI_BYTES || has_unsafe_chars(url) {
        return LinkVerdict::Deny;
    }
    if url.chars().any(char::is_whitespace) {
        return LinkVerdict::Deny;
    }
    let Some((scheme, rest)) = url.split_once(':') else {
        return LinkVerdict::Deny;
    };
    if !valid_scheme(scheme) {
        return LinkVerdict::Deny;
    }
    match scheme.to_ascii_lowercase().as_str() {
        "https" | "http" => match rest.strip_prefix("//") {
            Some(authority) if !authority.is_empty() && !authority.starts_with('/') => LinkVerdict::Allow,
            _ => LinkVerdict::Deny,
        },
        "mailto" if !rest.is_empty() => LinkVerdict::Allow,
        "file" if allow_file_links => LinkVerdict::Confirm,
        _ => LinkVerdict::Deny,
    }
}

/// RFC 3986 scheme: `ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )`.
fn valid_scheme(s: &str) -> bool {
    let mut bytes = s.bytes();
    matches!(bytes.next(), Some(b) if b.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist() {
        assert_eq!(
            link_verdict("https://example.com/a?b#c", false),
            LinkVerdict::Allow
        );
        assert_eq!(link_verdict("HTTP://example.com", false), LinkVerdict::Allow);
        assert_eq!(link_verdict("mailto:a@b.c", false), LinkVerdict::Allow);
        assert_eq!(link_verdict("file:///etc/passwd", true), LinkVerdict::Confirm);
        assert_eq!(link_verdict("file:///etc/passwd", false), LinkVerdict::Deny);
    }

    #[test]
    fn denials() {
        for url in [
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            "data:text/html,<b>",
            "vbscript:msgbox",
            "zenterm://open",
            "https:/no-authority",
            "https://",
            "mailto:",
            "no-scheme",
            ":empty",
            "1http://x",
            "https://ex.com/\u{1b}[31m",
            "https://ex.com/\r\nX",
            "https://ex.com/\u{202E}gnp.exe",
            "https://ex.com/a b",
            "https://ex.com/\u{9b}",
            "",
        ] {
            assert_eq!(link_verdict(url, true), LinkVerdict::Deny, "{url:?}");
        }
        let long = format!("https://ex.com/{}", "a".repeat(MAX_URI_BYTES));
        assert_eq!(link_verdict(&long, true), LinkVerdict::Deny);
    }
}
