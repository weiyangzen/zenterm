//! `zt env`: show the layered environment (GLOBAL / TAB / PAGE) zenterm applies to new
//! terminals of the current block. Read-only and daemon-only (`env.explain`): it never falls
//! back in-band, and secret values never reach it (the daemon masks them as `••••`).

use serde_json::{Value, json};

use super::Command;
use super::push::valid_block_ref;
use crate::cli::{Flag, Matches, Spec};
use crate::error::{CliError, Result};
use crate::output::{self, sanitize};
use crate::transport::Ctx;

pub const ENV: Command = Command {
    name: "env",
    summary: "show the layered env new terminals here get",
    help: "Usage: zt env [--json] [-b <block>] [NAME]\n\n\
           Lists the environment variables zenterm sets for new terminals of this block,\n\
           grouped by the layer that decides them (GLOBAL, TAB, PAGE). Lines read\n\
           NAME=value, NAME (unset) or NAME=•••• for secrets. Running shells are never\n\
           changed: open a new terminal to pick up edits (Settings, Cmd+,).\n\n\
           zt env NAME prints `NAME=value (layer)` and exits 0, or prints\n\
           `NAME is not set by zenterm` and exits 1.\n\
           --json prints the daemon's env.explain result (with NAME: that variable, or null).\n\
           Needs the local daemon (exit 2 without it).\n\n  \
           -b, --block <id>  target block (default: $ZENTERM_BLOCK)\n",
    spec: Spec::new(&[Flag::value("block", Some('b'))]),
    run: env,
    hidden: false,
};

/// Section headers in resolution order, with the `layer` value each one lists.
const SECTIONS: [(&str, &str); 3] = [("GLOBAL", "global"), ("TAB", "tab"), ("PAGE", "page")];

fn env(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(1, "env")?;
    let name = m.pos(0);
    if let Some(n) = name
        && !zenterm_config::env::is_valid_name(n)
    {
        return Err(CliError::Usage(format!(
            "env: invalid variable name {:?}",
            sanitize(n)
        )));
    }
    let block = m
        .value("block")
        .or(ctx.block.as_deref())
        .ok_or_else(|| CliError::Usage("env: no block (use --block or run inside zenterm)".into()))?;
    if !valid_block_ref(block) {
        return Err(CliError::Invalid(format!(
            "env: invalid block id {:?}",
            sanitize(block)
        )));
    }
    let result = ctx
        .call("env", "env.explain", json!({ "block": block }))
        .map_err(|e| match e {
            // No in-band fallback: a missing daemon is fatal for this verb (exit 2).
            e @ CliError::NoDaemon { .. } => CliError::Coded(2, Box::new(e)),
            other => other,
        })?;
    match name {
        Some(n) => one(ctx, &result, n),
        None if ctx.json => output::json(&result),
        None => {
            warn(&result);
            output::out(&render(&result))
        }
    }
}

/// `zt env NAME`: one variable with its layer; exit 1 when zenterm does not touch it.
fn one(ctx: &Ctx, result: &Value, name: &str) -> Result<()> {
    let var = vars(result).find(|v| v["name"].as_str() == Some(name));
    if ctx.json {
        output::json(var.unwrap_or(&Value::Null))?;
    } else {
        output::out(&match var {
            Some(v) => format!("{} ({})\n", line(v), sanitize(v["layer"].as_str().unwrap_or("?"))),
            None => format!("{name} is not set by zenterm\n"),
        })?;
    }
    if var.is_some() {
        Ok(())
    } else {
        Err(CliError::Exit(1))
    }
}

fn vars(result: &Value) -> impl Iterator<Item = &Value> {
    result["vars"].as_array().into_iter().flatten()
}

/// `NAME=value`, `NAME (unset)` or `NAME=••••` (control characters neutralised).
fn line(v: &Value) -> String {
    let name = sanitize(v["name"].as_str().unwrap_or("?"));
    match v["value"].as_str() {
        None => format!("{name} (unset)"),
        Some(_) if v["secret"].as_bool() == Some(true) => format!("{name}=••••"),
        Some(value) => format!("{name}={}", sanitize(value)),
    }
}

