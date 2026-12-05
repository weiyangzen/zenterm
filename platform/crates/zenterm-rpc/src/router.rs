//! Method routing.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::RwLock;

use crate::frame::RpcError;

/// Per-call context describing the authenticated peer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallCtx {
    /// Kernel-verified UID of the connected peer.
    pub peer_uid: u32,
    /// Peer PID when the platform reports it.
    pub peer_pid: Option<i32>,
    /// Server-unique connection id.
    pub conn_id: u64,
}

/// A method handler.
pub trait Handler: Send + Sync + 'static {
    /// Handles one call.
    fn call(
        &self,
        method: &str,
        params: serde_json::Value,
        ctx: &CallCtx,
    ) -> Result<serde_json::Value, RpcError>;
}

impl<F> Handler for F
where
    F: Fn(&str, serde_json::Value, &CallCtx) -> Result<serde_json::Value, RpcError> + Send + Sync + 'static,
{
    fn call(
        &self,
        method: &str,
        params: serde_json::Value,
        ctx: &CallCtx,
    ) -> Result<serde_json::Value, RpcError> {
        self(method, params, ctx)
    }
}

#[derive(Default)]
struct Table {
    exact: HashMap<String, Arc<dyn Handler>>,
    /// `(prefix, handler)`, kept sorted longest prefix first.
    prefixes: Vec<(String, Arc<dyn Handler>)>,
}

/// Maps method names to handlers. Cloning shares the same table.
///
/// Registrations ending in `.` (e.g. `"term."`) are prefixes matching every
/// method that starts with them; exact registrations win over prefixes and the
/// longest matching prefix wins among prefixes. Re-registering replaces.
#[derive(Clone, Default)]
pub struct Router {
    table: Arc<RwLock<Table>>,
}

impl std::fmt::Debug for Router {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let t = self.table.read();
        f.debug_struct("Router")
            .field("exact", &t.exact.keys().collect::<Vec<_>>())
            .field("prefixes", &t.prefixes.iter().map(|(p, _)| p).collect::<Vec<_>>())
            .finish()
    }
}

impl Router {
    /// Empty router.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `h` for an exact method or a `prefix.`.
    pub fn register(&self, method_or_prefix: &str, h: impl Handler) {
        let h: Arc<dyn Handler> = Arc::new(h);
        let mut t = self.table.write();
        if method_or_prefix.ends_with('.') {
            t.prefixes.retain(|(p, _)| p != method_or_prefix);
            t.prefixes.push((method_or_prefix.to_owned(), h));
            t.prefixes.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
        } else {
            t.exact.insert(method_or_prefix.to_owned(), h);
        }
    }

    /// Returns `true` if some registration would handle `method`.
    pub fn handles(&self, method: &str) -> bool {
        self.lookup(method).is_some()
    }

    /// Dispatches a call; unknown methods yield code `-32601`.
    pub fn dispatch(
        &self,
        method: &str,
        params: serde_json::Value,
        ctx: &CallCtx,
    ) -> Result<serde_json::Value, RpcError> {
        // Clone the handler out so the table lock is not held during the call
        // (handlers may register further methods).
        match self.lookup(method) {
            Some(h) => h.call(method, params, ctx),
            None => Err(RpcError::method_not_found(method)),
        }
    }

    fn lookup(&self, method: &str) -> Option<Arc<dyn Handler>> {
        let t = self.table.read();
        if let Some(h) = t.exact.get(method) {
            return Some(Arc::clone(h));
        }
        t.prefixes
            .iter()
            .find(|(p, _)| method.starts_with(p.as_str()))
            .map(|(_, h)| Arc::clone(h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ctx() -> CallCtx {
        CallCtx {
            peer_uid: 501,
            peer_pid: None,
            conn_id: 1,
        }
    }

    #[test]
    fn exact_beats_prefix_and_longest_prefix_wins() {
        let r = Router::new();
        r.register("term.", |_: &str, _, _: &CallCtx| Ok(json!("prefix")));
        r.register("term.run.", |_: &str, _, _: &CallCtx| Ok(json!("long")));
        r.register("term.run", |_: &str, _, _: &CallCtx| Ok(json!("exact")));
        assert_eq!(r.dispatch("term.run", json!({}), &ctx()).unwrap(), json!("exact"));
        assert_eq!(
            r.dispatch("term.kill", json!({}), &ctx()).unwrap(),
            json!("prefix")
        );
        assert_eq!(
            r.dispatch("term.run.x", json!({}), &ctx()).unwrap(),
            json!("long")
        );
    }

    #[test]
    fn unknown_is_32601() {
        let r = Router::new();
        r.register("term.", |_: &str, _, _: &CallCtx| Ok(json!(1)));
        let e = r.dispatch("termx", json!({}), &ctx()).unwrap_err();
        assert_eq!(e.code, -32601);
        assert!(!r.handles("nope"));
    }

    #[test]
    fn clones_share_table_and_reregister_replaces() {
        let r = Router::new();
        let r2 = r.clone();
        r2.register("a", |_: &str, _, _: &CallCtx| Ok(json!(1)));
        r.register("a", |_: &str, _, _: &CallCtx| Ok(json!(2)));
        assert_eq!(r2.dispatch("a", json!(null), &ctx()).unwrap(), json!(2));
    }

    #[test]
    fn handler_may_register_during_call() {
        let r = Router::new();
        let inner = r.clone();
        r.register("reg", move |_: &str, _, _: &CallCtx| {
            inner.register("late", |_: &str, _, _: &CallCtx| Ok(json!("late")));
            Ok(json!(true))
        });
        r.dispatch("reg", json!(null), &ctx()).unwrap();
        assert_eq!(r.dispatch("late", json!(null), &ctx()).unwrap(), json!("late"));
    }
}
