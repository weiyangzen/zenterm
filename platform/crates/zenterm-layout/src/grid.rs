//! Atomic `R×C` bento grids, pure optimal geometry solver, and serializable layout tree
//! snapshots (`blueprints/V14_ZT_AGENTIC_LAYOUT_SPEC.md` §2.1).
use crate::geometry::{precompute_cells, split_node_cached};
use crate::{Axis, BlockId, LayoutError, LayoutNode, LayoutState, MAX_RATIO, MIN_RATIO, NodeId, Rect};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Maximum pane count supported by [`optimize_grid_dims`] (`PLT-018`, raised from 32 to 256).
pub const MAX_GRID_BLOCKS: usize = 256;

/// Tuning parameters for [`optimize_grid_dims`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GridOptions {
    /// Minimum readable columns per pane; candidates below this are strongly penalized.
    pub min_cols: u16,
    /// Minimum readable rows per pane; candidates below this are strongly penalized.
    pub min_rows: u16,
    /// Desired terminal character-grid aspect (`cols / rows`, default `1.6`).
    pub target_aspect: f32,
    /// Pixel gutter between adjacent panes (default `4.0`).
    pub gap_px: f32,
    /// Per-pane header bar height in logical pixels (default `24.0`).
    pub header_px: f32,
    /// Horizontal inner text padding per pane (`TEXT_LEFT + TEXT_RIGHT`, default `28.0`).
    pub pad_x_px: f32,
    /// Vertical inner text padding per pane (`TEXT_TOP + TEXT_BOTTOM`, default `16.0`).
    pub pad_y_px: f32,
    /// Optional pinned row count.
    pub rows: Option<u8>,
    /// Optional pinned column count.
    pub cols: Option<u8>,
}

impl Default for GridOptions {
    fn default() -> Self {
        Self {
            min_cols: 40,
            min_rows: 12,
            target_aspect: 1.6,
            gap_px: 4.0,
            header_px: 24.0,
            pad_x_px: 28.0,
            pad_y_px: 16.0,
            rows: None,
            cols: None,
        }
    }
}

/// Optimal `(rows, cols)` plan returned by [`optimize_grid_dims`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GridPlan {
    pub rows: u8,
    pub cols: u8,
    pub pane_w: f32,
    pub pane_h: f32,
    pub pane_cols: u16,
    pub pane_rows: u16,
    pub empty_slots: usize,
    pub meets_minimums: bool,
    pub score: f64,
}

