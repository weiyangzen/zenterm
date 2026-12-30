//! `zt blocks`: list blocks known to the daemon (data-reading; daemon only).

use serde_json::{Map, Value, json};
use zenterm_rpc::{ClientError, RpcClient, RpcError};

use super::Command;
use crate::cli::{Flag, Matches, Spec};
use crate::error::{CliError, Result};
use crate::output::{self, sanitize};
use crate::transport::{CALL_TIMEOUT, Ctx, ERR_HOST_NOT_ATTACHED};

pub const BLOCKS: Command = Command {
    name: "blocks",
    summary: "list blocks (filter by workspace, tab or view kind)",
    help: "Usage: zt blocks [list] [-w <workspace-id>] [-t <tab-id>] [-v <view>]\n\n\
           Lists blocks in workspace and tab order. Needs the local daemon (never in-band).\n\n  \
           -w, --workspace <id>  only this workspace\n  \
           -t, --tab <id>        only this tab\n  \
           -v, --view <kind>     only this view kind (term, files, preview, ...)\n",
    spec: Spec::new(&[
        Flag::value("workspace", Some('w')),
        Flag::value("tab", Some('t')),
        Flag::value("view", Some('v')),
    ]),
    run: blocks,
    hidden: false,
};

/// Which blocks to collect.
#[derive(Debug, Default)]
pub(crate) struct Filter<'a> {
    pub workspace: Option<&'a str>,
    pub tab: Option<&'a str>,
    pub view: Option<&'a str>,
}

/// A block plus the workspace it belongs to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Found {
    pub workspace: Option<String>,
    pub block: Value,
}

fn call(c: &mut RpcClient, method: &str, params: Value) -> Result<Value> {
    Ok(c.call_timeout(method, params, CALL_TIMEOUT)?)
}

fn array(v: Value, what: &str) -> Result<Vec<Value>> {
    match v {
        Value::Array(a) => Ok(a),
        Value::Null => Ok(Vec::new()),
        _ => Err(CliError::Invalid(format!(
            "daemon returned a malformed {what} list"
        ))),
    }
}

/// Walks workspaces → tabs (in `tab_order`) → `block.list`.
pub(crate) fn collect(c: &mut RpcClient, f: &Filter<'_>) -> Result<Vec<Found>> {
    let mut tabs: Vec<(Option<String>, String)> = Vec::new();
    if let Some(tab) = f.tab {
        tabs.push((f.workspace.map(str::to_owned), tab.to_owned()));
    } else {
        for ws in array(call(c, "workspace.list", json!({}))?, "workspace")? {
            let id = ws.get("id").and_then(Value::as_str).map(str::to_owned);
            if f.workspace.is_some_and(|w| id.as_deref() != Some(w)) {
                continue;
            }
            let order = ws
                .get("tab_order")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            tabs.extend(
                order
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|t| (id.clone(), t.to_owned())),
            );
        }
    }
    let mut out = Vec::new();
    for (ws, tab) in tabs {
        for block in array(call(c, "block.list", json!({ "tab": tab }))?, "block")? {
            if f.view
                .is_some_and(|v| block.get("view").and_then(Value::as_str) != Some(v))
            {
                continue;
            }
            out.push(Found {
                workspace: ws.clone(),
                block,
            });
        }
    }
    Ok(out)
}

/// The curated public JSON shape (no raw meta map).
fn public(f: &Found) -> Value {
    let b = &f.block;
    json!({
        "id": b.get("id"),
        "workspace": f.workspace,
        "tab": b.get("tab_id"),
        "view": b.get("view"),
        "cwd": b.get("cwd"),
        "connection": b.get("connection"),
    })
}

fn text_row(f: &Found) -> String {
    let s = |k: &str| {
        f.block
            .get(k)
            .and_then(Value::as_str)
            .map(sanitize)
            .unwrap_or_default()
    };
    let row = format!(
        "{:<24} {:<10} {:<24} {}",
        s("id"),
        s("view"),
        s("tab_id"),
        s("cwd")
    );
    format!("{}\n", row.trim_end())
}

fn live_text_row(b: &Value) -> String {
    let s = |k: &str| b.get(k).and_then(Value::as_str).map(sanitize).unwrap_or_default();
    let focused = if b.get("focused").and_then(Value::as_bool) == Some(true) {
        "*"
    } else if b.get("minimized").and_then(Value::as_bool) == Some(true) {
        "-"
    } else {
        " "
    };
    let num = b
        .get("grid_num")
        .and_then(Value::as_u64)
        .map(|n| format!("#{n}"))
        .unwrap_or_else(|| "-".to_owned());
    let flags = match (
        b.get("pinned").and_then(Value::as_bool) == Some(true),
        b.get("minimized").and_then(Value::as_bool) == Some(true),
    ) {
        (true, true) => "P,M",
        (true, false) => "P",
        (false, true) => "M",
        (false, false) => "-",
    };
    let dims = b
        .get("grid_size")
        .and_then(|g| {
            Some(format!(
                "{}x{}",
                g.get("cols")?.as_u64()?,
                g.get("rows")?.as_u64()?
            ))
        })
        .unwrap_or_else(|| "-".to_owned());
    let row = format!(
        "{focused} {num:<5} {flags:<3} {:<24} {:<10} {:<20} {:<9} {}",
        s("id"),
        s("view"),
        s("tab"),
        dims,
        s("cwd")
    );
    format!("{}\n", row.trim_end())
}

