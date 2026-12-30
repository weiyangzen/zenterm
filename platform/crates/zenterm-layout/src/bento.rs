//! Bento-box sizing (`blueprints/V13_BENTO_REORDER_SPEC.md` §2.2): balancing, dividers, drag
//! ratios and snap lines.
//!
//! A **chain** is a maximal run of nested splits on the same axis (`A | (B | C)` is one
//! horizontal chain); its **cells** are the children that are not splits on that axis.
//! Balancing gives every cell of a chain the same share of the chain, independent of the
//! window size, so resizing the window keeps the proportions.
use crate::geometry::{cached_cells, cells, precompute_cells, split_node_cached};
use crate::{
    Axis, BlockId, Direction, LayoutError, LayoutNode, LayoutState, MAX_RATIO, MIN_RATIO, NodeId, Rect,
};
use std::collections::HashMap;

/// Columns `Place` fills before it starts adding rows (WaveTerm `DEFAULT_MAX_CHILDREN`).
pub const PLACE_MAX_COLUMNS: usize = 5;

/// A draggable divider: the gutter of one split.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Divider {
    /// The split this divider resizes.
    pub node: NodeId,
    /// The split's axis (`Horizontal`: a vertical bar dragged left/right).
    pub axis: Axis,
    /// The gutter between the two children.
    pub gutter: Rect,
    /// The whole split (both children and the gutter).
    pub span: Rect,
}

/// Balance the chain rooted at `node` (every split reachable through same-axis links) — iterative O(N).
fn balance_chain(node: &mut LayoutNode) {
    let LayoutNode::Split { axis, .. } = node else {
        return;
    };
    let axis = *axis;
    let counts = precompute_cells(node);
    let mut stack = vec![node];
    while let Some(cur) = stack.pop() {
        let LayoutNode::Split {
            axis: a,
            ratio,
            first,
            second,
            ..
        } = cur
        else {
            continue;
        };
        if *a != axis {
            continue;
        }
        let ca = cached_cells(&counts, first.id(), axis);
        let cb = cached_cells(&counts, second.id(), axis);
        *ratio = (ca as f32 / (ca + cb) as f32).clamp(MIN_RATIO, MAX_RATIO);
        stack.push(second.as_mut());
        stack.push(first.as_mut());
    }
}

/// Balance every chain of the tree — iterative O(N).
fn balance_all(node: &mut LayoutNode) {
    let counts = precompute_cells(node);
    let mut stack = vec![node];
    while let Some(cur) = stack.pop() {
        if let LayoutNode::Split {
            axis,
            ratio,
            first,
            second,
            ..
        } = cur
        {
            let ca = cached_cells(&counts, first.id(), *axis);
            let cb = cached_cells(&counts, second.id(), *axis);
            *ratio = (ca as f32 / (ca + cb) as f32).clamp(MIN_RATIO, MAX_RATIO);
            stack.push(second.as_mut());
            stack.push(first.as_mut());
        }
    }
}

/// Splits from the root down to the node with `id` (inclusive), or `None` if absent — iterative O(N).
fn path_to(root: &LayoutNode, id: NodeId) -> Option<Vec<&LayoutNode>> {
    let mut parent: HashMap<NodeId, &LayoutNode> = HashMap::new();
    let mut stack = vec![root];
    let mut found = None;
    while let Some(node) = stack.pop() {
        if node.id() == id {
            found = Some(node);
            break;
        }
        if let LayoutNode::Split { first, second, .. } = node {
            parent.insert(second.id(), node);
            parent.insert(first.id(), node);
            stack.push(second);
            stack.push(first);
        }
    }
    let mut cur = found?;
    let mut path = vec![cur];
    while let Some(&p) = parent.get(&cur.id()) {
        path.push(p);
        cur = p;
    }
    path.reverse();
    Some(path)
}

/// Rect of the node with `id` inside `rect` (the rect of `root`) — iterative O(N).
fn rect_of(root: &LayoutNode, rect: Rect, gap: f32, id: NodeId) -> Option<Rect> {
    let counts = precompute_cells(root);
    let mut stack = vec![(root, rect)];
    while let Some((node, r)) = stack.pop() {
        if node.id() == id {
            return Some(r);
        }
        if let LayoutNode::Split { first, second, .. } = node {
            let (a, b) = split_node_cached(node, r, gap, &counts)?;
            stack.push((second, b));
            stack.push((first, a));
        }
    }
    None
}

fn along(r: Rect, axis: Axis) -> (f32, f32) {
    match axis {
        Axis::Horizontal => (r.x, r.w),
        Axis::Vertical => (r.y, r.h),
    }
}

