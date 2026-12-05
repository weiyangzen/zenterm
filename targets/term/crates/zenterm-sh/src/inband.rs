//! The in-band fallback channel: `ESC ] 16162 ; zt ; <json> BEL`.
//!
//! When no daemon socket is reachable (typically `zt` running on a remote host
//! inside an SSH session in a zenterm terminal) push-only verbs are written to
//! the terminal as an OSC string that the terminal's sanitizer turns into a
//! host request. The channel is one-way by construction: nothing is ever read
//! back, so only [`INBAND_VERBS`] may use it.
//!
//! The JSON is emitted pure-ASCII (every non-ASCII char and DEL become `\uXXXX`
//! escapes; serde already escapes C0 controls), so no byte of the payload can
//! terminate or confuse the OSC string (no BEL, ESC, or UTF-8 encoded C1 ST).

use std::io::Write;

use serde_json::{Map, Value};

use crate::error::{CliError, Result};

/// Verbs that may travel in-band. None of them reads data back.
pub const INBAND_VERBS: &[&str] = &["view", "edit", "notify", "badge", "focus"];

/// Largest JSON body sent in-band (the terminal accepts up to 64 KiB).
pub const MAX_INBAND_JSON: usize = 16 * 1024;

/// The OSC number of zenterm's shell-integration channel.
pub const OSC_NUMBER: u32 = 16162;

/// Returns `true` if `verb` may use the in-band channel.
pub fn allows(verb: &str) -> bool {
    INBAND_VERBS.contains(&verb)
}

/// Encodes `payload` (which must carry an allow-listed `"verb"`) as the full
/// OSC sequence.
pub fn encode(payload: &Map<String, Value>) -> Result<Vec<u8>> {
    let verb = payload.get("verb").and_then(Value::as_str).unwrap_or("");
    if !allows(verb) {
        return Err(CliError::Invalid(format!(
            "verb {verb:?} may not use the in-band channel"
        )));
    }
    let json = ascii_json(payload)?;
    if json.len() > MAX_INBAND_JSON {
        return Err(CliError::Invalid(format!(
            "request too large for the in-band channel ({} > {MAX_INBAND_JSON} bytes)",
            json.len()
        )));
    }
    let mut out = Vec::with_capacity(json.len() + 16);
    out.extend_from_slice(format!("\x1b]{OSC_NUMBER};zt;").as_bytes());
    out.extend_from_slice(json.as_bytes());
    out.push(0x07);
    Ok(out)
}

/// Wraps `seq` in tmux's DCS passthrough so it reaches the outer terminal.
pub fn wrap_tmux(seq: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(seq.len() + 16);
    out.extend_from_slice(b"\x1bPtmux;");
    for &b in seq {
        if b == 0x1b {
            out.push(0x1b);
        }
        out.push(b);
    }
    out.extend_from_slice(b"\x1b\\");
    out
}

/// Writes the request for `payload` to the terminal (stdout), tmux-wrapped
/// when running inside tmux.
pub fn emit(payload: &Map<String, Value>) -> Result<()> {
    let mut seq = encode(payload)?;
    if std::env::var_os("TMUX").is_some_and(|v| !v.is_empty()) {
        seq = wrap_tmux(&seq);
    }
    let mut out = std::io::stdout().lock();
    out.write_all(&seq)
        .and_then(|()| out.flush())
        .map_err(|e| CliError::io("write in-band request to the terminal", e))
}

/// Serializes `payload` as JSON containing only printable ASCII.
fn ascii_json(payload: &Map<String, Value>) -> Result<String> {
    let raw =
        serde_json::to_string(payload).map_err(|e| CliError::Invalid(format!("encode request: {e}")))?;
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        if c.is_ascii() && c != '\x7f' {
            out.push(c);
        } else {
            // Non-ASCII only occurs inside JSON strings, where \u escapes are valid.
            let mut units = [0u16; 2];
            for u in c.encode_utf16(&mut units) {
                out.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map(v: Value) -> Map<String, Value> {
        match v {
            Value::Object(m) => m,
            _ => panic!("not an object"),
        }
    }

    #[test]
    fn encodes_osc_with_verb() {
        let seq = encode(&map(json!({"verb": "notify", "body": "hello zt"}))).expect("encode");
        let s = String::from_utf8(seq).expect("utf8");
        assert!(s.starts_with("\x1b]16162;zt;{"), "{s:?}");
        assert!(s.ends_with("}\x07"));
        let body = &s["\x1b]16162;zt;".len()..s.len() - 1];
        let v: Value = serde_json::from_str(body).expect("json");
        assert_eq!(v["verb"], "notify");
        assert_eq!(v["body"], "hello zt");
    }

    #[test]
    fn payload_is_printable_ascii_and_round_trips() {
        let nasty = "a\x07b\x1b]0;x\x07c\u{9c}d\u{7f}é😀\u{202e}";
        let seq = encode(&map(json!({"verb": "notify", "body": nasty}))).expect("encode");
        let body = &seq["\x1b]16162;zt;".len()..seq.len() - 1];
        assert!(body.iter().all(|b| (0x20..0x7f).contains(b)), "{body:?}");
        let v: Value = serde_json::from_slice(body).expect("json");
        assert_eq!(v["body"], nasty);
    }

    #[test]
    fn refuses_data_reading_or_missing_verbs() {
        for v in [
            json!({"verb": "blocks"}),
            json!({"verb": "meta"}),
            json!({"x": 1}),
        ] {
            assert!(encode(&map(v)).is_err());
        }
        for verb in INBAND_VERBS {
            assert!(encode(&map(json!({ "verb": verb }))).is_ok(), "{verb}");
        }
    }

    #[test]
    fn caps_size() {
        let big = "x".repeat(MAX_INBAND_JSON);
        assert!(encode(&map(json!({"verb": "notify", "body": big}))).is_err());
    }

    #[test]
    fn tmux_wrapping_doubles_escapes() {
        let w = wrap_tmux(b"\x1b]16162;zt;{}\x07");
        assert_eq!(w, b"\x1bPtmux;\x1b\x1b]16162;zt;{}\x07\x1b\\");
    }
}
