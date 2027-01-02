//! UDS-only v1.8.4 grid & hierarchy control commands (`TRM-018`, `C-ZT-V184-SPEC`):
//! `zt call <grid-num>`, `zt pane <pin|unpin|minimize|restore> [target]`,
//! and `zt workspace <list|pin|unpin|back> [workspace]`.

use serde_json::{Value, json};

use super::Command;
use super::push::{MAX_TAB_TITLE, valid_block_ref};
use crate::cli::{Flag, Matches, Spec};
use crate::error::{CliError, Result};
use crate::output::{self, clean_text, sanitize};
use crate::transport::{Ctx, request};

pub const CALL: Command = Command {
    name: "call",
    summary: "move grid #N from any PAGE/TAB into the active PAGE without restarting",
    help: "Usage: zt call <#N|N>\n\n\
           Moves the pane with grid number #N from any other PAGE/TAB into the active PAGE\n\
           with zero PTY restart (auto-unminimizing if minimized). Local UDS daemon only.\n",
    spec: Spec::new(&[]),
    run: call_grid,
    hidden: false,
};

pub const PANE: Command = Command {
    name: "pane",
    summary: "pin, unpin, minimize, restore, archive, or attach a /btw pane",
    help: "Usage:\n  \
           zt pane pin [block-id|#N]\n  \
           zt pane unpin [block-id|#N]\n  \
           zt pane minimize [block-id|#N]\n  \
           zt pane restore <block-id|#N>\n  \
           zt pane archive [block-id|#N]\n  \
           zt pane btw --parent <conv-id> --conv <btw-id> [--title <t>] [--cwd <dir>] [--app-data-dir <dir>]\n\n\
           Controls pane pin, per-PAGE minimize/restore, Archived TAB archive/restore, and\n\
           idempotent Antigravity /btw side-conversation takeover in 60/40 portrait layout.\n\
           Defaults to $ZENTERM_BLOCK (or the focused pane) when omitted. Local UDS daemon only.\n",
    spec: Spec::new(&[
        Flag::value("parent", None),
        Flag::value("conv", None),
        Flag::value("title", None),
        Flag::value("cwd", None),
        Flag::value("app-data-dir", None),
        Flag::value("agy-bin", None),
    ]),
    run: pane_cmd,
    hidden: false,
};

pub const WORKSPACE: Command = Command {
    name: "workspace",
    summary: "list, pin, unpin, or push Layer-1 workspace TABs to the back",
    help: "Usage:\n  \
           zt workspace list\n  \
           zt workspace pin <workspace-id|name>\n  \
           zt workspace unpin <workspace-id|name>\n  \
           zt workspace back <workspace-id|name>\n\n\
           Manages Layer-1 workspace TAB pinning and non-destructive push-to-back.\n\
           Local UDS daemon only.\n",
    spec: Spec::new(&[]),
    run: workspace_cmd,
    hidden: false,
};

fn parse_grid_num(raw: &str, cmd: &str) -> Result<u32> {
    let stripped = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    stripped
        .parse::<u32>()
        .ok()
        .filter(|&n| n > 0)
        .ok_or_else(|| {
            CliError::Invalid(format!(
                "{cmd}: expected positive grid number (e.g. 12 or #12), got {:?}",
                sanitize(raw)
            ))
        })
}

fn call_grid(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(1, "call")?;
    let raw = m
        .pos(0)
        .ok_or_else(|| CliError::Usage("call: missing <grid-num> (see `zt call --help`)".into()))?;
    let grid_num = parse_grid_num(raw, "call")?;
    let mut req = request("call");
    req.insert("grid_num".into(), json!(grid_num));
    let reply = ctx.exec_zt(req)?;
    if ctx.json {
        return output::json(&reply);
    }
    let block = reply
        .get("block_id")
        .and_then(Value::as_str)
        .map(sanitize)
        .unwrap_or_default();
    let to_tab = reply
        .get("to_tab")
        .and_then(Value::as_str)
        .map(sanitize)
        .unwrap_or_default();
    let moved = reply.get("moved").and_then(Value::as_bool).unwrap_or(false);
    if moved {
        output::out(&format!("moved #{grid_num} ({block}) -> {to_tab}\n"))
    } else {
        output::out(&format!("focused #{grid_num} ({block})\n"))
    }
}

