//! Cross-project synergy interop tests (`MST-020`, `C-ZT-V180-ZENPI-SYNERGY-SPEC` §3):
//! 1. `BentoLayoutSpec` v1 round-trip (`Freeform`, `Preset(Goal)`, `Dashboard`) and fail-closed checks.
//! 2. `AgentGraphSnapshot` v1 + nullable `zenpi` `DagNode.summary: null` ingestion & partitioning.
//! 3. `ZenpiBridge` LF-JSONL lifecycle (`prompt` -> `waiting_approval` -> `approve` -> `resume(from_sequence)` -> `shutdown`).

use std::collections::BTreeMap;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

use zenterm_desktop::zenpi_bridge::ZenpiBridge;
use zenterm_layout::{
    AGENT_GRAPH_SCHEMA_VERSION, BentoLayoutSpec, PresetKind, PresetLayoutSpec, PresetRatios, RowWeights,
    ingest_zenpi_dag_json, partition_agent_graph,
};
use zenterm_srv::SynergyRegistry;
use zenterm_view_api::AgentStatus;

#[test]
fn bento_layout_spec_matches_v180_canon_json() {
    let mut bindings = BTreeMap::new();
    bindings.insert("gantt".into(), "blk-02".into());
    bindings.insert("terminal".into(), "blk-03".into());
    let spec = BentoLayoutSpec::from_preset(PresetLayoutSpec {
        kind: PresetKind::Goal,
        ratios: PresetRatios { left: 28, center: 42, right: 30 },
        row_weights: RowWeights { gantt: 70, execution: 30 },
        collapsed: vec!["browser".into()],
        slot_bindings: bindings,
    });
    let json = spec.to_json_bytes().expect("serialize");
    let decoded = BentoLayoutSpec::from_json_bytes(&json).expect("decode");
    assert_eq!(decoded, spec);

    assert!(BentoLayoutSpec::from_json_bytes(br#"{"schema_version":2,"mode":"freeform"}"#).is_err());
}

#[test]
fn zenpi_dag_json_with_null_summary_ingests_and_partitions() {
    let raw = br#"{
      "nodes": {
        "master": { "id": "master", "parent": null, "children": ["w1"], "status": "open", "worker": "m-1", "summary": null, "worker_heartbeat_ms": 120 },
        "w1": { "id": "w1", "parent": "master", "children": [], "status": "green", "worker": "w-1", "summary": "done", "worker_heartbeat_ms": 125 },
        "solo": { "id": "solo", "parent": null, "children": [], "status": "waiting_approval", "worker": "s-1", "summary": null, "worker_heartbeat_ms": 130 }
      },
      "messages": [
        { "from": "master", "to": "w1", "claimed_by": null }
      ]
    }"#;
    let snap = ingest_zenpi_dag_json(raw, "/repo").expect("ingest nullable summary");
    assert_eq!(snap.schema_version, AGENT_GRAPH_SCHEMA_VERSION);
    let p = partition_agent_graph(&snap);
    assert_eq!(p.independent_cards.len(), 1);
    assert_eq!(p.independent_cards[0].id, "solo");
    assert_eq!(p.independent_cards[0].status, AgentStatus::WaitingApproval);
    assert_eq!(p.dag_clusters.len(), 1);
    assert_eq!(p.dag_clusters[0].nodes.len(), 2);
}

#[cfg(unix)]
#[test]
fn zenpi_bridge_supervises_jsonl_prompt_approval_resume_and_shutdown() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("mock_zenpi.sh");
    std::fs::write(
        &script,
        r#"#!/bin/sh
echo '{"type":"status","status":"running","sequence":1,"summary":"booted"}'
while IFS= read -r line; do
  case "$line" in
    *'"type":"prompt"'*)
      echo '{"type":"approval_request","id":"ap-1","sequence":2,"summary":"approve test"}'
      ;;
    *'"type":"approve"'*)
      echo '{"type":"approval_resolved","id":"ap-1","sequence":3,"summary":"approved"}'
      ;;
    *'"type":"resume"'*)
      echo '{"type":"status","status":"idle","sequence":4,"summary":"resumed"}'
      ;;
    *'"type":"shutdown"'*)
      echo '{"type":"status","status":"green","sequence":5,"summary":"bye"}'
      exit 0
      ;;
  esac
done
"#,
    )
    .unwrap();
    let mut perms = std::fs::metadata(&script).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&script, perms).unwrap();

    let reg = SynergyRegistry::new();
    let bridge = ZenpiBridge::new(reg.clone(), Some(script));
    let session = dir.path().join("sess.jsonl");
    let dto = bridge
        .spawn_local("ag-1".into(), "Mock Zenpi".into(), dir.path().to_path_buf(), session)
        .expect("spawn");
    assert_eq!(dto.id, "ag-1");

    bridge.send_prompt("ag-1", "hello").expect("prompt");
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut saw_approval = false;
    while Instant::now() < deadline {
        let list = bridge.sync_registry();
        if list.iter().any(|a| a.status == AgentStatus::WaitingApproval) {
            saw_approval = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(saw_approval, "bridge should observe waiting_approval");

    bridge.resolve_approval("ag-1", "ap-1", true).expect("approve");
    let seq = bridge.last_sequence("ag-1").unwrap_or(0);
    bridge.resume_from("ag-1", seq.saturating_add(1)).expect("resume");

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut saw_resumed = false;
    while Instant::now() < deadline {
        let list = bridge.sync_registry();
        if list.iter().any(|a| a.summary.contains("resumed") && bridge.last_sequence("ag-1") == Some(4)) {
            saw_resumed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(saw_resumed, "bridge should observe resumed sequence 4");

    bridge.shutdown_worker("ag-1");
    assert!(reg.snapshot(None).agents.is_empty());
}