/// Smallest extent of `node` along `axis` when every pane is at least `min` (w, h) — iterative O(N).
fn min_extent(root: &LayoutNode, axis: Axis, min: (f32, f32), gap: f32) -> f32 {
    let leaf_min = match axis {
        Axis::Horizontal => min.0,
        Axis::Vertical => min.1,
    };
    let mut order: Vec<&LayoutNode> = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        order.push(node);
        if let LayoutNode::Split { first, second, .. } = node {
            stack.push(first);
            stack.push(second);
        }
    }
    let mut vals: HashMap<NodeId, f32> = HashMap::with_capacity(order.len());
    for node in order.into_iter().rev() {
        let v = match node {
            LayoutNode::Leaf { .. } => leaf_min,
            LayoutNode::Split {
                axis: a,
                first,
                second,
                ..
            } => {
                let f = vals.get(&first.id()).copied().unwrap_or(leaf_min);
                let s = vals.get(&second.id()).copied().unwrap_or(leaf_min);
                if *a == axis { f + gap + s } else { f.max(s) }
            }
        };
        vals.insert(node.id(), v);
    }
    vals.get(&root.id()).copied().unwrap_or(leaf_min)
}

impl LayoutState {
    /// Balance the chain containing split `node`, or every chain for `None`.
    pub(crate) fn balance(&mut self, node: Option<NodeId>) -> Result<(), crate::LayoutError> {
        let Some(root) = self.root.as_mut() else {
            return match node {
                Some(n) => Err(crate::LayoutError::UnknownNode(n)),
                None => Ok(()),
            };
        };
        let Some(id) = node else {
            balance_all(root);
            return Ok(());
        };
        let top = {
            let path = path_to(root, id).ok_or(crate::LayoutError::UnknownNode(id))?;
            let LayoutNode::Split { axis, .. } = path[path.len() - 1] else {
                return Err(crate::LayoutError::NotASplit(id));
            };
            // Walk up while the parent splits on the same axis.
            let mut top = id;
            for n in path.iter().rev().skip(1) {
                match n {
                    LayoutNode::Split { axis: a, .. } if a == axis => top = n.id(),
                    _ => break,
                }
            }
            top
        };
        if let Some(n) = root.find_node_mut(top) {
            balance_chain(n);
        }
        Ok(())
    }

    /// The split directly containing `block` (the chain a new split of `block` changed).
    pub fn parent_split(&self, block: &BlockId) -> Option<NodeId> {
        let root = self.root.as_ref()?;
        let leaf = root.find_leaf(block)?.id();
        let path = path_to(root, leaf)?;
        path.len().checked_sub(2).map(|i| path[i].id())
    }

    /// The chain that removing `block` will change: its grandparent split, if that splits on
    /// the same axis as the parent (the chain loses a cell). Call before removing.
    pub fn chain_after_remove(&self, block: &BlockId) -> Option<NodeId> {
        let root = self.root.as_ref()?;
        let leaf = root.find_leaf(block)?.id();
        let path = path_to(root, leaf)?;
        let n = path.len();
        if n < 3 {
            return None;
        }
        match (path[n - 3], path[n - 2]) {
            (LayoutNode::Split { axis: g, .. }, LayoutNode::Split { axis: p, .. }) if g == p => {
                Some(path[n - 3].id())
            }
            _ => None,
        }
    }

    /// Every divider of the tiled tree inside `bounds` (none while a pane is magnified) — iterative O(N) (`PLT-018`).
    pub fn dividers(&self, bounds: Rect, gap: f32) -> Vec<Divider> {
        let mut out = Vec::new();
        if self
            .magnified
            .as_ref()
            .is_some_and(|m| self.root.as_ref().is_some_and(|r| r.contains(m)))
        {
            return out;
        }
        let Some(root) = &self.root else {
            return out;
        };
        let counts = precompute_cells(root);
        let mut stack = vec![(root, bounds)];
        while let Some((n, rect)) = stack.pop() {
            if let LayoutNode::Split {
                id,
                axis,
                first,
                second,
                ..
            } = n
                && let Some((a, b)) = split_node_cached(n, rect, gap, &counts)
            {
                let gutter = match axis {
                    Axis::Horizontal => Rect::new(a.x + a.w, rect.y, b.x - (a.x + a.w), rect.h),
                    Axis::Vertical => Rect::new(rect.x, a.y + a.h, rect.w, b.y - (a.y + a.h)),
                };
                out.push(Divider {
                    node: *id,
                    axis: *axis,
                    gutter,
                    span: rect,
                });
                stack.push((second, b));
                stack.push((first, a));
            }
        }
        out
    }

    /// The ratio that puts split `node`'s gutter centre at `pos` (pointer coordinate along the
    /// split axis), clamped so no pane gets smaller than `min` (w, h) and to
    /// `MIN_RATIO..=MAX_RATIO`. `None` for unknown nodes and leaves.
    pub fn ratio_at(&self, node: NodeId, pos: f32, bounds: Rect, gap: f32, min: (f32, f32)) -> Option<f32> {
        let root = self.root.as_ref()?;
        let span = rect_of(root, bounds, gap, node)?;
        let LayoutNode::Split {
            axis, first, second, ..
        } = path_to(root, node)?.pop()?
        else {
            return None;
        };
        // Inverse of `geometry::split_cells`: the ratio divides the chain's content.
        let (start, extent) = along(span, *axis);
        let (a, b) = (cells(first, *axis) as f32, cells(second, *axis) as f32);
        let avail = extent - gap.min(extent);
        let inner = (a + b - 2.0) * gap;
        let (content, lead) = if avail > inner && avail > 0.0 {
            (avail - inner, (a - 1.0) * gap)
        } else {
            (avail.max(f32::EPSILON), 0.0)
        };
        let raw = (pos - start - gap / 2.0 - lead) / content;
        let lo = ((min_extent(first, *axis, min, gap) - lead) / content).max(MIN_RATIO);
        let hi = (1.0 - (min_extent(second, *axis, min, gap) - (b - 1.0) * gap) / content).min(MAX_RATIO);
        // A span too small for both minimums keeps the plain ratio clamp.
        let r = if lo <= hi {
            raw.clamp(lo, hi)
        } else {
            raw.clamp(MIN_RATIO, MAX_RATIO)
        };
        r.is_finite().then_some(r)
    }

