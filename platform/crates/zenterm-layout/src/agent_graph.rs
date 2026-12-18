//! Project agent-relation graph ingestion & deterministic Sugiyama layered DAG solver
//! (`C-ZT-V180-ZENPI-SYNERGY-SPEC` §3.2).
//!
//! Pure computation + bounded read-only file discovery — `#![forbid(unsafe_code)]`, zero UI deps.
//!
//! Visual partition contract:
//! * Isolated agents (`deg == 0`, no incident edges) -> `independent_cards` (rendered as clean
//!   standalone Bento cards with zero wasted graph whitespace).
//! * Connected components (`|V| >= 2`) -> `dag_clusters`, laid out by iterative cycle-safe
//!   longest-path layering + barycenter crossing reduction + deterministic `(x, y)` coordinates
//!   and orthogonal/Bezier edge waypoints.

use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use thiserror::Error;
pub use zenterm_view_api::{
    AGENT_GRAPH_SCHEMA_VERSION, AgentEdgeDto, AgentEdgeKind, AgentGraphSnapshot, AgentKind, AgentNodeDto,
    AgentRuntimeMode, AgentStatus,
};

/// Maximum JSON document size read from `.zenpi/dag.json` or `blueprints/stack_ir.json`.
pub const MAX_AGENT_GRAPH_BYTES: usize = 1024 * 1024;
/// Maximum nodes retained in a merged graph snapshot.
pub const MAX_GRAPH_NODES: usize = 1024;
/// Maximum edges retained in a merged graph snapshot.
pub const MAX_GRAPH_EDGES: usize = 4096;

/// Canonical logical geometry constants for layered DAG rendering.
pub const DAG_CARD_W: f32 = 220.0;
pub const DAG_CARD_H: f32 = 74.0;
pub const DAG_NODE_GAP_X: f32 = 28.0;
pub const DAG_RANK_GAP_Y: f32 = 54.0;
pub const DAG_CLUSTER_PAD: f32 = 16.0;

/// Errors when parsing external graph snapshots fail-closed.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum AgentGraphError {
    #[error("agent graph exceeds max size ({len} > {max} bytes)")]
    Oversize { len: usize, max: usize },
    #[error("unsupported agent graph schema_version {found} (expected {expected})")]
    SchemaVersion { found: u32, expected: u32 },
    #[error("agent graph JSON error: {0}")]
    Json(String),
}

/// Positioned node inside a connected DAG cluster.
#[derive(Clone, Debug, PartialEq)]
pub struct DagNodeLayout {
    pub agent: AgentNodeDto,
    pub rank: usize,
    pub order: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Positioned directed edge inside a connected DAG cluster.
#[derive(Clone, Debug, PartialEq)]
pub struct DagEdgeLayout {
    pub edge: AgentEdgeDto,
    /// `true` when the edge breaks a cycle and points upward/sideways.
    pub is_back_edge: bool,
    /// Polyline waypoints from source bottom-center to target top-center.
    pub points: Vec<(f32, f32)>,
}

/// One connected component (`|V| >= 2`) laid out via Sugiyama layering.
#[derive(Clone, Debug, PartialEq)]
pub struct DagClusterLayout {
    pub cluster_id: String,
    pub nodes: Vec<DagNodeLayout>,
    pub edges: Vec<DagEdgeLayout>,
    pub width: f32,
    pub height: f32,
    pub ranks: usize,
    pub has_cycle: bool,
}

/// Partitioned topology ready for GPUI (`CHR-023`), CLI (`TRM-016`), or TUI (`ZPT-003`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartitionedAgentGraph {
    pub project_root: String,
    pub generated_ms: u64,
    /// Isolated nodes (`deg == 0`) rendered as standalone Bento cards.
    pub independent_cards: Vec<AgentNodeDto>,
    /// Connected components (`|V| >= 2`) rendered as layered DAGs.
    pub dag_clusters: Vec<DagClusterLayout>,
}

