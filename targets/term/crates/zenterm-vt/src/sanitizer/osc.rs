//! OSC buffering and dispatch: OSC 0/2 titles, 7 cwd, 8 hyperlinks, 52 clipboard,
//! 4/10–19 colours, 133 prompt marks and 16162 shell integration.

use std::sync::LazyLock;

use base64::Engine;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use memchr::memchr;
use serde_json::Value;
use zenterm_cwd::osc7::{self, Osc7Error};
use zenterm_view_api::ShellState;

use super::{Sanitizer, SignalSink};
use crate::link::{self, LinkVerdict};
use crate::types::{BlockedKind, Osc52Policy, PromptMark, TermSignal};

/// OSC number placeholder for payloads without a parsable number.
const UNKNOWN: u32 = u32::MAX;
/// At most this many bytes may precede the first `;` (the OSC number).
const MAX_NUM_DIGITS: usize = 9;
/// Generic OSC payload cap.
const GENERIC_CAP: usize = 4096;
/// Hard ceiling for the policy-derived OSC 52 buffer.
const OSC52_CAP_CEILING: usize = 16 * 1024 * 1024;
/// Titles are capped at this many characters (threat model T-04).
pub const MAX_TITLE_CHARS: usize = 256;
/// `running` command text is capped at this many characters.
pub const MAX_COMMAND_CHARS: usize = 8192;
/// Longest kept OSC 8 `id=` parameter.
const MAX_LINK_ID: usize = 256;
/// `zt` in-band request verbs that may reach the host (none of them read data back).
const ZT_VERBS: &[&str] = &["view", "edit", "notify", "badge", "focus"];

static BASE64: LazyLock<GeneralPurpose> = LazyLock::new(|| {
    GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    )
});

impl Sanitizer {
    /// Buffer cap for OSC number `num`.
    fn osc_cap(&self, num: u32) -> usize {
        match num {
            52 => (64 + 4 * self.policy.osc52_max_bytes.div_ceil(3)).min(OSC52_CAP_CEILING),
            7 => osc7::MAX_PAYLOAD_LEN + 16,
            16162 => 64 * 1024,
            133 => 1024,
            _ => GENERIC_CAP,
        }
    }

    /// Append payload bytes, enforcing the per-number cap. On overflow the payload is dropped,
    /// the rest of the string is discarded up to its terminator, and a signal is emitted
    /// immediately (so even a never-terminated bomb is reported).
    pub(super) fn osc_append<S: SignalSink>(&mut self, mut data: &[u8], at: usize, sink: &mut S) {
        if self.osc_overflow || data.is_empty() {
            return;
        }
        if self.osc_num.is_none() {
            let (head, tail) = match memchr(b';', data) {
                Some(p) => (&data[..p], Some(&data[p..])),
                None => (data, None),
            };
            if self.osc.len() + head.len() > MAX_NUM_DIGITS {
                self.osc_num = Some(UNKNOWN);
            } else {
                self.osc.extend_from_slice(head);
                let Some(tail) = tail else { return };
                self.osc_num = Some(parse_num(&self.osc));
                data = tail;
            }
        }
        let num = self.osc_num.unwrap_or(UNKNOWN);
        if self.osc.len() + data.len() > self.osc_cap(num) {
            self.osc_overflow = true;
            self.osc.clear();
            let kind = match num {
                52 => BlockedKind::Osc52Oversize,
                8 => BlockedKind::Osc8Scheme,
                _ => BlockedKind::OscOverflow,
            };
            sink.emit(at, TermSignal::Blocked(kind));
            return;
        }
        self.osc.extend_from_slice(data);
    }

    /// A complete OSC string was terminated: act on it.
    pub(super) fn dispatch_osc<S: SignalSink>(&mut self, out: &mut Vec<u8>, sink: &mut S) {
        if std::mem::take(&mut self.osc_overflow) {
            self.osc.clear();
            return;
        }
        let raw = std::mem::take(&mut self.osc);
        let (num, payload) = match memchr(b';', &raw) {
            Some(p) => (parse_num(&raw[..p]), &raw[p + 1..]),
            None => (parse_num(&raw), &raw[raw.len()..]),
        };
        let at = out.len();
        match num {
            0 | 2 => sink.emit(at, TermSignal::Title(sanitize_title(payload))),
            1 => {} // icon name: consumed, unused
            7 => self.osc7(payload, at, sink),
            8 => self.osc8(payload, out, sink),
            52 => self.osc52(payload, at, sink),
            133 => {
                if let Some(mark) = parse_osc133(payload) {
                    sink.emit(at, TermSignal::Prompt(mark));
                }
            }
            16162 => {
                if let Some(signal) = parse_osc16162(payload) {
                    sink.emit(at, signal);
                }
            }
            4 | 5 | 10..=19 if payload.split(|&b| b == b';').any(|f| f == b"?") => {
                sink.emit(at, TermSignal::Blocked(BlockedKind::ColorQuery));
            }
            // Colour set/reset: harmless, forwarded verbatim (the buffer holds no terminators).
            4 | 5 | 10..=19 | 104 | 105 | 110..=119 => {
                out.extend_from_slice(b"\x1b]");
                out.extend_from_slice(&raw);
                out.push(0x07);
            }
            _ => tracing::trace!(num, "dropped unsupported OSC"),
        }
        // Reuse the allocation for the next OSC.
        self.osc = raw;
        self.osc.clear();
    }

