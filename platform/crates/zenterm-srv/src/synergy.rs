//! UDS RPC surface for cross-project `zenterm` × `zenpi` synergy (`PLT-019`).
//!
//! Serves:
//! * `synergy.agent_graph` (`AgentGraphQuery` -> merged `AgentGraphSnapshot` v1)
//! * `synergy.agent.upsert` (registers/updates a headless or PTY agent + edges)
//! * `synergy.agent.remove` (removes an agent by id)
//! * `synergy.layout_mode` (validates `PageModeOp` and validates preset ratios fail-closed)

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use parking_lot::RwLock;
use serde::Deserialize;
use serde_json::{Value, json};
use zenterm_cwd::HotCwdBus;
use zenterm_layout::{
    AgentEdgeDto, AgentGraphSnapshot, AgentNodeDto, MAX_GRAPH_EDGES, MAX_GRAPH_NODES, PresetRatios,
    discover_project_agent_graph,
};
use zenterm_rpc::{CallCtx, Router, RpcError};
use zenterm_view_api::{AgentGraphQuery, PageModeOp};
use zenterm_wps::Broker;

/// Broker topic emitted whenever live registered agent state changes.
pub const TOPIC_AGENT_GRAPH: &str = "synergy:agent_graph";

#[derive(Default)]
struct Inner {
    agents: BTreeMap<String, AgentNodeDto>,
    edges: Vec<AgentEdgeDto>,
    last_mode_op: Option<PageModeOp>,
}