/// Compute the optimal symmetric `(rows, cols)` grid for `n` panes inside `viewport_px`
/// (`(width, height)`) given font cell metrics `cell_px` (`(cell_w, cell_h)`).
///
/// Pure and deterministic (zero UI dependencies). Strongly prefers candidates satisfying
/// `pane_cols >= min_cols` and `pane_rows >= min_rows`, then maximizes usable cell area ×
/// aspect-ratio fit × fill ratio, breaking ties deterministically toward fewer empty cells
/// and wider columns.
pub fn optimize_grid_dims(
    n: usize,
    viewport_px: (f32, f32),
    cell_px: (f32, f32),
    opts: GridOptions,
) -> GridPlan {
    let n = n.clamp(1, MAX_GRID_BLOCKS);
    let vw = viewport_px.0.max(1.0);
    let vh = viewport_px.1.max(1.0);
    let cw = if cell_px.0.is_finite() && cell_px.0 > 0.0 {
        cell_px.0
    } else {
        7.8
    };
    let ch = if cell_px.1.is_finite() && cell_px.1 > 0.0 {
        cell_px.1
    } else {
        16.0
    };
    let gap = opts.gap_px.max(0.0);
    let header = opts.header_px.max(0.0);
    let pad_x = opts.pad_x_px.max(0.0);
    let pad_y = opts.pad_y_px.max(0.0);
    let target = if opts.target_aspect.is_finite() && opts.target_aspect > 0.05 {
        f64::from(opts.target_aspect)
    } else {
        1.6
    };

    let mut candidates: Vec<(usize, usize)> = Vec::new();
    match (opts.rows, opts.cols) {
        (Some(r), Some(c)) => {
            let r = usize::from(r.max(1));
            let c = usize::from(c.max(1));
            let c = if r * c < n { n.div_ceil(r) } else { c };
            candidates.push((r, c));
        }
        (Some(r), None) => {
            let r = usize::from(r.max(1));
            candidates.push((r, n.div_ceil(r).max(1)));
        }
        (None, Some(c)) => {
            let c = usize::from(c.max(1));
            candidates.push((n.div_ceil(c).max(1), c));
        }
        (None, None) => {
            for r in 1..=n {
                let c = n.div_ceil(r);
                if !candidates.contains(&(r, c)) {
                    candidates.push((r, c));
                }
            }
            for c in 1..=n {
                let r = n.div_ceil(c);
                if !candidates.contains(&(r, c)) {
                    candidates.push((r, c));
                }
            }
        }
    }

    let evaluate = |(r, c): (usize, usize)| -> GridPlan {
        let pane_w = ((vw - (c.saturating_sub(1) as f32) * gap) / c as f32).max(1.0);
        let pane_h = ((vh - (r.saturating_sub(1) as f32) * gap) / r as f32).max(1.0);
        let text_w = (pane_w - pad_x).max(0.0);
        let text_h = (pane_h - header - pad_y).max(0.0);
        let pane_cols = ((text_w / cw).floor() as u32).min(u32::from(u16::MAX)) as u16;
        let pane_rows = ((text_h / ch).floor() as u32).min(u32::from(u16::MAX)) as u16;
        let empty_slots = (r * c).saturating_sub(n);
        let meets_minimums = pane_cols >= opts.min_cols && pane_rows >= opts.min_rows;
        let usable_area = f64::from(pane_cols.max(1)) * f64::from(pane_rows.max(1));
        let aspect = f64::from(pane_cols.max(1)) / f64::from(pane_rows.max(1));
        let aspect_fit = (aspect / target).min(target / aspect).clamp(0.0, 1.0);
        let waste_factor = (n as f64) / ((r * c) as f64);
        let base = usable_area * aspect_fit * waste_factor;
        let score = if meets_minimums {
            1_000_000.0 + base
        } else {
            let col_gap =
                f64::from(opts.min_cols.saturating_sub(pane_cols)) / f64::from(opts.min_cols.max(1));
            let row_gap =
                f64::from(opts.min_rows.saturating_sub(pane_rows)) / f64::from(opts.min_rows.max(1));
            base / (1.0 + 10.0 * (col_gap + row_gap))
        };
        GridPlan {
            rows: u8::try_from(r).unwrap_or(u8::MAX),
            cols: u8::try_from(c).unwrap_or(u8::MAX),
            pane_w,
            pane_h,
            pane_cols,
            pane_rows,
            empty_slots,
            meets_minimums,
            score,
        }
    };

    let mut best: Option<GridPlan> = None;
    for pair in candidates {
        let plan = evaluate(pair);
        let better = match best {
            None => true,
            Some(cur) => {
                let diff = plan.score - cur.score;
                if diff.abs() > 1e-6 {
                    diff > 0.0
                } else if plan.empty_slots != cur.empty_slots {
                    plan.empty_slots < cur.empty_slots
                } else if plan.pane_cols != cur.pane_cols {
                    plan.pane_cols > cur.pane_cols
                } else {
                    plan.rows < cur.rows
                }
            }
        };
        if better {
            best = Some(plan);
        }
    }
    best.unwrap_or_else(|| evaluate((1, 1)))
}

/// Kind of a node inside [`LayoutSnapshot`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotKind {
    Split,
    Leaf,
}

/// One node in a serialized [`LayoutSnapshot`], carrying exact computed pixel bounds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SnapshotNode {
    pub node_id: NodeId,
    pub kind: SnapshotKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis: Option<Axis>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ratio: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_id: Option<BlockId>,
    pub rect: Rect,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first: Option<Box<SnapshotNode>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub second: Option<Box<SnapshotNode>>,
}

