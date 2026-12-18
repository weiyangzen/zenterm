//! Agentic layout CRUD commands (UDS-only; never in-band):
//! `zt grid`, `zt close`, `zt move`, and `zt layout {tree|resize|balance|optimize}`.

use std::io::Read;

use serde_json::{Map, Value, json};

use super::Command;
use super::push::{MAX_TAB_TITLE, env_pair, existing_dir, valid_block_ref, validate_env_name};
use crate::cli::{Flag, Matches, Spec};
use crate::error::{CliError, Result};
use crate::output::{self, clean_text, sanitize};
use crate::transport::{Ctx, request};

/// Maximum panes allowed in one atomic grid request.
const MAX_GRID_CELLS: usize = 32;
/// Maximum specs JSON payload size (512 KiB).
const MAX_SPECS_JSON: usize = 512 * 1024;

pub const GRID: Command = Command {
    name: "grid",
    summary: "open an atomic RxC (or auto) grid of terminal/command blocks",
    help: "Usage: zt grid (<R>x<C>|auto) [-T|--new-tab] [--tab-title <t>] [--cwd <dir>] [-e K=V]... [--close] [--count <n>] [--specs-json <path> | --cmd <shell-cmd>...]\n\n\
           Opens up to R*C blocks atomically in a strictly balanced bento grid.\n\
           Always requires the local UDS daemon (never in-band).\n\n  \
           -T, --new-tab           open the grid in a new tab\n      \
           --tab-title <t>     title for the new tab\n      \
           --cwd <dir>         default working directory (default: current)\n  \
           -e, --env K=V           extra environment variable (repeatable; ZENTERM_* refused)\n      \
           --close             close command blocks when they exit\n      \
           --count <n>         pane count when using `auto` without --cmd/--specs-json\n      \
           --specs-json <file> JSON array of {argv?, shell_cmd?, cwd?, title?, env?, close_on_exit?} (`-` for stdin)\n  \
           -c, --cmd <shell-cmd>   shell command for one grid lane (repeatable)\n",
    spec: Spec::new(&[
        Flag::switch("new-tab", Some('T')),
        Flag::value("tab-title", None),
        Flag::value("cwd", None),
        Flag::value("env", Some('e')),
        Flag::switch("close", None),
        Flag::value("count", None),
        Flag::value("specs-json", None),
        Flag::value("cmd", Some('c')),
    ]),
    run: grid,
    hidden: false,
};

pub const CLOSE: Command = Command {
    name: "close",
    summary: "close one or more blocks and reap their jobs",
    help: "Usage: zt close <block-id>...\n\n\
           Closes the specified blocks cleanly (same path as Cmd+W). Local UDS daemon only.\n",
    spec: Spec::new(&[]),
    run: close,
    hidden: false,
};

pub const MOVE: Command = Command {
    name: "move",
    summary: "move or swap a block relative to another block",
    help: "Usage: zt move <block-id> --target <target-id> --zone <left|right|top|bottom|center>\n\n\
           Re-docks <block-id> next to <target-id> (`center` swaps the two blocks). Local UDS daemon only.\n\n  \
           -t, --target <id>  target block id\n  \
           -z, --zone <z>     left | right | top | bottom | center\n",
    spec: Spec::new(&[Flag::value("target", Some('t')), Flag::value("zone", Some('z'))]),
    run: move_block,
    hidden: false,
};

pub const LAYOUT: Command = Command {
    name: "layout",
    summary: "inspect, resize, balance, or optimize a tab's split layout",
    help: "Usage:\n  \
           zt layout tree [-t <tab-id>]\n  \
           zt layout resize <node-or-block-id> (--ratio <f> | --width-share <f> | --height-share <f>) [-t <tab-id>]\n  \
           zt layout balance [-t <tab-id>] [-n <node-id>]\n  \
           zt layout optimize [-t <tab-id>] [--min-cols <n>] [--min-rows <n>] [--aspect <f>] [--grid <R>x<C>]\n  \
           zt layout mode <freeform|preset <kind>|dashboard> [-t <tab-id>] [--filter <all|running|attention|linked|standalone>] [--keep-vt]\n\n\
           All layout commands require the local UDS daemon (never in-band).\n",
    spec: Spec::new(&[
        Flag::value("tab", Some('t')),
        Flag::value("node", Some('n')),
        Flag::value("ratio", Some('r')),
        Flag::value("width-share", None),
        Flag::value("height-share", None),
        Flag::value("min-cols", None),
        Flag::value("min-rows", None),
        Flag::value("aspect", None),
        Flag::value("grid", None),
        Flag::value("filter", None),
        Flag::switch("keep-vt", None),
    ]),
    run: layout,
    hidden: false,
};