/// Partition `snapshot` into standalone cards vs deterministic layered Sugiyama DAG clusters.
pub fn partition_agent_graph(snapshot: &AgentGraphSnapshot) -> PartitionedAgentGraph {
    let mut node_map: BTreeMap<&str, &AgentNodeDto> = BTreeMap::new();
    for a in snapshot.agents.iter().take(MAX_GRAPH_NODES) {
        if !a.id.is_empty() {
            node_map.entry(a.id.as_str()).or_insert(a);
        }
    }

    // Deduplicate valid edges whose endpoints both exist and drop self-loops for clustering.
    let mut seen_edges = BTreeSet::new();
    let mut edges: Vec<&AgentEdgeDto> = Vec::new();
    let mut undir: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for id in node_map.keys() {
        undir.entry(*id).or_default();
    }
    for e in snapshot.edges.iter().take(MAX_GRAPH_EDGES) {
        if e.from == e.to || !node_map.contains_key(e.from.as_str()) || !node_map.contains_key(e.to.as_str())
        {
            continue;
        }
        let key = (e.from.as_str(), e.to.as_str(), e.kind);
        if seen_edges.insert(key) {
            edges.push(e);
            undir.entry(e.from.as_str()).or_default().insert(e.to.as_str());
            undir.entry(e.to.as_str()).or_default().insert(e.from.as_str());
        }
    }

    // Find connected components deterministically.
    let mut visited = BTreeSet::new();
    let mut independent_cards = Vec::new();
    let mut dag_clusters = Vec::new();

    for &start in node_map.keys() {
        if !visited.insert(start) {
            continue;
        }
        let mut comp = vec![start];
        let mut q = VecDeque::from([start]);
        while let Some(u) = q.pop_front() {
            if let Some(nbrs) = undir.get(u) {
                for &v in nbrs {
                    if visited.insert(v) {
                        comp.push(v);
                        q.push_back(v);
                    }
                }
            }
        }
        comp.sort_unstable();
        if comp.len() == 1 {
            independent_cards.push(node_map[comp[0]].clone());
        } else {
            let comp_set: BTreeSet<&str> = comp.iter().copied().collect();
            let comp_edges: Vec<&AgentEdgeDto> = edges
                .iter()
                .copied()
                .filter(|e| comp_set.contains(e.from.as_str()) && comp_set.contains(e.to.as_str()))
                .collect();
            dag_clusters.push(layout_sugiyama_cluster(&comp, &node_map, &comp_edges));
        }
    }

    // Sort standalone cards: attention desc, urgency rank asc, label, id.
    independent_cards.sort_by(|a, b| {
        b.attention
            .cmp(&a.attention)
            .then_with(|| a.status.urgency_rank().cmp(&b.status.urgency_rank()))
            .then_with(|| a.label.cmp(&b.label))
            .then_with(|| a.id.cmp(&b.id))
    });
    dag_clusters.sort_by(|a, b| a.cluster_id.cmp(&b.cluster_id));

    PartitionedAgentGraph {
        project_root: snapshot.project_root.clone(),
        generated_ms: snapshot.generated_ms,
        independent_cards,
        dag_clusters,
    }
}

