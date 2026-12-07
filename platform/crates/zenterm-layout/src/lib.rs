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
mod bento;
mod error;
mod geometry;
mod grid;
mod node;
mod state;
mod types;

#[cfg(test)]
mod tests;

pub use action::LayoutAction;
pub use bento::{Divider, PLACE_MAX_COLUMNS, snap};
pub use error::LayoutError;
pub use grid::{
    GridOptions, GridPlan, LayoutSnapshot, MAX_GRID_BLOCKS, SnapshotKind, SnapshotNode, optimize_grid_dims,
};
pub use node::LayoutNode;
pub use state::{LayoutState, replay};
pub use types::{Axis, Direction, DropZone, MAX_RATIO, MIN_RATIO, NodeId, Rect};
pub use zenterm_view_api::BlockId;