    /// Snap lines for dragging split `node` (pointer coordinates along its axis, ascending):
    /// the gutter centres of an equal partition of its chain that fall inside the split, and
    /// the split's own midpoint.
    pub fn snap_lines(&self, node: NodeId, bounds: Rect, gap: f32) -> Vec<f32> {
        let Some(root) = self.root.as_ref() else {
            return Vec::new();
        };
        let Some(path) = path_to(root, node) else {
            return Vec::new();
        };
        let Some(LayoutNode::Split { axis, .. }) = path.last().copied() else {
            return Vec::new();
        };
        let axis = *axis;
        let mut top = path[path.len() - 1];
        for n in path.iter().rev().skip(1) {
            match n {
                LayoutNode::Split { axis: a, .. } if *a == axis => top = n,
                _ => break,
            }
        }
        let (Some(chain), Some(span)) = (
            rect_of(root, bounds, gap, top.id()),
            rect_of(root, bounds, gap, node),
        ) else {
            return Vec::new();
        };
        let (c0, ce) = along(chain, axis);
        let (s0, se) = along(span, axis);
        let n = cells(top, axis);
        let mut lines: Vec<f32> = (1..n)
            .map(|k| c0 + k as f32 * (ce + gap) / n as f32 - gap / 2.0)
            .filter(|p| *p > s0 + gap && *p < s0 + se - gap)
            .collect();
        lines.push(s0 + se / 2.0);
        lines.sort_by(f32::total_cmp);
        lines.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        lines
    }
}

/// Cells of `node` along `axis`, in order (iterative, `PLT-018`).
fn cell_nodes(root: &LayoutNode, axis: Axis, out: &mut Vec<NodeId>) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node {
            LayoutNode::Split {
                axis: a,
                first,
                second,
                ..
            } if *a == axis => {
                stack.push(second);
                stack.push(first);
            }
            _ => out.push(node.id()),
        }
    }
}

/// Share of each cell of `node`'s chain on `axis` (product of the ratios down the chain) — iterative.
fn shares(root: &LayoutNode, axis: Axis, init_scale: f32, out: &mut HashMap<NodeId, f32>) {
    let mut stack = vec![(root, init_scale)];
    while let Some((node, scale)) = stack.pop() {
        match node {
            LayoutNode::Split {
                axis: a,
                ratio,
                first,
                second,
                ..
            } if *a == axis => {
                stack.push((second, scale * (1.0 - ratio)));
                stack.push((first, scale * ratio));
            }
            _ => {
                out.insert(node.id(), scale);
            }
        }
    }
}

/// Set the ratios of `node`'s chain on `axis` so each cell gets `share[cell]` (relative) — iterative.
fn set_shares(root: &mut LayoutNode, axis: Axis, share: &HashMap<NodeId, f32>) -> f32 {
    // Pass 1 (immutable): compute total share of every same-axis subtree bottom-up.
    let mut order: Vec<&LayoutNode> = Vec::new();
    let mut stack = vec![&*root];
    while let Some(node) = stack.pop() {
        order.push(node);
        if let LayoutNode::Split {
            axis: a,
            first,
            second,
            ..
        } = node
            && *a == axis
        {
            stack.push(first);
            stack.push(second);
        }
    }
    let mut totals: HashMap<NodeId, f32> = HashMap::with_capacity(order.len());
    for node in order.into_iter().rev() {
        let total = match node {
            LayoutNode::Split {
                axis: a,
                first,
                second,
                ..
            } if *a == axis => {
                totals.get(&first.id()).copied().unwrap_or(0.0)
                    + totals.get(&second.id()).copied().unwrap_or(0.0)
            }
            _ => share.get(&node.id()).copied().unwrap_or(0.0),
        };
        totals.insert(node.id(), total);
    }
    let root_total = totals.get(&root.id()).copied().unwrap_or(0.0);
    // Pass 2 (mutable): assign ratios iteratively.
    let mut mstack = vec![root];
    while let Some(node) = mstack.pop() {
        if let LayoutNode::Split {
            axis: a,
            ratio,
            first,
            second,
            ..
        } = node
            && *a == axis
        {
            let f = totals.get(&first.id()).copied().unwrap_or(0.0);
            let s = totals.get(&second.id()).copied().unwrap_or(0.0);
            if f + s > 0.0 {
                *ratio = (f / (f + s)).clamp(MIN_RATIO, MAX_RATIO);
            }
            mstack.push(second.as_mut());
            mstack.push(first.as_mut());
        }
    }
    root_total
}