/// Deterministic cycle-safe Sugiyama layered layout for one connected component.
fn layout_sugiyama_cluster(
    comp: &[&str],
    node_map: &BTreeMap<&str, &AgentNodeDto>,
    comp_edges: &[&AgentEdgeDto],
) -> DagClusterLayout {
    let mut adj: BTreeMap<&str, Vec<&str>> = comp.iter().map(|&id| (id, Vec::new())).collect();
    let mut indeg: BTreeMap<&str, usize> = comp.iter().map(|&id| (id, 0)).collect();
    for e in comp_edges {
        adj.entry(e.from.as_str()).or_default().push(e.to.as_str());
        *indeg.entry(e.to.as_str()).or_default() += 1;
    }
    for nbrs in adj.values_mut() {
        nbrs.sort_unstable();
        nbrs.dedup();
    }

    // Kahn topological ordering with cycle-breaking fallback (pick lowest-id unplaced node).
    let mut topo: Vec<&str> = Vec::with_capacity(comp.len());
    let mut placed: BTreeSet<&str> = BTreeSet::new();
    let mut indeg_work = indeg.clone();
    while topo.len() < comp.len() {
        let next = comp
            .iter()
            .copied()
            .find(|id| !placed.contains(id) && indeg_work.get(id).copied().unwrap_or(0) == 0)
            .or_else(|| comp.iter().copied().find(|id| !placed.contains(id)));
        let Some(u) = next else { break };
        placed.insert(u);
        topo.push(u);
        for &v in adj.get(u).map(Vec::as_slice).unwrap_or(&[]) {
            if let Some(d) = indeg_work.get_mut(v) {
                *d = d.saturating_sub(1);
            }
        }
    }

    let topo_idx: BTreeMap<&str, usize> = topo.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    let mut has_cycle = false;
    let mut fwd_adj: BTreeMap<&str, Vec<&str>> = comp.iter().map(|&id| (id, Vec::new())).collect();
    let mut fwd_rev: BTreeMap<&str, Vec<&str>> = comp.iter().map(|&id| (id, Vec::new())).collect();
    let mut back_edges: BTreeSet<(&str, &str)> = BTreeSet::new();

    for e in comp_edges {
        let u = e.from.as_str();
        let v = e.to.as_str();
        if topo_idx[u] >= topo_idx[v] {
            has_cycle = true;
            back_edges.insert((u, v));
        } else {
            fwd_adj.entry(u).or_default().push(v);
            fwd_rev.entry(v).or_default().push(u);
        }
    }

    // Longest-path rank assignment along the acyclic forward subgraph.
    let mut rank_of: BTreeMap<&str, usize> = comp.iter().map(|&id| (id, 0)).collect();
    for &u in &topo {
        let ru = rank_of[u];
        for &v in fwd_adj.get(u).map(Vec::as_slice).unwrap_or(&[]) {
            let rv = rank_of.entry(v).or_insert(0);
            if ru + 1 > *rv {
                *rv = ru + 1;
            }
        }
    }
    let max_rank = rank_of.values().copied().max().unwrap_or(0);
    let mut layers: Vec<Vec<&str>> = vec![Vec::new(); max_rank + 1];
    for &id in comp {
        layers[rank_of[id]].push(id);
    }
    for layer in &mut layers {
        layer.sort_unstable();
    }

    // Barycenter crossing minimization (4 alternating sweeps).
    for sweep in 0..4 {
        if sweep % 2 == 0 {
            for r in 1..layers.len() {
                let prev_pos: BTreeMap<&str, usize> =
                    layers[r - 1].iter().enumerate().map(|(i, &id)| (id, i)).collect();
                layers[r].sort_by(|a, b| {
                    let ba = barycenter(fwd_rev.get(a).map(Vec::as_slice).unwrap_or(&[]), &prev_pos);
                    let bb = barycenter(fwd_rev.get(b).map(Vec::as_slice).unwrap_or(&[]), &prev_pos);
                    ba.total_cmp(&bb).then_with(|| a.cmp(b))
                });
            }
        } else {
            for r in (0..layers.len().saturating_sub(1)).rev() {
                let next_pos: BTreeMap<&str, usize> =
                    layers[r + 1].iter().enumerate().map(|(i, &id)| (id, i)).collect();
                layers[r].sort_by(|a, b| {
                    let ba = barycenter(fwd_adj.get(a).map(Vec::as_slice).unwrap_or(&[]), &next_pos);
                    let bb = barycenter(fwd_adj.get(b).map(Vec::as_slice).unwrap_or(&[]), &next_pos);
                    ba.total_cmp(&bb).then_with(|| a.cmp(b))
                });
            }
        }
    }

    let max_cols = layers.iter().map(Vec::len).max().unwrap_or(1);
    let width = DAG_CLUSTER_PAD * 2.0
        + max_cols as f32 * DAG_CARD_W
        + max_cols.saturating_sub(1) as f32 * DAG_NODE_GAP_X;
    let height = DAG_CLUSTER_PAD * 2.0
        + layers.len() as f32 * DAG_CARD_H
        + layers.len().saturating_sub(1) as f32 * DAG_RANK_GAP_Y;

    let mut nodes = Vec::with_capacity(comp.len());
    let mut node_rect: BTreeMap<&str, (f32, f32)> = BTreeMap::new();
    for (r, layer) in layers.iter().enumerate() {
        let row_w = layer.len() as f32 * DAG_CARD_W + layer.len().saturating_sub(1) as f32 * DAG_NODE_GAP_X;
        let x0 = (width - row_w) * 0.5;
        let y = DAG_CLUSTER_PAD + r as f32 * (DAG_CARD_H + DAG_RANK_GAP_Y);
        for (ord, &id) in layer.iter().enumerate() {
            let x = x0 + ord as f32 * (DAG_CARD_W + DAG_NODE_GAP_X);
            node_rect.insert(id, (x, y));
            nodes.push(DagNodeLayout {
                agent: node_map[id].clone(),
                rank: r,
                order: ord,
                x,
                y,
                w: DAG_CARD_W,
                h: DAG_CARD_H,
            });
        }
    }

    let mut edges = Vec::with_capacity(comp_edges.len());
    for e in comp_edges {
        let (sx, sy) = node_rect[e.from.as_str()];
        let (tx, ty) = node_rect[e.to.as_str()];
        let is_back_edge = back_edges.contains(&(e.from.as_str(), e.to.as_str()));
        let points = if is_back_edge {
            let gutter_x = (sx.max(tx) + DAG_CARD_W + 18.0).min(width - 4.0);
            vec![
                (sx + DAG_CARD_W, sy + DAG_CARD_H * 0.5),
                (gutter_x, sy + DAG_CARD_H * 0.5),
                (gutter_x, ty + DAG_CARD_H * 0.5),
                (tx + DAG_CARD_W, ty + DAG_CARD_H * 0.5),
            ]
        } else {
            let p0 = (sx + DAG_CARD_W * 0.5, sy + DAG_CARD_H);
            let p3 = (tx + DAG_CARD_W * 0.5, ty);
            let mid_y = (p0.1 + p3.1) * 0.5;
            vec![p0, (p0.0, mid_y), (p3.0, mid_y), p3]
        };
        edges.push(DagEdgeLayout {
            edge: (*e).clone(),
            is_back_edge,
            points,
        });
    }

    DagClusterLayout {
        cluster_id: comp[0].to_owned(),
        nodes,
        edges,
        width,
        height,
        ranks: layers.len(),
        has_cycle,
    }
}

