//! `zt tab`: list, create, switch, and close tabs (local UDS daemon only).

use serde_json::{Value, json};

use super::Command;
use super::push::{MAX_TAB_TITLE, existing_dir, valid_block_ref};
use crate::cli::{Flag, Matches, Spec};
use crate::error::{CliError, Result};
use crate::output::{self, clean_text, sanitize};
use crate::transport::{Ctx, request};

pub const TAB: Command = Command {
    name: "tab",
    summary: "list, create, switch, pin, push-to-back, or close PAGE tabs",
    help: "Usage:\n  \
           zt tab list\n  \
           zt tab new [--title <t>] [--cwd <dir>]\n  \
           zt tab switch <tab-id|title>\n  \
           zt tab pin <tab-id|title>\n  \
           zt tab unpin <tab-id|title>\n  \
           zt tab back <tab-id|title>\n  \
           zt tab close <tab-id>\n\n\
           All tab commands require the local UDS daemon (never in-band).\n",
    spec: Spec::new(&[Flag::value("title", Some('t')), Flag::value("cwd", None)]),
    run: tab,
    hidden: false,
};

fn tab(ctx: &Ctx, m: &Matches) -> Result<()> {
    let action = m.pos(0).unwrap_or("list");
    let mut req = request("tab");
    req.insert("action".into(), json!(action));
    match action {
        "list" => {
            m.max_positionals(1, "tab list")?;
        }
        "new" => {
            m.max_positionals(1, "tab new")?;
            if let Some(title) = m.value("title") {
                let cleaned = clean_text(title, MAX_TAB_TITLE).replace('\n', " ");
                if cleaned.trim().is_empty() {
                    return Err(CliError::Invalid("tab new: --title cannot be empty".into()));
                }
                req.insert("title".into(), json!(cleaned));
            }
            if let Some(cwd) = m.value("cwd") {
                req.insert("cwd".into(), json!(existing_dir(cwd)?));
            }
        }
        "switch" | "pin" | "unpin" | "back" => {
            m.max_positionals(2, "tab")?;
            let target = m
                .pos(1)
                .ok_or_else(|| CliError::Usage(format!("tab {action}: missing <tab-id|title>")))?;
            let cleaned = clean_text(target, MAX_TAB_TITLE).replace('\n', " ");
            if cleaned.trim().is_empty() {
                return Err(CliError::Invalid(format!(
                    "tab {action}: target cannot be empty"
                )));
            }
            req.insert("target".into(), json!(cleaned));
        }
        "close" => {
            m.max_positionals(2, "tab close")?;
            let id = m
                .pos(1)
                .ok_or_else(|| CliError::Usage("tab close: missing <tab-id>".into()))?;
            if !valid_block_ref(id) {
                return Err(CliError::Invalid(format!(
                    "tab close: invalid tab id {:?}",
                    sanitize(id)
                )));
            }
            req.insert("tab".into(), json!(id));
        }
        other => {
            return Err(CliError::Usage(format!(
                "tab: unknown action {:?} (expected list|new|switch|pin|unpin|back|close)",
                sanitize(other)
            )));
        }
    }

    let reply = ctx.exec_zt(req)?;
    if ctx.json {
        return output::json(&reply);
    }
    match action {
        "list" => {
            if let Some(tabs) = reply.get("tabs").and_then(Value::as_array) {
                let mut text = String::new();
                for t in tabs {
                    let active = if t.get("active").and_then(Value::as_bool) == Some(true) {
                        "*"
                    } else {
                        " "
                    };
                    let id = t
                        .get("id")
                        .and_then(Value::as_str)
                        .map(sanitize)
                        .unwrap_or_default();
                    let title = t
                        .get("title")
                        .and_then(Value::as_str)
                        .map(sanitize)
                        .unwrap_or_default();
                    let pin = if t.get("pinned").and_then(Value::as_bool) == Some(true) {
                        "[PIN] "
                    } else {
                        ""
                    };
                    let count = t.get("blocks").and_then(Value::as_u64).unwrap_or(0);
                    let min_count = t.get("minimized").and_then(Value::as_u64).unwrap_or(0);
                    if min_count > 0 {
                        text.push_str(&format!(
                            "{active} {id:<24} ({count} blocks, {min_count} min) {pin}{title}\n"
                        ));
                    } else {
                        text.push_str(&format!("{active} {id:<24} ({count} blocks) {pin}{title}\n"));
                    }
                }
                return output::out(&text);
            }
        }
        "new" => {
            if let Some(id) = reply.get("tab_id").and_then(Value::as_str) {
                return output::out(&format!("{}\n", sanitize(id)));
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse;
    use crate::transport::tests::fake_daemon;
    use std::sync::{Arc, Mutex};
    use zenterm_rpc::{CallCtx, Router};

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn tab_crud_routes_over_uds_only() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = Arc::clone(&seen);
        let r = Router::new();
        r.register("zt.exec", move |_: &str, params: Value, _: &CallCtx| {
            seen2.lock().unwrap().push(params);
            Ok(json!({
                "ok": true,
                "tab_id": "tab-2",
                "tabs": [{ "id": "tab-1", "title": "main", "active": true, "blocks": 3 }]
            }))
        });
        let d = fake_daemon(r);

        let m = parse(&TAB.spec, "tab", &args(&["list"])).unwrap();
        tab(&d.ctx, &m).unwrap();
        assert_eq!(seen.lock().unwrap().pop().unwrap()["action"], "list");

        let m = parse(&TAB.spec, "tab", &args(&["new", "--title", "Workers"])).unwrap();
        tab(&d.ctx, &m).unwrap();
        let req = seen.lock().unwrap().pop().unwrap();
        assert_eq!(
            (req["action"].as_str(), req["title"].as_str()),
            (Some("new"), Some("Workers"))
        );

        let m = parse(&TAB.spec, "tab", &args(&["switch", "Workers"])).unwrap();
        tab(&d.ctx, &m).unwrap();
        assert_eq!(seen.lock().unwrap().pop().unwrap()["target"], "Workers");

        let m = parse(&TAB.spec, "tab", &args(&["pin", "Workers"])).unwrap();
        tab(&d.ctx, &m).unwrap();
        let req = seen.lock().unwrap().pop().unwrap();
        assert_eq!(
            (req["action"].as_str(), req["target"].as_str()),
            (Some("pin"), Some("Workers"))
        );

        let m = parse(&TAB.spec, "tab", &args(&["back", "Workers"])).unwrap();
        tab(&d.ctx, &m).unwrap();
        assert_eq!(seen.lock().unwrap().pop().unwrap()["action"], "back");

        let m = parse(&TAB.spec, "tab", &args(&["close", "tab-2"])).unwrap();
        tab(&d.ctx, &m).unwrap();
        assert_eq!(seen.lock().unwrap().pop().unwrap()["tab"], "tab-2");
    }
}
