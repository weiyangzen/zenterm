//! OSC 7 (`ESC ] 7 ; file://host/path BEL`) payload parsing.
//!
//! The payload is attacker-influenced (any program writing to the PTY can emit it), and the
//! decoded path later flows into `cd` injection, so parsing is strict:
//!
//! * the scheme must be `file://` (ASCII case-insensitive);
//! * an absolute path (starting with `/`) must follow the optional host;
//! * percent-escapes are decoded as UTF-8; malformed escapes or invalid UTF-8 are rejected;
//! * any control character (C0, DEL, C1), raw or percent-encoded, in host or path is rejected;
//! * payloads longer than [`MAX_PAYLOAD_LEN`] bytes are rejected.
//!
//! `?` and `#` are kept literally as part of the path: common shell integrations do not
//! escape them, and they are legal file-name characters.

/// Upper bound on accepted payload length (bytes).
pub const MAX_PAYLOAD_LEN: usize = 16 * 1024;

const SCHEME: &str = "file://";

/// Why an OSC 7 payload was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Osc7Error {
    /// The payload exceeds [`MAX_PAYLOAD_LEN`].
    #[error("OSC 7 payload exceeds {MAX_PAYLOAD_LEN} bytes")]
    TooLong,
    /// The scheme is not `file://`.
    #[error("OSC 7 payload is not a file:// URL")]
    NotFileScheme,
    /// No absolute path follows the host.
    #[error("OSC 7 payload has no absolute path")]
    MissingPath,
    /// A `%` is not followed by two hex digits.
    #[error("OSC 7 payload has a malformed percent-escape")]
    BadEscape,
    /// Decoded bytes are not valid UTF-8.
    #[error("OSC 7 payload does not decode to UTF-8")]
    InvalidUtf8,
    /// A control character (raw or percent-encoded) is present.
    #[error("OSC 7 payload contains a control character")]
    ControlChar,
}

/// Parse an OSC 7 payload into `(host, decoded absolute path)`.
///
/// An empty host (`file:///tmp`) yields `None`. Returns `None` for any rejected payload; use
/// [`parse_url`] to learn why.
pub fn parse(payload: &str) -> Option<(Option<String>, String)> {
    parse_url(payload).ok()
}

/// Like [`parse`], but reports the rejection reason.
pub fn parse_url(payload: &str) -> Result<(Option<String>, String), Osc7Error> {
    if payload.len() > MAX_PAYLOAD_LEN {
        return Err(Osc7Error::TooLong);
    }
    if has_control_chars(payload) {
        return Err(Osc7Error::ControlChar);
    }
    let rest = strip_scheme(payload).ok_or(Osc7Error::NotFileScheme)?;
    let slash = rest.find('/').ok_or(Osc7Error::MissingPath)?;
    let (host_raw, path_raw) = rest.split_at(slash);
    let host = percent_decode(host_raw)?;
    let path = percent_decode(path_raw)?;
    if has_control_chars(&host) || has_control_chars(&path) {
        return Err(Osc7Error::ControlChar);
    }
    let host = (!host.is_empty()).then_some(host);
    let path = normalize_windows_drive_path(path);
    Ok((host, path))
}

/// Strips the single leading `/` from an RFC 8089 Windows drive path
/// (`/<drive>:` at end of string or followed by `/`), leaving POSIX paths intact.
fn normalize_windows_drive_path(path: String) -> String {
    let b = path.as_bytes();
    if b.len() >= 3
        && b[0] == b'/'
        && b[1].is_ascii_alphabetic()
        && b[2] == b':'
        && (b.len() == 3 || b[3] == b'/')
    {
        path[1..].to_owned()
    } else {
        path
    }
}

/// `true` if `s` contains any Unicode control character (C0, DEL or C1).
pub(crate) fn has_control_chars(s: &str) -> bool {
    s.chars().any(char::is_control)
}

fn strip_scheme(payload: &str) -> Option<&str> {
    let head = payload.get(..SCHEME.len())?;
    head.eq_ignore_ascii_case(SCHEME)
        .then(|| &payload[SCHEME.len()..])
}

