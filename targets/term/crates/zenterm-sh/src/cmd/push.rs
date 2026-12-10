//! Push verbs: requests to the zenterm window that read nothing back.
//!
//! `view`, `edit`, `notify`, `badge` and `focus` may travel in-band when no
//! daemon is reachable; `term`, `run` and `ssh` need the daemon.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::Command;
use crate::cli::{Flag, Matches, Spec};
use crate::error::{CliError, Result};
use crate::output::{self, clean_text};
use crate::transport::{Ctx, Delivery, request};

/// Longest notification title, in chars.
const MAX_TITLE: usize = 256;
/// Longest notification body, in chars.
const MAX_BODY: usize = 4096;
/// Longest tab title, in chars.
pub(crate) const MAX_TAB_TITLE: usize = 128;

pub const VIEW: Command = Command {
    name: "view",
    summary: "open a file, directory or http(s) URL in a zenterm preview block",
    help: "Usage: zt view [-m] [--placement <p>] [--target <id>] [--tab <id>] [--tab-title <t>] <path|url>\n\n\
           Opens a file in the native preview, a directory in the files block, or hands an\n\
           http(s) URL to the system browser.\n\n  \
           -m, --magnify      magnify the new block\n  \
           --placement <p>    right|down|root-right|root-down|new-tab|replace\n  \
           -d, --down         split below\n      \
           --root-down    full-width bottom row\n      \
           --root-right   full-height right column\n  \
           -T, --new-tab      open in a new tab\n      \
           --replace      replace target/focused block\n      \
           --target <id>  anchor block id\n      \
           --tab <id>     target tab id\n      \
           --tab-title <t> title for a new tab\n",
    spec: Spec::new(&[
        Flag::switch("magnify", Some('m')),
        Flag::value("placement", None),
        Flag::switch("down", Some('d')),
        Flag::switch("root-down", None),
        Flag::switch("root-right", None),
        Flag::switch("new-tab", Some('T')),
        Flag::switch("replace", None),
        Flag::value("target", None),
        Flag::value("tab", None),
        Flag::value("tab-title", None),
    ]),
    run: view,
    hidden: false,
};

pub const EDIT: Command = Command {
    name: "edit",
    summary: "open a file in the zenterm editor block",
    help: "Usage: zt edit [-m] [--placement <p>] [--target <id>] [--tab <id>] [--tab-title <t>] <path>\n\n\
           Opens the file (created on save if missing) in the native editor block.\n\n  \
           -m, --magnify      magnify the new block\n  \
           --placement <p>    right|down|root-right|root-down|new-tab|replace\n  \
           -d, --down         split below\n      \
           --root-down    full-width bottom row\n      \
           --root-right   full-height right column\n  \
           -T, --new-tab      open in a new tab\n      \
           --replace      replace target/focused block\n      \
           --target <id>  anchor block id\n      \
           --tab <id>     target tab id\n      \
           --tab-title <t> title for a new tab\n",
    spec: Spec::new(&[
        Flag::switch("magnify", Some('m')),
        Flag::value("placement", None),
        Flag::switch("down", Some('d')),
        Flag::switch("root-down", None),
        Flag::switch("root-right", None),
        Flag::switch("new-tab", Some('T')),
        Flag::switch("replace", None),
        Flag::value("target", None),
        Flag::value("tab", None),
        Flag::value("tab-title", None),
    ]),
    run: edit,
    hidden: false,
};

pub const NOTIFY: Command = Command {
    name: "notify",
    summary: "show a desktop notification",
    help: "Usage: zt notify [-t <title>] [-s] <message...>\n\n  \
           -t, --title <t>  notification title\n  \
           -s, --silent     no sound\n",
    spec: Spec::new(&[Flag::value("title", Some('t')), Flag::switch("silent", Some('s'))]),
    run: notify,
    hidden: false,
};