    fn osc7<S: SignalSink>(&self, payload: &[u8], at: usize, sink: &mut S) {
        let parsed = match std::str::from_utf8(payload) {
            Ok(s) => osc7::parse_url(s),
            Err(_) => Err(Osc7Error::InvalidUtf8),
        };
        let signal = match parsed {
            Ok((host, path)) => TermSignal::Cwd { host, path },
            Err(Osc7Error::ControlChar) => TermSignal::Blocked(BlockedKind::ControlCharsInOsc),
            Err(_) => TermSignal::Blocked(BlockedKind::Osc7Invalid),
        };
        sink.emit(at, signal);
    }

    fn osc8<S: SignalSink>(&self, payload: &[u8], out: &mut Vec<u8>, sink: &mut S) {
        let Some(p) = memchr(b';', payload) else {
            tracing::debug!("malformed OSC 8 dropped");
            return;
        };
        let (params, uri) = (&payload[..p], &payload[p + 1..]);
        if uri.is_empty() {
            out.extend_from_slice(b"\x1b]8;;\x07");
            return;
        }
        let Ok(uri) = std::str::from_utf8(uri) else {
            sink.emit(out.len(), TermSignal::Blocked(BlockedKind::ControlCharsInOsc));
            return;
        };
        if link::has_unsafe_chars(uri) {
            sink.emit(out.len(), TermSignal::Blocked(BlockedKind::ControlCharsInOsc));
            return;
        }
        if link::link_verdict(uri, self.policy.allow_file_links) == LinkVerdict::Deny {
            sink.emit(out.len(), TermSignal::Blocked(BlockedKind::Osc8Scheme));
            return;
        }
        out.extend_from_slice(b"\x1b]8;");
        if let Some(id) = link_id(params) {
            out.extend_from_slice(b"id=");
            out.extend_from_slice(id);
        }
        out.push(b';');
        out.extend_from_slice(uri.as_bytes());
        out.push(0x07);
    }

    fn osc52<S: SignalSink>(&self, payload: &[u8], at: usize, sink: &mut S) {
        let Some(p) = memchr(b';', payload) else { return };
        let (selection, data) = (&payload[..p], &payload[p + 1..]);
        if data.split(|&b| b == b';').any(|f| f == b"?") {
            sink.emit(at, TermSignal::Blocked(BlockedKind::Osc52Read));
            return;
        }
        let selection_ok = selection.len() <= 10 && selection.iter().all(|b| b"cpqs01234567".contains(b));
        if !selection_ok {
            tracing::debug!("OSC 52 with invalid selection dropped");
            return;
        }
        match self.policy.osc52 {
            Osc52Policy::Disabled => return,
            Osc52Policy::WriteOnlyFocused if !self.focused => return,
            _ => {}
        }
        let max = self.policy.osc52_max_bytes;
        if data.len() / 4 * 3 > max.saturating_add(3) {
            sink.emit(at, TermSignal::Blocked(BlockedKind::Osc52Oversize));
            return;
        }
        let Ok(decoded) = BASE64.decode(data) else {
            tracing::debug!("OSC 52 with invalid base64 dropped");
            return;
        };
        if decoded.len() > max {
            sink.emit(at, TermSignal::Blocked(BlockedKind::Osc52Oversize));
            return;
        }
        match String::from_utf8(decoded) {
            Ok(text) => sink.emit(at, TermSignal::ClipboardWrite(text)),
            Err(_) => tracing::debug!("OSC 52 with non-UTF-8 payload dropped"),
        }
    }
}

/// Parse an OSC number; anything but 1–9 ASCII digits is [`UNKNOWN`].
fn parse_num(digits: &[u8]) -> u32 {
    if digits.is_empty() || digits.len() > MAX_NUM_DIGITS || !digits.iter().all(u8::is_ascii_digit) {
        return UNKNOWN;
    }
    digits.iter().fold(0, |n, &b| n * 10 + u32::from(b - b'0'))
}