fn barycenter(neighbors: &[&str], pos: &BTreeMap<&str, usize>) -> f32 {
    let mut sum = 0.0_f32;
    let mut count = 0usize;
    for n in neighbors {
        if let Some(&p) = pos.get(n) {
            sum += p as f32;
            count += 1;
        }
    }
    if count == 0 { f32::MAX } else { sum / count as f32 }
}

/// Fail-closed decode of an [`AgentGraphSnapshot`] v1 document.
pub fn parse_agent_graph_bytes(bytes: &[u8]) -> Result<AgentGraphSnapshot, AgentGraphError> {
    if bytes.len() > MAX_AGENT_GRAPH_BYTES {
        return Err(AgentGraphError::Oversize {
            len: bytes.len(),
            max: MAX_AGENT_GRAPH_BYTES,
        });
    }
    let snap: AgentGraphSnapshot =
        serde_json::from_slice(bytes).map_err(|e| AgentGraphError::Json(e.to_string()))?;
    if snap.schema_version != AGENT_GRAPH_SCHEMA_VERSION {
        return Err(AgentGraphError::SchemaVersion {
            found: snap.schema_version,
            expected: AGENT_GRAPH_SCHEMA_VERSION,
        });
    }
    Ok(snap)
}

#[derive(Deserialize)]
struct RawZenpiDagStore {
    #[serde(default)]
    nodes: BTreeMap<String, RawZenpiDagNode>,
    #[serde(default)]
    messages: Vec<RawZenpiDagMessage>,
}