fn percent_decode(s: &str) -> Result<String, Osc7Error> {
    if !s.contains('%') {
        return Ok(s.to_owned());
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = bytes.get(i + 1).copied().and_then(hex_val);
            let lo = bytes.get(i + 2).copied().and_then(hex_val);
            match (hi, lo) {
                (Some(hi), Some(lo)) => out.push(hi << 4 | lo),
                _ => return Err(Osc7Error::BadEscape),
            }
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| Osc7Error::InvalidUtf8)
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(host: Option<&str>, path: &str) -> Result<(Option<String>, String), Osc7Error> {
        Ok((host.map(str::to_owned), path.to_owned()))
    }

    #[test]
    fn parses_host_and_path() {
        assert_eq!(
            parse_url("file://mac.local/Users/me"),
            ok(Some("mac.local"), "/Users/me")
        );
        assert_eq!(parse_url("file:///tmp/x"), ok(None, "/tmp/x"));
        assert_eq!(parse_url("file://h/"), ok(Some("h"), "/"));
        assert_eq!(parse_url("FILE://h/a"), ok(Some("h"), "/a"));
    }

    #[test]
    fn percent_decodes_utf8() {
        assert_eq!(parse_url("file://h/My%20Proj"), ok(Some("h"), "/My Proj"));
        assert_eq!(parse_url("file://h/%E4%BD%A0%e5%a5%bd"), ok(Some("h"), "/你好"));
        assert_eq!(parse_url("file://h/a%2Fb"), ok(Some("h"), "/a/b"));
        assert_eq!(parse_url("file://h/raw/你好"), ok(Some("h"), "/raw/你好"));
        assert_eq!(parse_url("file://h/a#b?c"), ok(Some("h"), "/a#b?c"));
    }

    #[test]
    fn rejects_other_schemes_and_missing_paths() {
        assert_eq!(parse_url(""), Err(Osc7Error::NotFileScheme));
        assert_eq!(parse_url("http://h/tmp"), Err(Osc7Error::NotFileScheme));
        assert_eq!(parse_url("file:/tmp"), Err(Osc7Error::NotFileScheme));
        assert_eq!(parse_url("/tmp"), Err(Osc7Error::NotFileScheme));
        assert_eq!(parse_url("file://hrelative"), Err(Osc7Error::MissingPath));
        assert_eq!(parse_url("file://"), Err(Osc7Error::MissingPath));
    }

    #[test]
    fn rejects_control_characters() {
        assert_eq!(parse_url("file://h/tmp/%1b[2J"), Err(Osc7Error::ControlChar));
        assert_eq!(parse_url("file://h/tmp/\u{7}bell"), Err(Osc7Error::ControlChar));
        assert_eq!(parse_url("file://h/a%00b"), Err(Osc7Error::ControlChar));
        assert_eq!(parse_url("file://h/a%7Fb"), Err(Osc7Error::ControlChar));
        assert_eq!(
            parse_url("file://h/a%C2%9Bb"),
            Err(Osc7Error::ControlChar),
            "C1 CSI"
        );
        assert_eq!(parse_url("file://h/a\nb"), Err(Osc7Error::ControlChar));
        assert_eq!(
            parse_url("file://h%0A/a"),
            Err(Osc7Error::ControlChar),
            "host too"
        );
    }

    #[test]
    fn rejects_bad_escapes_utf8_and_oversize() {
        assert_eq!(parse_url("file://h/a%zz"), Err(Osc7Error::BadEscape));
        assert_eq!(parse_url("file://h/a%2"), Err(Osc7Error::BadEscape));
        assert_eq!(parse_url("file://h/a%"), Err(Osc7Error::BadEscape));
        assert_eq!(parse_url("file://h/a%FF"), Err(Osc7Error::InvalidUtf8));
        let long = format!("file://h/{}", "a".repeat(MAX_PAYLOAD_LEN));
        assert_eq!(parse_url(&long), Err(Osc7Error::TooLong));
        assert_eq!(parse(&long), None);
    }

    #[test]
    fn non_ascii_prefix_does_not_panic() {
        assert_eq!(parse_url("fi你好le:///x"), Err(Osc7Error::NotFileScheme));
    }

    #[test]
    fn normalizes_rfc8089_windows_drive_paths_only() {
        assert_eq!(parse_url("file:///C%3A/Users/me"), ok(None, "C:/Users/me"));
        assert_eq!(
            parse_url("file://localhost/D:/work"),
            ok(Some("localhost"), "D:/work")
        );
        assert_eq!(parse_url("file:///c:"), ok(None, "c:"));
        assert_eq!(parse_url("file:///c:relative"), ok(None, "/c:relative"));
        assert_eq!(parse_url("file:///Users/me"), ok(None, "/Users/me"));
        assert_eq!(parse_url("file:///etc"), ok(None, "/etc"));
    }
}