/// Parses `<R>x<C>` (case-insensitive `x`) with `1..=16` and `R*C <= MAX_GRID_CELLS`.
pub(crate) fn parse_dims(s: &str, cmd: &str) -> Result<(u8, u8)> {
    let lower = s.to_ascii_lowercase();
    let (r, c) = lower.split_once('x').ok_or_else(|| {
        CliError::Usage(format!(
            "{cmd}: expected <R>x<C> (e.g. 2x6), got {:?}",
            sanitize(s)
        ))
    })?;
    let rows: u8 = r
        .parse()
        .ok()
        .filter(|&v| (1..=16).contains(&v))
        .ok_or_else(|| CliError::Invalid(format!("{cmd}: invalid row count {:?}", sanitize(r))))?;
    let cols: u8 = c
        .parse()
        .ok()
        .filter(|&v| (1..=16).contains(&v))
        .ok_or_else(|| CliError::Invalid(format!("{cmd}: invalid column count {:?}", sanitize(c))))?;
    if (rows as usize) * (cols as usize) > MAX_GRID_CELLS {
        return Err(CliError::Invalid(format!(
            "{cmd}: grid {rows}x{cols} exceeds maximum of {MAX_GRID_CELLS} panes"
        )));
    }
    Ok((rows, cols))
}

fn read_specs_json(
    path: &str,
    default_cwd: &str,
    default_env: &Map<String, Value>,
    default_close: bool,
) -> Result<Vec<Value>> {
    let raw = if path == "-" {
        let mut buf = Vec::new();
        std::io::stdin()
            .take((MAX_SPECS_JSON + 1) as u64)
            .read_to_end(&mut buf)
            .map_err(|e| CliError::io("read --specs-json from stdin", e))?;
        if buf.len() > MAX_SPECS_JSON {
            return Err(CliError::Invalid(format!(
                "grid: --specs-json exceeds {MAX_SPECS_JSON} bytes"
            )));
        }
        String::from_utf8(buf)
            .map_err(|_| CliError::Invalid("grid: --specs-json must be valid UTF-8".into()))?
    } else {
        let meta = std::fs::metadata(path).map_err(|e| CliError::io(path, e))?;
        if meta.len() as usize > MAX_SPECS_JSON {
            return Err(CliError::Invalid(format!(
                "grid: --specs-json exceeds {MAX_SPECS_JSON} bytes"
            )));
        }
        std::fs::read_to_string(path).map_err(|e| CliError::io(path, e))?
    };
    let parsed: Value = serde_json::from_str(&raw)
        .map_err(|e| CliError::Invalid(format!("grid: invalid --specs-json: {e}")))?;
    let arr = parsed
        .as_array()
        .ok_or_else(|| CliError::Invalid("grid: --specs-json must be a JSON array".into()))?;
    if arr.is_empty() || arr.len() > MAX_GRID_CELLS {
        return Err(CliError::Invalid(format!(
            "grid: --specs-json must have 1..={MAX_GRID_CELLS} entries (got {})",
            arr.len()
        )));
    }
    let mut specs = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| CliError::Invalid(format!("grid: spec[{idx}] must be an object")))?;
        let mut out = Map::new();
        if let Some(argv) = obj.get("argv") {
            let list = argv
                .as_array()
                .ok_or_else(|| CliError::Invalid(format!("grid: spec[{idx}].argv must be an array")))?;
            if list.is_empty() || !list.iter().all(|v| v.is_string()) {
                return Err(CliError::Invalid(format!(
                    "grid: spec[{idx}].argv must be a non-empty array of strings"
                )));
            }
            out.insert("argv".into(), argv.clone());
        }
        if let Some(cmd) = obj.get("shell_cmd") {
            let s = cmd
                .as_str()
                .ok_or_else(|| CliError::Invalid(format!("grid: spec[{idx}].shell_cmd must be a string")))?;
            if out.contains_key("argv") {
                return Err(CliError::Invalid(format!(
                    "grid: spec[{idx}] cannot specify both argv and shell_cmd"
                )));
            }
            out.insert("shell_cmd".into(), json!(s));
        }
        let cwd = match obj.get("cwd") {
            Some(Value::String(p)) => existing_dir(p)?,
            Some(_) => {
                return Err(CliError::Invalid(format!(
                    "grid: spec[{idx}].cwd must be a string"
                )));
            }
            None => default_cwd.to_owned(),
        };
        out.insert("cwd".into(), json!(cwd));
        if let Some(title) = obj.get("title") {
            let t = title
                .as_str()
                .ok_or_else(|| CliError::Invalid(format!("grid: spec[{idx}].title must be a string")))?;
            out.insert(
                "title".into(),
                json!(clean_text(t, MAX_TAB_TITLE).replace('\n', " ")),
            );
        }
        let mut env = default_env.clone();
        if let Some(spec_env) = obj.get("env") {
            let map = spec_env
                .as_object()
                .ok_or_else(|| CliError::Invalid(format!("grid: spec[{idx}].env must be an object")))?;
            for (k, v) in map {
                validate_env_name("grid", k)?;
                let val = v.as_str().ok_or_else(|| {
                    CliError::Invalid(format!("grid: spec[{idx}].env[{k:?}] must be a string"))
                })?;
                env.insert(k.clone(), json!(val));
            }
        }
        if !env.is_empty() {
            out.insert("env".into(), Value::Object(env));
        }
        let close_on_exit = match obj.get("close_on_exit") {
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                return Err(CliError::Invalid(format!(
                    "grid: spec[{idx}].close_on_exit must be a boolean"
                )));
            }
            None => default_close,
        };
        if close_on_exit {
            out.insert("close_on_exit".into(), json!(true));
        }
        specs.push(Value::Object(out));
    }
    Ok(specs)
}

