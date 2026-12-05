//! `zt version` and `zt ping`.

use serde_json::{Value, json};

use super::Command;
use crate::cli::{Flag, Matches, Spec};
use crate::error::Result;
use crate::output::{self, scalar};
use crate::transport::Ctx;

/// Crate version.
pub const VERSION_STR: &str = env!("CARGO_PKG_VERSION");
/// Git revision of the build (see `build.rs`).
pub const GIT_HASH: &str = env!("ZT_GIT_HASH");

pub const VERSION: Command = Command {
    name: "version",
    summary: "print the zt version (--server: also the daemon's)",
    help: "Usage: zt version [--server]\n\n  --server   also query the local zenterm daemon\n",
    spec: Spec::new(&[Flag::switch("server", Some('s'))]),
    run: version,
    hidden: false,
};

pub const PING: Command = Command {
    name: "ping",
    summary: "check that the local daemon answers",
    help: "Usage: zt ping\n",
    spec: Spec::new(&[]),
    run: ping,
    hidden: true,
};

/// The one-line version banner.
pub fn banner() -> String {
    format!("zenterm-sh (zt) {VERSION_STR} ({GIT_HASH})")
}

fn version(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(0, "version")?;
    let server = if m.flag("server") {
        Some(ctx.call("version", "srv.version", json!({}))?)
    } else {
        None
    };
    if ctx.json {
        let mut v = json!({ "name": "zenterm-sh", "version": VERSION_STR, "git": GIT_HASH });
        if let Some(s) = server {
            v["server"] = s;
        }
        return output::json(&v);
    }
    let mut text = format!("{}\n", banner());
    if let Some(s) = server {
        let field = |k: &str| s.get(k).map(scalar).unwrap_or_default();
        text.push_str(&format!(
            "server: {} {} (protocol {})\n",
            field("name"),
            field("version"),
            field("protocol")
        ));
    }
    output::out(&text)
}

fn ping(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(0, "ping")?;
    let v = ctx.call("ping", "srv.ping", Value::Null)?;
    if ctx.json {
        return output::json(&v);
    }
    output::out("pong\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse;
    use crate::transport::tests::fake_daemon;
    use zenterm_rpc::{CallCtx, Router};

    #[test]
    fn banner_names_zenterm() {
        let b = banner();
        assert!(b.starts_with("zenterm-sh (zt) "));
        assert!(!b.contains("0.0.0"));
    }

    #[test]
    fn server_version_and_ping() {
        let r = Router::new();
        r.register("srv.version", |_: &str, _: Value, _: &CallCtx| {
            Ok(json!({"name": "zenterm-srv", "version": "0.1.0", "protocol": 1}))
        });
        r.register("srv.ping", |_: &str, _: Value, _: &CallCtx| {
            Ok(json!({"pong": true}))
        });
        let mut d = fake_daemon(r);
        let m = parse(&VERSION.spec, "version", &["--server".to_owned()]).expect("parse");
        assert!(version(&d.ctx, &m).is_ok());
        d.ctx.json = true;
        assert!(version(&d.ctx, &m).is_ok());
        assert!(ping(&d.ctx, &Matches::default()).is_ok());
        d.ctx.socket = "/nonexistent/s".into();
        assert!(ping(&d.ctx, &Matches::default()).is_err());
        assert!(version(&d.ctx, &Matches::default()).is_ok());
    }
}
