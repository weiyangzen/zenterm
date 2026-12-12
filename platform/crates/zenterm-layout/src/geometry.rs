//! Pure geometry over a [`LayoutState`]: pane rects, drop zones, neighbours.
use crate::{Axis, BlockId, Direction, DropZone, LayoutNode, LayoutState, NodeId, Rect};
use std::collections::HashMap;

/// Share of the bounds the ephemeral overlay occupies (centered).
pub const EPHEMERAL_SCALE: f32 = 0.7;
/// Width of the outer bands (as a fraction of the pane) that map to side zones.
pub const DROP_EDGE_FRACTION: f32 = 0.25;
/// Reference bounds used for directional focus, which has no window size.
const FOCUS_BOUNDS: Rect = Rect::new(0.0, 0.0, 1000.0, 1000.0);
/// Tolerance when testing whether a pane lies beyond an edge.
const EPS: f32 = 1e-3;

/// Cells of `node` along `axis`: a split on `axis` adds up its children, anything else is one
/// (iterative, `PLT-018`).
pub(crate) fn cells(node: &LayoutNode, axis: Axis) -> usize {
    let mut total = 0usize;
    let mut stack = vec![node];
    while let Some(cur) = stack.pop() {
        match cur {
            LayoutNode::Split {
                axis: a,
                first,
                second,
                ..
            } if *a == axis => {
                stack.push(second);
                stack.push(first);
            }
            _ => total += 1,
        }
    }
    total
}

/// Precompute `(horizontal_cells, vertical_cells)` for every node under `root` in a single
/// iterative O(N) post-order pass (`PLT-018`), eliminating O(N²) `cells()` recomputations in
/// `compute_rects`, `dividers`, `balance`, and `snapshot`.
pub(crate) fn precompute_cells(root: &LayoutNode) -> HashMap<NodeId, (usize, usize)> {
    let mut order: Vec<&LayoutNode> = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        order.push(node);
        if let LayoutNode::Split { first, second, .. } = node {
            stack.push(first);
            stack.push(second);
        }
    }
    let mut counts = HashMap::with_capacity(order.len());
    for node in order.into_iter().rev() {
        match node {
            LayoutNode::Leaf { id, .. } => {
                counts.insert(*id, (1usize, 1usize));
            }
            LayoutNode::Split {
                id,
                axis,
                first,
                second,
                ..
            } => {
                let (fh, fv) = counts.get(&first.id()).copied().unwrap_or((1, 1));
                let (sh, sv) = counts.get(&second.id()).copied().unwrap_or((1, 1));
                let pair = match axis {
                    Axis::Horizontal => (fh + sh, 1),
                    Axis::Vertical => (1, fv + sv),
                };
                counts.insert(*id, pair);
            }
        }
    }
    counts
}

#[inline]
pub(crate) fn cached_cells(counts: &HashMap<NodeId, (usize, usize)>, id: NodeId, axis: Axis) -> usize {
    let (h, v) = counts.get(&id).copied().unwrap_or((1, 1));
    match axis {
        Axis::Horizontal => h,
        Axis::Vertical => v,
    }
}

/// Split `rect` for a split node on `axis` whose children hold `a` and `b` cells of its
/// chain. The ratio divides the chain's **content** (its extent without the gutters inside
/// it), so equal shares are equal pixels at every nesting depth (V13 §2.2) and a plain
/// two-pane split is unchanged ([`Rect::split`]).
pub(crate) fn split_cells(rect: Rect, axis: Axis, ratio: f32, gap: f32, a: usize, b: usize) -> (Rect, Rect) {
    let gap = gap.max(0.0);
    let extent = match axis {
        Axis::Horizontal => rect.w,
        Axis::Vertical => rect.h,
    };
    let avail = extent - gap.min(extent);
    let inner = (a + b).saturating_sub(2) as f32 * gap;
    if avail <= inner || avail <= 0.0 {
        return rect.split(axis, ratio, gap);
    }
    let content = avail - inner;
    let first = content * ratio + a.saturating_sub(1) as f32 * gap;
    rect.split(axis, (first / avail).clamp(0.0, 1.0), gap)
}

/// O(1) [`split_cells`] using precomputed cell counts from [`precompute_cells`].
pub(crate) fn split_node_cached(
    node: &LayoutNode,
    rect: Rect,
    gap: f32,
    counts: &HashMap<NodeId, (usize, usize)>,
) -> Option<(Rect, Rect)> {
    let LayoutNode::Split {
        axis,
        ratio,
        first,
        second,
        ..
    } = node
    else {
        return None;
    };
    Some(split_cells(
        rect,
        *axis,
        *ratio,
        gap,
        cached_cells(counts, first.id(), *axis),
        cached_cells(counts, second.id(), *axis),
    ))
}