pub const BADGE: Command = Command {
    name: "badge",
    summary: "set or clear the badge on this block's tab",
    help: "Usage: zt badge [<icon>] [-c <color>] [-p <priority>] [--pid <pid>] [--clear]\n\n\
           <icon> is an icon name (a-z, 0-9, '-'); <color> is #rgb, #rrggbb or a theme\n\
           color token. With --pid the badge clears when that process exits.\n",
    spec: Spec::new(&[
        Flag::value("color", Some('c')),
        Flag::value("priority", Some('p')),
        Flag::value("pid", None),
        Flag::switch("clear", None),
    ]),
    run: badge,
    hidden: false,
};

pub const FOCUS: Command = Command {
    name: "focus",
    summary: "focus a block (default: this one)",
    help: "Usage: zt focus [<block-id>]\n",
    spec: Spec::new(&[]),
    run: focus,
    hidden: false,
};

pub const TERM: Command = Command {
    name: "term",
    summary: "open a new terminal block (default: in the current directory)",
    help: "Usage: zt term [-m] [--placement <p>] [--target <id>] [--tab <id>] [--tab-title <t>] [<dir>]\n\n  \
           -m, --magnify      magnify the new block\n  \
           --placement <p>    right|down|root-right|root-down|new-tab|replace\n  \
           -d, --down         split below\n      \
           --root-down    full-width bottom row\n      \
           --root-right   full-height right column\n  \
           -T, --new-tab      open in a new tab\n      \
           --replace      replace target/focused block\n      \
           --target <id>  anchor block id\n      \
           --tab <id>     target tab id\n      \
           --tab-title <t> title for a new tab\n",
    spec: Spec::new(&[
        Flag::switch("magnify", Some('m')),
        Flag::value("placement", None),
        Flag::switch("down", Some('d')),
        Flag::switch("root-down", None),
        Flag::switch("root-right", None),
        Flag::switch("new-tab", Some('T')),
        Flag::switch("replace", None),
        Flag::value("target", None),
        Flag::value("tab", None),
        Flag::value("tab-title", None),
    ]),
    run: term,
    hidden: false,
};

pub const RUN: Command = Command {
    name: "run",
    summary: "run a command in a new durable command block",
    help: "Usage: zt run [--cwd <dir>] [-e K=V]... [--close] [-m] [--placement <p>] [--target <id>] [--tab <id>] [--tab-title <t>] (-c <shell-cmd> | <argv>...)\n\n\
           argv is passed as a vector (no re-quoting); only -c goes through a shell.\n\
           Only variables given with -e are passed; ZENTERM_* names are refused.\n\n  \
           -c, --command <s>  run <s> with the user's shell\n      \
           --cwd <dir>    working directory (default: current)\n  \
           -e, --env K=V      extra environment variable (repeatable)\n      \
           --close        close the block when the command exits\n  \
           -m, --magnify      magnify the new block\n  \
           --placement <p>    right|down|root-right|root-down|new-tab|replace\n  \
           -d, --down         split below\n      \
           --root-down    full-width bottom row\n      \
           --root-right   full-height right column\n  \
           -T, --new-tab      open in a new tab\n      \
           --replace      replace target/focused block\n      \
           --target <id>  anchor block id\n      \
           --tab <id>     target tab id\n      \
           --tab-title <t> title for a new tab\n",
    spec: Spec {
        flags: &[
            Flag::value("command", Some('c')),
            Flag::value("cwd", None),
            Flag::value("env", Some('e')),
            Flag::switch("close", None),
            Flag::switch("magnify", Some('m')),
            Flag::value("placement", None),
            Flag::switch("down", Some('d')),
            Flag::switch("root-down", None),
            Flag::switch("root-right", None),
            Flag::switch("new-tab", Some('T')),
            Flag::switch("replace", None),
            Flag::value("target", None),
            Flag::value("tab", None),
            Flag::value("tab-title", None),
        ],
        stop_at_positional: true,
    },
    run: run_block,
    hidden: false,
};