/// Serializable full-tree geometry export for `zt layout tree` (`V14` §2.1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutSnapshot {
    pub bounds: Rect,
    pub gap: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focused: Option<BlockId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub magnified: Option<BlockId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ephemeral: Option<BlockId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub minimized: Vec<BlockId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<SnapshotNode>,
}

fn build_snapshot(root: &LayoutNode, rect: Rect, gap: f32) -> SnapshotNode {
    let counts = precompute_cells(root);
    let mut order: Vec<(&LayoutNode, Rect)> = Vec::new();
    let mut stack = vec![(root, rect)];
    while let Some((node, r)) = stack.pop() {
        order.push((node, r));
        if let LayoutNode::Split { first, second, .. } = node {
            let (a, b) = split_node_cached(node, r, gap, &counts).expect("split");
            stack.push((second, b));
            stack.push((first, a));
        }
    }
    let mut built: HashMap<NodeId, SnapshotNode> = HashMap::with_capacity(order.len());
    for (node, r) in order.into_iter().rev() {
        let snap = match node {
            LayoutNode::Leaf { id, block } => SnapshotNode {
                node_id: *id,
                kind: SnapshotKind::Leaf,
                axis: None,
                ratio: None,
                block_id: Some(block.clone()),
                rect: r,
                first: None,
                second: None,
            },
            LayoutNode::Split {
                id,
                axis,
                ratio,
                first,
                second,
            } => SnapshotNode {
                node_id: *id,
                kind: SnapshotKind::Split,
                axis: Some(*axis),
                ratio: Some(*ratio),
                block_id: None,
                rect: r,
                first: built.remove(&first.id()).map(Box::new),
                second: built.remove(&second.id()).map(Box::new),
            },
        };
        built.insert(node.id(), snap);
    }
    built.remove(&root.id()).expect("root snapshot")
}

/// Build a balanced binary chain over `nodes` along `axis` (`mid = len / 2`, ratio `mid / len`),
/// keeping every split ratio within `[1/3, 1/2]` so `split_cells` achieves `<= 1 px` variance
/// even for wide grids (never hitting `MIN_RATIO = 0.10`).
fn balanced_chain(mut nodes: Vec<LayoutNode>, axis: Axis, alloc: &mut impl FnMut() -> NodeId) -> LayoutNode {
    debug_assert!(!nodes.is_empty());
    if nodes.len() == 1 {
        return nodes.pop().expect("single");
    }
    let mid = nodes.len() / 2;
    let right = nodes.split_off(mid);
    let left_count = nodes.len();
    let total = left_count + right.len();
    let id = alloc();
    let first = balanced_chain(nodes, axis, alloc);
    let second = balanced_chain(right, axis, alloc);
    LayoutNode::Split {
        id,
        axis,
        ratio: (left_count as f32 / total as f32).clamp(MIN_RATIO, MAX_RATIO),
        first: Box::new(first),
        second: Box::new(second),
    }
}

