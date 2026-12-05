//! Output helpers: JSON mode, text mode, and display sanitizing.

use std::io::Write;

use serde_json::Value;

use crate::error::{CliError, Result};

/// Writes `text` to stdout.
pub fn out(text: &str) -> Result<()> {
    let mut o = std::io::stdout().lock();
    o.write_all(text.as_bytes())
        .and_then(|()| o.flush())
        .map_err(|e| CliError::io("write stdout", e))
}

/// Writes `v` as one line of compact JSON.
pub fn json(v: &Value) -> Result<()> {
    out(&format!("{v}\n"))
}

/// Replaces C0/C1 controls, DEL and bidi overrides with `?` so names coming
/// from files or remote hosts cannot inject escape sequences when printed.
pub fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| if is_unsafe_char(c) { '?' } else { c })
        .collect()
}

/// Removes unsafe characters (see [`sanitize`]) and caps the length in chars.
pub fn clean_text(s: &str, max_chars: usize) -> String {
    s.chars()
        .filter(|&c| !is_unsafe_char(c) || c == '\n' || c == '\t')
        .take(max_chars)
        .collect()
}

fn is_unsafe_char(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Renders a JSON value for `key=value` text output (strings unquoted).
pub fn scalar(v: &Value) -> String {
    match v {
        Value::String(s) => sanitize(s),
        other => sanitize(&other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sanitize_replaces_controls() {
        assert_eq!(sanitize("a\x1b]0;x\x07b\u{9b}c\u{202e}d"), "a?]0;x?b?c?d");
        assert_eq!(sanitize("plain 文件"), "plain 文件");
    }

    #[test]
    fn clean_text_keeps_newlines_and_caps() {
        assert_eq!(clean_text("a\nb\x1bc\td", 100), "a\nbc\td");
        assert_eq!(clean_text("abcdef", 3), "abc");
    }

    #[test]
    fn scalar_rendering() {
        assert_eq!(scalar(&json!("x\x07")), "x?");
        assert_eq!(scalar(&json!(3)), "3");
        assert_eq!(scalar(&json!({"a": true})), r#"{"a":true}"#);
    }
}