pub const SSH: Command = Command {
    name: "ssh",
    summary: "connect this block (or a new one) to an SSH host",
    help: "Usage: zt ssh [-n] [-p <port>] [-i <identity>]... [--system-ssh] [--placement <p>] [--target <id>] [--tab <id>] [--tab-title <t>] [user@]host[:port]\n\n\
           Host keys are checked strictly against known_hosts by the app (native russh engine by default).\n\n  \
           -n, --new           open a new block instead of switching this one\n  \
           -p, --port <port>   SSH port\n  \
           -i, --identity <f>  identity file (resolved locally, repeatable)\n  \
           --system-ssh        opt in to system ssh(1) fallback for exotic ProxyCommand/GSSAPI\n  \
           --placement <p>     right|down|root-right|root-down|new-tab|replace\n  \
           -d, --down          split below\n      \
           --root-down     full-width bottom row\n      \
           --root-right    full-height right column\n  \
           -T, --new-tab       open in a new tab\n      \
           --replace       replace target/focused block\n      \
           --target <id>   anchor block id\n      \
           --tab <id>      target tab id\n      \
           --tab-title <t> title for a new tab\n",
    spec: Spec::new(&[
        Flag::switch("new", Some('n')),
        Flag::switch("system-ssh", None),
        Flag::value("port", Some('p')),
        Flag::value("identity", Some('i')),
        Flag::value("placement", None),
        Flag::switch("down", Some('d')),
        Flag::switch("root-down", None),
        Flag::switch("root-right", None),
        Flag::switch("new-tab", Some('T')),
        Flag::switch("replace", None),
        Flag::value("target", None),
        Flag::value("tab", None),
        Flag::value("tab-title", None),
    ]),
    run: ssh,
    hidden: false,
};

/// Delivers `req` and reports the outcome.
fn deliver(ctx: &Ctx, req: Map<String, Value>) -> Result<()> {
    let d = ctx.push(req)?;
    if ctx.json {
        let v = match d {
            Delivery::Sync(mut reply) => {
                if let Some(obj) = reply.as_object_mut() {
                    obj.entry("ok").or_insert(Value::Bool(true));
                    obj.entry("transport").or_insert(json!("uds"));
                }
                reply
            }
            Delivery::Uds { seq } => json!({ "ok": true, "transport": "uds", "seq": seq }),
            Delivery::InBand => json!({ "ok": true, "transport": "inband" }),
        };
        output::json(&v)?;
    }
    Ok(())
}

/// Validates and attaches optional layout placement/target/tab flags to `req`.
fn attach_placement(cmd: &str, m: &Matches, req: &mut Map<String, Value>) -> Result<()> {
    let mut chosen: Option<&str> = None;
    let mut set = |p: &'static str| -> Result<()> {
        if let Some(prev) = chosen
            && prev != p
        {
            return Err(CliError::Usage(format!(
                "{cmd}: conflicting placement options ({prev} and {p})"
            )));
        }
        chosen = Some(p);
        Ok(())
    };
    if let Some(p) = m.value("placement") {
        let norm = match p {
            "right" | "split-right" | "split_right" => "right",
            "down" | "split-down" | "split_down" => "down",
            "root-right" | "root_right" | "split-root-right" | "split_root_right" => "root-right",
            "root-down" | "root_down" | "split-root-down" | "split_root_down" => "root-down",
            "new-tab" | "new_tab" | "tab" => "new-tab",
            "replace" | "replace-focused" | "replace_focused" => "replace",
            other => {
                return Err(CliError::Usage(format!(
                    "{cmd}: invalid --placement {:?} (expected right|down|root-right|root-down|new-tab|replace)",
                    output::sanitize(other)
                )));
            }
        };
        set(norm)?;
    }
    if m.flag("down") {
        set("down")?;
    }
    if m.flag("root-down") {
        set("root-down")?;
    }
    if m.flag("root-right") {
        set("root-right")?;
    }
    if m.flag("new-tab") {
        set("new-tab")?;
    }
    if m.flag("replace") {
        set("replace")?;
    }
    if let Some(p) = chosen {
        req.insert("placement".into(), json!(p));
    }
    if let Some(target) = m.value("target") {
        if !valid_block_ref(target) {
            return Err(CliError::Invalid(format!(
                "{cmd}: invalid --target block id {:?}",
                output::sanitize(target)
            )));
        }
        req.insert("target_block".into(), json!(target));
    }
    if let Some(tab) = m.value("tab") {
        if !valid_block_ref(tab) {
            return Err(CliError::Invalid(format!(
                "{cmd}: invalid --tab id {:?}",
                output::sanitize(tab)
            )));
        }
        req.insert("tab".into(), json!(tab));
    }
    if let Some(title) = m.value("tab-title") {
        let cleaned = clean_text(title, MAX_TAB_TITLE).replace('\n', " ");
        if cleaned.trim().is_empty() {
            return Err(CliError::Invalid(format!("{cmd}: --tab-title cannot be empty")));
        }
        req.insert("tab_title".into(), json!(cleaned));
    }
    Ok(())
}

