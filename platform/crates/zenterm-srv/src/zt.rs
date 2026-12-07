//! Synchronous UDS `zt.exec` request/reply surface (`V14` §2.1 & `V141` §2.1).
//!
//! All agentic layout CRUD, geometry queries (`blocks`, `layout.tree`), and opt-in
//! `send` calls arrive over the `0600` + `PEERCRED` Unix Domain Socket here so callers
//! receive structured JSON (`block_id`, `block_ids`, `tab_id`, `layout`, `bytes`).
//!
//! Security boundary (`V141` §1): `verb == "send"` is gated fail-closed against live
//! `zenterm_config::read_pty_inject(&config_dir)` BEFORE any host handler is invoked.

use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::RwLock;
use serde_json::Value;
use zenterm_rpc::{CallCtx, Router, RpcError};

/// JSON-RPC error code when no desktop host is attached to execute `zt.exec`.
pub const ERR_HOST_NOT_ATTACHED: i32 = -32002;
/// JSON-RPC error code when a request is refused by security policy (e.g. `allow_pty_inject = false`).
pub const ERR_POLICY_REFUSED: i32 = -32003;

/// Synchronous host callback invoked by `zt.exec` (`(verb, request_object) -> reply_object`).
pub type ZtHandler = Arc<dyn Fn(&str, Value) -> Result<Value, RpcError> + Send + Sync>;

/// Pluggable bridge connecting `zenterm-srv`'s RPC router to the desktop shell host.
#[derive(Clone)]
pub(crate) struct ZtBridge {
    config_dir: PathBuf,
    handler: Arc<RwLock<Option<ZtHandler>>>,
}

impl ZtBridge {
    pub fn new(config_dir: PathBuf) -> Self {
        Self {
            config_dir,
            handler: Arc::new(RwLock::new(None)),
        }
    }

    pub fn set_handler(&self, handler: ZtHandler) {
        *self.handler.write() = Some(handler);
    }

    pub fn clear_handler(&self) {
        *self.handler.write() = None;
    }

    pub fn register(&self, router: &Router) {
        let bridge = self.clone();
        router.register("zt.exec", move |_: &str, params: Value, _: &CallCtx| {
            bridge.dispatch(params)
        });
    }

    fn dispatch(&self, params: Value) -> Result<Value, RpcError> {
        let Some(verb) = params
            .as_object()
            .ok_or_else(|| RpcError::invalid_params("zt.exec params must be a JSON object"))?
            .get("verb")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return Err(RpcError::invalid_params("zt.exec requires a string `verb`"));
        };
        if verb.is_empty() || verb.len() > 64 || verb.chars().any(char::is_control) {
            return Err(RpcError::invalid_params("invalid `verb`"));
        }
        // Fail-closed security gate for PTY input injection (`V141` §1 & §2.1).
        if verb == "send" && !zenterm_config::read_pty_inject(&self.config_dir) {
            return Err(RpcError::new(
                ERR_POLICY_REFUSED,
                "PTY input injection is disabled; enable it in Settings -> Security",
            ));
        }
        let handler = self.handler.read().clone().ok_or_else(|| {
            RpcError::new(
                ERR_HOST_NOT_ATTACHED,
                "desktop host is not attached to handle zt.exec",
            )
        })?;
        let mut reply = handler(&verb, params)?;
        if let Some(map) = reply.as_object_mut() {
            map.entry("ok").or_insert(Value::Bool(true));
        }
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ctx() -> CallCtx {
        CallCtx {
            peer_uid: 0,
            peer_pid: None,
            conn_id: 1,
        }
    }

    #[test]
    fn zt_exec_routes_synchronously_and_gates_send_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let router = Router::new();
        let bridge = ZtBridge::new(dir.path().to_path_buf());
        bridge.register(&router);

        // No handler attached -> fails closed.
        let err = router
            .dispatch("zt.exec", json!({"verb": "run", "argv": ["echo", "hi"]}), &ctx())
            .unwrap_err();
        assert_eq!(err.code, ERR_HOST_NOT_ATTACHED);

        // Attach a synchronous mock host handler.
        let seen = Arc::new(RwLock::new(Vec::<String>::new()));
        let seen2 = Arc::clone(&seen);
        bridge.set_handler(Arc::new(move |verb, req| {
            seen2.write().push(verb.to_owned());
            Ok(json!({
                "block_id": "blk-42",
                "tab_id": "tab-7",
                "verb": verb,
                "echo": req.get("text").cloned().unwrap_or(Value::Null),
            }))
        }));

        // Layout/run verbs succeed and return structured block_id/tab_id + ok:true.
        let res = router
            .dispatch("zt.exec", json!({"verb": "grid", "rows": 2, "cols": 6}), &ctx())
            .expect("grid");
        assert_eq!(res["ok"], true);
        assert_eq!(res["block_id"], "blk-42");
        assert_eq!(res["tab_id"], "tab-7");

        // `send` is refused BEFORE hitting the host handler while allow_pty_inject == false.
        let err = router
            .dispatch(
                "zt.exec",
                json!({"verb": "send", "block": "blk-42", "text": "hi"}),
                &ctx(),
            )
            .unwrap_err();
        assert_eq!(err.code, ERR_POLICY_REFUSED);
        assert!(err.message.contains("Settings -> Security"));
        assert!(
            !seen.read().contains(&"send".to_owned()),
            "handler must never run when disabled"
        );

        // Enabling `term.allow_pty_inject` allows `send` over UDS.
        zenterm_config::write_pty_inject(dir.path(), true).unwrap();
        let res = router
            .dispatch(
                "zt.exec",
                json!({"verb": "send", "block": "blk-42", "text": "hi"}),
                &ctx(),
            )
            .expect("send allowed");
        assert_eq!(res["ok"], true);
        assert!(seen.read().contains(&"send".to_owned()));

        // Disabling immediately re-closes the gate.
        zenterm_config::write_pty_inject(dir.path(), false).unwrap();
        let err = router
            .dispatch(
                "zt.exec",
                json!({"verb": "send", "block": "blk-42", "text": "hi"}),
                &ctx(),
            )
            .unwrap_err();
        assert_eq!(err.code, ERR_POLICY_REFUSED);
    }
}