#[derive(Deserialize)]
struct RawZenpiDagNode {
    #[serde(default)]
    id: String,
    #[serde(default)]
    parent: Option<String>,
    #[serde(default)]
    children: Vec<String>,
    #[serde(default)]
    status: String,
    #[serde(default)]
    worker: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    worker_heartbeat_ms: u64,
}

#[derive(Deserialize)]
struct RawZenpiDagMessage {
    from: String,
    to: String,
    #[serde(default)]
    claimed_by: Option<String>,
}

/// Read-only ingest of `zenpi`'s `<project>/.zenpi/dag.json` into [`AgentGraphSnapshot`] v1.
pub fn ingest_zenpi_dag_json(
    bytes: &[u8],
    project_root: &str,
) -> Result<AgentGraphSnapshot, AgentGraphError> {
    if bytes.len() > MAX_AGENT_GRAPH_BYTES {
        return Err(AgentGraphError::Oversize {
            len: bytes.len(),
            max: MAX_AGENT_GRAPH_BYTES,
        });
    }
    let raw: RawZenpiDagStore =
        serde_json::from_slice(bytes).map_err(|e| AgentGraphError::Json(e.to_string()))?;
    let mut agents = Vec::with_capacity(raw.nodes.len());
    let mut edges = Vec::new();
    let mut seen_spawn = BTreeSet::new();

    for (key, n) in raw.nodes.iter().take(MAX_GRAPH_NODES) {
        let id = if n.id.is_empty() {
            key.clone()
        } else {
            n.id.clone()
        };
        let status = match n.status.as_str() {
            "green" => AgentStatus::Green,
            "red" => AgentStatus::Red,
            "waiting_approval" => AgentStatus::WaitingApproval,
            "disconnected" => AgentStatus::Disconnected,
            _ if n.worker.is_some() => AgentStatus::Running,
            _ => AgentStatus::Idle,
        };
        agents.push(AgentNodeDto {
            id: id.clone(),
            label: n.worker.clone().unwrap_or_else(|| id.clone()),
            kind: AgentKind::ZenpiHeadless,
            runtime_mode: AgentRuntimeMode::Headless,
            host: "local".into(),
            cwd: project_root.to_owned(),
            worktree: "main".into(),
            status,
            summary: n.summary.clone().unwrap_or_default(),
            attention: u32::from(matches!(status, AgentStatus::Red | AgentStatus::WaitingApproval)),
            heartbeat_ms: n.worker_heartbeat_ms,
            session_ref: n.worker.clone(),
            block_id: None,
        });
        if let Some(parent) = &n.parent
            && !parent.is_empty()
            && seen_spawn.insert((parent.clone(), id.clone()))
        {
            edges.push(AgentEdgeDto {
                from: parent.clone(),
                to: id.clone(),
                kind: AgentEdgeKind::Spawn,
                label: String::new(),
                pending_messages: 0,
            });
        }
        for child in &n.children {
            if !child.is_empty() && seen_spawn.insert((id.clone(), child.clone())) {
                edges.push(AgentEdgeDto {
                    from: id.clone(),
                    to: child.clone(),
                    kind: AgentEdgeKind::Spawn,
                    label: String::new(),
                    pending_messages: 0,
                });
            }
        }
    }

    let mut handoff_counts: BTreeMap<(String, String), u32> = BTreeMap::new();
    for m in &raw.messages {
        if m.from.is_empty() || m.to.is_empty() || m.from == m.to {
            continue;
        }
        let pending = u32::from(m.claimed_by.is_none());
        let entry = handoff_counts.entry((m.from.clone(), m.to.clone())).or_insert(0);
        *entry = entry.saturating_add(pending);
    }
    for ((from, to), pending) in handoff_counts {
        edges.push(AgentEdgeDto {
            from,
            to,
            kind: AgentEdgeKind::Handoff,
            label: if pending > 0 {
                format!("{pending} msg")
            } else {
                String::new()
            },
            pending_messages: pending,
        });
    }

    Ok(AgentGraphSnapshot {
        schema_version: AGENT_GRAPH_SCHEMA_VERSION,
        project_root: project_root.to_owned(),
        generated_ms: 0,
        agents,
        edges,
    })
}