fn need<'a>(m: &'a Matches, i: usize, cmd: &str, what: &str) -> Result<&'a str> {
    m.pos(i)
        .ok_or_else(|| CliError::Usage(format!("{cmd}: missing <{what}> (see `zt {cmd} --help`)")))
}

fn utf8(p: &Path) -> Result<String> {
    p.to_str()
        .map(str::to_owned)
        .ok_or_else(|| CliError::Invalid(format!("path is not valid UTF-8: {}", p.display())))
}

/// Canonical absolute path of an existing file or directory.
pub(crate) fn existing_path(p: &str) -> Result<String> {
    let raw = std::fs::canonicalize(p).map_err(|e| CliError::io(p, e))?;
    let c = zenterm_view_api::platform::strip_verbatim_path(&raw);
    utf8(&c)
}

/// Absolute path of a file that may not exist yet (its directory must).
fn maybe_new_path(p: &str) -> Result<String> {
    if Path::new(p).exists() {
        return existing_path(p);
    }
    let path = Path::new(p);
    let name = path
        .file_name()
        .ok_or_else(|| CliError::Invalid(format!("not a file path: {p}")))?;
    let parent = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let raw = std::fs::canonicalize(&parent).map_err(|e| CliError::io(format!("{}", parent.display()), e))?;
    let dir = zenterm_view_api::platform::strip_verbatim_path(&raw);
    utf8(&dir.join(name))
}

/// `Some(url)` for an allowed URL, an error for another scheme, `None` for a path.
fn classify_url(target: &str) -> Result<Option<&str>> {
    let Some((scheme, _)) = target.split_once("://") else {
        return Ok(None);
    };
    let is_scheme = !scheme.is_empty()
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    if !is_scheme {
        return Ok(None);
    }
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" if !target.chars().any(char::is_control) => Ok(Some(target)),
        _ => Err(CliError::Invalid(format!(
            "only http and https URLs can be opened (got {scheme}://)"
        ))),
    }
}

fn view(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(1, "view")?;
    let target = need(m, 0, "view", "path|url")?;
    let mut req = request("view");
    match classify_url(target)? {
        Some(url) => {
            req.insert("url".into(), json!(url));
        }
        None => {
            let path = existing_path(target)?;
            let kind = if Path::new(&path).is_dir() { "dir" } else { "file" };
            req.insert("path".into(), json!(path));
            req.insert("kind".into(), json!(kind));
        }
    }
    if m.flag("magnify") {
        req.insert("magnify".into(), json!(true));
    }
    attach_placement("view", m, &mut req)?;
    deliver(ctx, req)
}

fn edit(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(1, "edit")?;
    let path = maybe_new_path(need(m, 0, "edit", "path")?)?;
    if Path::new(&path).is_dir() {
        return Err(CliError::Invalid(format!(
            "{path} is a directory (use `zt view`)"
        )));
    }
    let mut req = request("edit");
    req.insert("path".into(), json!(path));
    if m.flag("magnify") {
        req.insert("magnify".into(), json!(true));
    }
    attach_placement("edit", m, &mut req)?;
    deliver(ctx, req)
}