fn grid(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(1, "grid")?;
    let dim_arg = m
        .pos(0)
        .ok_or_else(|| CliError::Usage("grid: missing <R>x<C> or `auto` (see `zt grid --help`)".into()))?;
    let dims = if dim_arg.eq_ignore_ascii_case("auto") {
        None
    } else {
        Some(parse_dims(dim_arg, "grid")?)
    };

    let cwd = existing_dir(m.value("cwd").unwrap_or("."))?;
    let mut env = Map::new();
    for kv in m.values("env") {
        let (k, v) = env_pair("grid", kv)?;
        env.insert(k, json!(v));
    }
    let close_on_exit = m.flag("close");
    let cmds: Vec<&str> = m.values("cmd").collect();
    let specs_path = m.value("specs-json");
    if specs_path.is_some() && !cmds.is_empty() {
        return Err(CliError::Usage(
            "grid: pass either --specs-json or --cmd, not both".into(),
        ));
    }

    let specs = if let Some(path) = specs_path {
        read_specs_json(path, &cwd, &env, close_on_exit)?
    } else if !cmds.is_empty() {
        if cmds.len() > MAX_GRID_CELLS {
            return Err(CliError::Invalid(format!(
                "grid: too many --cmd entries ({} > {MAX_GRID_CELLS})",
                cmds.len()
            )));
        }
        cmds.into_iter()
            .map(|c| {
                let mut o = Map::new();
                o.insert("shell_cmd".into(), json!(c));
                o.insert("cwd".into(), json!(cwd));
                if !env.is_empty() {
                    o.insert("env".into(), Value::Object(env.clone()));
                }
                if close_on_exit {
                    o.insert("close_on_exit".into(), json!(true));
                }
                Value::Object(o)
            })
            .collect()
    } else {
        let count = match (dims, m.value("count")) {
            (Some((r, c)), None) => (r as usize) * (c as usize),
            (_, Some(n)) => {
                let count: usize = n
                    .parse()
                    .ok()
                    .filter(|&v| (1..=MAX_GRID_CELLS).contains(&v))
                    .ok_or_else(|| {
                        CliError::Invalid(format!(
                            "grid: --count must be 1..={MAX_GRID_CELLS}, got {:?}",
                            sanitize(n)
                        ))
                    })?;
                count
            }
            (None, None) => {
                return Err(CliError::Usage(
                    "grid: `auto` requires --specs-json, --cmd, or --count <n>".into(),
                ));
            }
        };
        (0..count)
            .map(|_| {
                let mut o = Map::new();
                o.insert("cwd".into(), json!(cwd));
                if !env.is_empty() {
                    o.insert("env".into(), Value::Object(env.clone()));
                }
                if close_on_exit {
                    o.insert("close_on_exit".into(), json!(true));
                }
                Value::Object(o)
            })
            .collect()
    };

    if let Some((r, c)) = dims
        && specs.len() > (r as usize) * (c as usize)
    {
        return Err(CliError::Invalid(format!(
            "grid: {} specs exceed {r}x{c} capacity ({})",
            specs.len(),
            (r as usize) * (c as usize)
        )));
    }

    let mut req = request("grid");
    if let Some((r, c)) = dims {
        req.insert("rows".into(), json!(r));
        req.insert("cols".into(), json!(c));
    } else {
        req.insert("auto".into(), json!(true));
    }
    req.insert("specs".into(), Value::Array(specs));
    if m.flag("new-tab") {
        req.insert("new_tab".into(), json!(true));
    }
    if let Some(title) = m.value("tab-title") {
        let cleaned = clean_text(title, MAX_TAB_TITLE).replace('\n', " ");
        if cleaned.trim().is_empty() {
            return Err(CliError::Invalid("grid: --tab-title cannot be empty".into()));
        }
        req.insert("tab_title".into(), json!(cleaned));
    }

    let reply = ctx.exec_zt(req)?;
    if ctx.json {
        return output::json(&reply);
    }
    if let Some(ids) = reply.get("block_ids").and_then(Value::as_array) {
        let mut text = String::new();
        for id in ids {
            if let Some(s) = id.as_str() {
                text.push_str(&sanitize(s));
                text.push('\n');
            }
        }
        output::out(&text)?;
    }
    Ok(())
}