#[derive(Deserialize)]
struct RawStackIr {
    #[serde(default)]
    nodes: Vec<RawStackIrNode>,
    #[serde(default)]
    edges: Vec<RawStackIrEdge>,
}

#[derive(Deserialize)]
struct RawStackIrNode {
    blueprint_id: String,
    item_id: String,
    #[serde(default)]
    state: String,
}

#[derive(Deserialize)]
struct RawStackIrEdge {
    from: String,
    to: String,
}

/// Read-only ingest of `b3ehive` `blueprints/stack_ir.json` `depends_on` edges for active items.
pub fn ingest_stack_ir_edges(
    bytes: &[u8],
    known_agent_ids: &BTreeSet<String>,
) -> Result<Vec<AgentEdgeDto>, AgentGraphError> {
    if bytes.len() > MAX_AGENT_GRAPH_BYTES {
        return Err(AgentGraphError::Oversize {
            len: bytes.len(),
            max: MAX_AGENT_GRAPH_BYTES,
        });
    }
    let ir: RawStackIr = serde_json::from_slice(bytes).map_err(|e| AgentGraphError::Json(e.to_string()))?;
    let mut item_to_key: BTreeMap<String, String> = BTreeMap::new();
    for n in ir.nodes {
        let fq = format!("{}#{}", n.blueprint_id, n.item_id);
        if known_agent_ids.contains(&fq) {
            item_to_key.insert(fq.clone(), fq);
        } else if known_agent_ids.contains(&n.item_id) {
            item_to_key.insert(fq, n.item_id);
        } else if n.state == "submitted" && known_agent_ids.contains(&n.blueprint_id) {
            item_to_key.insert(fq, n.blueprint_id);
        }
    }
    let mut out = Vec::new();
    for e in ir.edges {
        if let (Some(u), Some(v)) = (item_to_key.get(&e.from), item_to_key.get(&e.to))
            && u != v
        {
            out.push(AgentEdgeDto {
                from: u.clone(),
                to: v.clone(),
                kind: AgentEdgeKind::DependsOn,
                label: e.to.split('#').next_back().unwrap_or_default().to_owned(),
                pending_messages: 0,
            });
        }
    }
    Ok(out)
}

/// Merge multiple [`AgentGraphSnapshot`] sources deterministically, deduping nodes and edges.
pub fn merge_agent_snapshots(
    project_root: &str,
    generated_ms: u64,
    sources: &[AgentGraphSnapshot],
) -> AgentGraphSnapshot {
    let mut agents: BTreeMap<String, AgentNodeDto> = BTreeMap::new();
    let mut edges: BTreeMap<(String, String, AgentEdgeKind), AgentEdgeDto> = BTreeMap::new();

    for src in sources {
        for a in &src.agents {
            if agents.len() >= MAX_GRAPH_NODES && !agents.contains_key(&a.id) {
                break;
            }
            agents
                .entry(a.id.clone())
                .and_modify(|prev| {
                    if a.heartbeat_ms > prev.heartbeat_ms
                        || (a.heartbeat_ms == prev.heartbeat_ms
                            && a.block_id.is_some()
                            && prev.block_id.is_none())
                    {
                        *prev = a.clone();
                    }
                })
                .or_insert_with(|| a.clone());
        }
        for e in &src.edges {
            if edges.len() >= MAX_GRAPH_EDGES {
                break;
            }
            let key = (e.from.clone(), e.to.clone(), e.kind);
            edges
                .entry(key)
                .and_modify(|prev| {
                    prev.pending_messages = prev.pending_messages.max(e.pending_messages);
                    if prev.label.is_empty() && !e.label.is_empty() {
                        prev.label = e.label.clone();
                    }
                })
                .or_insert_with(|| e.clone());
        }
    }

    AgentGraphSnapshot {
        schema_version: AGENT_GRAPH_SCHEMA_VERSION,
        project_root: project_root.to_owned(),
        generated_ms,
        agents: agents.into_values().collect(),
        edges: edges.into_values().collect(),
    }
}

