//! Reference encoders for the in-band protocol the shell scripts speak.
//!
//! The scripts are the producers inside a shell; these functions are the
//! byte-exact Rust equivalents (used by `zt` and by the tests that compare the
//! scripts' output against them).
//!
//! Wire format: `ESC ] 16162 ; <verb> [; <json>] BEL`.

use std::fmt::Write as _;

/// OSC number of zenterm's shell-state channel.
pub const OSC_SHELL: u32 = 16162;
/// Verb: the prompt is shown and the shell is idle.
pub const VERB_READY: &str = "ready";
/// Verb: a command line was accepted (`{"cmd":"…"}`).
pub const VERB_RUNNING: &str = "running";
/// Verb: the command finished (`{"code":N}`).
pub const VERB_EXIT: &str = "exit";
/// Verb: one-time shell metadata (`{"shell":"zsh","hascurcwd":true}`).
pub const VERB_META: &str = "meta";
/// Verb: exported-env report `E;<token>;<base64 json>` (see [`env_report`]).
pub const VERB_ENV: &str = "E";
/// Environment variable carrying the per-spawn env report token (removed from the
/// environment by the scripts at startup).
pub const ENV_REPORT_TOKEN: &str = "ZENTERM_REPORT_TOKEN";
/// Longest command (in characters) the scripts put into a `running` payload.
pub const MAX_COMMAND_CHARS: usize = 4096;

/// `true` for the bytes OSC 7 paths keep verbatim: `A-Za-z0-9/._~-`.
pub fn is_url_safe(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'~' | b'-')
}

/// Percent-encode the UTF-8 bytes of `s`, keeping only `A-Za-z0-9/._~-`
/// (upper-case hex, exactly like the shell scripts).
pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if is_url_safe(b) {
            out.push(char::from(b));
        } else {
            // Writing to a String cannot fail.
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// JSON string-body escaping as done by the scripts: `\` and `"` are escaped,
/// `\n` `\t` `\r` keep their short forms and every other control character
/// (C0, DEL, C1) becomes `\u00XX`, so the result never contains BEL or ESC.
/// Input is truncated to [`MAX_COMMAND_CHARS`] characters first.
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars().take(MAX_COMMAND_CHARS) {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out
}

/// `ESC ] 7 ; file://<host><path> BEL` with host and path percent-encoded.
pub fn osc7(host: &str, path: &str) -> String {
    format!(
        "\x1b]7;file://{}{}\x07",
        percent_encode(host),
        percent_encode(path)
    )
}

/// `ESC ] 16162 ; <verb> [; <json>] BEL`.
pub fn osc16162(verb: &str, json: Option<&str>) -> String {
    match json {
        Some(j) => format!("\x1b]{OSC_SHELL};{verb};{j}\x07"),
        None => format!("\x1b]{OSC_SHELL};{verb}\x07"),
    }
}

/// The `ready` message.
pub fn ready() -> String {
    osc16162(VERB_READY, None)
}

/// The `running` message for the command line `cmd`.
pub fn running(cmd: &str) -> String {
    osc16162(
        VERB_RUNNING,
        Some(&format!("{{\"cmd\":\"{}\"}}", json_escape(cmd))),
    )
}

/// The `exit` message for status `code`.
pub fn exit(code: i32) -> String {
    osc16162(VERB_EXIT, Some(&format!("{{\"code\":{code}}}")))
}

/// The exported-env report: `ESC ] 16162 ; E ; <token> ; <b64> BEL`, where `b64` is the
/// standard base64 of `{"set":{NAME:value,..},"unset":[NAME,..],"skipped":N}` (the
/// exported variables that differ from the spawn environment; never-captured names left
/// out, secret-like names counted in `skipped`). Sent at a prompt when the delta changed.
pub fn env_report(token: &str, b64: &str) -> String {
    format!("\x1b]{OSC_SHELL};{VERB_ENV};{token};{b64}\x07")
}

/// The one-time `meta` message for `shell`.
pub fn meta(shell: &str) -> String {
    osc16162(
        VERB_META,
        Some(&format!(
            "{{\"shell\":\"{}\",\"hascurcwd\":true}}",
            json_escape(shell)
        )),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encoding_is_bytewise_and_minimal() {
        assert_eq!(percent_encode("/a b/c"), "/a%20b/c");
        assert_eq!(percent_encode("/x/你好"), "/x/%E4%BD%A0%E5%A5%BD");
        assert_eq!(percent_encode("/A-z_0.9~"), "/A-z_0.9~");
        assert_eq!(percent_encode("%;'\"\n"), "%25%3B%27%22%0A");
        assert_eq!(percent_encode("é"), "%C3%A9");
    }

    #[test]
    fn json_escape_never_leaks_terminators() {
        let e = json_escape("a\"b\\c\nd\te\rf\x07g\x1bh\x7fi\u{9c}j");
        assert_eq!(e, "a\\\"b\\\\c\\nd\\te\\rf\\u0007g\\u001bh\\u007fi\\u009cj");
        assert!(!e.chars().any(char::is_control));
        let long = "x".repeat(MAX_COMMAND_CHARS + 10);
        assert_eq!(json_escape(&long).len(), MAX_COMMAND_CHARS);
    }

    #[test]
    fn messages_match_the_wire_format() {
        assert_eq!(ready(), "\x1b]16162;ready\x07");
        assert_eq!(exit(1), "\x1b]16162;exit;{\"code\":1}\x07");
        assert_eq!(
            running("echo \"hi\""),
            "\x1b]16162;running;{\"cmd\":\"echo \\\"hi\\\"\"}\x07"
        );
        assert_eq!(
            meta("zsh"),
            "\x1b]16162;meta;{\"shell\":\"zsh\",\"hascurcwd\":true}\x07"
        );
        assert_eq!(osc7("mac", "/a b"), "\x1b]7;file://mac/a%20b\x07");
    }
}