fn close(ctx: &Ctx, m: &Matches) -> Result<()> {
    if m.positionals.is_empty() {
        return Err(CliError::Usage(
            "close: missing <block-id>... (see `zt close --help`)".into(),
        ));
    }
    for id in &m.positionals {
        if !valid_block_ref(id) {
            return Err(CliError::Invalid(format!(
                "close: invalid block id {:?}",
                sanitize(id)
            )));
        }
    }
    let mut req = request("close");
    req.insert("blocks".into(), json!(m.positionals));
    let reply = ctx.exec_zt(req)?;
    if ctx.json {
        return output::json(&reply);
    }
    Ok(())
}

fn move_block(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(1, "move")?;
    let block = m
        .pos(0)
        .ok_or_else(|| CliError::Usage("move: missing <block-id> (see `zt move --help`)".into()))?;
    if !valid_block_ref(block) {
        return Err(CliError::Invalid(format!(
            "move: invalid block id {:?}",
            sanitize(block)
        )));
    }
    let target = m
        .value("target")
        .ok_or_else(|| CliError::Usage("move: missing --target <block-id>".into()))?;
    if !valid_block_ref(target) {
        return Err(CliError::Invalid(format!(
            "move: invalid --target block id {:?}",
            sanitize(target)
        )));
    }
    let zone = m
        .value("zone")
        .ok_or_else(|| CliError::Usage("move: missing --zone <left|right|top|bottom|center>".into()))?;
    let norm = match zone {
        "left" | "right" | "top" | "bottom" | "center" => zone,
        other => {
            return Err(CliError::Invalid(format!(
                "move: invalid --zone {:?} (expected left|right|top|bottom|center)",
                sanitize(other)
            )));
        }
    };
    let mut req = request("move");
    req.insert("block".into(), json!(block));
    req.insert("target".into(), json!(target));
    req.insert("zone".into(), json!(norm));
    let reply = ctx.exec_zt(req)?;
    if ctx.json {
        return output::json(&reply);
    }
    Ok(())
}