fn pane_cmd(ctx: &Ctx, m: &Matches) -> Result<()> {
    let action = m.pos(0).ok_or_else(|| {
        CliError::Usage("pane: missing action (pin|unpin|minimize|restore|archive|btw)".into())
    })?;
    if action == "btw" {
        m.max_positionals(1, "pane btw")?;
        let parent = m
            .value("parent")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CliError::Usage("pane btw: missing --parent <conv-id>".into()))?;
        let conv = m
            .value("conv")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CliError::Usage("pane btw: missing --conv <btw-id>".into()))?;
        let mut req = request("pane");
        req.insert("action".into(), json!("btw"));
        req.insert("parent".into(), json!(parent));
        req.insert("conv".into(), json!(conv));
        if let Some(title) = m.value("title").map(|t| clean_text(t, 80)).filter(|s| !s.is_empty()) {
            req.insert("title".into(), json!(title));
        }
        if let Some(cwd) = m.value("cwd").map(str::trim).filter(|s| !s.is_empty()) {
            req.insert("cwd".into(), json!(cwd));
        }
        if let Some(dir) = m.value("app-data-dir").map(str::trim).filter(|s| !s.is_empty()) {
            req.insert("app_data_dir".into(), json!(dir));
        }
        if let Some(bin) = m.value("agy-bin").map(str::trim).filter(|s| !s.is_empty()) {
            req.insert("agy_bin".into(), json!(bin));
        }
        if let Some(block) = &ctx.block {
            req.insert("block".into(), json!(block));
        }
        let reply = ctx.exec_zt(req)?;
        if ctx.json {
            return output::json(&reply);
        }
        let block = reply
            .get("block_id")
            .and_then(Value::as_str)
            .map(sanitize)
            .unwrap_or_default();
        let tab = reply
            .get("tab_title")
            .and_then(Value::as_str)
            .map(sanitize)
            .unwrap_or_default();
        let created = reply.get("created").and_then(Value::as_bool).unwrap_or(false);
        let verb = if created { "opened" } else { "reused" };
        return output::out(&format!("pane btw {verb}: {block} in {tab}\n"));
    }
    m.max_positionals(2, "pane")?;
    if !matches!(action, "pin" | "unpin" | "minimize" | "restore" | "archive") {
        return Err(CliError::Usage(format!(
            "pane: unknown action {:?} (expected pin|unpin|minimize|restore|archive|btw)",
            sanitize(action)
        )));
    }
    let mut req = request("pane");
    req.insert("action".into(), json!(action));
    if let Some(target) = m.pos(1) {
        if let Some(stripped) = target.trim().strip_prefix('#') {
            let num = parse_grid_num(stripped, "pane")?;
            req.insert("grid_num".into(), json!(num));
        } else if let Ok(num) = target.trim().parse::<u32>()
            && num > 0
        {
            req.insert("grid_num".into(), json!(num));
        } else if valid_block_ref(target) {
            req.insert("target".into(), json!(target));
        } else {
            return Err(CliError::Invalid(format!(
                "pane {action}: invalid block id or grid # {:?}",
                sanitize(target)
            )));
        }
    } else if let Some(block) = &ctx.block {
        req.insert("target".into(), json!(block));
    } else if action == "restore" {
        return Err(CliError::Usage(
            "pane restore: specify <block-id|#N> to restore".into(),
        ));
    }
    let reply = ctx.exec_zt(req)?;
    if ctx.json {
        return output::json(&reply);
    }
    let block = reply
        .get("block_id")
        .and_then(Value::as_str)
        .map(sanitize)
        .unwrap_or_default();
    let num = reply
        .get("grid_num")
        .and_then(Value::as_u64)
        .map(|n| format!(" #{n}"))
        .unwrap_or_default();
    output::out(&format!("pane {action}: {block}{num}\n"))
}