impl LayoutState {
    /// [`crate::LayoutAction::TileGrid`]: build a balanced two-level `rows × cols` bento tree
    /// (`Vertical` chain of rows, each a `Horizontal` chain of up to `cols` leaves).
    pub(crate) fn tile_grid(&mut self, blocks: &[BlockId], rows: u8, cols: u8) -> Result<(), LayoutError> {
        if rows == 0 || cols == 0 {
            return Err(LayoutError::Invalid(format!(
                "grid dimensions {rows}x{cols} must be >= 1"
            )));
        }
        if blocks.is_empty() {
            return Err(LayoutError::Invalid("grid requires at least one block".into()));
        }
        let cap = usize::from(rows) * usize::from(cols);
        if blocks.len() > cap {
            return Err(LayoutError::Invalid(format!(
                "{} blocks exceed {rows}x{cols} grid capacity ({cap})",
                blocks.len()
            )));
        }
        let mut seen = HashSet::with_capacity(blocks.len());
        for b in blocks {
            if !seen.insert(b) || self.ephemeral.as_ref() == Some(b) || self.is_minimized(b) {
                return Err(LayoutError::DuplicateBlock(b.clone()));
            }
        }

        let cols_n = usize::from(cols);
        let mut row_nodes = Vec::with_capacity(blocks.len().div_ceil(cols_n));
        for chunk in blocks.chunks(cols_n) {
            let leaves: Vec<LayoutNode> = chunk
                .iter()
                .map(|b| LayoutNode::Leaf {
                    id: self.alloc_id(),
                    block: b.clone(),
                })
                .collect();
            let mut next_id = || self.alloc_id();
            row_nodes.push(balanced_chain(leaves, Axis::Horizontal, &mut next_id));
        }
        let mut next_id = || self.alloc_id();
        let root = balanced_chain(row_nodes, Axis::Vertical, &mut next_id);

        self.root = Some(root);
        self.focus_stack.retain(|b| seen.contains(b));
        if self.focus_stack.is_empty() {
            self.focus_stack.push(blocks[0].clone());
        }
        if self.magnified.as_ref().is_some_and(|m| !seen.contains(m)) {
            self.magnified = None;
        }
        Ok(())
    }

    /// [`crate::LayoutAction::MainSideGrid`]: place `main` on the left at `main_ratio`
    /// (clamped to `MIN_RATIO..=MAX_RATIO`, e.g. `0.60`) spanning full height, and partition
    /// `side` panes cleanly across portrait vertical columns on the right (`1 - main_ratio`).
    pub(crate) fn main_side_grid(
        &mut self,
        main: &BlockId,
        side: &[BlockId],
        main_ratio: f32,
    ) -> Result<(), LayoutError> {
        if !main_ratio.is_finite() {
            return Err(LayoutError::InvalidRatio(main_ratio));
        }
        let mut seen = HashSet::with_capacity(1 + side.len());
        for b in std::iter::once(main).chain(side.iter()) {
            if !seen.insert(b) || self.ephemeral.as_ref() == Some(b) || self.is_minimized(b) {
                return Err(LayoutError::DuplicateBlock(b.clone()));
            }
        }

        let main_leaf = LayoutNode::Leaf {
            id: self.alloc_id(),
            block: main.clone(),
        };
        let root = if side.is_empty() {
            main_leaf
        } else {
            // Portrait-leaning column count for the right ~40% vertical strip:
            // 1 -> 1 col, 2..=6 -> 2 cols, 7..=12 -> 3 cols, 13..=20 -> 4 cols, else ceil(sqrt(k * 0.75)).
            let n = side.len();
            let cols = match n {
                1 => 1,
                2..=6 => 2,
                7..=12 => 3,
                13..=20 => 4,
                k => ((k as f32 * 0.75).sqrt().ceil() as usize).max(4),
            };
            let mut col_nodes = Vec::with_capacity(cols);
            let mut idx = 0usize;
            let mut rem_items = n;
            let mut rem_cols = cols;
            while idx < n {
                let take = rem_items.div_ceil(rem_cols);
                let chunk = &side[idx..idx + take];
                let leaves: Vec<LayoutNode> = chunk
                    .iter()
                    .map(|b| LayoutNode::Leaf {
                        id: self.alloc_id(),
                        block: b.clone(),
                    })
                    .collect();
                let mut next_id = || self.alloc_id();
                col_nodes.push(balanced_chain(leaves, Axis::Vertical, &mut next_id));
                idx += take;
                rem_items -= take;
                rem_cols -= 1;
            }
            let mut next_id = || self.alloc_id();
            let right_node = balanced_chain(col_nodes, Axis::Horizontal, &mut next_id);
            let split_id = self.alloc_id();
            LayoutNode::Split {
                id: split_id,
                axis: Axis::Horizontal,
                ratio: main_ratio.clamp(MIN_RATIO, MAX_RATIO),
                first: Box::new(main_leaf),
                second: Box::new(right_node),
            }
        };

        self.root = Some(root);
        self.focus_stack.retain(|b| seen.contains(b));
        if self.focus_stack.is_empty() {
            self.focus_stack.push(main.clone());
        }
        if self.magnified.as_ref().is_some_and(|m| !seen.contains(m)) {
            self.magnified = None;
        }
        Ok(())
    }