impl LayoutState {
    /// Top of the `axis` chain containing node `id` (`id` itself if its parent splits otherwise).
    fn chain_top(&self, id: NodeId, axis: Axis) -> Option<NodeId> {
        let path = path_to(self.root.as_ref()?, id)?;
        let mut top = id;
        for n in path.iter().rev().skip(1) {
            match n {
                LayoutNode::Split { axis: a, .. } if *a == axis => top = n.id(),
                _ => break,
            }
        }
        Some(top)
    }

    /// Cell shares of the `axis` chain whose top is `top`.
    fn chain_shares(&self, top: NodeId, axis: Axis) -> HashMap<NodeId, f32> {
        let mut out = HashMap::new();
        if let Some(n) = self.root.as_ref().and_then(|r| find(r, top)) {
            shares(n, axis, 1.0, &mut out);
        }
        out
    }

    /// After wrapping `wrapped` with the new leaf of `block` on `axis`: the new cell gets
    /// `1 / n` of its chain and the cells that were there keep their proportions (`before`).
    fn proportion_new_cell(&mut self, block: &BlockId, axis: Axis, before: &HashMap<NodeId, f32>) {
        let Some(split) = self.parent_split(block) else {
            return;
        };
        let Some(top) = self.chain_top(split, axis) else {
            return;
        };
        let Some(new_leaf) = self
            .root
            .as_ref()
            .and_then(|r| r.find_leaf(block))
            .map(LayoutNode::id)
        else {
            return;
        };
        let mut cells = Vec::new();
        if let Some(n) = self.root.as_ref().and_then(|r| find(r, top)) {
            cell_nodes(n, axis, &mut cells);
        }
        let n = cells.len() as f32;
        let total: f32 = cells
            .iter()
            .filter(|c| **c != new_leaf)
            .filter_map(|c| before.get(c))
            .sum();
        let mut want = HashMap::new();
        for c in cells {
            let v = if c == new_leaf {
                1.0 / n
            } else {
                // Missing (should not happen): treat as an average cell.
                before
                    .get(&c)
                    .map_or(1.0 / n, |s| s / total.max(f32::EPSILON) * (n - 1.0) / n)
            };
            want.insert(c, v);
        }
        if let Some(node) = self.root.as_mut().and_then(|r| r.find_node_mut(top)) {
            set_shares(node, axis, &want);
        }
    }

    /// Shares of the chain `wrapped` will join on `axis`, before the wrap.
    fn shares_before_wrap(&self, wrapped: NodeId, axis: Axis) -> HashMap<NodeId, f32> {
        let top = self.chain_top(wrapped, axis).unwrap_or(wrapped);
        let mut m = self.chain_shares(top, axis);
        if m.is_empty() {
            m.insert(wrapped, 1.0);
        }
        m
    }

    /// [`crate::LayoutAction::Add`].
    pub(crate) fn add(
        &mut self,
        block: BlockId,
        target: Option<&BlockId>,
        dir: Direction,
    ) -> Result<(), LayoutError> {
        // Same target rule as `insert`: explicit, else focused, else the last block.
        let fallback = self.blocks().pop();
        let target_leaf = target
            .or_else(|| self.focused())
            .or(fallback.as_ref())
            .and_then(|t| self.root.as_ref().and_then(|r| r.find_leaf(t)))
            .map(LayoutNode::id);
        let before = target_leaf.map(|t| self.shares_before_wrap(t, dir.axis()));
        self.insert(block.clone(), target, dir)?;
        if let Some(before) = before {
            self.proportion_new_cell(&block, dir.axis(), &before);
        }
        Ok(())
    }

    /// Compute the proportional share rebalance plan for removing `block` from `root`.
    fn close_rebalance_plan(&self, block: &BlockId) -> Option<(NodeId, Axis, HashMap<NodeId, f32>)> {
        self.parent_split(block).and_then(|p| {
            let root = self.root.as_ref()?;
            let LayoutNode::Split { axis, .. } = find(root, p)? else {
                return None;
            };
            let top = self.chain_top(p, *axis)?;
            let leaf = root.find_leaf(block)?.id();
            if top != p {
                let mut m = self.chain_shares(top, *axis);
                m.remove(&leaf);
                return Some((top, *axis, m));
            }
            self.hoist_plan(p, leaf)
        })
    }

    fn apply_rebalance_plan(&mut self, plan: Option<(NodeId, Axis, HashMap<NodeId, f32>)>) {
        if let Some((top, axis, m)) = plan
            && let Some(node) = self.root.as_mut().and_then(|r| r.find_node_mut(top))
        {
            set_shares(node, axis, &m);
        }
        if self.focus_stack.is_empty()
            && let Some(first) = self.blocks().into_iter().next()
        {
            self.focus_front(&first);
        }
    }

    /// [`crate::LayoutAction::Close`].
    pub(crate) fn close(&mut self, block: &BlockId) -> Result<(), LayoutError> {
        let plan = self.close_rebalance_plan(block);
        self.remove(block)?;
        self.apply_rebalance_plan(plan);
        Ok(())
    }

