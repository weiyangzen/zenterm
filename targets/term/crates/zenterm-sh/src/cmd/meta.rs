//! `zt meta`: read a block's metadata (daemon only) or request changes.

use serde_json::{Map, Value, json};

use super::Command;
use super::blocks::{Filter, collect};
use super::push::valid_block_ref;
use crate::cli::{Flag, Matches, Spec};
use crate::error::{CliError, Result};
use crate::output::{self, sanitize, scalar};
use crate::transport::{Ctx, Delivery, request};

pub const META: Command = Command {
    name: "meta",
    summary: "get or set block metadata",
    help: "Usage: zt meta [get] [-b <block>] [<prefix>]\n       \
           zt meta set [-b <block>] <key>=<value>...\n\n\
           get prints keys (optionally only those starting with <prefix>, e.g. `term:`).\n\
           set parses <value> as JSON when possible (true, 3, \"s\", {...}), else as a string;\n\
           an empty value deletes the key. Security-relevant keys (connection, controller,\n\
           cmd*) cannot be set here. Both need the local daemon.\n\n  \
           -b, --block <id>  target block (default: $ZENTERM_BLOCK)\n",
    spec: Spec::new(&[Flag::value("block", Some('b'))]),
    run: meta,
    hidden: false,
};

fn target<'a>(ctx: &'a Ctx, m: &'a Matches) -> Result<&'a str> {
    let b = m
        .value("block")
        .or(ctx.block.as_deref())
        .ok_or_else(|| CliError::Usage("meta: no block (use --block or run inside zenterm)".into()))?;
    if !valid_block_ref(b) {
        return Err(CliError::Invalid(format!(
            "meta: invalid block id {:?}",
            sanitize(b)
        )));
    }
    Ok(b)
}

fn meta(ctx: &Ctx, m: &Matches) -> Result<()> {
    match m.pos(0) {
        Some("set") => set(ctx, m, &m.positionals[1..]),
        Some("get") => get(ctx, m, &m.positionals[1..]),
        _ => get(ctx, m, &m.positionals),
    }
}

/// Keys of `meta` matching `prefix` (`None` = all).
fn filtered(meta: &Map<String, Value>, prefix: Option<&str>) -> Map<String, Value> {
    meta.iter()
        .filter(|(k, _)| prefix.is_none_or(|p| k.starts_with(p)))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn get(ctx: &Ctx, m: &Matches, rest: &[String]) -> Result<()> {
    if rest.len() > 1 {
        return Err(CliError::Usage("meta get: at most one <prefix>".into()));
    }
    let block = target(ctx, m)?;
    let mut client = ctx.client("meta")?;
    let found = collect(&mut client, &Filter::default())?;
    let b = found
        .iter()
        .find(|f| f.block.get("id").and_then(Value::as_str) == Some(block))
        .ok_or_else(|| CliError::Invalid(format!("meta: no such block {block}")))?;
    let empty = Map::new();
    let all = b.block.get("meta").and_then(Value::as_object).unwrap_or(&empty);
    let sel = filtered(all, rest.first().map(String::as_str));
    if ctx.json {
        return output::json(&Value::Object(sel));
    }
    let text: String = sel
        .iter()
        .map(|(k, v)| format!("{}={}\n", sanitize(k), scalar(v)))
        .collect();
    output::out(&text)
}

/// Keys that only typed verbs may change.
fn protected(key: &str) -> bool {
    matches!(key, "connection" | "controller") || key.starts_with("cmd")
}

/// Parses `key=value` into a meta update.
fn assignment(kv: &str) -> Result<(String, Value)> {
    let (k, v) = kv
        .split_once('=')
        .ok_or_else(|| CliError::Usage(format!("meta set: expected key=value, got {:?}", sanitize(kv))))?;
    let valid = (1..=128).contains(&k.len())
        && k.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'-' | b'_' | b'.' | b'*'));
    if !valid {
        return Err(CliError::Invalid(format!(
            "meta set: invalid key {:?}",
            sanitize(k)
        )));
    }
    if protected(k) {
        return Err(CliError::Invalid(format!(
            "meta set: {k} can only be changed by its own command"
        )));
    }
    let value = if v.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(v).unwrap_or_else(|_| Value::String(v.to_owned()))
    };
    Ok((k.to_owned(), value))
}

fn set(ctx: &Ctx, m: &Matches, rest: &[String]) -> Result<()> {
    if rest.is_empty() {
        return Err(CliError::Usage("meta set: missing key=value".into()));
    }
    let block = target(ctx, m)?;
    let updates = rest
        .iter()
        .map(|kv| assignment(kv))
        .collect::<Result<Map<_, _>>>()?;
    let mut req = request("meta.set");
    req.insert("target".into(), json!(block));
    req.insert("meta".into(), Value::Object(updates));
    let d = ctx.push(req)?;
    if ctx.json
        && let Delivery::Uds { seq } = d
    {
        output::json(&json!({ "ok": true, "transport": "uds", "seq": seq }))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::blocks::tests::seeded;
    use super::*;
    use crate::cli::parse;

    fn m(a: &[&str]) -> Matches {
        let a: Vec<String> = a.iter().map(|s| (*s).to_owned()).collect();
        parse(&META.spec, "meta", &a).expect("parse")
    }

    #[test]
    fn assignments_parse_json_or_string() {
        assert_eq!(assignment("a=3").expect("n"), ("a".into(), json!(3)));
        assert_eq!(assignment("a=true").expect("b"), ("a".into(), json!(true)));
        assert_eq!(
            assignment("term:font=Menlo").expect("s"),
            ("term:font".into(), json!("Menlo"))
        );
        assert_eq!(assignment("a=").expect("del"), ("a".into(), Value::Null));
        assert_eq!(assignment("a={\"x\":1}").expect("obj").1, json!({"x": 1}));
        for bad in [
            "noeq",
            "=v",
            "a b=1",
            "connection=x",
            "cmd:cwd=/",
            "controller=shell",
        ] {
            assert!(assignment(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn prefix_filter() {
        let mut meta = Map::new();
        meta.insert("term:a".into(), json!(1));
        meta.insert("x".into(), json!(2));
        assert_eq!(filtered(&meta, Some("term:")).len(), 1);
        assert_eq!(filtered(&meta, None).len(), 2);
    }

    #[test]
    fn get_and_set_against_daemon() {
        let d = seeded();
        assert!(meta(&d.ctx, &m(&["get", "term:"])).is_ok());
        assert!(meta(&d.ctx, &m(&["-b", "blk-9"])).is_err());
        assert!(meta(&d.ctx, &m(&["set", "term:fontsize=14", "x="])).is_ok());
        let got = d.published.lock().expect("lock").clone();
        assert_eq!(got[0]["topic"], "zt:meta.set");
        assert_eq!(got[0]["data"]["target"], "blk-1");
        assert_eq!(got[0]["data"]["meta"], json!({"term:fontsize": 14, "x": null}));
        assert!(matches!(meta(&d.ctx, &m(&["set"])), Err(CliError::Usage(_))));
    }

    #[test]
    fn no_block_is_a_usage_error() {
        let mut d = seeded();
        d.ctx.block = None;
        assert!(matches!(meta(&d.ctx, &m(&[])), Err(CliError::Usage(_))));
    }
}
