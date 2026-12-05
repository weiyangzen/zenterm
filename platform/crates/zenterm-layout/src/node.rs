//! The binary split tree and its structural operations.
use crate::{Axis, BlockId, Direction, NodeId};
use serde::{Deserialize, Serialize};

/// A node of the split tree: either a pane or a two-way split.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LayoutNode {
    /// A single pane showing one block.
    Leaf { id: NodeId, block: BlockId },
    /// Two children sharing the space along `axis`.
    Split {
        id: NodeId,
        axis: Axis,
        /// Share of the first child, clamped to `MIN_RATIO..=MAX_RATIO`.
        ratio: f32,
        first: Box<LayoutNode>,
        second: Box<LayoutNode>,
    },
}

impl LayoutNode {
    /// This node's id.
    pub fn id(&self) -> NodeId {
        match self {
            LayoutNode::Leaf { id, .. } | LayoutNode::Split { id, .. } => *id,
        }
    }

    /// Visit every block in order (left→right / top→bottom).
    pub fn for_each_block<'a>(&'a self, f: &mut impl FnMut(&'a BlockId)) {
        match self {
            LayoutNode::Leaf { block, .. } => f(block),
            LayoutNode::Split { first, second, .. } => {
                first.for_each_block(f);
                second.for_each_block(f);
            }
        }
    }

    /// Visit every node (pre-order).
    pub fn for_each_node<'a>(&'a self, f: &mut impl FnMut(&'a LayoutNode)) {
        f(self);
        if let LayoutNode::Split { first, second, .. } = self {
            first.for_each_node(f);
            second.for_each_node(f);
        }
    }

    /// Number of leaves.
    pub fn leaf_count(&self) -> usize {
        match self {
            LayoutNode::Leaf { .. } => 1,
            LayoutNode::Split { first, second, .. } => first.leaf_count() + second.leaf_count(),
        }
    }

    /// `true` if some leaf shows `block`.
    pub fn contains(&self, block: &BlockId) -> bool {
        self.find_leaf(block).is_some()
    }

    /// The leaf showing `block`.
    pub fn find_leaf(&self, block: &BlockId) -> Option<&LayoutNode> {
        match self {
            LayoutNode::Leaf { block: b, .. } => (b == block).then_some(self),
            LayoutNode::Split { first, second, .. } => {
                first.find_leaf(block).or_else(|| second.find_leaf(block))
            }
        }
    }

    /// Mutable access to the leaf showing `block`.
    pub(crate) fn find_leaf_mut(&mut self, block: &BlockId) -> Option<&mut LayoutNode> {
        match self {
            LayoutNode::Leaf { block: b, .. } => {
                if b == block {
                    Some(self)
                } else {
                    None
                }
            }
            LayoutNode::Split { first, second, .. } => match first.find_leaf_mut(block) {
                Some(n) => Some(n),
                None => second.find_leaf_mut(block),
            },
        }
    }

    /// Mutable access to the node with `id`.
    pub(crate) fn find_node_mut(&mut self, id: NodeId) -> Option<&mut LayoutNode> {
        if self.id() == id {
            return Some(self);
        }
        match self {
            LayoutNode::Leaf { .. } => None,
            LayoutNode::Split { first, second, .. } => match first.find_node_mut(id) {
                Some(n) => Some(n),
                None => second.find_node_mut(id),
            },
        }
    }

    /// Mutable access to the block shown by the leaf.
    pub(crate) fn block_mut(&mut self) -> Option<&mut BlockId> {
        match self {
            LayoutNode::Leaf { block, .. } => Some(block),
            LayoutNode::Split { .. } => None,
        }
    }