/// Call `f` for every leaf of `node` with its rect inside `rect`, in order — iterative O(N) (`PLT-018`).
fn visit<'a>(root: &'a LayoutNode, rect: Rect, gap: f32, f: &mut impl FnMut(&'a BlockId, Rect)) {
    let counts = precompute_cells(root);
    let mut stack = vec![(root, rect)];
    while let Some((node, r)) = stack.pop() {
        match node {
            LayoutNode::Leaf { block, .. } => f(block, r),
            LayoutNode::Split { first, second, .. } => {
                let (a, b) = split_node_cached(node, r, gap, &counts).expect("split");
                stack.push((second, b));
                stack.push((first, a));
            }
        }
    }
}

impl LayoutState {
    /// The magnified block, if it is actually part of the tree.
    fn effective_magnified(&self) -> Option<&BlockId> {
        let m = self.magnified.as_ref()?;
        self.root.as_ref().filter(|r| r.contains(m)).map(|_| m)
    }

    /// Visit every visible tree pane with its rect (magnify-aware, no overlay).
    fn visit_visible<'a>(&'a self, bounds: Rect, gap: f32, f: &mut impl FnMut(&'a BlockId, Rect)) {
        if let Some(m) = self.effective_magnified() {
            f(m, bounds);
        } else if let Some(root) = &self.root {
            visit(root, bounds, gap, f);
        }
    }

    /// Pane rectangles inside `bounds`, in tree order, with `gap` pixels
    /// between siblings. Without magnify/ephemeral the rects tile `bounds`
    /// exactly. A magnified block alone fills `bounds` (other panes are hidden).
    /// The ephemeral overlay, if any, is appended last as a centered rect of
    /// 70 % of `bounds`. Allocates only the returned `Vec` (plus the cloned ids).
    pub fn compute_rects(&self, bounds: Rect, gap: f32) -> Vec<(BlockId, Rect)> {
        let tiled = match (&self.root, self.effective_magnified()) {
            (_, Some(_)) => 1,
            (Some(root), None) => root.leaf_count(),
            (None, None) => 0,
        };
        let mut out = Vec::with_capacity(tiled + usize::from(self.ephemeral.is_some()));
        self.visit_visible(bounds, gap, &mut |b, r| out.push((b.clone(), r)));
        if let Some(e) = &self.ephemeral {
            out.push((e.clone(), bounds.centered(EPHEMERAL_SCALE)));
        }
        out
    }

    /// The tree pane under `(x, y)` and the drop zone the point falls into:
    /// within the outer 25 % band of an edge → that side (nearest edge wins in
    /// corners), otherwise [`DropZone::Center`]. Points in gaps or outside
    /// `bounds` yield `None`. The ephemeral overlay is never a drop target.
    pub fn drop_target(&self, bounds: Rect, gap: f32, x: f32, y: f32) -> Option<(BlockId, DropZone)> {
        let mut hit: Option<(&BlockId, Rect)> = None;
        self.visit_visible(bounds, gap, &mut |b, r| {
            if hit.is_none() && r.w > 0.0 && r.h > 0.0 && r.contains(x, y) {
                hit = Some((b, r));
            }
        });
        let (block, r) = hit?;
        let fx = (x - r.x) / r.w;
        let fy = (y - r.y) / r.h;
        let candidates = [
            (fx, DropZone::Left),
            (1.0 - fx, DropZone::Right),
            (fy, DropZone::Top),
            (1.0 - fy, DropZone::Bottom),
        ];
        let (dist, zone) = candidates
            .into_iter()
            .fold((f32::INFINITY, DropZone::Center), |best, c| {
                if c.0 < best.0 { c } else { best }
            });
        let zone = if dist < DROP_EDGE_FRACTION {
            zone
        } else {
            DropZone::Center
        };
        Some((block.clone(), zone))
    }

    /// The tree pane nearest (by center distance) among those lying entirely
    /// on side `dir` of `from`, using the un-magnified tiling. Ties go to the
    /// earlier pane in tree order.
    pub(crate) fn neighbor(&self, from: &BlockId, dir: Direction) -> Option<BlockId> {
        let root = self.root.as_ref()?;
        let mut origin = None;
        visit(root, FOCUS_BOUNDS, 0.0, &mut |b, r| {
            if b == from {
                origin = Some(r);
            }
        });
        let f = origin?;
        let mut best: Option<(&BlockId, f32)> = None;
        visit(root, FOCUS_BOUNDS, 0.0, &mut |b, c| {
            let beyond = match dir {
                Direction::Left => c.x + c.w <= f.x + EPS,
                Direction::Right => c.x >= f.x + f.w - EPS,
                Direction::Up => c.y + c.h <= f.y + EPS,
                Direction::Down => c.y >= f.y + f.h - EPS,
            };
            if b == from || !beyond {
                return;
            }
            let (dx, dy) = (c.center_x() - f.center_x(), c.center_y() - f.center_y());
            let d = dx * dx + dy * dy;
            if best.is_none_or(|(_, bd)| d < bd) {
                best = Some((b, d));
            }
        });
        best.map(|(b, _)| b.clone())
    }
}

