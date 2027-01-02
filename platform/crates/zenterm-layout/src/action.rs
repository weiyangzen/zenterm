//! The closed set of layout mutations.
use crate::{BlockId, Direction, DropZone, NodeId};
use serde::{Deserialize, Serialize};

/// A layout mutation, applied with [`crate::LayoutState::apply`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum LayoutAction {
    /// Split `target` (default: the focused block) and put `block` on side
    /// `dir`. Into an empty layout, `block` becomes the root. The new block is
    /// focused.
    Insert {
        block: BlockId,
        target: Option<BlockId>,
        dir: Direction,
    },
    /// Remove a block (tree leaf or the ephemeral overlay); its parent split
    /// collapses into the sibling. If it was focused, the next MRU entry is.
    /// The last tree block cannot be removed ([`crate::LayoutError::LastBlock`]).
    Remove { block: BlockId },
    /// Focus a block, moving it to the front of the MRU stack.
    Focus { block: BlockId },
    /// Focus the nearest pane (by center distance) lying entirely on side `dir`
    /// of the focused pane. No neighbour on that side is a no-op.
    FocusDirection { dir: Direction },
    /// Set a split's first-child share; clamped to `MIN_RATIO..=MAX_RATIO`.
    Resize { node: NodeId, ratio: f32 },
    /// Give every cell of the same-axis chain containing split `node` an equal share
    /// (`None`: every chain of the tree). Ratios stay size-independent, so window resizes
    /// keep the balance.
    Balance { node: Option<NodeId> },
    /// Interactive split (`V13_BENTO_REORDER_SPEC.md` §2.2): like `Insert`, then the new pane
    /// gets `1 / n` of its same-axis chain and every other cell keeps its proportion.
    Add {
        block: BlockId,
        target: Option<BlockId>,
        dir: Direction,
    },
    /// Interactive close: like `Remove`, then the freed extent is shared among the remaining
    /// cells of the chain in proportion to their sizes. Focus falls back to the first block.
    Close { block: BlockId },
    /// Place a block with no explicit target (WaveTerm grid fill): a new column at the right
    /// while the top-level row has fewer than [`crate::PLACE_MAX_COLUMNS`] columns, else a new
    /// row at the bottom of the column with the fewest rows (rightmost on ties). Proportional
    /// like `Add`; the new block is focused.
    Place { block: BlockId },
    /// Exchange the positions of two blocks.
    Swap { a: BlockId, b: BlockId },
    /// Magnify `block`, or un-magnify it if it already is magnified.
    ToggleMagnify { block: BlockId },
    /// Show `block` as the ephemeral overlay (replacing any previous one).
    SetEphemeral { block: BlockId },
    /// Insert the ephemeral block into the tree next to the focused block on
    /// side `dir` and focus it.
    PromoteEphemeral { dir: Direction },
    /// Drag-and-drop: side zones re-insert `block` next to `target`; `Center`
    /// swaps the two.
    Move {
        block: BlockId,
        target: BlockId,
        zone: DropZone,
    },
    /// Wrap the entire current root tree in a new outer split along `dir.axis()`,
    /// placing `block` on side `dir` (proportional `1 / n` if the root is already a
    /// same-axis chain, `0.5 / 0.5` otherwise) and focusing it (`V14` §2.1).
    AddRoot { block: BlockId, dir: Direction },
    /// Replace the tiling tree atomically with a balanced two-level `rows × cols` bento
    /// grid over `blocks` (`V14` §2.1). Preserves focus if the focused block remains in
    /// `blocks`, else focuses `blocks[0]`.
    TileGrid {
        blocks: Vec<BlockId>,
        rows: u8,
        cols: u8,
    },
    /// Replace the tiling tree with a main-left (`main_ratio`, e.g. `0.60`) + portrait
    /// right-hand column grid over `side` panes (vertically-elongated columns for `/btw`s).
    MainSideGrid {
        main: BlockId,
        side: Vec<BlockId>,
        main_ratio: f32,
    },
    /// Hide `block` from the active split tree into this PAGE's minimized dock without
    /// destroying it (even when it is the sole visible pane, `PLT-020`).
    Minimize { block: BlockId },
    /// Restore a previously minimized `block` back into this PAGE's split tree and focus it (`PLT-020`).
    Restore { block: BlockId },
    /// Detach `block` from this PAGE (whether visible, minimized, or ephemeral, even if it is
    /// the last block) so it can be transferred to another PAGE via `Call for Grid` (`PLT-020`).
    RemoveFromTab { block: BlockId },
}