fn workspace_cmd(ctx: &Ctx, m: &Matches) -> Result<()> {
    let action = m.pos(0).unwrap_or("list");
    let mut req = request("workspace");
    req.insert("action".into(), json!(action));
    match action {
        "list" => {
            m.max_positionals(1, "workspace list")?;
        }
        "pin" | "unpin" | "back" => {
            m.max_positionals(2, "workspace")?;
            let target = m.pos(1).ok_or_else(|| {
                CliError::Usage(format!("workspace {action}: missing <workspace-id|name>"))
            })?;
            let cleaned = clean_text(target, MAX_TAB_TITLE).replace('\n', " ");
            if cleaned.trim().is_empty() {
                return Err(CliError::Invalid(format!(
                    "workspace {action}: target cannot be empty"
                )));
            }
            req.insert("workspace".into(), json!(cleaned));
        }
        other => {
            return Err(CliError::Usage(format!(
                "workspace: unknown action {:?} (expected list|pin|unpin|back)",
                sanitize(other)
            )));
        }
    }
    let reply = ctx.exec_zt(req)?;
    if ctx.json {
        return output::json(&reply);
    }
    if action == "list"
        && let Some(wss) = reply.get("workspaces").and_then(Value::as_array)
    {
        let mut text = String::new();
        for w in wss {
            let active = if w.get("active").and_then(Value::as_bool) == Some(true) {
                "*"
            } else {
                " "
            };
            let pin = if w.get("pinned").and_then(Value::as_bool) == Some(true) {
                "[PIN] "
            } else {
                ""
            };
            let id = w
                .get("id")
                .and_then(Value::as_str)
                .map(sanitize)
                .unwrap_or_default();
            let name = w
                .get("name")
                .and_then(Value::as_str)
                .map(sanitize)
                .unwrap_or_default();
            let tabs = w.get("tabs").and_then(Value::as_u64).unwrap_or(0);
            text.push_str(&format!("{active} {id:<24} {pin}{name} ({tabs} pages)\n"));
        }
        return output::out(&text);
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
    fn call_pane_and_workspace_route_over_uds_only() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = Arc::clone(&seen);
        let r = Router::new();
        r.register("zt.exec", move |_: &str, params: Value, _: &CallCtx| {
            seen2.lock().unwrap().push(params);
            Ok(json!({
                "ok": true,
                "grid_num": 7,
                "block_id": "blk-7",
                "to_tab": "tab-1",
                "moved": true,
                "workspaces": [{ "id": "ws-1", "name": "proj", "pinned": true, "active": true, "tabs": 2 }]
            }))
        });
        let d = fake_daemon(r);

        // zt call #7
        let m = parse(&CALL.spec, "call", &args(&["#7"])).unwrap();
        call_grid(&d.ctx, &m).unwrap();
        let req = seen.lock().unwrap().pop().unwrap();
        assert_eq!((req["verb"].as_str(), req["grid_num"].as_u64()), (Some("call"), Some(7)));

        // zt call 0 rejected
        let bad = parse(&CALL.spec, "call", &args(&["0"])).unwrap();
        assert!(call_grid(&d.ctx, &bad).is_err());

        // zt pane pin #7
        let m = parse(&PANE.spec, "pane", &args(&["pin", "#7"])).unwrap();
        pane_cmd(&d.ctx, &m).unwrap();
        let req = seen.lock().unwrap().pop().unwrap();
        assert_eq!(
            (req["verb"].as_str(), req["action"].as_str(), req["grid_num"].as_u64()),
            (Some("pane"), Some("pin"), Some(7))
        );

        // zt pane minimize blk-7
        let m = parse(&PANE.spec, "pane", &args(&["minimize", "blk-7"])).unwrap();
        pane_cmd(&d.ctx, &m).unwrap();
        let req = seen.lock().unwrap().pop().unwrap();
        assert_eq!(
            (req["action"].as_str(), req["target"].as_str()),
            (Some("minimize"), Some("blk-7"))
        );

        // zt workspace pin & back
        let m = parse(&WORKSPACE.spec, "workspace", &args(&["pin", "proj"])).unwrap();
        workspace_cmd(&d.ctx, &m).unwrap();
        let req = seen.lock().unwrap().pop().unwrap();
        assert_eq!(
            (req["verb"].as_str(), req["action"].as_str(), req["workspace"].as_str()),
            (Some("workspace"), Some("pin"), Some("proj"))
        );
        let m = parse(&WORKSPACE.spec, "workspace", &args(&["back", "proj"])).unwrap();
        workspace_cmd(&d.ctx, &m).unwrap();
        assert_eq!(seen.lock().unwrap().pop().unwrap()["action"], "back");

        // zt workspace list
        let m = parse(&WORKSPACE.spec, "workspace", &args(&["list"])).unwrap();
        workspace_cmd(&d.ctx, &m).unwrap();
        assert_eq!(seen.lock().unwrap().pop().unwrap()["action"], "list");

        // zt pane btw --parent p-1 --conv b-1 --title "side q" --app-data-dir antigravity
        let m = parse(
            &PANE.spec,
            "pane",
            &args(&[
                "btw",
                "--parent",
                "p-1",
                "--conv",
                "b-1",
                "--title",
                "side q",
                "--app-data-dir",
                "antigravity",
            ]),
        )
        .unwrap();
        pane_cmd(&d.ctx, &m).unwrap();
        let req = seen.lock().unwrap().pop().unwrap();
        assert_eq!(
            (
                req["verb"].as_str(),
                req["action"].as_str(),
                req["parent"].as_str(),
                req["conv"].as_str(),
                req["app_data_dir"].as_str(),
            ),
            (
                Some("pane"),
                Some("btw"),
                Some("p-1"),
                Some("b-1"),
                Some("antigravity"),
            )
        );
    }
}