#[cfg(test)]
mod tests {
    use crate::{BlockId, Direction, DropZone, LayoutAction, LayoutState, Rect, replay};

    const B: Rect = Rect::new(0.0, 0.0, 1200.0, 800.0);

    fn b(s: &str) -> BlockId {
        BlockId::from(s)
    }

    fn ins(block: &str, target: Option<&str>, dir: Direction) -> LayoutAction {
        LayoutAction::Insert {
            block: b(block),
            target: target.map(b),
            dir,
        }
    }

    /// a | (c / d) with b below a: grid  a c / b d
    fn grid() -> LayoutState {
        replay(&[
            ins("a", None, Direction::Right),
            ins("c", Some("a"), Direction::Right),
            ins("b", Some("a"), Direction::Down),
            ins("d", Some("c"), Direction::Down),
        ])
        .unwrap()
    }

    #[test]
    fn empty_layout_has_no_rects() {
        let s = LayoutState::new();
        assert!(s.compute_rects(B, 4.0).is_empty());
        assert_eq!(s.drop_target(B, 0.0, 10.0, 10.0), None);
    }

    #[test]
    fn grid_rects_with_gap() {
        let rs = grid().compute_rects(B, 10.0);
        let ids: Vec<_> = rs.iter().map(|(id, _)| id.0.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c", "d"]);
        assert_eq!(rs[0].1, Rect::new(0.0, 0.0, 595.0, 395.0));
        assert_eq!(rs[1].1, Rect::new(0.0, 405.0, 595.0, 395.0));
        assert_eq!(rs[2].1, Rect::new(605.0, 0.0, 595.0, 395.0));
        assert_eq!(rs[3].1, Rect::new(605.0, 405.0, 595.0, 395.0));
    }

    #[test]
    fn magnify_and_ephemeral_rects() {
        let mut s = grid();
        s.apply(&LayoutAction::ToggleMagnify { block: b("d") }).unwrap();
        s.apply(&LayoutAction::SetEphemeral { block: b("e") }).unwrap();
        let rs = s.compute_rects(B, 4.0);
        assert_eq!(rs.len(), 2);
        assert_eq!(rs[0], (b("d"), B));
        assert_eq!(rs[1].0, b("e"));
        assert_eq!(rs[1].1, B.centered(0.7));
        assert_eq!(s.drop_target(B, 4.0, 5.0, 400.0), Some((b("d"), DropZone::Left)));
    }

    #[test]
    fn drop_zones_cover_edges_corners_and_gaps() {
        let s = grid();
        // pane a = (0,0,600,400)
        assert_eq!(
            s.drop_target(B, 0.0, 300.0, 200.0),
            Some((b("a"), DropZone::Center))
        );
        assert_eq!(s.drop_target(B, 0.0, 10.0, 200.0), Some((b("a"), DropZone::Left)));
        assert_eq!(
            s.drop_target(B, 0.0, 590.0, 200.0),
            Some((b("a"), DropZone::Right))
        );
        assert_eq!(
            s.drop_target(B, 0.0, 300.0, 390.0),
            Some((b("a"), DropZone::Bottom))
        );
        // corner: nearer to the top edge than to the left edge
        assert_eq!(s.drop_target(B, 0.0, 20.0, 5.0), Some((b("a"), DropZone::Top)));
        // inside the 10px gap between a and c
        assert_eq!(s.drop_target(B, 10.0, 600.0, 100.0), None);
        assert_eq!(s.drop_target(B, 0.0, -5.0, 100.0), None);
        assert_eq!(
            s.drop_target(B, 0.0, 900.0, 600.0),
            Some((b("d"), DropZone::Center))
        );
    }

    #[test]
    fn neighbors_by_direction() {
        let s = grid();
        assert_eq!(s.neighbor(&b("d"), Direction::Left), Some(b("b")));
        assert_eq!(s.neighbor(&b("d"), Direction::Up), Some(b("c")));
        assert_eq!(s.neighbor(&b("a"), Direction::Right), Some(b("c")));
        assert_eq!(s.neighbor(&b("a"), Direction::Down), Some(b("b")));
        assert_eq!(s.neighbor(&b("a"), Direction::Left), None);
        assert_eq!(s.neighbor(&b("zz"), Direction::Left), None);
    }
}