fn try_live_blocks(c: &mut RpcClient, filter: &Filter<'_>) -> Result<Option<Vec<Value>>> {
    let mut req = Map::new();
    req.insert("verb".into(), json!("blocks"));
    if let Some(w) = filter.workspace {
        req.insert("workspace".into(), json!(w));
    }
    if let Some(t) = filter.tab {
        req.insert("tab".into(), json!(t));
    }
    if let Some(v) = filter.view {
        req.insert("view".into(), json!(v));
    }
    match c.call_timeout("zt.exec", Value::Object(req), CALL_TIMEOUT) {
        Ok(val) => {
            if let Some(arr) = val.get("blocks").and_then(Value::as_array) {
                Ok(Some(arr.clone()))
            } else if let Some(arr) = val.as_array() {
                Ok(Some(arr.clone()))
            } else {
                Ok(None)
            }
        }
        Err(ClientError::Rpc(e))
            if e.code == RpcError::METHOD_NOT_FOUND || e.code == ERR_HOST_NOT_ATTACHED =>
        {
            Ok(None)
        }
        Err(e) => Err(e.into()),
    }
}

fn blocks(ctx: &Ctx, m: &Matches) -> Result<()> {
    match m.positionals.as_slice() {
        [] => {}
        [l] if l == "list" => {}
        [other, ..] => {
            return Err(CliError::Usage(format!(
                "blocks: unknown action {:?}",
                sanitize(other)
            )));
        }
    }
    let filter = Filter {
        workspace: m.value("workspace"),
        tab: m.value("tab"),
        view: m.value("view"),
    };
    let mut client = ctx.client("blocks")?;
    if let Some(live) = try_live_blocks(&mut client, &filter)? {
        if ctx.json {
            return output::json(&Value::Array(live));
        }
        let text: String = live.iter().map(live_text_row).collect();
        return output::out(&text);
    }
    let found = collect(&mut client, &filter)?;
    if ctx.json {
        return output::json(&Value::Array(found.iter().map(public).collect()));
    }
    let text: String = found.iter().map(text_row).collect();
    output::out(&text)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::cli::parse;
    use crate::transport::tests::{FakeDaemon, fake_daemon};
    use zenterm_rpc::{CallCtx, Router, RpcError};

    /// A daemon with one workspace, two tabs and three blocks.
    pub(crate) fn seeded() -> FakeDaemon {
        let r = Router::new();
        r.register("workspace.list", |_: &str, _: Value, _: &CallCtx| {
            Ok(json!([{"id": "ws-1", "tab_order": ["tab-a", "tab-b"]}, {"id": "ws-2", "tab_order": []}]))
        });
        r.register("block.list", |_: &str, p: Value, _: &CallCtx| {
            match p["tab"].as_str() {
                Some("tab-a") => Ok(json!([
                    {"id": "blk-1", "tab_id": "tab-a", "view": "term", "cwd": "/w", "meta": {"term:fontsize": 13, "x": "y"}},
                    {"id": "blk-2", "tab_id": "tab-a", "view": "files", "cwd": null, "meta": {}}
                ])),
                Some("tab-b") => Ok(json!([{"id": "blk-3", "tab_id": "tab-b", "view": "term", "meta": {}}])),
                _ => Err(RpcError::invalid_params("no tab")),
            }
        });
        fake_daemon(r)
    }

    fn ids(found: &[Found]) -> Vec<&str> {
        found.iter().filter_map(|f| f.block["id"].as_str()).collect()
    }

    #[test]
    fn collects_in_order_with_filters() {
        let d = seeded();
        let mut c = d.ctx.client("blocks").expect("client");
        assert_eq!(
            ids(&collect(&mut c, &Filter::default()).expect("all")),
            ["blk-1", "blk-2", "blk-3"]
        );
        let term = Filter {
            view: Some("term"),
            ..Filter::default()
        };
        assert_eq!(ids(&collect(&mut c, &term).expect("term")), ["blk-1", "blk-3"]);
        let tab = Filter {
            tab: Some("tab-b"),
            ..Filter::default()
        };
        assert_eq!(ids(&collect(&mut c, &tab).expect("tab")), ["blk-3"]);
        let ws = Filter {
            workspace: Some("ws-2"),
            ..Filter::default()
        };
        assert!(collect(&mut c, &ws).expect("ws").is_empty());
        let all = collect(&mut c, &Filter::default()).expect("all");
        let p = public(&all[0]);
        assert_eq!(
            (p["workspace"].as_str(), p["tab"].as_str()),
            (Some("ws-1"), Some("tab-a"))
        );
        assert!(p.get("meta").is_none());
        assert!(text_row(&all[0]).starts_with("blk-1"));
    }

    #[test]
    fn command_runs_and_rejects_unknown_actions() {
        let d = seeded();
        let m = parse(&BLOCKS.spec, "blocks", &["list".to_owned()]).expect("parse");
        assert!(blocks(&d.ctx, &m).is_ok());
        let m = parse(&BLOCKS.spec, "blocks", &["rm".to_owned()]).expect("parse");
        assert!(matches!(blocks(&d.ctx, &m), Err(CliError::Usage(_))));
    }
}