    /// Export the full tree with computed pixel rects for `zt layout tree`.
    pub fn snapshot(&self, bounds: Rect, gap: f32) -> LayoutSnapshot {
        LayoutSnapshot {
            bounds,
            gap,
            focused: self.focused().cloned(),
            magnified: self.magnified.clone(),
            ephemeral: self.ephemeral.clone(),
            minimized: self.minimized.clone(),
            root: self.root.as_ref().map(|r| build_snapshot(r, bounds, gap)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Direction, LayoutAction};

    fn ids(n: usize) -> Vec<BlockId> {
        (1..=n).map(|i| BlockId::from(format!("b{i}"))).collect()
    }

    #[test]
    fn tile_grid_2x6_is_pixel_equal() {
        let mut st = LayoutState::new();
        let blocks = ids(12);
        st.apply(&LayoutAction::TileGrid {
            blocks: blocks.clone(),
            rows: 2,
            cols: 6,
        })
        .expect("tile 2x6");
        st.validate().expect("valid");
        assert_eq!(st.blocks(), blocks);
        assert_eq!(st.focused(), Some(&blocks[0]));

        let bounds = Rect::new(0.0, 0.0, 3440.0, 1440.0);
        let rects = st.compute_rects(bounds, 4.0);
        assert_eq!(rects.len(), 12);
        let ws: Vec<f32> = rects.iter().map(|(_, r)| r.w).collect();
        let hs: Vec<f32> = rects.iter().map(|(_, r)| r.h).collect();
        let w_var = ws.iter().copied().fold(0.0f32, f32::max) - ws.iter().copied().fold(f32::MAX, f32::min);
        let h_var = hs.iter().copied().fold(0.0f32, f32::max) - hs.iter().copied().fold(f32::MAX, f32::min);
        assert!(w_var <= 1.0, "width variance {w_var} too large: {ws:?}");
        assert!(h_var <= 1.0, "height variance {h_var} too large: {hs:?}");
    }

    #[test]
    fn add_root_down_on_1x6_creates_full_width_bottom_row() {
        let mut st = LayoutState::new();
        st.apply(&LayoutAction::TileGrid {
            blocks: ids(6),
            rows: 1,
            cols: 6,
        })
        .expect("1x6");
        let b7 = BlockId::from("b7");
        st.apply(&LayoutAction::AddRoot {
            block: b7.clone(),
            dir: Direction::Down,
        })
        .expect("add root down");
        let bounds = Rect::new(0.0, 0.0, 1800.0, 1000.0);
        let rects = st.compute_rects(bounds, 4.0);
        let (_, r7) = rects.iter().find(|(id, _)| id == &b7).expect("b7");
        assert!(
            (r7.w - 1800.0).abs() <= 1.0,
            "bottom row must span full width: {r7:?}"
        );
        assert!(
            (r7.h - 498.0).abs() <= 1.0,
            "bottom row must take half height: {r7:?}"
        );
        assert_eq!(st.focused(), Some(&b7));

        // Adding a third root row balances the vertical chain to thirds (1/3 each).
        let b8 = BlockId::from("b8");
        st.apply(&LayoutAction::AddRoot {
            block: b8.clone(),
            dir: Direction::Down,
        })
        .expect("second root down");
        let rects = st.compute_rects(bounds, 4.0);
        let (_, r7) = rects.iter().find(|(id, _)| id == &b7).expect("b7");
        let (_, r8) = rects.iter().find(|(id, _)| id == &b8).expect("b8");
        assert!(
            (r7.h - r8.h).abs() <= 1.0,
            "root vertical chain balanced: {r7:?} vs {r8:?}"
        );
    }

    #[test]
    fn optimize_grid_selects_spec_canonical_plans() {
        let cell = (7.8, 16.0);
        let ultra = optimize_grid_dims(12, (3440.0, 1440.0), cell, GridOptions::default());
        assert_eq!((ultra.rows, ultra.cols), (2, 6), "ultrawide 12 -> 2x6: {ultra:?}");
        assert!(ultra.meets_minimums);

        let fhd = optimize_grid_dims(12, (1920.0, 1080.0), cell, GridOptions::default());
        assert_eq!((fhd.rows, fhd.cols), (3, 4), "1080p 12 -> 3x4: {fhd:?}");
        assert!(fhd.meets_minimums);

        // Property sweep: every n in 1..=32 across common viewports is valid and deterministic.
        for vp in [
            (3440.0, 1440.0),
            (2560.0, 1440.0),
            (1920.0, 1080.0),
            (1440.0, 900.0),
        ] {
            for n in 1..=32 {
                let p = optimize_grid_dims(n, vp, cell, GridOptions::default());
                let p2 = optimize_grid_dims(n, vp, cell, GridOptions::default());
                assert_eq!(p, p2, "deterministic");
                assert!(
                    usize::from(p.rows) * usize::from(p.cols) >= n,
                    "{n} @ {vp:?}: {p:?}"
                );
                if n <= 12 {
                    assert!(
                        p.pane_cols >= 20 && p.pane_rows >= 8,
                        "not squished {n} @ {vp:?}: {p:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn tile_grid_validation_and_snapshot_round_trip() {
        let mut st = LayoutState::new();
        assert!(
            st.apply(&LayoutAction::TileGrid {
                blocks: vec![],
                rows: 1,
                cols: 1
            })
            .is_err()
        );
        assert!(
            st.apply(&LayoutAction::TileGrid {
                blocks: ids(2),
                rows: 0,
                cols: 2
            })
            .is_err()
        );
        assert!(
            st.apply(&LayoutAction::TileGrid {
                blocks: ids(5),
                rows: 2,
                cols: 2
            })
            .is_err()
        );
        let dup = vec![BlockId::from("a"), BlockId::from("a")];
        assert!(
            st.apply(&LayoutAction::TileGrid {
                blocks: dup,
                rows: 1,
                cols: 2
            })
            .is_err()
        );

        st.apply(&LayoutAction::TileGrid {
            blocks: ids(4),
            rows: 2,
            cols: 2,
        })
        .expect("2x2");
        let snap = st.snapshot(Rect::new(0.0, 0.0, 1000.0, 600.0), 4.0);
        let json = serde_json::to_string(&snap).expect("ser");
        let back: LayoutSnapshot = serde_json::from_str(&json).expect("de");
        assert_eq!(snap, back);
        assert_eq!(snap.root.as_ref().map(|r| r.kind), Some(SnapshotKind::Split));
    }

    #[test]
    fn main_side_grid_gives_main_60_percent_and_portrait_side_columns() {
        let bounds = Rect::new(0.0, 0.0, 1500.0, 1000.0);
        for k in [1usize, 2, 3, 4, 6, 10, 15, 19] {
            let mut st = LayoutState::new();
            let main = BlockId::from("main");
            let side = ids(k);
            st.apply(&LayoutAction::MainSideGrid {
                main: main.clone(),
                side: side.clone(),
                main_ratio: 0.60,
            })
            .expect("main_side_grid");
            st.validate().expect("valid");
            let rects: HashMap<BlockId, Rect> = st.compute_rects(bounds, 4.0).into_iter().collect();
            let mr = rects[&main];
            assert!(
                (mr.w / bounds.w - 0.60).abs() < 0.01,
                "k={k}: main width ratio {} != 0.60",
                mr.w / bounds.w
            );
            assert!((mr.h - bounds.h).abs() < 1.0, "k={k}: main must span full height");
            for b in &side {
                let r = rects[b];
                assert!(
                    r.h > r.w,
                    "k={k}: side pane {b} expected portrait (h > w), got {}x{}",
                    r.w,
                    r.h
                );
            }
        }
    }
}
