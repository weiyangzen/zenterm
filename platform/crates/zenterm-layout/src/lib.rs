//! `zenterm-layout` — the deterministic tiling engine shared by every leaf.
//!
//! A tab's panes are arranged as a binary split tree ([`LayoutNode`]). All
//! mutations go through [`LayoutAction`] and [`LayoutState::apply`], which is
//! atomic: on error the state is left untouched. Replaying the same action list
//! with [`replay`] always yields the same state.
//!
//! Beyond the tree the state carries:
//! * an MRU focus stack (`focus_stack[0]` is the focused block),
//! * an optional magnified block (fills the bounds, `Cmd+M`),
//! * an optional ephemeral block, an overlay that is not part of the tree until
//!   it is promoted with [`LayoutAction::PromoteEphemeral`].
//!
//! Bento-box sizing ([`LayoutAction::Balance`], [`LayoutState::dividers`],
//! [`LayoutState::ratio_at`], [`LayoutState::snap_lines`]) keeps every size a ratio, so a
//! window resize rescales all panes proportionally.
//!
//! Geometry ([`LayoutState::compute_rects`], [`LayoutState::drop_target`]) is
//! pure arithmetic over a caller-supplied [`Rect`]; the crate has no UI
//! dependency.
#![forbid(unsafe_code)]

mod action;
mod agent_graph;
mod bento;
mod error;
mod geometry;
mod grid;
mod node;
mod preset;
mod state;
mod types;

#[cfg(test)]
mod tests;

pub use action::LayoutAction;
pub use agent_graph::{
    AGENT_GRAPH_SCHEMA_VERSION, AgentEdgeDto, AgentEdgeKind, AgentGraphError, AgentGraphSnapshot, AgentKind,
    AgentNodeDto, AgentRuntimeMode, AgentStatus, DAG_CARD_H, DAG_CARD_W, DAG_CLUSTER_PAD, DAG_NODE_GAP_X,
    DAG_RANK_GAP_Y, DagClusterLayout, DagEdgeLayout, DagNodeLayout, MAX_AGENT_GRAPH_BYTES, MAX_GRAPH_EDGES,
    MAX_GRAPH_NODES, PartitionedAgentGraph, discover_project_agent_graph, ingest_stack_ir_edges,
    ingest_zenpi_dag_json, merge_agent_snapshots, parse_agent_graph_bytes, partition_agent_graph,
};
pub use bento::{Divider, PLACE_MAX_COLUMNS, snap};
pub use error::LayoutError;
pub use grid::{
    GridOptions, GridPlan, LayoutSnapshot, MAX_GRID_BLOCKS, SnapshotKind, SnapshotNode, optimize_grid_dims,
};
pub use node::LayoutNode;
pub use preset::{
    BENTO_LAYOUT_SCHEMA_VERSION, BentoLayoutSpec, DashboardFilter, DashboardLayoutSpec, FreeformLayoutSpec,
    FreeformNodeSpec, MAX_BENTO_SPEC_BYTES, PRESET_COMPACT_WIDTH, PRESET_STANDARD_WIDTH, PRESET_WIDE_WIDTH,
    PageViewMode, PresetBreakpoint, PresetColumn, PresetError, PresetGeometry, PresetKind, PresetLayoutSpec,
    PresetRatios, PresetRect, PresetSlotSpec, RowWeights, SlotAssignment, compute_preset_rects,
    map_blocks_to_preset, preset_slots,
};
pub use state::{LayoutState, replay};
pub use types::{Axis, Direction, DropZone, MAX_RATIO, MIN_RATIO, NodeId, Rect};
pub use zenterm_view_api::BlockId;
