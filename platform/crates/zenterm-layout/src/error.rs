//! Errors returned by layout actions and (de)serialization.
use crate::{BlockId, NodeId};

/// Why a layout action or a persisted layout was rejected.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum LayoutError {
    /// The block is not part of the layout.
    #[error("unknown block {0}")]
    UnknownBlock(BlockId),
    /// The block is already part of the layout (tree or ephemeral overlay).
    #[error("duplicate block {0}")]
    DuplicateBlock(BlockId),
    /// No node with this id exists.
    #[error("unknown node {0}")]
    UnknownNode(NodeId),
    /// The node exists but is a leaf, so it has no ratio.
    #[error("node {0} is not a split")]
    NotASplit(NodeId),
    /// A ratio was NaN or infinite.
    #[error("invalid ratio {0}")]
    InvalidRatio(f32),
    /// A move targeted the dragged block itself.
    #[error("cannot move block {0} onto itself")]
    SameBlock(BlockId),
    /// `PromoteEphemeral` without an ephemeral block.
    #[error("no ephemeral block")]
    NoEphemeral,
    /// Directional focus with nothing focused.
    #[error("no focused block")]
    NoFocus,
    /// Removing the only tree block; the caller closes the tab instead.
    #[error("cannot remove {0}: it is the last block (close the tab instead)")]
    LastBlock(BlockId),
    /// A structural invariant does not hold (see [`crate::LayoutState::validate`]).
    #[error("invalid layout: {0}")]
    Invalid(String),
    /// The JSON value is not a layout.
    #[error("malformed layout json: {0}")]
    Json(String),
}