    /// [`crate::LayoutAction::Minimize`]: hide a visible tree pane into this PAGE's minimized dock
    /// while proportionally reflowing any remaining visible panes (`PLT-020`).
    pub(crate) fn minimize(&mut self, block: &BlockId) -> Result<(), LayoutError> {
        self.require(block)?;
        let plan = self.close_rebalance_plan(block);
        self.remove_from_tree_allow_empty(block, true)?;
        self.focus_stack.retain(|b| b != block);
        if self.magnified.as_ref() == Some(block) {
            self.magnified = None;
        }
        self.apply_rebalance_plan(plan);
        self.minimized.push(block.clone());
        Ok(())
    }

    /// [`crate::LayoutAction::Restore`]: return a minimized pane to the active split tree and
    /// focus it (`PLT-020`).
    pub(crate) fn restore_minimized(&mut self, block: &BlockId) -> Result<(), LayoutError> {
        let pos = self
            .minimized
            .iter()
            .position(|b| b == block)
            .ok_or_else(|| LayoutError::UnknownBlock(block.clone()))?;
        self.minimized.remove(pos);
        self.place(block.clone())?;
        self.focus_front(block);
        Ok(())
    }

    /// [`crate::LayoutAction::RemoveFromTab`]: detach `block` from visible tree, minimized dock,
    /// or ephemeral overlay (even if it is the sole block) for cross-PAGE transfer (`PLT-020`).
    pub(crate) fn remove_from_tab(&mut self, block: &BlockId) -> Result<(), LayoutError> {
        if self.ephemeral.as_ref() == Some(block) {
            self.ephemeral = None;
            return Ok(());
        }
        if let Some(pos) = self.minimized.iter().position(|b| b == block) {
            self.minimized.remove(pos);
            return Ok(());
        }
        let plan = self.close_rebalance_plan(block);
        self.remove_from_tree_allow_empty(block, true)?;
        self.focus_stack.retain(|b| b != block);
        if self.magnified.as_ref() == Some(block) {
            self.magnified = None;
        }
        self.apply_rebalance_plan(plan);
        Ok(())
    }

    /// Closing `leaf` removes its parent `p`; when the surviving sibling splits on the axis
    /// of `p`'s own parent chain, its cells join that chain. WaveTerm hoists them with their
    /// weights: each joins at the size of an average cell of the chain, scaled by its share
    /// of the sibling, so a balanced layout stays balanced. Only applied when both the chain
    /// and the sibling are balanced (otherwise `None`: the sibling fills the slot).
    fn hoist_plan(&self, p: NodeId, leaf: NodeId) -> Option<(NodeId, Axis, HashMap<NodeId, f32>)> {
        let root = self.root.as_ref()?;
        let path = path_to(root, p)?;
        let LayoutNode::Split { axis: g_axis, .. } = path.get(path.len().checked_sub(2)?)? else {
            return None;
        };
        let LayoutNode::Split { first, second, .. } = find(root, p)? else {
            return None;
        };
        let sibling = if first.id() == leaf { second } else { first };
        if !matches!(sibling.as_ref(), LayoutNode::Split { axis, .. } if axis == g_axis) {
            return None;
        }
        let top = self.chain_top(p, *g_axis)?;
        let mut m = self.chain_shares(top, *g_axis);
        let sp = m.remove(&p)?;
        let others = m.len().max(1) as f32;
        let avg = (1.0 - sp) / others;
        let mut inner = HashMap::new();
        shares(sibling, *g_axis, 1.0, &mut inner);
        let k = inner.len() as f32;
        // Only a balanced chain with a balanced sibling is re-evened; otherwise the sibling just
        // fills `p`'s slot, so no hand-sized pane shrinks.
        let chain_even = m.values().all(|x| (x - sp).abs() < 1e-3);
        let inner_even = inner.values().all(|x| (x - 1.0 / k).abs() < 1e-3);
        if !(chain_even && inner_even) {
            return None;
        }
        for (c, f) in inner {
            m.insert(c, avg * f * k);
        }
        Some((top, *g_axis, m))
    }

    /// [`crate::LayoutAction::AddRoot`].
    pub(crate) fn add_root(&mut self, block: BlockId, dir: Direction) -> Result<(), LayoutError> {
        if self.contains(&block) || self.ephemeral.as_ref() == Some(&block) || self.is_minimized(&block) {
            return Err(LayoutError::DuplicateBlock(block));
        }
        let Some(root_id) = self.root.as_ref().map(LayoutNode::id) else {
            let id = self.alloc_id();
            self.root = Some(LayoutNode::Leaf { id, block });
            return Ok(());
        };
        let before = self.shares_before_wrap(root_id, dir.axis());
        let (split_id, leaf_id) = (self.alloc_id(), self.alloc_id());
        if let Some(root) = self.root.as_mut() {
            root.split_with(block.clone(), dir, split_id, leaf_id);
        }
        self.proportion_new_cell(&block, dir.axis(), &before);
        Ok(())
    }

