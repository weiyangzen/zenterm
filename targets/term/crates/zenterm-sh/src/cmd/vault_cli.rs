//! Termius-replacement CLI subcommands (`V15` §2.3 & §3.2):
//! * `zt hosts list|connect <host-or-id>`
//! * `zt tunnel list|start|stop <id>`
//! * `zt template list|save <name>|run <name-or-id>`
//! * `zt broadcast on|off`
use crate::cli::{Flag, Matches, Spec};
use crate::cmd::Command;
use crate::error::{CliError, Result};
use crate::output;
use crate::transport::Ctx;
use serde_json::{Map, Value, json};

pub const HOSTS: Command = Command {
    name: "hosts",
    summary: "list saved Vault hosts or open an SSH/channel pane",
    help: "Usage: zt hosts <list|connect <name-or-id>> [--placement <p>]\n\n\
           Commands:\n  \
           list                  list active hosts stored in the local Vault\n  \
           connect <name-or-id>  connect to a Vault host (by label, hostname, or UUID)\n",
    spec: Spec {
        flags: &[Flag::value("placement", None)],
        stop_at_positional: false,
    },
    run: hosts_cmd,
    hidden: false,
};

pub const TUNNEL: Command = Command {
    name: "tunnel",
    summary: "list, start, or stop SSH port-forwarding tunnels",
    help: "Usage: zt tunnel <list|start <id>|stop <id>>\n\n\
           Commands:\n  \
           list          list saved & active SSH port-forwarding rules\n  \
           start <id>    start a port-forwarding rule by id or label\n  \
           stop <id>     stop an active port-forwarding rule by id or label\n",
    spec: Spec::new(&[]),
    run: tunnel_cmd,
    hidden: false,
};

pub const TEMPLATE: Command = Command {
    name: "template",
    summary: "list, save, or launch multi-pane Workspace Templates",
    help: "Usage: zt template <list|save <name>|run <name-or-id>>\n\n\
           Commands:\n  \
           list              list saved Workspace Templates\n  \
           save <name>       snapshot the current tab as a named template\n  \
           run <name-or-id>  launch a saved Workspace Template\n",
    spec: Spec::new(&[]),
    run: template_cmd,
    hidden: false,
};

pub const BROADCAST: Command = Command {
    name: "broadcast",
    summary: "enable or disable Broadcast Input across panes in the active tab",
    help: "Usage: zt broadcast <on|off> [--blocks <id1,id2,...>]\n\n\
           Broadcasts keystrokes across selected panes with a high-contrast safety border.\n",
    spec: Spec {
        flags: &[Flag::value("blocks", None)],
        stop_at_positional: false,
    },
    run: broadcast_cmd,
    hidden: false,
};

fn publish_zt(ctx: &Ctx, verb: &str, mut data: Map<String, Value>) -> Result<()> {
    data.insert("verb".into(), json!(verb));
    if let Some(b) = &ctx.block {
        data.insert("block".into(), json!(b));
    }
    ctx.call(
        verb,
        "event.publish",
        json!({
            "topic": format!("zt:{verb}"),
            "data": Value::Object(data),
        }),
    )?;
    if ctx.json {
        output::json(&json!({ "ok": true, "verb": verb }))
    } else {
        Ok(())
    }
}

fn hosts_cmd(ctx: &Ctx, m: &Matches) -> Result<()> {
    let sub = m
        .pos(0)
        .ok_or_else(|| CliError::Usage("hosts: expected `list` or `connect <name>`".into()))?;
    match sub {
        "list" => {
            let res = ctx.call("hosts", "vault.hosts.list", json!({}))?;
            if ctx.json {
                return output::json(&res);
            }
            let arr = res.as_array().cloned().unwrap_or_default();
            if arr.is_empty() {
                return output::out("no saved hosts in vault\n");
            }
            let mut s = String::new();
            for h in arr {
                let id = h["id"].as_str().unwrap_or("");
                let label = h["label"].as_str().unwrap_or("");
                let proto = h["protocol"].as_str().unwrap_or("ssh");
                let host = h["hostname"].as_str().unwrap_or("");
                let port = h["port"].as_u64().unwrap_or(22);
                s.push_str(&format!("{label}\t{proto}://{host}:{port}\t{id}\n"));
            }
            output::out(&s)
        }
        "connect" => {
            let target = m
                .pos(1)
                .ok_or_else(|| CliError::Usage("hosts connect: missing host name or id".into()))?;
            let mut data = Map::new();
            data.insert("host".into(), json!(target));
            if let Some(p) = m.value("placement") {
                data.insert("placement".into(), json!(p));
            }
            publish_zt(ctx, "hosts.connect", data)
        }
        other => Err(CliError::Usage(format!(
            "hosts: unknown subcommand {:?}",
            output::sanitize(other)
        ))),
    }
}