/// Thread-safe registry of live runtime agents and relation edges served by `zenterm-srv`.
#[derive(Clone, Default)]
pub struct SynergyRegistry {
    inner: Arc<RwLock<Inner>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpsertParams {
    agent: AgentNodeDto,
    #[serde(default)]
    edges: Vec<AgentEdgeDto>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemoveParams {
    id: String,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl SynergyRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn upsert(&self, agent: AgentNodeDto, edges: Vec<AgentEdgeDto>) -> Result<(), RpcError> {
        if agent.id.trim().is_empty() || agent.id.len() > 128 || agent.id.chars().any(char::is_control) {
            return Err(RpcError::invalid_params("invalid agent id"));
        }
        let mut guard = self.inner.write();
        if guard.agents.len() >= MAX_GRAPH_NODES && !guard.agents.contains_key(&agent.id) {
            return Err(RpcError::invalid_params("max agent nodes reached"));
        }
        let id = agent.id.clone();
        guard.agents.insert(id.clone(), agent);
        guard.edges.retain(|e| e.from != id);
        let remain = MAX_GRAPH_EDGES.saturating_sub(guard.edges.len());
        guard.edges.extend(edges.into_iter().take(remain));
        Ok(())
    }

    pub fn remove(&self, id: &str) -> bool {
        let mut guard = self.inner.write();
        let removed = guard.agents.remove(id).is_some();
        if removed {
            guard.edges.retain(|e| e.from != id && e.to != id);
        }
        removed
    }

    pub fn snapshot(&self, project_root: Option<&str>) -> AgentGraphSnapshot {
        let guard = self.inner.read();
        let agents: Vec<AgentNodeDto> = guard.agents.values().cloned().collect();
        let edges = guard.edges.clone();
        drop(guard);
        match project_root.filter(|s| !s.trim().is_empty()) {
            Some(root) => discover_project_agent_graph(&PathBuf::from(root), now_ms(), agents, edges),
            None => AgentGraphSnapshot {
                schema_version: zenterm_view_api::AGENT_GRAPH_SCHEMA_VERSION,
                project_root: String::new(),
                generated_ms: now_ms(),
                agents,
                edges,
            },
        }
    }

    pub fn last_mode_op(&self) -> Option<PageModeOp> {
        self.inner.read().last_mode_op.clone()
    }

    fn set_last_mode_op(&self, op: PageModeOp) {
        self.inner.write().last_mode_op = Some(op);
    }
}

/// Register synergy RPC methods onto `router`.
pub fn register_synergy_methods(
    router: &Router,
    registry: SynergyRegistry,
    cwd: Arc<HotCwdBus>,
    broker: Arc<Broker>,
) {
    let reg = registry.clone();
    let cwd_bus = Arc::clone(&cwd);
    router.register(
        "synergy.agent_graph",
        move |_: &str, params: Value, _: &CallCtx| {
            let params = if params.is_null() { json!({}) } else { params };
            let q: AgentGraphQuery =
                serde_json::from_value(params).map_err(|e| RpcError::invalid_params(e.to_string()))?;
            let root = q.project_root.or_else(|| {
                let snap = cwd_bus.resolve();
                (!snap.cwd.is_empty()).then_some(snap.cwd)
            });
            let graph = reg.snapshot(root.as_deref());
            serde_json::to_value(&graph).map_err(|e| RpcError::internal(e.to_string()))
        },
    );

    let reg = registry.clone();
    let brk = Arc::clone(&broker);
    router.register(
        "synergy.agent.upsert",
        move |_: &str, params: Value, _: &CallCtx| {
            let p: UpsertParams =
                serde_json::from_value(params).map_err(|e| RpcError::invalid_params(e.to_string()))?;
            let id = p.agent.id.clone();
            reg.upsert(p.agent, p.edges)?;
            brk.publish(TOPIC_AGENT_GRAPH, json!({ "upserted": id }));
            Ok(json!({ "ok": true }))
        },
    );

    let reg = registry.clone();
    let brk = Arc::clone(&broker);
    router.register(
        "synergy.agent.remove",
        move |_: &str, params: Value, _: &CallCtx| {
            let p: RemoveParams =
                serde_json::from_value(params).map_err(|e| RpcError::invalid_params(e.to_string()))?;
            let removed = reg.remove(&p.id);
            if removed {
                brk.publish(TOPIC_AGENT_GRAPH, json!({ "removed": p.id }));
            }
            Ok(json!({ "ok": true, "removed": removed }))
        },
    );

    let reg = registry;
    let brk = broker;
    router.register(
        "synergy.layout_mode",
        move |_: &str, params: Value, _: &CallCtx| {
            let tab = match params.get("tab") {
                None | Some(Value::Null) => None,
                Some(Value::String(s))
                    if !s.trim().is_empty() && s.len() <= 128 && !s.chars().any(char::is_control) =>
                {
                    Some(s.clone())
                }
                Some(_) => return Err(RpcError::invalid_params("invalid tab id")),
            };
            let op: PageModeOp =
                serde_json::from_value(params).map_err(|e| RpcError::invalid_params(e.to_string()))?;
            if let PageModeOp::SetPresetRatios { left, center, right } = &op
                && !(PresetRatios {
                    left: *left,
                    center: *center,
                    right: *right,
                })
                .is_valid()
            {
                return Err(RpcError::invalid_params(
                    "preset ratios must be in [5, 90] and sum to 100",
                ));
            }
            reg.set_last_mode_op(op.clone());
            let mut payload = serde_json::to_value(&op).map_err(|e| RpcError::internal(e.to_string()))?;
            if let Some(tab) = tab
                && let Some(obj) = payload.as_object_mut()
            {
                obj.insert("tab".into(), Value::String(tab));
            }
            brk.publish("synergy:layout_mode", payload.clone());
            Ok(json!({ "ok": true, "mode_op": payload }))
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_view_api::{AgentEdgeKind, AgentKind, AgentStatus};

    fn ctx() -> CallCtx {
        CallCtx {
            peer_uid: 0,
            peer_pid: None,
            conn_id: 1,
        }
    }

    #[test]
    fn synergy_rpc_serves_merged_graph_and_validates_layout_mode() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".zenpi")).unwrap();
        std::fs::write(
            dir.path().join(".zenpi/dag.json"),
            r#"{"nodes":{"m":{"id":"m","status":"open","worker":"master","children":["w"]},"w":{"id":"w","parent":"m","status":"green"}},"messages":[]}"#,
        )
        .unwrap();

        let router = Router::new();
        let broker = Broker::new(32);
        let cwd = HotCwdBus::new(dir.path().display().to_string());
        let reg = SynergyRegistry::new();
        register_synergy_methods(&router, reg.clone(), cwd, broker);

        router
            .dispatch(
                "synergy.agent.upsert",
                json!({
                    "agent": { "id": "solo", "label": "Solo", "kind": "zenpi_headless", "status": "running" },
                    "edges": []
                }),
                &ctx(),
            )
            .expect("upsert");

        let val = router
            .dispatch(
                "synergy.agent_graph",
                json!({ "project_root": dir.path().display().to_string() }),
                &ctx(),
            )
            .expect("agent_graph");
        let snap: AgentGraphSnapshot = serde_json::from_value(val).unwrap();
        assert_eq!(snap.schema_version, 1);
        assert_eq!(snap.agents.len(), 3);
        assert!(
            snap.edges
                .iter()
                .any(|e| e.from == "m" && e.to == "w" && e.kind == AgentEdgeKind::Spawn)
        );
        assert!(snap.agents.iter().any(|a| a.id == "solo"
            && a.kind == AgentKind::ZenpiHeadless
            && a.status == AgentStatus::Running));

        let err = router
            .dispatch(
                "synergy.layout_mode",
                json!({ "op": "set_preset_ratios", "left": 50, "center": 50, "right": 50 }),
                &ctx(),
            )
            .unwrap_err();
        assert_eq!(err.code, RpcError::INVALID_PARAMS);

        let ok = router
            .dispatch(
                "synergy.layout_mode",
                json!({ "op": "set_preset", "kind": "goal", "tab": "tab-7" }),
                &ctx(),
            )
            .expect("set_preset");
        assert_eq!(ok["ok"], true);
        assert_eq!(ok["mode_op"]["tab"], "tab-7");

        // Upserting with empty edges unconditionally clears prior outgoing edges.
        router
            .dispatch(
                "synergy.agent.upsert",
                json!({
                    "agent": { "id": "solo", "label": "Solo", "kind": "zenpi_headless", "status": "running" },
                    "edges": [{ "from": "solo", "to": "w", "kind": "handoff" }]
                }),
                &ctx(),
            )
            .expect("upsert edge");
        assert!(
            reg.snapshot(None)
                .edges
                .iter()
                .any(|e| e.from == "solo" && e.to == "w")
        );
        router
            .dispatch(
                "synergy.agent.upsert",
                json!({
                    "agent": { "id": "solo", "label": "Solo", "kind": "zenpi_headless", "status": "running" },
                    "edges": []
                }),
                &ctx(),
            )
            .expect("clear edge");
        assert!(!reg.snapshot(None).edges.iter().any(|e| e.from == "solo"));
    }
}