/// Strip control and bidi characters and cap the length.
fn sanitize_text(raw: &[u8], max_chars: usize) -> String {
    String::from_utf8_lossy(raw)
        .chars()
        .filter(|&c| !c.is_control() && !link::is_bidi_control(c))
        .take(max_chars)
        .collect()
}

fn sanitize_title(raw: &[u8]) -> String {
    sanitize_text(raw, MAX_TITLE_CHARS)
}

/// The OSC 8 `id=` parameter, if it is short and made of visible ASCII.
fn link_id(params: &[u8]) -> Option<&[u8]> {
    params
        .split(|&b| b == b':')
        .find_map(|kv| kv.strip_prefix(b"id="))
        .filter(|id| {
            !id.is_empty()
                && id.len() <= MAX_LINK_ID
                && id.iter().all(|&b| (0x21..=0x7e).contains(&b) && b != b';')
        })
}

/// `A`, `B`, `C`, `D[;exit]` (extra `key=value` fields are ignored).
fn parse_osc133(payload: &[u8]) -> Option<PromptMark> {
    let mut fields = payload.split(|&b| b == b';');
    let mark = match fields.next()? {
        b"A" => PromptMark::PromptStart,
        b"B" => PromptMark::CommandStart,
        b"C" => PromptMark::OutputStart,
        b"D" => {
            let exit = fields
                .next()
                .and_then(|f| std::str::from_utf8(f).ok())
                .and_then(|f| f.parse::<i32>().ok());
            PromptMark::CommandEnd { exit }
        }
        _ => return None,
    };
    Some(mark)
}