/// Discover and merge read-only project agent graph state from `<project_root>/.zenpi/dag.json`
/// and `<project_root>/blueprints/stack_ir.json`, combined with live runtime agents/edges.
pub fn discover_project_agent_graph(
    project_root: &Path,
    generated_ms: u64,
    runtime_agents: Vec<AgentNodeDto>,
    runtime_edges: Vec<AgentEdgeDto>,
) -> AgentGraphSnapshot {
    let root_str = project_root.display().to_string();
    let mut sources = Vec::new();
    sources.push(AgentGraphSnapshot {
        schema_version: AGENT_GRAPH_SCHEMA_VERSION,
        project_root: root_str.clone(),
        generated_ms,
        agents: runtime_agents,
        edges: runtime_edges,
    });

    let dag_path = project_root.join(".zenpi").join("dag.json");
    if let Some(bytes) = read_bounded_file(&dag_path)
        && let Ok(snap) = ingest_zenpi_dag_json(&bytes, &root_str)
    {
        sources.push(snap);
    }

    let mut merged = merge_agent_snapshots(&root_str, generated_ms, &sources);
    let known: BTreeSet<String> = merged.agents.iter().map(|a| a.id.clone()).collect();
    let ir_path = project_root.join("blueprints").join("stack_ir.json");
    if !known.is_empty()
        && let Some(bytes) = read_bounded_file(&ir_path)
        && let Ok(ir_edges) = ingest_stack_ir_edges(&bytes, &known)
    {
        merged.edges.extend(ir_edges);
        merged = merge_agent_snapshots(&root_str, generated_ms, &[merged]);
    }
    merged
}

