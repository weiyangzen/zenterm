//! `zt send`: opt-in PTY input injection (UDS-only; fail-closed unless enabled in
//! Settings -> Security with double confirmation; never in-band OSC).

use std::io::Read;

use serde_json::json;

use super::Command;
use super::push::valid_block_ref;
use crate::cli::{Flag, Matches, Spec};
use crate::error::{CliError, Result};
use crate::output::{self, sanitize};
use crate::transport::{Ctx, request};

/// Maximum payload size accepted by `zt send` (256 KiB, matching `V141_FIXES_AND_INJECT_SPEC.md` §1.4).
pub const MAX_SEND_BYTES: usize = 256 * 1024;

pub const SEND: Command = Command {
    name: "send",
    summary: "inject text/Enter into an explicit terminal block (opt-in via Settings -> Security)",
    help: "Usage: zt send <block-id> [--enter] [--stdin | --text <text> | <text>...]\n\
                  zt send --block <block-id> [--enter] [--stdin | --text <text> | <text>...]\n\n\
           Writes text (and optionally a trailing Enter / CR) into an existing terminal pane.\n\
           Disabled by default (fail-closed). Enable it in Settings -> Security (double confirmation).\n\
           Strictly local UDS daemon only — never falls back to in-band OSC.\n\n  \
           -b, --block <id>   explicit target block id\n  \
           -t, --text <s>     text payload to send\n      \
           --stdin        read UTF-8 payload from stdin (<= 256 KiB)\n      \
           --enter        press Enter (CR) after the text\n",
    spec: Spec::new(&[
        Flag::value("block", Some('b')),
        Flag::value("text", Some('t')),
        Flag::switch("stdin", None),
        Flag::switch("enter", None),
    ]),
    run: send,
    hidden: false,
};