fn parse_ratio(raw: &str, flag: &str) -> Result<f32> {
    let r: f32 = raw
        .parse()
        .ok()
        .filter(|v: &f32| v.is_finite() && *v > 0.0 && *v < 1.0)
        .ok_or_else(|| {
            CliError::Invalid(format!(
                "layout: --{flag} must be a number strictly between 0.0 and 1.0, got {:?}",
                sanitize(raw)
            ))
        })?;
    Ok(r)
}

fn format_tree(node: &Value, depth: usize, out: &mut String) {
    let indent = "  ".repeat(depth);
    let id = node.get("node_id").and_then(Value::as_u64).unwrap_or(0);
    let kind = node.get("kind").and_then(Value::as_str).unwrap_or("?");
    let rect = node.get("rect").and_then(|r| {
        Some(format!(
            "{:.0}x{:.0}@{:.0},{:.0}",
            r.get("w")?.as_f64()?,
            r.get("h")?.as_f64()?,
            r.get("x")?.as_f64()?,
            r.get("y")?.as_f64()?
        ))
    });
    match kind {
        "leaf" => {
            let block = node
                .get("block_id")
                .and_then(Value::as_str)
                .map(sanitize)
                .unwrap_or_default();
            let dims = node
                .get("grid_size")
                .and_then(|g| {
                    Some(format!(
                        " {}x{}",
                        g.get("cols")?.as_u64()?,
                        g.get("rows")?.as_u64()?
                    ))
                })
                .unwrap_or_default();
            out.push_str(&format!(
                "{indent}leaf#{id} block={block} {}{dims}\n",
                rect.unwrap_or_default()
            ));
        }
        "split" => {
            let axis = node.get("axis").and_then(Value::as_str).unwrap_or("?");
            let ratio = node.get("ratio").and_then(Value::as_f64).unwrap_or(0.5);
            out.push_str(&format!(
                "{indent}split#{id} axis={axis} ratio={ratio:.3} {}\n",
                rect.unwrap_or_default()
            ));
            if let Some(a) = node.get("first") {
                format_tree(a, depth + 1, out);
            }
            if let Some(b) = node.get("second") {
                format_tree(b, depth + 1, out);
            }
        }
        _ => {}
    }
}

fn layout_mode(ctx: &Ctx, m: &Matches) -> Result<()> {
    let target = m
        .pos(1)
        .ok_or_else(|| CliError::Usage("layout mode: expected freeform|preset <kind>|dashboard".into()))?;
    let (mut op, label) = match target {
        "freeform" => {
            m.max_positionals(2, "layout mode freeform")?;
            (json!({ "op": "set_freeform" }), "freeform".to_owned())
        }
        "preset" => {
            m.max_positionals(3, "layout mode preset")?;
            let kind = m.pos(2).ok_or_else(|| {
                CliError::Usage("layout mode preset: missing <project|goal|learn|review|session>".into())
            })?;
            let norm = match kind.to_ascii_lowercase().as_str() {
                "project" => "project",
                "goal" => "goal",
                "learn" => "learn",
                "review" => "review",
                "session" => "session",
                other => {
                    return Err(CliError::Invalid(format!(
                        "layout mode preset: invalid kind {:?} (expected project|goal|learn|review|session)",
                        sanitize(other)
                    )));
                }
            };
            (
                json!({ "op": "set_preset", "kind": norm }),
                format!("preset {norm}"),
            )
        }
        "dashboard" => {
            m.max_positionals(2, "layout mode dashboard")?;
            let filter = match m.value("filter").unwrap_or("all") {
                "all" | "running" | "attention" | "linked" | "standalone" => {
                    m.value("filter").unwrap_or("all")
                }
                other => {
                    return Err(CliError::Invalid(format!(
                        "layout mode dashboard: invalid --filter {:?} (expected all|running|attention|linked|standalone)",
                        sanitize(other)
                    )));
                }
            };
            let suspend_vt = !m.flag("keep-vt");
            (
                json!({
                    "op": "set_dashboard",
                    "filter": filter,
                    "headless_suspend_vt": suspend_vt,
                }),
                format!("dashboard ({filter})"),
            )
        }
        other => {
            return Err(CliError::Usage(format!(
                "layout mode: unknown mode {:?} (expected freeform|preset <kind>|dashboard)",
                sanitize(other)
            )));
        }
    };

    if let Some(tab) = m.value("tab") {
        if !valid_block_ref(tab) {
            return Err(CliError::Invalid(format!(
                "layout mode: invalid --tab id {:?}",
                sanitize(tab)
            )));
        }
        if let Some(obj) = op.as_object_mut() {
            obj.insert("tab".into(), json!(tab));
        }
    }

    let reply = ctx.call("layout", "synergy.layout_mode", op)?;
    if ctx.json {
        return output::json(&reply);
    }
    output::out(&format!("layout mode: {label}\n"))
}

