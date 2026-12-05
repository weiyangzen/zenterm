//! Core RPC methods served by every daemon.
//!
//! | method          | params                         | result                    |
//! |-----------------|--------------------------------|---------------------------|
//! | `srv.ping`      | `{}`                           | `{"pong": true}`          |
//! | `srv.version`   | `{}`                           | `{name, version, protocol}` |
//! | `workspace.list`| `{}`                           | `[Workspace]` (by order)  |
//! | `block.list`    | `{"tab": "<id>"}`              | `[Block]`                 |
//! | `cwd.hot`       | `{}`                           | `HotCwdSnapshot`          |
//! | `cwd.publish`   | `TermStateUpdate`              | `{"ok": true}`            |
//! | `cwd.focus`     | `{"block": "<id>" \| null}`    | `{"ok": true}`            |
//! | `cwd.context`   | `ActiveContext`                | `{"ok": true}`            |
//! | `cwd.remove`    | `{"block": "<id>"}`            | `{"ok": true}`            |
//! | `event.publish` | `{"topic": "a:b", "data": …}`  | `{"seq": n}`              |

use std::sync::Arc;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use zenterm_core::{BlockId, TabId};
use zenterm_cwd::{ActiveContext, HotCwdBus, TermStateUpdate, is_acceptable_cwd};
use zenterm_rpc::{CallCtx, Router, RpcError};
use zenterm_store::Store;
use zenterm_wps::Broker;