    /// Replace this node by a split holding the old node and a new leaf for
    /// `block` on side `dir`. Ids come from `split_id` and `leaf_id`.
    pub(crate) fn split_with(&mut self, block: BlockId, dir: Direction, split_id: NodeId, leaf_id: NodeId) {
        let old = std::mem::replace(self, placeholder());
        let new_leaf = Box::new(LayoutNode::Leaf { id: leaf_id, block });
        let (first, second) = if dir.is_leading() {
            (new_leaf, Box::new(old))
        } else {
            (Box::new(old), new_leaf)
        };
        *self = LayoutNode::Split {
            id: split_id,
            axis: dir.axis(),
            ratio: 0.5,
            first,
            second,
        };
    }

    /// Remove the leaf showing `block` from a subtree that has at least two
    /// leaves; its parent split is replaced by the sibling. Returns `false` if
    /// no such leaf exists below this node.
    pub(crate) fn remove_descendant(&mut self, block: &BlockId) -> bool {
        let LayoutNode::Split { first, second, .. } = self else {
            return false;
        };
        let is_target = |n: &LayoutNode| matches!(n, LayoutNode::Leaf { block: b, .. } if b == block);
        let keep = if is_target(first) {
            std::mem::replace(second.as_mut(), placeholder())
        } else if is_target(second) {
            std::mem::replace(first.as_mut(), placeholder())
        } else {
            return first.remove_descendant(block) || second.remove_descendant(block);
        };
        *self = keep;
        true
    }
}

/// Non-allocating stand-in used while a node is temporarily moved out.
fn placeholder() -> LayoutNode {
    LayoutNode::Leaf {
        id: 0,
        block: BlockId(String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(id: NodeId, b: &str) -> LayoutNode {
        LayoutNode::Leaf {
            id,
            block: BlockId::from(b),
        }
    }

    fn blocks(n: &LayoutNode) -> Vec<String> {
        let mut v = Vec::new();
        n.for_each_block(&mut |b| v.push(b.0.clone()));
        v
    }

    #[test]
    fn split_with_orders_children_by_side() {
        let mut n = leaf(1, "a");
        n.split_with(BlockId::from("b"), Direction::Left, 2, 3);
        assert_eq!(blocks(&n), ["b", "a"]);
        assert!(matches!(
            n,
            LayoutNode::Split {
                id: 2,
                axis: Axis::Horizontal,
                ..
            }
        ));
        n.find_leaf_mut(&BlockId::from("a"))
            .unwrap()
            .split_with(BlockId::from("c"), Direction::Down, 4, 5);
        assert_eq!(blocks(&n), ["b", "a", "c"]);
        assert_eq!(n.leaf_count(), 3);
        assert_eq!(n.find_leaf(&BlockId::from("c")).map(LayoutNode::id), Some(5));
    }

    #[test]
    fn remove_collapses_parent() {
        let mut n = leaf(1, "a");
        n.split_with(BlockId::from("b"), Direction::Right, 2, 3);
        n.find_leaf_mut(&BlockId::from("b"))
            .unwrap()
            .split_with(BlockId::from("c"), Direction::Down, 4, 5);
        assert!(n.remove_descendant(&BlockId::from("b")));
        assert_eq!(blocks(&n), ["a", "c"]);
        // split 4 collapsed into leaf 5
        assert!(n.find_node_mut(4).is_none());
        assert!(n.find_node_mut(5).is_some());
        assert!(!n.remove_descendant(&BlockId::from("zz")));
        assert!(n.remove_descendant(&BlockId::from("a")));
        assert_eq!(n, leaf(5, "c"));
    }

    #[test]
    fn node_visit_and_lookup() {
        let mut n = leaf(1, "a");
        n.split_with(BlockId::from("b"), Direction::Up, 2, 3);
        let mut ids = Vec::new();
        n.for_each_node(&mut |x| ids.push(x.id()));
        assert_eq!(ids, [2, 3, 1]);
        assert!(n.contains(&BlockId::from("a")) && !n.contains(&BlockId::from("x")));
        assert!(n.find_node_mut(2).unwrap().block_mut().is_none());
        assert!(n.find_node_mut(1).unwrap().block_mut().is_some());
    }
}