fn layout(ctx: &Ctx, m: &Matches) -> Result<()> {
    let action = m.pos(0).ok_or_else(|| {
        CliError::Usage("layout: missing action (tree|resize|balance|optimize|mode)".into())
    })?;
    if action == "mode" {
        return layout_mode(ctx, m);
    }
    let mut req = request("layout");
    req.insert("action".into(), json!(action));
    if let Some(tab) = m.value("tab") {
        if !valid_block_ref(tab) {
            return Err(CliError::Invalid(format!(
                "layout: invalid --tab id {:?}",
                sanitize(tab)
            )));
        }
        req.insert("tab".into(), json!(tab));
    }

    match action {
        "tree" => {
            m.max_positionals(1, "layout tree")?;
        }
        "resize" => {
            m.max_positionals(2, "layout resize")?;
            let target = m
                .pos(1)
                .ok_or_else(|| CliError::Usage("layout resize: missing <node-or-block-id>".into()))?;
            if let Ok(node_id) = target.parse::<u64>() {
                req.insert("node_id".into(), json!(node_id));
            } else if valid_block_ref(target) {
                req.insert("target_block".into(), json!(target));
            } else {
                return Err(CliError::Invalid(format!(
                    "layout resize: invalid target {:?}",
                    sanitize(target)
                )));
            }
            let ratio = match (m.value("ratio"), m.value("width-share"), m.value("height-share")) {
                (Some(r), None, None) => parse_ratio(r, "ratio")?,
                (None, Some(w), None) => {
                    req.insert("axis".into(), json!("horizontal"));
                    parse_ratio(w, "width-share")?
                }
                (None, None, Some(h)) => {
                    req.insert("axis".into(), json!("vertical"));
                    parse_ratio(h, "height-share")?
                }
                (None, None, None) => {
                    return Err(CliError::Usage(
                        "layout resize: specify --ratio, --width-share, or --height-share".into(),
                    ));
                }
                _ => {
                    return Err(CliError::Usage(
                        "layout resize: pass only one of --ratio, --width-share, --height-share".into(),
                    ));
                }
            };
            req.insert("ratio".into(), json!(ratio));
        }
        "balance" => {
            m.max_positionals(1, "layout balance")?;
            if let Some(node) = m.value("node") {
                let id: u64 = node.parse().map_err(|_| {
                    CliError::Invalid(format!("layout balance: invalid --node {:?}", sanitize(node)))
                })?;
                req.insert("node_id".into(), json!(id));
            }
        }
        "optimize" => {
            m.max_positionals(1, "layout optimize")?;
            if let Some(mc) = m.value("min-cols") {
                let n: u16 = mc
                    .parse()
                    .ok()
                    .filter(|&v| v > 0)
                    .ok_or_else(|| CliError::Invalid("layout optimize: --min-cols must be > 0".into()))?;
                req.insert("min_cols".into(), json!(n));
            }
            if let Some(mr) = m.value("min-rows") {
                let n: u16 = mr
                    .parse()
                    .ok()
                    .filter(|&v| v > 0)
                    .ok_or_else(|| CliError::Invalid("layout optimize: --min-rows must be > 0".into()))?;
                req.insert("min_rows".into(), json!(n));
            }
            if let Some(asp) = m.value("aspect") {
                let a: f32 = asp
                    .parse()
                    .ok()
                    .filter(|v: &f32| v.is_finite() && *v > 0.0)
                    .ok_or_else(|| CliError::Invalid("layout optimize: --aspect must be > 0".into()))?;
                req.insert("target_aspect".into(), json!(a));
            }
            if let Some(g) = m.value("grid") {
                let (r, c) = parse_dims(g, "layout optimize")?;
                req.insert("rows".into(), json!(r));
                req.insert("cols".into(), json!(c));
            }
        }
        other => {
            return Err(CliError::Usage(format!(
                "layout: unknown action {:?} (expected tree|resize|balance|optimize|mode)",
                sanitize(other)
            )));
        }
    }

    let reply = ctx.exec_zt(req)?;
    if ctx.json {
        return output::json(&reply);
    }
    if action == "tree"
        && let Some(root) = reply
            .get("layout")
            .and_then(|l| l.get("root"))
            .or_else(|| reply.get("root"))
    {
        let mut text = String::new();
        format_tree(root, 0, &mut text);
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

    fn zt_daemon() -> (crate::transport::tests::FakeDaemon, Arc<Mutex<Vec<Value>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = Arc::clone(&seen);
        let r = Router::new();
        r.register("zt.exec", move |_: &str, params: Value, _: &CallCtx| {
            seen2.lock().expect("lock").push(params.clone());
            Ok(json!({
                "ok": true,
                "tab_id": "tab-1",
                "block_ids": ["b1", "b2"],
                "layout": {
                    "root": {
                        "node_id": 1,
                        "kind": "leaf",
                        "block_id": "b1",
                        "rect": { "x": 0.0, "y": 0.0, "w": 800.0, "h": 600.0 }
                    }
                }
            }))
        });
        (fake_daemon(r), seen)
    }

    #[test]
    fn grid_parses_dims_cmds_and_specs_json() {
        let (d, seen) = zt_daemon();
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_str().unwrap();

        let m = parse(
            &GRID.spec,
            "grid",
            &args(&["2x6", "--new-tab", "--tab-title", "W03", "--cwd", dir]),
        )
        .unwrap();
        grid(&d.ctx, &m).unwrap();
        let req = seen.lock().unwrap().pop().unwrap();
        assert_eq!(req["verb"], "grid");
        assert_eq!(req["rows"], 2);
        assert_eq!(req["cols"], 6);
        assert_eq!(req["new_tab"], true);
        assert_eq!(req["tab_title"], "W03");
        assert_eq!(req["specs"].as_array().unwrap().len(), 12);

        // --specs-json refuses ZENTERM_* env overrides.
        let bad_specs = tmp.path().join("bad.json");
        std::fs::write(
            &bad_specs,
            r#"[{"argv":["echo","hi"],"env":{"ZENTERM_BLOCK":"evil"}}]"#,
        )
        .unwrap();
        let m = parse(
            &GRID.spec,
            "grid",
            &args(&["auto", "--specs-json", bad_specs.to_str().unwrap()]),
        )
        .unwrap();
        assert!(grid(&d.ctx, &m).is_err());

        // Valid --specs-json with auto.
        let ok_specs = tmp.path().join("ok.json");
        std::fs::write(
            &ok_specs,
            r#"[{"argv":["echo","1"],"title":"lane-1"},{"shell_cmd":"echo 2","env":{"FOO":"bar"}}]"#,
        )
        .unwrap();
        let m = parse(
            &GRID.spec,
            "grid",
            &args(&["auto", "--specs-json", ok_specs.to_str().unwrap()]),
        )
        .unwrap();
        grid(&d.ctx, &m).unwrap();
        let req = seen.lock().unwrap().pop().unwrap();
        assert_eq!(req["auto"], true);
        assert_eq!(req["specs"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn close_move_and_layout_validate_and_send_uds_only() {
        let (d, seen) = zt_daemon();

        let m = parse(&CLOSE.spec, "close", &args(&["b1", "b2"])).unwrap();
        close(&d.ctx, &m).unwrap();
        assert_eq!(seen.lock().unwrap().pop().unwrap()["blocks"], json!(["b1", "b2"]));

        let m = parse(
            &MOVE.spec,
            "move",
            &args(&["b1", "--target", "b2", "--zone", "center"]),
        )
        .unwrap();
        move_block(&d.ctx, &m).unwrap();
        let mv = seen.lock().unwrap().pop().unwrap();
        assert_eq!(
            (mv["verb"].as_str(), mv["zone"].as_str()),
            (Some("move"), Some("center"))
        );

        let m = parse(
            &LAYOUT.spec,
            "layout",
            &args(&["resize", "b1", "--ratio", "0.35"]),
        )
        .unwrap();
        layout(&d.ctx, &m).unwrap();
        let rz = seen.lock().unwrap().pop().unwrap();
        assert_eq!(rz["action"], "resize");
        assert_eq!(rz["target_block"], "b1");

        let m = parse(
            &LAYOUT.spec,
            "layout",
            &args(&["optimize", "--min-cols", "45", "--grid", "2x6"]),
        )
        .unwrap();
        layout(&d.ctx, &m).unwrap();
        let op = seen.lock().unwrap().pop().unwrap();
        assert_eq!(
            (op["rows"].as_u64(), op["cols"].as_u64(), op["min_cols"].as_u64()),
            (Some(2), Some(6), Some(45))
        );

        let m = parse(&LAYOUT.spec, "layout", &args(&["tree"])).unwrap();
        layout(&d.ctx, &m).unwrap();
        assert_eq!(seen.lock().unwrap().pop().unwrap()["action"], "tree");

        // Reject invalid ratio and missing daemon (never in-band).
        let bad = parse(&LAYOUT.spec, "layout", &args(&["resize", "b1", "--ratio", "1.5"])).unwrap();
        assert!(layout(&d.ctx, &bad).is_err());

        let mut no_daemon = d.ctx.clone();
        no_daemon.socket = "/nonexistent/zt.sock".into();
        let m = parse(&CLOSE.spec, "close", &args(&["b1"])).unwrap();
        assert!(matches!(close(&no_daemon, &m), Err(CliError::NoDaemon { .. })));
    }

    #[test]
    fn layout_mode_calls_synergy_rpc_uds_only() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = Arc::clone(&seen);
        let r = Router::new();
        r.register(
            "synergy.layout_mode",
            move |_: &str, params: Value, _: &CallCtx| {
                seen2.lock().expect("lock").push(params.clone());
                Ok(json!({ "ok": true, "mode_op": params }))
            },
        );
        let d = fake_daemon(r);

        let m = parse(&LAYOUT.spec, "layout", &args(&["mode", "freeform"])).unwrap();
        layout(&d.ctx, &m).unwrap();
        assert_eq!(
            seen.lock().unwrap().pop().unwrap(),
            json!({ "op": "set_freeform" })
        );

        let m = parse(
            &LAYOUT.spec,
            "layout",
            &args(&["mode", "preset", "goal", "--tab", "tab-42"]),
        )
        .unwrap();
        layout(&d.ctx, &m).unwrap();
        assert_eq!(
            seen.lock().unwrap().pop().unwrap(),
            json!({ "op": "set_preset", "kind": "goal", "tab": "tab-42" })
        );

        let m = parse(
            &LAYOUT.spec,
            "layout",
            &args(&["mode", "dashboard", "--filter", "attention", "--keep-vt"]),
        )
        .unwrap();
        layout(&d.ctx, &m).unwrap();
        assert_eq!(
            seen.lock().unwrap().pop().unwrap(),
            json!({
                "op": "set_dashboard",
                "filter": "attention",
                "headless_suspend_vt": false
            })
        );

        let bad_preset = parse(&LAYOUT.spec, "layout", &args(&["mode", "preset", "bogus"])).unwrap();
        assert!(layout(&d.ctx, &bad_preset).is_err());

        let mut no_daemon = d.ctx.clone();
        no_daemon.socket = "/nonexistent/zt.sock".into();
        let m = parse(&LAYOUT.spec, "layout", &args(&["mode", "freeform"])).unwrap();
        assert!(matches!(layout(&no_daemon, &m), Err(CliError::NoDaemon { .. })));
    }
}