/// Version of the daemon's RPC surface; bumped on incompatible changes.
pub const PROTOCOL_VERSION: u32 = 1;
/// Longest topic accepted by `event.publish`.
const MAX_TOPIC_LEN: usize = 256;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TabParams {
    tab: TabId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FocusParams {
    block: Option<BlockId>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockParams {
    block: BlockId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishParams {
    topic: String,
    #[serde(default)]
    data: Value,
}

fn parse<T: DeserializeOwned>(params: Value) -> Result<T, RpcError> {
    // `null` / missing params behave like `{}` for parameterless shapes.
    let params = if params.is_null() { json!({}) } else { params };
    serde_json::from_value(params).map_err(|e| RpcError::invalid_params(e.to_string()))
}

fn to_json<T: serde::Serialize>(v: &T) -> Result<Value, RpcError> {
    serde_json::to_value(v).map_err(|e| RpcError::internal(e.to_string()))
}

fn store_err(e: zenterm_store::StoreError) -> RpcError {
    tracing::warn!(error = %e, "store error while serving rpc");
    RpcError::internal("store error")
}

fn ok() -> Value {
    json!({ "ok": true })
}

/// Validates a topic published by a client: `:`-separated, non-empty literal segments
/// (wildcards are only meaningful in subscription patterns), bounded length, no control chars.
fn validate_topic(topic: &str) -> Result<(), RpcError> {
    if topic.is_empty() || topic.len() > MAX_TOPIC_LEN {
        return Err(RpcError::invalid_params("topic must be 1..=256 bytes"));
    }
    if topic.chars().any(char::is_control) {
        return Err(RpcError::invalid_params("topic contains control characters"));
    }
    if topic.split(':').any(|s| s.is_empty() || s == "*" || s == "**") {
        return Err(RpcError::invalid_params(
            "topic segments must be non-empty literals",
        ));
    }
    Ok(())
}

/// Registers the core methods on `router`.
pub fn register_core_methods(router: &Router, store: Arc<Store>, broker: Arc<Broker>, cwd: Arc<HotCwdBus>) {
    router.register("srv.ping", |_: &str, _: Value, _: &CallCtx| {
        Ok(json!({ "pong": true }))
    });
    router.register("srv.version", |_: &str, _: Value, _: &CallCtx| {
        Ok(json!({
            "name": env!("CARGO_PKG_NAME"),
            "version": env!("CARGO_PKG_VERSION"),
            "protocol": PROTOCOL_VERSION,
        }))
    });

    let s = Arc::clone(&store);
    router.register("workspace.list", move |_: &str, _: Value, _: &CallCtx| {
        to_json(&s.list_workspaces().map_err(store_err)?)
    });
    let s = store;
    router.register("block.list", move |_: &str, p: Value, _: &CallCtx| {
        let p: TabParams = parse(p)?;
        to_json(&s.list_blocks(&p.tab).map_err(store_err)?)
    });

    let c = Arc::clone(&cwd);
    router.register("cwd.hot", move |_: &str, _: Value, _: &CallCtx| {
        to_json(&c.resolve())
    });
    let c = Arc::clone(&cwd);
    router.register("cwd.publish", move |_: &str, p: Value, _: &CallCtx| {
        let u: TermStateUpdate = parse(p)?;
        if let Some(dir) = &u.cwd
            && !is_acceptable_cwd(dir)
        {
            return Err(RpcError::invalid_params(
                "cwd must be an absolute path without control characters",
            ));
        }
        c.publish(u);
        Ok(ok())
    });
    let c = Arc::clone(&cwd);
    router.register("cwd.focus", move |_: &str, p: Value, _: &CallCtx| {
        let p: FocusParams = parse(p)?;
        c.set_focus(p.block);
        Ok(ok())
    });
    let c = Arc::clone(&cwd);
    router.register("cwd.context", move |_: &str, p: Value, _: &CallCtx| {
        let ctx: ActiveContext = parse(p)?;
        c.set_context(ctx);
        Ok(ok())
    });
    let c = cwd;
    router.register("cwd.remove", move |_: &str, p: Value, _: &CallCtx| {
        let p: BlockParams = parse(p)?;
        c.remove_block(&p.block);
        Ok(ok())
    });

    router.register("event.publish", move |_: &str, p: Value, _: &CallCtx| {
        let p: PublishParams = parse(p)?;
        validate_topic(&p.topic)?;
        Ok(json!({ "seq": broker.publish(&p.topic, p.data) }))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_cwd::{ConnectionRef, CwdSource, HotCwdSnapshot, ResolutionLevel, ShellState};

    fn setup() -> (Router, Arc<Store>, Arc<Broker>, Arc<HotCwdBus>) {
        let router = Router::new();
        let store = Arc::new(Store::open_in_memory().expect("store"));
        let broker = Broker::new(64);
        let cwd = HotCwdBus::new("/home/u");
        register_core_methods(&router, Arc::clone(&store), Arc::clone(&broker), Arc::clone(&cwd));
        (router, store, broker, cwd)
    }

    fn ctx() -> CallCtx {
        CallCtx {
            peer_uid: 0,
            peer_pid: None,
            conn_id: 1,
        }
    }

    fn call(r: &Router, m: &str, p: Value) -> Result<Value, RpcError> {
        r.dispatch(m, p, &ctx())
    }

    #[test]
    fn ping_version_and_unknown() {
        let (r, ..) = setup();
        assert_eq!(
            call(&r, "srv.ping", json!({})).expect("ping"),
            json!({"pong": true})
        );
        assert_eq!(
            call(&r, "srv.ping", Value::Null).expect("ping null"),
            json!({"pong": true})
        );
        let v = call(&r, "srv.version", json!({})).expect("version");
        assert_eq!(v["protocol"], PROTOCOL_VERSION);
        assert_eq!(v["name"], "zenterm-srv");
        let e = call(&r, "srv.nope", json!({})).expect_err("unknown");
        assert_eq!(e.code, RpcError::METHOD_NOT_FOUND);
    }

    #[test]
    fn workspace_and_block_lists() {
        let (r, store, ..) = setup();
        assert_eq!(call(&r, "workspace.list", json!({})).expect("list"), json!([]));
        let ws = zenterm_core::Workspace::new("/p", ConnectionRef::Local, zenterm_core::AccentToken::nth(0));
        store.put_workspace(&ws).expect("put ws");
        let list = call(&r, "workspace.list", json!({})).expect("list");
        assert_eq!(list.as_array().map(Vec::len), Some(1));
        let tab = zenterm_core::Tab::new(ws.id.clone(), zenterm_core::TabKind::Main, "main", "/p");
        store.put_tab(&tab).expect("put tab");
        store
            .put_block(&zenterm_core::Block::new(tab.id.clone(), "term"))
            .expect("put block");
        let blocks = call(&r, "block.list", json!({"tab": tab.id.as_str()})).expect("blocks");
        assert_eq!(blocks.as_array().map(Vec::len), Some(1));
        let e = call(&r, "block.list", json!({})).expect_err("missing tab");
        assert_eq!(e.code, RpcError::INVALID_PARAMS);
    }

    #[test]
    fn cwd_methods_drive_the_bus() {
        let (r, _, _, cwd) = setup();
        let hot: HotCwdSnapshot =
            serde_json::from_value(call(&r, "cwd.hot", json!({})).expect("hot")).expect("de");
        assert_eq!((hot.level, hot.cwd.as_str()), (ResolutionLevel::Home, "/home/u"));

        let upd = TermStateUpdate {
            block_id: "blk-1".into(),
            connection: ConnectionRef::Local,
            cwd: Some("/work".into()),
            source: CwdSource::Osc7,
            shell_state: Some(ShellState::Ready),
            has_cur_cwd: true,
            agent_badge: None,
        };
        call(&r, "cwd.publish", to_json(&upd).expect("ser")).expect("publish");
        call(&r, "cwd.focus", json!({"block": "blk-1"})).expect("focus");
        let hot = cwd.resolve();
        assert_eq!(
            (hot.level, hot.cwd.as_str()),
            (ResolutionLevel::FocusedTerm, "/work")
        );

        call(&r, "cwd.focus", json!({"block": null})).expect("unfocus");
        let ctx = ActiveContext {
            workspace: None,
            tab: None,
            tab_term_blocks: vec!["blk-1".into()],
        };
        call(&r, "cwd.context", to_json(&ctx).expect("ser")).expect("context");
        assert_eq!(cwd.resolve().level, ResolutionLevel::MruTerm);
        call(&r, "cwd.remove", json!({"block": "blk-1"})).expect("remove");
        assert_eq!(cwd.resolve().level, ResolutionLevel::Home);

        let mut bad = upd;
        bad.cwd = Some("relative/path".into());
        let e = call(&r, "cwd.publish", to_json(&bad).expect("ser")).expect_err("relative");
        assert_eq!(e.code, RpcError::INVALID_PARAMS);
        let e = call(&r, "cwd.focus", json!({"block": 5})).expect_err("bad type");
        assert_eq!(e.code, RpcError::INVALID_PARAMS);
    }

    #[test]
    fn event_publish_validates_topics() {
        let (r, _, broker, _) = setup();
        let sub = broker.subscribe("user:**", 8);
        let v = call(&r, "event.publish", json!({"topic": "user:x", "data": {"a": 1}})).expect("publish");
        assert!(v["seq"].as_u64().is_some_and(|s| s >= 1));
        let ev = sub.try_recv().expect("event");
        assert_eq!((ev.topic.as_str(), &ev.data), ("user:x", &json!({"a": 1})));
        for bad in ["", "a::b", "a:*", "**", "a:\u{7}"] {
            let e = call(&r, "event.publish", json!({"topic": bad})).expect_err(bad);
            assert_eq!(e.code, RpcError::INVALID_PARAMS, "{bad:?}");
        }
        let long = "x".repeat(MAX_TOPIC_LEN + 1);
        assert!(call(&r, "event.publish", json!({"topic": long})).is_err());
    }
}