fn tunnel_cmd(ctx: &Ctx, m: &Matches) -> Result<()> {
    let sub = m
        .pos(0)
        .ok_or_else(|| CliError::Usage("tunnel: expected `list`, `start`, or `stop`".into()))?;
    match sub {
        "list" => {
            let res = ctx.call("tunnel", "vault.tunnels.list", json!({}))?;
            if ctx.json {
                return output::json(&res);
            }
            let arr = res.as_array().cloned().unwrap_or_default();
            if arr.is_empty() {
                return output::out("no saved port-forwarding rules\n");
            }
            let mut s = String::new();
            for r in arr {
                let id = r["id"].as_str().unwrap_or("");
                let label = r["label"].as_str().unwrap_or("");
                let kind = r["kind"].as_str().unwrap_or("local");
                let bh = r["bind_host"].as_str().unwrap_or("127.0.0.1");
                let bp = r["bind_port"].as_u64().unwrap_or(0);
                s.push_str(&format!("{label}\t{kind}\t{bh}:{bp}\t{id}\n"));
            }
            output::out(&s)
        }
        "start" | "stop" => {
            let target = m
                .pos(1)
                .ok_or_else(|| CliError::Usage(format!("tunnel {sub}: missing tunnel id")))?;
            let mut data = Map::new();
            data.insert("action".into(), json!(sub));
            data.insert("tunnel".into(), json!(target));
            publish_zt(ctx, "tunnel", data)
        }
        other => Err(CliError::Usage(format!(
            "tunnel: unknown subcommand {:?}",
            output::sanitize(other)
        ))),
    }
}

fn template_cmd(ctx: &Ctx, m: &Matches) -> Result<()> {
    let sub = m
        .pos(0)
        .ok_or_else(|| CliError::Usage("template: expected `list`, `save`, or `run`".into()))?;
    match sub {
        "list" => {
            let res = ctx.call("template", "vault.templates.list", json!({}))?;
            if ctx.json {
                return output::json(&res);
            }
            let arr = res.as_array().cloned().unwrap_or_default();
            if arr.is_empty() {
                return output::out("no saved workspace templates\n");
            }
            let mut s = String::new();
            for t in arr {
                let id = t["id"].as_str().unwrap_or("");
                let label = t["label"].as_str().unwrap_or("");
                let panes = t["panes"].as_array().map_or(0, Vec::len);
                s.push_str(&format!("{label}\t{panes} panes\t{id}\n"));
            }
            output::out(&s)
        }
        "save" | "run" => {
            let name = m
                .pos(1)
                .ok_or_else(|| CliError::Usage(format!("template {sub}: missing template name")))?;
            let mut data = Map::new();
            data.insert("action".into(), json!(sub));
            data.insert("name".into(), json!(name));
            publish_zt(ctx, "template", data)
        }
        other => Err(CliError::Usage(format!(
            "template: unknown subcommand {:?}",
            output::sanitize(other)
        ))),
    }
}

fn broadcast_cmd(ctx: &Ctx, m: &Matches) -> Result<()> {
    let mode = m
        .pos(0)
        .ok_or_else(|| CliError::Usage("broadcast: expected `on` or `off`".into()))?;
    let enabled = match mode {
        "on" => true,
        "off" => false,
        other => {
            return Err(CliError::Usage(format!(
                "broadcast: expected `on` or `off`, got {:?}",
                output::sanitize(other)
            )));
        }
    };
    let mut data = Map::new();
    data.insert("enabled".into(), json!(enabled));
    if let Some(blocks) = m.value("blocks") {
        let list: Vec<&str> = blocks.split(',').filter(|s| !s.is_empty()).collect();
        data.insert("blocks".into(), json!(list));
    }
    publish_zt(ctx, "broadcast", data)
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

    #[test]
    fn vault_cli_verbs_publish_clean_events() {
        let d = fake_daemon(Router::new());
        for (cmd, argv, topic) in [
            (&HOSTS, &["connect", "prod-1"][..], "zt:hosts.connect"),
            (&TUNNEL, &["start", "db-fwd"][..], "zt:tunnel"),
            (&TEMPLATE, &["save", "k8s-debug"][..], "zt:template"),
            (&BROADCAST, &["on"][..], "zt:broadcast"),
        ] {
            let m = parse(&cmd.spec, cmd.name, &args(argv)).unwrap();
            (cmd.run)(&d.ctx, &m).unwrap();
            let got = d.published.lock().unwrap();
            assert_eq!(got.last().unwrap()["topic"], topic);
        }
    }
}