/// The text listing: every section header (empty sections too), then the variables whose
/// final layer it is, sorted by name; sections are separated by a blank line.
fn render(result: &Value) -> String {
    let mut out = String::new();
    for (i, (header, layer)) in SECTIONS.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(header);
        out.push('\n');
        let mut lines: Vec<(&str, String)> = vars(result)
            .filter(|v| v["layer"].as_str() == Some(layer))
            .map(|v| (v["name"].as_str().unwrap_or(""), line(v)))
            .collect();
        lines.sort();
        for (_, l) in lines {
            out.push_str(&l);
            out.push('\n');
        }
    }
    out
}

/// Resolution warnings (skipped layers, missing secrets) go to stderr in text mode.
fn warn(result: &Value) {
    for w in result["warnings"].as_array().into_iter().flatten() {
        let layer = sanitize(w["layer"].as_str().unwrap_or("?"));
        let text = match w["kind"].as_str() {
            Some("invalid_layer") => format!(
                "{layer} env layer skipped: {}",
                sanitize(w["reason"].as_str().unwrap_or(""))
            ),
            Some("missing_secret") => format!(
                "{layer} secret {} has no stored value",
                sanitize(w["name"].as_str().unwrap_or("?"))
            ),
            _ => sanitize(&w.to_string()),
        };
        eprintln!("zt env: warning: {text}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse;
    use crate::transport::tests::fake_daemon;
    use zenterm_rpc::{CallCtx, Router, RpcError};

    fn explained() -> Value {
        json!({
            "vars": [
                {"name": "SHARED", "value": "t", "layer": "tab", "secret": false},
                {"name": "API_KEY", "value": "••••", "layer": "global", "secret": true},
                {"name": "B", "value": "x\u{1b}]0;y", "layer": "global", "secret": false},
                {"name": "GONE", "value": null, "layer": "page", "secret": false}
            ],
            "warnings": [{"kind": "missing_secret", "layer": "global", "name": "OTHER"}]
        })
    }

    fn m(a: &[&str]) -> Matches {
        let a: Vec<String> = a.iter().map(|s| (*s).to_owned()).collect();
        parse(&ENV.spec, "env", &a).expect("parse")
    }

    #[test]
    fn render_groups_sorts_masks_and_sanitizes() {
        assert_eq!(
            render(&explained()),
            "GLOBAL\nAPI_KEY=••••\nB=x?]0;y\n\nTAB\nSHARED=t\n\nPAGE\nGONE (unset)\n"
        );
        assert_eq!(
            render(&json!({"vars": [], "warnings": []})),
            "GLOBAL\n\nTAB\n\nPAGE\n"
        );
    }

    #[test]
    fn against_daemon() {
        let r = Router::new();
        r.register("env.explain", |_: &str, p: Value, _: &CallCtx| {
            if p["block"] == "blk-1" {
                Ok(explained())
            } else {
                Err(RpcError::invalid_params("unknown block"))
            }
        });
        let d = fake_daemon(r);
        assert!(env(&d.ctx, &m(&[])).is_ok());
        assert!(env(&d.ctx, &m(&["SHARED"])).is_ok());
        assert!(matches!(env(&d.ctx, &m(&["NOPE"])), Err(CliError::Exit(1))));
        assert!(matches!(env(&d.ctx, &m(&["-b", "blk-9"])), Err(CliError::Rpc(_))));
        assert!(matches!(env(&d.ctx, &m(&["A", "B"])), Err(CliError::Usage(_))));
        assert!(matches!(env(&d.ctx, &m(&["1BAD"])), Err(CliError::Usage(_))));
        let mut no_block = d.ctx.clone();
        no_block.block = None;
        assert!(matches!(env(&no_block, &m(&[])), Err(CliError::Usage(_))));
    }

    #[test]
    fn no_daemon_exits_2() {
        let ctx = Ctx {
            json: false,
            block: Some("blk-1".into()),
            socket: "/nonexistent/zt.sock".into(),
            push_skips_socket: false,
        };
        let e = env(&ctx, &m(&[])).expect_err("no daemon");
        assert_eq!(e.exit_code(), 2);
        assert!(e.to_string().contains("daemon"), "{e}");
    }

    #[test]
    fn single_line_forms() {
        let v = explained();
        let lines: Vec<String> = vars(&v).map(line).collect();
        assert_eq!(lines, ["SHARED=t", "API_KEY=••••", "B=x?]0;y", "GONE (unset)"]);
    }
}