    /// [`crate::LayoutAction::Place`].
    pub(crate) fn place(&mut self, block: BlockId) -> Result<(), LayoutError> {
        if self.contains(&block) {
            return Err(LayoutError::DuplicateBlock(block));
        }
        let Some(root) = self.root.as_ref() else {
            return self.insert(block, None, Direction::Right);
        };
        let mut columns = Vec::new();
        cell_nodes(root, Axis::Horizontal, &mut columns);
        let (wrapped, dir) = if columns.len() < PLACE_MAX_COLUMNS {
            (*columns.last().unwrap_or(&root.id()), Direction::Right)
        } else {
            let rows = |c: &NodeId| {
                let mut v = Vec::new();
                if let Some(n) = find(root, *c) {
                    cell_nodes(n, Axis::Vertical, &mut v);
                }
                v.len()
            };
            // Fewest rows; the rightmost wins ties.
            let pick = columns
                .iter()
                .rev()
                .min_by_key(|c| rows(c))
                .copied()
                .unwrap_or(root.id());
            (pick, Direction::Down)
        };
        let before = self.shares_before_wrap(wrapped, dir.axis());
        let (split_id, leaf_id) = (self.alloc_id(), self.alloc_id());
        let node = self
            .root
            .as_mut()
            .and_then(|r| r.find_node_mut(wrapped))
            .ok_or(LayoutError::UnknownNode(wrapped))?;
        node.split_with(block.clone(), dir, split_id, leaf_id);
        self.proportion_new_cell(&block, dir.axis(), &before);
        Ok(())
    }
}

/// The node with `id` below `root` (iterative, `PLT-018`).
fn find(root: &LayoutNode, id: NodeId) -> Option<&LayoutNode> {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.id() == id {
            return Some(node);
        }
        if let LayoutNode::Split { first, second, .. } = node {
            stack.push(second);
            stack.push(first);
        }
    }
    None
}