fn read_stdin_payload() -> Result<String> {
    let mut buf = Vec::new();
    std::io::stdin()
        .take((MAX_SEND_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| CliError::io("read --stdin", e))?;
    if buf.len() > MAX_SEND_BYTES {
        return Err(CliError::Invalid(format!(
            "send: payload exceeds {MAX_SEND_BYTES} bytes"
        )));
    }
    String::from_utf8(buf).map_err(|_| CliError::Invalid("send: stdin payload must be valid UTF-8".into()))
}

fn validate_payload(text: &str, enter: bool) -> Result<()> {
    if text.is_empty() && !enter {
        return Err(CliError::Usage(
            "send: provide <text>, --text, --stdin, or --enter".into(),
        ));
    }
    if text.len() > MAX_SEND_BYTES {
        return Err(CliError::Invalid(format!(
            "send: payload exceeds {MAX_SEND_BYTES} bytes ({} bytes)",
            text.len()
        )));
    }
    if text.as_bytes().contains(&0) {
        return Err(CliError::Invalid(
            "send: payload must not contain NUL bytes".into(),
        ));
    }
    Ok(())
}

fn send(ctx: &Ctx, m: &Matches) -> Result<()> {
    let (block_id, text_positionals): (&str, &[String]) = if let Some(b) = m.value("block") {
        (b, &m.positionals)
    } else if let Some(first) = m.pos(0) {
        (first, &m.positionals[1..])
    } else {
        return Err(CliError::Usage(
            "send: missing explicit <block-id> (see `zt send --help`)".into(),
        ));
    };

    if !valid_block_ref(block_id) {
        return Err(CliError::Invalid(format!(
            "send: invalid block id {:?}",
            sanitize(block_id)
        )));
    }

    let use_stdin = m.flag("stdin");
    let flag_text = m.value("text");
    let has_pos_text = !text_positionals.is_empty();
    let sources = usize::from(use_stdin) + usize::from(flag_text.is_some()) + usize::from(has_pos_text);
    if sources > 1 {
        return Err(CliError::Usage(
            "send: specify only one of <text>..., --text, or --stdin".into(),
        ));
    }

    let text = if use_stdin {
        read_stdin_payload()?
    } else if let Some(t) = flag_text {
        t.to_owned()
    } else if has_pos_text {
        text_positionals.join(" ")
    } else {
        String::new()
    };

    let enter = m.flag("enter");
    validate_payload(&text, enter)?;

    let mut req = request("send");
    req.insert("block".into(), json!(block_id));
    req.insert("text".into(), json!(text));
    req.insert("enter".into(), json!(enter));

    let reply = ctx.exec_zt(req)?;
    if ctx.json {
        return output::json(&reply);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse;
    use crate::inband;
    use crate::transport::tests::fake_daemon;
    use std::sync::{Arc, Mutex};
    use zenterm_rpc::{CallCtx, Router, RpcError};

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn send_is_never_inband_and_validates_inputs() {
        assert!(!inband::allows("send"));

        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = Arc::clone(&seen);
        let r = Router::new();
        r.register(
            "zt.exec",
            move |_: &str, params: serde_json::Value, _: &CallCtx| {
                seen2.lock().unwrap().push(params.clone());
                Ok(json!({
                    "ok": true,
                    "block_id": params["block"],
                    "bytes": params["text"].as_str().unwrap_or("").len(),
                    "enter": params["enter"],
                }))
            },
        );
        let d = fake_daemon(r);

        // Positional block + text + --enter.
        let m = parse(&SEND.spec, "send", &args(&["blk-9", "fix", "issue", "--enter"])).unwrap();
        send(&d.ctx, &m).unwrap();
        let got = seen.lock().unwrap().pop().unwrap();
        assert_eq!(got["verb"], "send");
        assert_eq!(got["block"], "blk-9");
        assert_eq!(got["text"], "fix issue");
        assert_eq!(got["enter"], true);

        // --block + --text + enter-only.
        let m = parse(&SEND.spec, "send", &args(&["--block", "blk-9", "--enter"])).unwrap();
        send(&d.ctx, &m).unwrap();
        let got = seen.lock().unwrap().pop().unwrap();
        assert_eq!(
            (got["text"].as_str(), got["enter"].as_bool()),
            (Some(""), Some(true))
        );

        // Reject missing block, NUL bytes, >256 KiB, and empty without --enter.
        let missing = parse(&SEND.spec, "send", &args(&["--enter"])).unwrap();
        assert!(matches!(send(&d.ctx, &missing), Err(CliError::Usage(_))));
        let nul = parse(&SEND.spec, "send", &args(&["blk-9", "a\0b"])).unwrap();
        assert!(matches!(send(&d.ctx, &nul), Err(CliError::Invalid(_))));
        let big_str = "x".repeat(MAX_SEND_BYTES + 1);
        let big = parse(&SEND.spec, "send", &["blk-9".into(), big_str]).unwrap();
        assert!(matches!(send(&d.ctx, &big), Err(CliError::Invalid(_))));
        let empty = parse(&SEND.spec, "send", &args(&["blk-9"])).unwrap();
        assert!(matches!(send(&d.ctx, &empty), Err(CliError::Usage(_))));

        // Without daemon -> NoDaemon, never in-band.
        let mut absent = d.ctx.clone();
        absent.socket = "/nonexistent/zt.sock".into();
        let m = parse(&SEND.spec, "send", &args(&["blk-9", "hi", "--enter"])).unwrap();
        assert!(matches!(send(&absent, &m), Err(CliError::NoDaemon { .. })));

        // Daemon policy refusal propagates cleanly.
        let r2 = Router::new();
        r2.register("zt.exec", |_: &str, _: serde_json::Value, _: &CallCtx| {
            Err(RpcError::new(-32003, "Refused: PTY input injection is disabled"))
        });
        let d2 = fake_daemon(r2);
        let m = parse(&SEND.spec, "send", &args(&["blk-9", "hi"])).unwrap();
        assert!(matches!(send(&d2.ctx, &m), Err(CliError::Rpc(_))));
    }
}