fn read_bounded_file(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_AGENT_GRAPH_BYTES as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_AGENT_GRAPH_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_AGENT_GRAPH_BYTES).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str, status: AgentStatus, attention: u32) -> AgentNodeDto {
        AgentNodeDto {
            id: id.into(),
            label: id.into(),
            status,
            attention,
            ..Default::default()
        }
    }

    #[test]
    fn partitions_isolated_cards_and_sugiyama_dag_deterministically() {
        let snap = AgentGraphSnapshot {
            schema_version: AGENT_GRAPH_SCHEMA_VERSION,
            project_root: "/proj".into(),
            generated_ms: 100,
            agents: vec![
                agent("solo-a", AgentStatus::Running, 0),
                agent("solo-b", AgentStatus::WaitingApproval, 2),
                agent("root", AgentStatus::Running, 0),
                agent("child-1", AgentStatus::Green, 0),
                agent("child-2", AgentStatus::Running, 0),
                agent("leaf", AgentStatus::Idle, 0),
            ],
            edges: vec![
                AgentEdgeDto {
                    from: "root".into(),
                    to: "child-1".into(),
                    kind: AgentEdgeKind::Spawn,
                    ..Default::default()
                },
                AgentEdgeDto {
                    from: "root".into(),
                    to: "child-2".into(),
                    kind: AgentEdgeKind::Spawn,
                    ..Default::default()
                },
                AgentEdgeDto {
                    from: "child-1".into(),
                    to: "leaf".into(),
                    kind: AgentEdgeKind::DependsOn,
                    ..Default::default()
                },
                AgentEdgeDto {
                    from: "child-2".into(),
                    to: "leaf".into(),
                    kind: AgentEdgeKind::Handoff,
                    pending_messages: 3,
                    label: "3 msg".into(),
                },
            ],
        };
        let p = partition_agent_graph(&snap);
        assert_eq!(p.independent_cards.len(), 2);
        // Attention-first ordering.
        assert_eq!(p.independent_cards[0].id, "solo-b");
        assert_eq!(p.independent_cards[1].id, "solo-a");
        assert_eq!(p.dag_clusters.len(), 1);
        let c = &p.dag_clusters[0];
        assert_eq!(c.ranks, 3);
        assert!(!c.has_cycle);
        let rank_of = |id: &str| c.nodes.iter().find(|n| n.agent.id == id).unwrap().rank;
        assert_eq!(rank_of("root"), 0);
        assert_eq!(rank_of("child-1"), 1);
        assert_eq!(rank_of("child-2"), 1);
        assert_eq!(rank_of("leaf"), 2);
        assert_eq!(c.edges.len(), 4);
    }

    #[test]
    fn cyclic_graph_terminates_and_marks_back_edge() {
        let snap = AgentGraphSnapshot {
            schema_version: AGENT_GRAPH_SCHEMA_VERSION,
            agents: vec![
                agent("a", AgentStatus::Running, 0),
                agent("b", AgentStatus::Running, 0),
            ],
            edges: vec![
                AgentEdgeDto {
                    from: "a".into(),
                    to: "b".into(),
                    kind: AgentEdgeKind::Handoff,
                    ..Default::default()
                },
                AgentEdgeDto {
                    from: "b".into(),
                    to: "a".into(),
                    kind: AgentEdgeKind::Handoff,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let p = partition_agent_graph(&snap);
        assert_eq!(p.dag_clusters.len(), 1);
        assert!(p.dag_clusters[0].has_cycle);
        assert!(p.dag_clusters[0].edges.iter().any(|e| e.is_back_edge));
    }

    #[test]
    fn ingests_zenpi_dag_store_json_and_pending_messages() {
        let raw = br#"{
          "nodes": {
            "master": { "id": "master", "children": ["w1"], "status": "open", "worker": "m-1", "summary": "coord", "worker_heartbeat_ms": 50 },
            "w1": { "id": "w1", "parent": "master", "status": "green", "summary": "done" },
            "solo": { "id": "solo", "status": "red", "summary": "blocked" }
          },
          "messages": [
            { "from": "master", "to": "w1" },
            { "from": "master", "to": "w1", "claimed_by": "w1" }
          ]
        }"#;
        let snap = ingest_zenpi_dag_json(raw, "/repo").expect("ingest");
        let p = partition_agent_graph(&snap);
        assert_eq!(p.independent_cards.len(), 1);
        assert_eq!(p.independent_cards[0].id, "solo");
        assert_eq!(p.independent_cards[0].status, AgentStatus::Red);
        assert_eq!(p.dag_clusters.len(), 1);
        assert_eq!(p.dag_clusters[0].edges.len(), 2); // 1 spawn + 1 handoff
        let handoff = p.dag_clusters[0]
            .edges
            .iter()
            .find(|e| e.edge.kind == AgentEdgeKind::Handoff)
            .unwrap();
        assert_eq!(handoff.edge.pending_messages, 1);
    }

    #[test]
    fn merge_keeps_live_runtime_entry_over_file_entry_on_equal_heartbeat() {
        let mut live = agent("ag-1", AgentStatus::Running, 0);
        live.heartbeat_ms = 42;
        live.block_id = Some("blk-live".into());
        let mut file = agent("ag-1", AgentStatus::Idle, 0);
        file.heartbeat_ms = 42;
        file.block_id = None;
        let merged = merge_agent_snapshots(
            "/repo",
            100,
            &[
                AgentGraphSnapshot {
                    agents: vec![live],
                    ..Default::default()
                },
                AgentGraphSnapshot {
                    agents: vec![file],
                    ..Default::default()
                },
            ],
        );
        assert_eq!(merged.agents[0].block_id.as_deref(), Some("blk-live"));
    }

    #[test]
    fn ingests_zenpi_dag_node_without_explicit_id_field() {
        let raw = br#"{ "nodes": { "solo": { "status": "running", "summary": "ok" } }, "messages": [] }"#;
        let snap = ingest_zenpi_dag_json(raw, "/repo").expect("ingest missing id");
        assert_eq!(snap.agents.len(), 1);
        assert_eq!(snap.agents[0].id, "solo");
    }
}