/// `pos` moved onto the nearest of `lines` when within `threshold`, else unchanged.
pub fn snap(pos: f32, lines: &[f32], threshold: f32) -> f32 {
    lines
        .iter()
        .copied()
        .map(|l| (l, (l - pos).abs()))
        .filter(|(_, d)| *d <= threshold)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(pos, |(l, _)| l)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Direction, LayoutAction};

    const B: Rect = Rect::new(0.0, 0.0, 1200.0, 800.0);
    const GAP: f32 = 4.0;

    fn b(s: &str) -> BlockId {
        BlockId::from(s)
    }
    fn ins(st: &mut LayoutState, block: &str, target: Option<&str>, dir: Direction) {
        st.apply(&LayoutAction::Insert {
            block: b(block),
            target: target.map(b),
            dir,
        })
        .unwrap();
    }
    fn widths(st: &LayoutState) -> Vec<f32> {
        st.compute_rects(B, GAP).into_iter().map(|(_, r)| r.w).collect()
    }
    /// `a | b | c` built by splitting right twice (the v1.0 halving: 50 / 25 / 25).
    fn row3() -> LayoutState {
        let mut st = LayoutState::new();
        ins(&mut st, "a", None, Direction::Right);
        ins(&mut st, "b", Some("a"), Direction::Right);
        ins(&mut st, "c", Some("b"), Direction::Right);
        st
    }

    #[test]
    fn balancing_the_changed_chain_gives_equal_cells() {
        let mut st = row3();
        let w = widths(&st);
        assert!(w[0] > 1.9 * w[1], "v1.0 insert halves the target: {w:?}");
        let chain = st.parent_split(&b("c")).unwrap();
        st.apply(&LayoutAction::Balance { node: Some(chain) }).unwrap();
        let w = widths(&st);
        let (lo, hi) = (
            w.iter().copied().fold(f32::MAX, f32::min),
            w.iter().copied().fold(0.0, f32::max),
        );
        assert!(hi - lo <= GAP, "equal within one gutter: {w:?}");
        let again = st.clone();
        st.apply(&LayoutAction::Balance { node: Some(chain) }).unwrap();
        assert_eq!(st, again, "idempotent");
    }

    #[test]
    fn balancing_one_chain_keeps_other_ratios() {
        // (a / d) | b | c : a vertical split inside a horizontal chain.
        let mut st = row3();
        ins(&mut st, "d", Some("a"), Direction::Down);
        let v = st.parent_split(&b("d")).unwrap();
        st.apply(&LayoutAction::Resize { node: v, ratio: 0.3 }).unwrap();
        let h = st.parent_split(&b("c")).unwrap();
        st.apply(&LayoutAction::Balance { node: Some(h) }).unwrap();
        let ratio_of = |st: &LayoutState, id| {
            let mut r = None;
            st.root.as_ref().unwrap().for_each_node(&mut |n| {
                if let LayoutNode::Split { id: i, ratio, .. } = n
                    && *i == id
                {
                    r = Some(*ratio);
                }
            });
            r.unwrap()
        };
        assert!(
            (ratio_of(&st, v) - 0.3).abs() < 1e-6,
            "hand-sized vertical split kept"
        );
        st.apply(&LayoutAction::Balance { node: None }).unwrap();
        assert!((ratio_of(&st, v) - 0.5).abs() < 1e-6, "balance-all evens it");
        let w = widths(&st);
        assert!((w[0] - w[2]).abs() <= GAP && (w[2] - w[3]).abs() <= GAP, "{w:?}");
    }

    #[test]
    fn balance_errors_and_empty() {
        let mut st = LayoutState::new();
        assert!(st.apply(&LayoutAction::Balance { node: None }).is_ok());
        assert!(st.apply(&LayoutAction::Balance { node: Some(9) }).is_err());
        ins(&mut st, "a", None, Direction::Right);
        let leaf = st.root.as_ref().unwrap().id();
        assert_eq!(
            st.apply(&LayoutAction::Balance { node: Some(leaf) }),
            Err(crate::LayoutError::NotASplit(leaf))
        );
    }

    #[test]
    fn dividers_sit_in_the_gutters() {
        let mut st = row3();
        ins(&mut st, "d", Some("c"), Direction::Down);
        let rects = st.compute_rects(B, GAP);
        let ds = st.dividers(B, GAP);
        assert_eq!(ds.len(), 3, "one per split");
        for d in &ds {
            let thick = if d.axis == Axis::Horizontal {
                d.gutter.w
            } else {
                d.gutter.h
            };
            assert!((thick - GAP).abs() < 1e-3, "{d:?}");
            for (_, r) in &rects {
                let ox = (r.x + r.w).min(d.gutter.x + d.gutter.w) - r.x.max(d.gutter.x);
                let oy = (r.y + r.h).min(d.gutter.y + d.gutter.h) - r.y.max(d.gutter.y);
                assert!(ox <= 1e-3 || oy <= 1e-3, "gutter overlaps a pane: {d:?} {r:?}");
            }
        }
        st.apply(&LayoutAction::ToggleMagnify { block: b("a") }).unwrap();
        assert!(st.dividers(B, GAP).is_empty(), "no dividers while magnified");
    }

    #[test]
    fn ratio_at_round_trips_and_respects_minimums() {
        let mut st = row3();
        let top = st.root.as_ref().unwrap().id();
        for r in [0.2_f32, 0.37, 0.5, 0.81] {
            st.apply(&LayoutAction::Resize { node: top, ratio: r }).unwrap();
            let d = st.dividers(B, GAP).into_iter().find(|d| d.node == top).unwrap();
            let centre = d.gutter.x + d.gutter.w / 2.0;
            let got = st.ratio_at(top, centre, B, GAP, (0.0, 0.0)).unwrap();
            assert!((got - r).abs() < 1e-4, "{r} -> {got}");
        }
        // The second child holds two panes: it needs 2 * 120 + gap.
        let widths =
            |st: &LayoutState| -> Vec<f32> { st.compute_rects(B, GAP).iter().map(|(_, r)| r.w).collect() };
        let hi = st.ratio_at(top, B.w, B, GAP, (120.0, 64.0)).unwrap();
        let mut at = st.clone();
        at.apply(&LayoutAction::Resize { node: top, ratio: hi }).unwrap();
        let w = widths(&at);
        assert!(
            (w[1] - 120.0).abs() < 0.01 && (w[2] - 120.0).abs() < 0.01,
            "{hi}: {w:?}"
        );
        let lo = st.ratio_at(top, -50.0, B, GAP, (120.0, 64.0)).unwrap();
        at.apply(&LayoutAction::Resize { node: top, ratio: lo }).unwrap();
        let w = widths(&at);
        assert!(
            (w[0] - 120.0_f32.max(MIN_RATIO * (B.w - 2.0 * GAP))).abs() < 0.01,
            "{lo}: {w:?}"
        );
        assert_eq!(st.ratio_at(top + 99, 10.0, B, GAP, (0.0, 0.0)), None);
    }

    #[test]
    fn snap_lines_are_chain_equalisers_and_midpoint() {
        let st = row3();
        let top = st.root.as_ref().unwrap().id();
        let inner = st.parent_split(&b("c")).unwrap();
        let third = (B.w + GAP) / 3.0 - GAP / 2.0;
        let lines = st.snap_lines(top, B, GAP);
        assert!(lines.iter().any(|l| (l - third).abs() < 0.01), "{lines:?}");
        assert!(
            lines.iter().any(|l| (l - 2.0 * third - GAP / 2.0).abs() < 0.6),
            "{lines:?}"
        );
        assert!(
            lines.iter().any(|l| (l - B.w / 2.0).abs() < 0.01),
            "midpoint: {lines:?}"
        );
        // The inner split spans the right half: only the 2/3 line falls inside it.
        let inner_lines = st.snap_lines(inner, B, GAP);
        assert!(inner_lines.iter().all(|l| *l > B.w / 2.0), "{inner_lines:?}");
        assert!(
            inner_lines
                .iter()
                .any(|l| (l - (2.0 * (B.w + GAP) / 3.0 - GAP / 2.0)).abs() < 0.01)
        );
        assert_eq!(snap(395.0, &lines, 8.0), third);
        assert_eq!(snap(380.0, &lines, 8.0), 380.0, "beyond the threshold: free");
    }

    fn act(st: &mut LayoutState, a: LayoutAction) {
        st.apply(&a).unwrap();
    }
    fn add(st: &mut LayoutState, block: &str, target: Option<&str>, dir: Direction) {
        act(
            st,
            LayoutAction::Add {
                block: b(block),
                target: target.map(b),
                dir,
            },
        );
    }

    #[test]
    fn add_gives_equal_shares_in_a_row_like_waveterm() {
        let mut st = LayoutState::new();
        add(&mut st, "a", None, Direction::Right);
        for (n, t) in [("b", "a"), ("c", "b"), ("d", "c")] {
            add(&mut st, n, Some(t), Direction::Right);
        }
        let w = widths(&st);
        let (lo, hi) = (
            w.iter().copied().fold(f32::MAX, f32::min),
            w.iter().copied().fold(0.0, f32::max),
        );
        assert!(hi - lo <= 2.0 * GAP, "quarters, not 50/25/12.5: {w:?}");
        assert_eq!(st.focused(), Some(&b("d")), "new pane focused");
    }

    #[test]
    fn add_and_close_keep_hand_sized_proportions() {
        let mut st = LayoutState::new();
        add(&mut st, "a", None, Direction::Right);
        add(&mut st, "b", Some("a"), Direction::Right);
        let top = st.root.as_ref().unwrap().id();
        act(
            &mut st,
            LayoutAction::Resize {
                node: top,
                ratio: 0.75,
            },
        ); // a : b = 3 : 1
        add(&mut st, "c", Some("b"), Direction::Right);
        let w = widths(&st);
        // c gets a third; a and b keep 3 : 1 of the remaining two thirds.
        assert!((w[2] - (B.w - 2.0 * GAP) / 3.0).abs() <= 2.0 * GAP, "{w:?}");
        assert!((w[0] / w[1] - 3.0).abs() < 0.1, "{w:?}");
        act(&mut st, LayoutAction::Close { block: b("c") });
        let w = widths(&st);
        assert!(
            (w[0] / w[1] - 3.0).abs() < 0.1,
            "close shares space proportionally: {w:?}"
        );
    }

    #[test]
    fn close_redistributes_instead_of_giving_the_sibling_everything() {
        let mut st = LayoutState::new();
        add(&mut st, "a", None, Direction::Right);
        add(&mut st, "b", Some("a"), Direction::Right);
        add(&mut st, "c", Some("b"), Direction::Right);
        act(&mut st, LayoutAction::Close { block: b("b") });
        let w = widths(&st);
        assert!((w[0] - w[1]).abs() <= GAP, "a and c split evenly: {w:?}");
        // Remove keeps v1.0 semantics (c would take b's whole slot).
        let mut old = LayoutState::new();
        add(&mut old, "a", None, Direction::Right);
        add(&mut old, "b", Some("a"), Direction::Right);
        add(&mut old, "c", Some("b"), Direction::Right);
        act(&mut old, LayoutAction::Remove { block: b("b") });
        let w = widths(&old);
        assert!(w[1] > 1.5 * w[0], "{w:?}");
    }

    #[test]
    fn close_focus_falls_back_to_the_first_block() {
        let mut st = LayoutState::new();
        add(&mut st, "a", None, Direction::Right);
        add(&mut st, "b", Some("a"), Direction::Down);
        st.focus_stack = vec![b("b")];
        act(&mut st, LayoutAction::Close { block: b("b") });
        assert_eq!(st.focused(), Some(&b("a")));
        assert!(matches!(
            st.apply(&LayoutAction::Close { block: b("a") }),
            Err(crate::LayoutError::LastBlock(_))
        ));
    }

    #[test]
    fn place_fills_five_columns_then_rows_right_to_left() {
        let mut st = LayoutState::new();
        for i in 0..5 {
            act(
                &mut st,
                LayoutAction::Place {
                    block: b(&format!("p{i}")),
                },
            );
        }
        let rs = st.compute_rects(B, GAP);
        assert!(
            rs.iter().all(|(_, r)| (r.h - B.h).abs() < 1e-3),
            "five full-height columns"
        );
        let w: Vec<f32> = rs.iter().map(|(_, r)| r.w).collect();
        assert!(w.iter().all(|x| (x - w[0]).abs() <= 2.0 * GAP), "{w:?}");
        act(&mut st, LayoutAction::Place { block: b("p5") });
        let r = |st: &LayoutState, id: &str| {
            st.compute_rects(B, GAP)
                .into_iter()
                .find(|(x, _)| x == &b(id))
                .unwrap()
                .1
        };
        assert!(
            (r(&st, "p5").x - r(&st, "p4").x).abs() < 1e-3,
            "6th goes under the rightmost column"
        );
        assert!(r(&st, "p5").y > r(&st, "p4").y);
        act(&mut st, LayoutAction::Place { block: b("p6") });
        assert!(
            (r(&st, "p6").x - r(&st, "p3").x).abs() < 1e-3,
            "7th under the next column to the left"
        );
        assert_eq!(st.focused(), Some(&b("p6")));
    }
    #[test]
    fn chain_after_remove_only_for_same_axis_grandparent() {
        let mut st = row3();
        ins(&mut st, "d", Some("a"), Direction::Down);
        // c's parent (b|c) sits in the horizontal chain under the root: removing c shrinks it.
        assert_eq!(
            st.chain_after_remove(&b("c")),
            st.root.as_ref().map(LayoutNode::id)
        );
        // d's parent (a/d) is vertical under a horizontal root: the row keeps its cell count.
        assert_eq!(st.chain_after_remove(&b("d")), None);
        assert_eq!(st.parent_split(&b("zz")), None);
    }
}