/// OSC 16162 wire format: `<verb>[;<json>]` with verbs `ready`, `running`, `exit`, `meta`, `zt`.
/// Malformed JSON yields no signal; `zt` verbs outside the allowlist yield
/// [`BlockedKind::ZtVerbDenied`].
pub(crate) fn parse_osc16162(payload: &[u8]) -> Option<TermSignal> {
    let (verb, json) = match memchr(b';', payload) {
        Some(p) => (&payload[..p], Some(&payload[p + 1..])),
        None => (payload, None),
    };
    let object = |json: Option<&[u8]>| -> Option<serde_json::Map<String, Value>> {
        match serde_json::from_slice(json?) {
            Ok(Value::Object(map)) => Some(map),
            _ => None,
        }
    };
    match verb {
        b"ready" => Some(TermSignal::Shell(ShellState::Ready)),
        b"running" => {
            let command = match json {
                None => None,
                Some(_) => object(json)?
                    .get("cmd")
                    .and_then(Value::as_str)
                    .map(|cmd| sanitize_text(cmd.as_bytes(), MAX_COMMAND_CHARS)),
            };
            Some(TermSignal::Shell(ShellState::Running { command }))
        }
        b"exit" => {
            let code = object(json)?.get("code")?.as_i64()?;
            Some(TermSignal::Shell(ShellState::Exited {
                code: i32::try_from(code).ok()?,
            }))
        }
        b"meta" => Some(TermSignal::ShellMeta(Value::Object(object(json)?))),
        // `E;<token>;<base64 json>`: the shell's exported-env report. Carried to the pane as
        // `ShellMeta {"env_report": {"token", "data"}}`; the pane checks the token and decodes.
        b"E" => {
            let rest = json?;
            let (token, data) = match memchr(b';', rest) {
                Some(p) => (&rest[..p], &rest[p + 1..]),
                None => (&b""[..], rest),
            };
            let token_ok = token.len() <= 128 && token.iter().all(u8::is_ascii_alphanumeric);
            let data_ok = data
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
            if !token_ok || !data_ok {
                return None;
            }
            let text = |b: &[u8]| Value::String(String::from_utf8_lossy(b).into_owned());
            let mut report = serde_json::Map::new();
            report.insert("token".into(), text(token));
            report.insert("data".into(), text(data));
            let mut meta = serde_json::Map::new();
            meta.insert("env_report".into(), Value::Object(report));
            Some(TermSignal::ShellMeta(Value::Object(meta)))
        }
        b"zt" => {
            let map = object(json)?;
            let allowed = map
                .get("verb")
                .and_then(Value::as_str)
                .is_some_and(|v| ZT_VERBS.contains(&v));
            Some(if allowed {
                TermSignal::ZtRequest(Value::Object(map))
            } else {
                TermSignal::Blocked(BlockedKind::ZtVerbDenied)
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc_numbers() {
        assert_eq!(parse_num(b"52"), 52);
        assert_eq!(parse_num(b"16162"), 16162);
        assert_eq!(parse_num(b""), UNKNOWN);
        assert_eq!(parse_num(b"5a"), UNKNOWN);
        assert_eq!(parse_num(b"1234567890"), UNKNOWN);
    }

    #[test]
    fn osc133_marks() {
        assert_eq!(parse_osc133(b"A"), Some(PromptMark::PromptStart));
        assert_eq!(parse_osc133(b"B"), Some(PromptMark::CommandStart));
        assert_eq!(parse_osc133(b"C;cmdline=ls"), Some(PromptMark::OutputStart));
        assert_eq!(
            parse_osc133(b"D;7"),
            Some(PromptMark::CommandEnd { exit: Some(7) })
        );
        assert_eq!(parse_osc133(b"D"), Some(PromptMark::CommandEnd { exit: None }));
        assert_eq!(parse_osc133(b"Z"), None);
    }

    #[test]
    fn osc16162_verbs() {
        assert_eq!(
            parse_osc16162(b"ready"),
            Some(TermSignal::Shell(ShellState::Ready))
        );
        assert_eq!(
            parse_osc16162(br#"running;{"cmd":"ls; rm"}"#),
            Some(TermSignal::Shell(ShellState::Running {
                command: Some("ls; rm".into())
            }))
        );
        assert_eq!(
            parse_osc16162(b"running"),
            Some(TermSignal::Shell(ShellState::Running { command: None }))
        );
        assert_eq!(
            parse_osc16162(br#"exit;{"code":-1}"#),
            Some(TermSignal::Shell(ShellState::Exited { code: -1 }))
        );
        assert!(matches!(
            parse_osc16162(br#"meta;{"shell":"zsh"}"#),
            Some(TermSignal::ShellMeta(_))
        ));
        assert!(matches!(
            parse_osc16162(br#"zt;{"verb":"notify","title":"x"}"#),
            Some(TermSignal::ZtRequest(_))
        ));
        assert_eq!(
            parse_osc16162(br#"zt;{"verb":"getclipboard"}"#),
            Some(TermSignal::Blocked(BlockedKind::ZtVerbDenied))
        );
    }

    #[test]
    fn osc16162_env_report() {
        assert_eq!(
            parse_osc16162(b"E;abc123;eyJ9"),
            Some(TermSignal::ShellMeta(
                serde_json::json!({"env_report": {"token": "abc123", "data": "eyJ9"}})
            ))
        );
        assert_eq!(
            parse_osc16162(b"E;eyJ9"),
            Some(TermSignal::ShellMeta(
                serde_json::json!({"env_report": {"token": "", "data": "eyJ9"}})
            )),
            "token-less reports reach the pane, which drops them"
        );
        assert_eq!(parse_osc16162(b"E;t;not base64!"), None);
        assert_eq!(parse_osc16162(b"E;to-ken;eyJ9"), None);
        assert_eq!(parse_osc16162(b"E"), None);
    }

    #[test]
    fn osc16162_malformed_yields_nothing() {
        for p in [
            &br#"running;{"cmd":"#[..],
            br#"exit;{"code":"x"}"#,
            br#"exit;{"code":99999999999}"#,
            b"exit",
            b"meta;[1,2]",
            b"meta;nope",
            b"zt;{",
            br#"zt;"view""#,
            b"bogus",
            b"",
        ] {
            assert_eq!(parse_osc16162(p), None, "{:?}", String::from_utf8_lossy(p));
        }
    }

    #[test]
    fn running_command_is_sanitized() {
        let Some(TermSignal::Shell(ShellState::Running { command: Some(c) })) =
            parse_osc16162("running;{\"cmd\":\"a\\u001b[2Jb\\u202e\"}".as_bytes())
        else {
            panic!("expected running");
        };
        assert_eq!(c, "a[2Jb");
    }

    #[test]
    fn link_ids() {
        assert_eq!(link_id(b"id=abc"), Some(&b"abc"[..]));
        assert_eq!(link_id(b"foo=1:id=x"), Some(&b"x"[..]));
        assert_eq!(link_id(b"id="), None);
        assert_eq!(link_id(b"id=a b"), None);
        assert_eq!(link_id(b""), None);
    }

    #[test]
    fn titles() {
        assert_eq!(sanitize_title(b"ti\x08tle"), "title");
        assert_eq!(sanitize_title("a\u{202e}b".as_bytes()), "ab");
        assert_eq!(sanitize_title(&[b'x'; 1000]).len(), MAX_TITLE_CHARS);
    }
}
