//! Transport selection: local UDS RPC first, in-band OSC only for push verbs.
//!
//! * Data-reading verbs ([`Ctx::call`]) always need the daemon socket and fail
//!   with [`CliError::NoDaemon`] otherwise. They never touch the terminal.
//! * Push verbs ([`Ctx::push`]) are published on the daemon's broker as topic
//!   `zt:<verb>` (via `event.publish`). Without a reachable socket the
//!   [`inband::INBAND_VERBS`] subset is written to the terminal instead; the
//!   other push verbs (`term`, `run`, `ssh`, `meta set`) fail like reads.
//!
//! Inside an SSH session with no explicit `ZENTERM_SOCK`, push verbs skip the
//! host's default socket: the request belongs to the zenterm window the user is
//! typing in, which the in-band channel reaches, not to a zenterm instance that
//! may happen to run on the remote host.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Map, Value, json};
use zenterm_rpc::{ClientError, RpcClient, RpcError};

use crate::error::{CliError, Result};
use crate::inband;

/// Per-call deadline for daemon requests.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(10);
/// Environment variable naming the block `zt` runs in (set by the terminal).
pub const ENV_BLOCK: &str = "ZENTERM_BLOCK";
/// Server error code meaning `zenterm-srv` is running headless without a desktop host attached.
pub const ERR_HOST_NOT_ATTACHED: i32 = -32002;

/// How a push request was delivered.
#[derive(Clone, Debug, PartialEq)]
pub enum Delivery {
    /// Executed synchronously by the attached desktop host via UDS `zt.exec`.
    Sync(Value),
    /// Published on the daemon broker with this sequence number.
    Uds {
        /// Broker sequence number.
        seq: u64,
    },
    /// Written to the terminal as OSC 16162.
    InBand,
}

/// Invocation-wide context: global flags plus transport configuration.
#[derive(Clone, Debug)]
pub struct Ctx {
    /// `--json` output mode.
    pub json: bool,
    /// Target block (`--block`, else `$ZENTERM_BLOCK`).
    pub block: Option<String>,
    /// Daemon socket path.
    pub socket: PathBuf,
    /// Push verbs skip the socket (SSH session without explicit `ZENTERM_SOCK`).
    pub push_skips_socket: bool,
}

impl Ctx {
    /// Builds the context from global flags and the environment.
    pub fn from_env(json: bool, block: Option<String>) -> Self {
        let set = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
        let in_ssh = set("SSH_CONNECTION") || set("SSH_TTY");
        Self {
            json,
            block: block.or_else(|| std::env::var(ENV_BLOCK).ok().filter(|b| !b.is_empty())),
            socket: zenterm_config::paths::socket_path(),
            push_skips_socket: in_ssh && !set(zenterm_config::paths::ENV_SOCK),
        }
    }

    /// Connects to the daemon; `Ok(None)` when no daemon is listening.
    pub fn connect(&self) -> Result<Option<RpcClient>> {
        match RpcClient::connect(&self.socket) {
            Ok(c) => Ok(Some(c)),
            Err(e) if is_absent(&e) => Ok(None),
            Err(e) => Err(CliError::io(format!("connect to {}", self.socket.display()), e)),
        }
    }

    /// Calls a data-reading daemon method. Never falls back in-band.
    pub fn call(&self, verb: &str, method: &str, params: Value) -> Result<Value> {
        let mut client = self.connect()?.ok_or_else(|| self.no_daemon(verb))?;
        Ok(client.call_timeout(method, params, CALL_TIMEOUT)?)
    }

    /// Opens a client for several data-reading calls.
    pub fn client(&self, verb: &str) -> Result<RpcClient> {
        self.connect()?.ok_or_else(|| self.no_daemon(verb))
    }

    /// Executes a synchronous `zt.exec` request over the local UDS daemon.
    ///
    /// Strictly UDS-only: never falls back to `event.publish` or the in-band OSC channel.
    pub fn exec_zt(&self, mut payload: Map<String, Value>) -> Result<Value> {
        let verb = payload
            .get("verb")
            .and_then(Value::as_str)
            .ok_or_else(|| CliError::Invalid("zt request without a verb".into()))?
            .to_owned();
        if let Some(b) = &self.block {
            payload.entry("block").or_insert_with(|| Value::String(b.clone()));
        }
        let mut client = self.connect()?.ok_or_else(|| self.no_daemon(&verb))?;
        Ok(client.call_timeout("zt.exec", Value::Object(payload), CALL_TIMEOUT)?)
    }