fn notify(ctx: &Ctx, m: &Matches) -> Result<()> {
    let body = clean_text(&m.positionals.join(" "), MAX_BODY);
    if body.trim().is_empty() {
        return Err(CliError::Usage("notify: missing <message>".into()));
    }
    let mut req = request("notify");
    req.insert("body".into(), json!(body));
    if let Some(t) = m.value("title") {
        req.insert("title".into(), json!(clean_text(t, MAX_TITLE).replace('\n', " ")));
    }
    if m.flag("silent") {
        req.insert("silent".into(), json!(true));
    }
    deliver(ctx, req)
}

/// Icon names: 1..=64 of `a-z 0-9 -`.
fn valid_icon(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// `#rgb`, `#rrggbb`, or a theme token like `accent-3` / `red`.
fn valid_color(s: &str) -> bool {
    if let Some(hex) = s.strip_prefix('#') {
        return matches!(hex.len(), 3 | 6) && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    let mut b = s.bytes();
    s.len() <= 32
        && b.next().is_some_and(|c| c.is_ascii_lowercase())
        && b.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn badge(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(1, "badge")?;
    let mut req = request("badge");
    if m.flag("clear") {
        if m.pos(0).is_some() {
            return Err(CliError::Usage("badge: --clear takes no icon".into()));
        }
        req.insert("clear".into(), json!(true));
        return deliver(ctx, req);
    }
    let icon = need(m, 0, "badge", "icon")?;
    if !valid_icon(icon) {
        return Err(CliError::Invalid(format!(
            "badge: invalid icon name {:?}",
            output::sanitize(icon)
        )));
    }
    req.insert("icon".into(), json!(icon));
    if let Some(c) = m.value("color") {
        if !valid_color(c) {
            return Err(CliError::Invalid(format!(
                "badge: invalid color {:?}",
                output::sanitize(c)
            )));
        }
        req.insert("color".into(), json!(c));
    }
    if let Some(p) = m.value("priority") {
        let p: f64 = p
            .parse()
            .ok()
            .filter(|p: &f64| p.is_finite())
            .ok_or_else(|| CliError::Invalid("badge: --priority must be a number".into()))?;
        req.insert("priority".into(), json!(p));
    }
    if let Some(pid) = m.value("pid") {
        let pid: u32 = pid
            .parse()
            .ok()
            .filter(|p| *p > 0)
            .ok_or_else(|| CliError::Invalid("badge: --pid must be a positive integer".into()))?;
        req.insert("pid".into(), json!(pid));
    }
    deliver(ctx, req)
}

/// Block ids/refs: 1..=128 of `A-Za-z0-9 - _ :`.
pub(crate) fn valid_block_ref(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
}

fn focus(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(1, "focus")?;
    let mut req = request("focus");
    if let Some(target) = m.pos(0) {
        if !valid_block_ref(target) {
            return Err(CliError::Invalid(format!(
                "focus: invalid block id {:?}",
                output::sanitize(target)
            )));
        }
        req.insert("target".into(), json!(target));
    }
    deliver(ctx, req)
}

pub(crate) fn existing_dir(p: &str) -> Result<String> {
    let dir = existing_path(p)?;
    if !Path::new(&dir).is_dir() {
        return Err(CliError::Invalid(format!("not a directory: {dir}")));
    }
    Ok(dir)
}

fn term(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(1, "term")?;
    let mut req = request("term");
    req.insert("cwd".into(), json!(existing_dir(m.pos(0).unwrap_or("."))?));
    if m.flag("magnify") {
        req.insert("magnify".into(), json!(true));
    }
    attach_placement("term", m, &mut req)?;
    deliver(ctx, req)
}

/// Validates an environment variable name, refusing `ZENTERM_*`.
pub(crate) fn validate_env_name(cmd: &str, k: &str) -> Result<()> {
    let valid = !k.is_empty()
        && !k.as_bytes()[0].is_ascii_digit()
        && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !valid {
        return Err(CliError::Invalid(format!("{cmd}: invalid variable name {k:?}")));
    }
    if k.starts_with("ZENTERM_") {
        return Err(CliError::Invalid(format!("{cmd}: {k} is reserved for zenterm")));
    }
    Ok(())
}

/// Parses `K=V`, refusing malformed names and zenterm session identifiers.
pub(crate) fn env_pair(cmd: &str, kv: &str) -> Result<(String, String)> {
    let (k, v) = kv
        .split_once('=')
        .ok_or_else(|| CliError::Usage(format!("{cmd}: --env expects K=V, got {kv:?}")))?;
    validate_env_name(cmd, k)?;
    Ok((k.to_owned(), v.to_owned()))
}

fn run_block(ctx: &Ctx, m: &Matches) -> Result<()> {
    let mut req = request("run");
    match (m.value("command"), m.positionals.is_empty()) {
        (Some(cmd), true) => {
            req.insert("shell_cmd".into(), json!(cmd));
        }
        (None, false) => {
            req.insert("argv".into(), json!(m.positionals));
        }
        (Some(_), false) => {
            return Err(CliError::Usage(
                "run: give either -c <cmd> or <argv>, not both".into(),
            ));
        }
        (None, true) => {
            return Err(CliError::Usage(
                "run: missing command (see `zt run --help`)".into(),
            ));
        }
    }
    req.insert("cwd".into(), json!(existing_dir(m.value("cwd").unwrap_or("."))?));
    let mut env = Map::new();
    for kv in m.values("env") {
        let (k, v) = env_pair("run", kv)?;
        env.insert(k, json!(v));
    }
    if !env.is_empty() {
        req.insert("env".into(), Value::Object(env));
    }
    if m.flag("close") {
        req.insert("close_on_exit".into(), json!(true));
    }
    if m.flag("magnify") {
        req.insert("magnify".into(), json!(true));
    }
    attach_placement("run", m, &mut req)?;
    deliver(ctx, req)
}

/// SSH target `[user@]host[:port]`.
#[derive(Debug, PartialEq, Eq)]
struct SshTarget {
    user: Option<String>,
    host: String,
    port: Option<u16>,
}

fn parse_port(p: &str) -> Result<u16> {
    p.parse()
        .ok()
        .filter(|p| *p > 0)
        .ok_or_else(|| CliError::Invalid(format!("ssh: invalid port {:?}", output::sanitize(p))))
}

fn parse_ssh_target(s: &str) -> Result<SshTarget> {
    let bad = || CliError::Invalid(format!("ssh: invalid target {:?}", output::sanitize(s)));
    if s.is_empty() || s.starts_with('-') || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(bad());
    }
    let (user, rest) = match s.rsplit_once('@') {
        Some((u, r)) if !u.is_empty() => (Some(u.to_owned()), r),
        Some(_) => return Err(bad()),
        None => (None, s),
    };
    let (host, port) = if let Some(v6) = rest.strip_prefix('[') {
        let (h, tail) = v6.split_once(']').ok_or_else(bad)?;
        match tail.strip_prefix(':') {
            Some(p) => (h, Some(parse_port(p)?)),
            None if tail.is_empty() => (h, None),
            None => return Err(bad()),
        }
    } else {
        match rest.split_once(':') {
            Some((h, p)) => (h, Some(parse_port(p)?)),
            None => (rest, None),
        }
    };
    if host.is_empty() || host.starts_with('-') {
        return Err(bad());
    }
    Ok(SshTarget {
        user,
        host: host.to_owned(),
        port,
    })
}

fn ssh(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(1, "ssh")?;
    let t = parse_ssh_target(need(m, 0, "ssh", "[user@]host")?)?;
    let port = match m.value("port") {
        Some(p) => Some(parse_port(p)?),
        None => t.port,
    };
    let mut req = request("ssh");
    req.insert("host".into(), json!(t.host));
    if let Some(u) = t.user {
        req.insert("user".into(), json!(u));
    }
    if let Some(p) = port {
        req.insert("port".into(), json!(p));
    }
    let ids = m
        .values("identity")
        .map(existing_path)
        .collect::<Result<Vec<_>>>()?;
    if !ids.is_empty() {
        req.insert("identity_files".into(), json!(ids));
    }
    if m.flag("new") {
        req.insert("new".into(), json!(true));
    }
    if m.flag("system-ssh") {
        req.insert("system_ssh".into(), json!(true));
    } else {
        req.insert("native".into(), json!(true));
    }
    attach_placement("ssh", m, &mut req)?;
    deliver(ctx, req)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse;
    use crate::transport::tests::fake_daemon;
    use zenterm_rpc::Router;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    /// Runs `cmd` against a fake daemon and returns the published request.
    fn published(cmd: &Command, a: &[&str]) -> Result<Value> {
        let d = fake_daemon(Router::new());
        let m = parse(&cmd.spec, cmd.name, &args(a))?;
        (cmd.run)(&d.ctx, &m)?;
        let got = d.published.lock().expect("lock").clone();
        assert_eq!(got.len(), 1);
        assert_eq!(
            got[0]["topic"],
            format!("zt:{}", got[0]["data"]["verb"].as_str().unwrap_or(""))
        );
        Ok(got[0]["data"].clone())
    }

    #[test]
    fn view_paths_and_urls() {
        let d = tempfile::tempdir().expect("tmp");
        let dir = d.path().to_str().expect("utf8");
        let v = published(&VIEW, &[dir]).expect("view dir");
        assert_eq!(v["verb"], "view");
        assert_eq!(v["kind"], "dir");
        assert!(v["path"].as_str().is_some_and(|p| Path::new(p).is_absolute()));
        let v = published(&VIEW, &["https://example.com/x", "-m"]).expect("url");
        assert_eq!(
            (v["url"].as_str(), v["magnify"].as_bool()),
            (Some("https://example.com/x"), Some(true))
        );
        assert!(published(&VIEW, &["javascript://alert(1)"]).is_err());
        assert!(published(&VIEW, &["file:///etc/passwd"]).is_err());
        assert!(published(&VIEW, &["/definitely/not/here"]).is_err());
        assert!(matches!(published(&VIEW, &[]), Err(CliError::Usage(_))));
    }

    #[test]
    fn edit_allows_new_files_in_existing_dirs() {
        let d = tempfile::tempdir().expect("tmp");
        let p = d.path().join("new.txt");
        let v = published(&EDIT, &[p.to_str().expect("utf8")]).expect("edit");
        assert!(
            v["path"]
                .as_str()
                .is_some_and(|s| s.ends_with("/new.txt") || s.ends_with("\\new.txt"))
        );
        let nodir = d.path().join("no/such.txt");
        assert!(published(&EDIT, &[nodir.to_str().expect("utf8")]).is_err());
        assert!(published(&EDIT, &[d.path().to_str().expect("utf8")]).is_err());
    }

    #[test]
    fn notify_cleans_and_joins() {
        let v = published(&NOTIFY, &["hello", "zt\x1b[2J", "-t", "T\x07itle", "-s"]).expect("notify");
        assert_eq!(v["body"], "hello zt[2J");
        assert_eq!(v["title"], "Title");
        assert_eq!(v["silent"], true);
        assert_eq!(v["block"], "blk-1");
        assert!(published(&NOTIFY, &["\x1b"]).is_err());
    }

    #[test]
    fn badge_validation() {
        let v = published(&BADGE, &["bell", "-c", "#ff0", "-p", "2.5", "--pid", "42"]).expect("badge");
        assert_eq!(
            (v["icon"].as_str(), v["color"].as_str()),
            (Some("bell"), Some("#ff0"))
        );
        assert_eq!((v["priority"].as_f64(), v["pid"].as_u64()), (Some(2.5), Some(42)));
        assert_eq!(published(&BADGE, &["--clear"]).expect("clear")["clear"], true);
        for bad in [
            &["Bell"][..],
            &["bell", "-c", "url(x)"],
            &["bell", "-p", "nan"],
            &["bell", "--pid", "0"],
            &[],
        ] {
            assert!(published(&BADGE, bad).is_err(), "{bad:?}");
        }
        assert!(valid_color("accent-3") && valid_color("#a1b2c3") && !valid_color("#12345"));
    }

    #[test]
    fn focus_target() {
        assert_eq!(published(&FOCUS, &["blk-2"]).expect("focus")["target"], "blk-2");
        assert!(published(&FOCUS, &[]).expect("self")["target"].is_null());
        assert!(published(&FOCUS, &["a b"]).is_err());
    }

    #[test]
    fn term_and_run() {
        let d = tempfile::tempdir().expect("tmp");
        let dir = d.path().to_str().expect("utf8");
        assert!(published(&TERM, &[dir]).expect("term")["cwd"].as_str().is_some());
        let v = published(
            &RUN,
            &["--cwd", dir, "-e", "A=1", "--close", "ls", "-la", "--cwd"],
        )
        .expect("run");
        assert_eq!(v["argv"], json!(["ls", "-la", "--cwd"]));
        assert_eq!(v["env"], json!({"A": "1"}));
        assert_eq!(v["close_on_exit"], true);
        let v = published(&RUN, &["-c", "echo hi | wc"]).expect("run -c");
        assert_eq!(v["shell_cmd"], "echo hi | wc");
        for bad in [
            &[][..],
            &["-c", "x", "y"],
            &["-e", "ZENTERM_BLOCK=x", "ls"],
            &["-e", "1A=x", "ls"],
            &["-e", "noeq", "ls"],
        ] {
            assert!(published(&RUN, bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn ssh_targets() {
        assert_eq!(
            parse_ssh_target("me@host:2222").expect("t"),
            SshTarget {
                user: Some("me".into()),
                host: "host".into(),
                port: Some(2222)
            }
        );
        assert_eq!(parse_ssh_target("[::1]:22").expect("v6").host, "::1");
        assert_eq!(parse_ssh_target("h").expect("h").port, None);
        for bad in ["", "-oProxyCommand=x", "@h", "h:0", "h:x", "a b", "u@-h", "[::1"] {
            assert!(parse_ssh_target(bad).is_err(), "{bad}");
        }
        let v = published(&SSH, &["u@h", "-p", "2200", "-n"]).expect("ssh");
        assert_eq!(
            (v["host"].as_str(), v["user"].as_str(), v["port"].as_u64()),
            (Some("h"), Some("u"), Some(2200))
        );
        assert_eq!(v["new"], true);
    }

    #[test]
    fn placement_flags_and_sync_zt_exec_reply() {
        let d = tempfile::tempdir().expect("tmp");
        let dir = d.path().to_str().expect("utf8");
        let v = published(
            &RUN,
            &[
                "--cwd",
                dir,
                "--root-down",
                "--target",
                "blk-1",
                "--tab",
                "tab-1",
                "--tab-title",
                "W03",
                "echo",
                "ok",
            ],
        )
        .expect("run root-down");
        assert_eq!(v["placement"], "root-down");
        assert_eq!(v["target_block"], "blk-1");
        assert_eq!(v["tab"], "tab-1");
        assert_eq!(v["tab_title"], "W03");
        assert!(published(&TERM, &["--down", "--new-tab", dir]).is_err());
        assert!(published(&TERM, &["--placement", "diagonal", dir]).is_err());

        // Synchronous UDS reply from desktop zt.exec.
        let r = Router::new();
        r.register("zt.exec", |_: &str, p: Value, _: &zenterm_rpc::CallCtx| {
            Ok(json!({ "ok": true, "block_id": "blk-99", "tab_id": "tab-5", "verb": p["verb"] }))
        });
        let fd = fake_daemon(r);
        let mut req = request("term");
        req.insert("cwd".into(), json!(dir));
        let del = fd.ctx.push(req).expect("sync push");
        match del {
            Delivery::Sync(v) => {
                assert_eq!(v["block_id"], "blk-99");
                assert_eq!(v["tab_id"], "tab-5");
            }
            other => panic!("expected Delivery::Sync, got {other:?}"),
        }
    }
}