    /// Delivers a push request. `payload["verb"]` names the verb; the target
    /// block is added when known.
    ///
    /// Over UDS, tries synchronous `zt.exec` first so desktop replies (`block_id`,
    /// `tab_id`, `layout`) come back directly, falling back to `event.publish` only
    /// when the daemon does not implement `zt.exec` or has no desktop host attached.
    /// Layout-specific flags (`placement`, `target_block`, `tab`, `tab_title`) never
    /// fall back to the in-band channel.
    pub fn push(&self, mut payload: Map<String, Value>) -> Result<Delivery> {
        let verb = payload
            .get("verb")
            .and_then(Value::as_str)
            .ok_or_else(|| CliError::Invalid("push request without a verb".into()))?
            .to_owned();
        if let Some(b) = &self.block {
            payload.entry("block").or_insert_with(|| Value::String(b.clone()));
        }
        let has_layout_flags = ["placement", "target_block", "tab", "tab_title"]
            .iter()
            .any(|k| payload.contains_key(*k));
        let client = if self.push_skips_socket && !has_layout_flags {
            None
        } else {
            self.connect()?
        };
        match client {
            Some(mut c) => match c.call_timeout("zt.exec", Value::Object(payload.clone()), CALL_TIMEOUT) {
                Ok(reply) => Ok(Delivery::Sync(reply)),
                Err(ClientError::Rpc(e))
                    if e.code == RpcError::METHOD_NOT_FOUND || e.code == ERR_HOST_NOT_ATTACHED =>
                {
                    let params = json!({
                        "topic": format!("zt:{verb}"),
                        "data": Value::Object(payload),
                    });
                    let r = c.call_timeout("event.publish", params, CALL_TIMEOUT)?;
                    Ok(Delivery::Uds {
                        seq: r.get("seq").and_then(Value::as_u64).unwrap_or(0),
                    })
                }
                Err(e) => Err(e.into()),
            },
            None if !has_layout_flags && inband::allows(&verb) => {
                inband::emit(&payload)?;
                Ok(Delivery::InBand)
            }
            None => Err(self.no_daemon(&verb)),
        }
    }

    fn no_daemon(&self, verb: &str) -> CliError {
        CliError::NoDaemon {
            socket: self.socket.clone(),
            verb: verb.to_owned(),
        }
    }
}

/// Errors meaning "nobody is listening here" (as opposed to a real failure).
fn is_absent(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused | io::ErrorKind::NotADirectory
    )
}

/// Builds a request object `{"verb": verb}`.
pub fn request(verb: &str) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("verb".into(), Value::String(verb.to_owned()));
    m
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use zenterm_rpc::{CallCtx, Router, RpcServer};

    /// A daemon stand-in recording `event.publish` calls.
    pub(crate) struct FakeDaemon {
        pub server: Option<RpcServer>,
        pub published: Arc<Mutex<Vec<Value>>>,
        pub ctx: Ctx,
        _dir: tempfile::TempDir,
    }

    impl Drop for FakeDaemon {
        fn drop(&mut self) {
            if let Some(s) = self.server.take() {
                s.shutdown();
            }
        }
    }

    pub(crate) fn fake_daemon(router: Router) -> FakeDaemon {
        let dir = tempfile::Builder::new()
            .prefix("zt")
            .tempdir_in("/tmp")
            .expect("tempdir");
        let sock = dir.path().join("s.sock");
        let published = Arc::new(Mutex::new(Vec::new()));
        let p = Arc::clone(&published);
        router.register("event.publish", move |_: &str, params: Value, _: &CallCtx| {
            let mut v = p.lock().expect("lock");
            v.push(params);
            Ok(json!({ "seq": v.len() }))
        });
        let server = RpcServer::bind(&sock, router).expect("bind");
        FakeDaemon {
            server: Some(server),
            published,
            ctx: Ctx {
                json: false,
                block: Some("blk-1".into()),
                socket: sock,
                push_skips_socket: false,
            },
            _dir: dir,
        }
    }

    fn absent_ctx() -> Ctx {
        Ctx {
            json: false,
            block: None,
            socket: "/nonexistent/zt.sock".into(),
            push_skips_socket: false,
        }
    }

    #[test]
    fn push_over_uds_publishes_topic_with_block() {
        let d = fake_daemon(Router::new());
        let mut req = request("notify");
        req.insert("body".into(), json!("hi"));
        assert_eq!(d.ctx.push(req).expect("push"), Delivery::Uds { seq: 1 });
        let got = d.published.lock().expect("lock").clone();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0]["topic"], "zt:notify");
        assert_eq!(got[0]["data"]["verb"], "notify");
        assert_eq!(got[0]["data"]["body"], "hi");
        assert_eq!(got[0]["data"]["block"], "blk-1");
    }

    #[test]
    fn non_inband_push_and_reads_need_the_daemon() {
        let ctx = absent_ctx();
        for verb in ["term", "run", "ssh", "meta.set"] {
            let e = ctx.push(request(verb)).expect_err(verb);
            assert!(matches!(e, CliError::NoDaemon { .. }), "{verb}: {e}");
        }
        let e = ctx.call("blocks", "workspace.list", json!({})).expect_err("read");
        assert!(matches!(e, CliError::NoDaemon { .. }));
        assert!(matches!(ctx.client("meta"), Err(CliError::NoDaemon { .. })));
    }

    #[test]
    fn ssh_sessions_skip_socket_for_push_only() {
        let mut d = fake_daemon(Router::new());
        d.ctx.push_skips_socket = true;
        let e = d.ctx.push(request("run")).expect_err("run in ssh");
        assert!(matches!(e, CliError::NoDaemon { .. }));
        assert!(d.published.lock().expect("lock").is_empty());
        let v = d
            .ctx
            .call("x", "event.publish", json!({"topic": "a"}))
            .expect("read ok");
        assert_eq!(v["seq"], 1);
    }

    #[test]
    fn rpc_errors_surface() {
        let d = fake_daemon(Router::new());
        let e = d.ctx.call("x", "no.such", json!({})).expect_err("unknown");
        assert!(matches!(e, CliError::Rpc(_)));
    }

    #[test]
    fn absent_error_kinds() {
        assert!(is_absent(&io::Error::from(io::ErrorKind::NotFound)));
        assert!(is_absent(&io::Error::from(io::ErrorKind::ConnectionRefused)));
        assert!(!is_absent(&io::Error::from(io::ErrorKind::PermissionDenied)));
    }
}
