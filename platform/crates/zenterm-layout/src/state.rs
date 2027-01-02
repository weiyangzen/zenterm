//! [`LayoutState`]: the tree plus focus/magnify/ephemeral, and atomic actions.
use crate::{
    Axis, BlockId, Direction, DropZone, LayoutAction, LayoutError, LayoutNode, MAX_RATIO, MIN_RATIO, NodeId,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Complete layout of one tab. Serialized as the store's `LayoutRecord.tree`.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutState {
    /// The split tree; `None` when the tab has no visible panes.
    pub root: Option<LayoutNode>,
    /// MRU focus history of tree blocks; `[0]` is the focused block.
    pub focus_stack: Vec<BlockId>,
    /// Block that currently fills the whole bounds.
    pub magnified: Option<BlockId>,
    /// Overlay block that is not part of the tree until promoted.
    pub ephemeral: Option<BlockId>,
    /// Panes minimized in this PAGE's bottom dock (disjoint from `root` and `ephemeral`, `PLT-020`).
    pub minimized: Vec<BlockId>,
    /// Next id handed to a new node; greater than every id in the tree.
    pub next_node_id: NodeId,
}

/// Apply `actions` in order to an empty layout; stops at the first error.
pub fn replay(actions: &[LayoutAction]) -> Result<LayoutState, LayoutError> {
    let mut s = LayoutState::new();
    for a in actions {
        s.apply(a)?;
    }
    Ok(s)
}

impl LayoutState {
    /// An empty layout.
    pub fn new() -> Self {
        Self::default()
    }

    /// The focused block, if any. Does not allocate.
    pub fn focused(&self) -> Option<&BlockId> {
        self.focus_stack.first()
    }

    /// Tree blocks in order (left→right / top→bottom). Minimized panes and the ephemeral
    /// overlay are not included.
    pub fn blocks(&self) -> Vec<BlockId> {
        let mut out = Vec::with_capacity(self.root.as_ref().map_or(0, LayoutNode::leaf_count));
        if let Some(root) = &self.root {
            root.for_each_block(&mut |b| out.push(b.clone()));
        }
        out
    }

    /// Panes currently minimized in this PAGE's bottom dock, in minimize order (`PLT-020`).
    pub fn minimized(&self) -> &[BlockId] {
        &self.minimized
    }

    /// Whether `block` is currently minimized in this PAGE (`PLT-020`).
    pub fn is_minimized(&self, block: &BlockId) -> bool {
        self.minimized.iter().any(|b| b == block)
    }

    /// All non-ephemeral blocks belonging to this PAGE: visible tree blocks followed by
    /// minimized blocks (`PLT-020`).
    pub fn all_blocks(&self) -> Vec<BlockId> {
        let mut out = self.blocks();
        out.extend(self.minimized.iter().cloned());
        out
    }

    /// Apply one action atomically: on `Err` the state is unchanged.
    pub fn apply(&mut self, a: &LayoutAction) -> Result<(), LayoutError> {
        let mut next = self.clone();
        next.apply_in_place(a)?;
        debug_assert_eq!(next.validate(), Ok(()), "action {a:?} broke an invariant");
        *self = next;
        Ok(())
    }

    /// Serialize to the persisted JSON form (iteratively, safe for 1,000+ deep trees, `PLT-018`).
    pub fn to_json(&self) -> serde_json::Value {
        let mut map = serde_json::Map::with_capacity(6);
        map.insert(
            "root".into(),
            match &self.root {
                Some(root) => node_to_json_iter(root),
                None => serde_json::Value::Null,
            },
        );
        map.insert(
            "focus_stack".into(),
            serde_json::to_value(&self.focus_stack).unwrap_or(serde_json::Value::Null),
        );
        map.insert(
            "magnified".into(),
            serde_json::to_value(&self.magnified).unwrap_or(serde_json::Value::Null),
        );
        map.insert(
            "ephemeral".into(),
            serde_json::to_value(&self.ephemeral).unwrap_or(serde_json::Value::Null),
        );
        if !self.minimized.is_empty() {
            map.insert(
                "minimized".into(),
                serde_json::to_value(&self.minimized).unwrap_or(serde_json::Value::Null),
            );
        }
        map.insert("next_node_id".into(), serde_json::Value::from(self.next_node_id));
        serde_json::Value::Object(map)
    }

    /// Parse and [`validate`](Self::validate) a persisted layout (iteratively, safe for 1,000+
    /// deep trees without hitting `serde` call-stack or recursion limits, `PLT-018`).
    pub fn from_json(v: &serde_json::Value) -> Result<Self, LayoutError> {
        let obj = v
            .as_object()
            .ok_or_else(|| LayoutError::Json("expected layout JSON object".into()))?;
        let root = match obj.get("root") {
            None | Some(serde_json::Value::Null) => None,
            Some(rv) => Some(node_from_json_iter(rv)?),
        };
        let focus_stack = match obj.get("focus_stack") {
            None => Vec::new(),
            Some(fv) => Vec::<BlockId>::deserialize(fv).map_err(|e| LayoutError::Json(e.to_string()))?,
        };
        let magnified = match obj.get("magnified") {
            None | Some(serde_json::Value::Null) => None,
            Some(mv) => Some(BlockId::deserialize(mv).map_err(|e| LayoutError::Json(e.to_string()))?),
        };
        let ephemeral = match obj.get("ephemeral") {
            None | Some(serde_json::Value::Null) => None,
            Some(ev) => Some(BlockId::deserialize(ev).map_err(|e| LayoutError::Json(e.to_string()))?),
        };
        let minimized = match obj.get("minimized") {
            None | Some(serde_json::Value::Null) => Vec::new(),
            Some(mv) => Vec::<BlockId>::deserialize(mv).map_err(|e| LayoutError::Json(e.to_string()))?,
        };
        let next_node_id = match obj.get("next_node_id") {
            None => 0,
            Some(nv) => NodeId::deserialize(nv).map_err(|e| LayoutError::Json(e.to_string()))?,
        };
        let s = Self {
            root,
            focus_stack,
            magnified,
            ephemeral,
            minimized,
            next_node_id,
        };
        s.validate()?;
        Ok(s)
    }

    /// Check every structural invariant: unique blocks and node ids,
    /// `next_node_id` above every id, ratios finite and within
    /// `MIN_RATIO..=MAX_RATIO`, `focus_stack` a duplicate-free subset of the
    /// tree blocks, `magnified` in the tree, `ephemeral` outside it.
    pub fn validate(&self) -> Result<(), LayoutError> {
        let mut blocks = HashSet::new();
        let mut nodes = HashSet::new();
        let mut err = None;
        if let Some(root) = &self.root {
            root.for_each_node(&mut |n| {
                if err.is_some() {
                    return;
                }
                let id = n.id();
                if !nodes.insert(id) {
                    err = Some(LayoutError::Invalid(format!("duplicate node id {id}")));
                } else if id >= self.next_node_id {
                    err = Some(LayoutError::Invalid(format!(
                        "node id {id} not below next_node_id {}",
                        self.next_node_id
                    )));
                }
                match n {
                    LayoutNode::Leaf { block, .. } if !blocks.insert(block) => {
                        err = Some(LayoutError::DuplicateBlock(block.clone()));
                    }
                    LayoutNode::Split { ratio, .. } if !(MIN_RATIO..=MAX_RATIO).contains(ratio) => {
                        err = Some(LayoutError::Invalid(format!(
                            "ratio {ratio} of node {id} out of range"
                        )));
                    }
                    _ => {}
                }
            });
        }
        if let Some(e) = err {
            return Err(e);
        }
        let mut seen = HashSet::new();
        for f in &self.focus_stack {
            if !blocks.contains(f) {
                return Err(LayoutError::Invalid(format!("focused block {f} not in tree")));
            }
            if !seen.insert(f) {
                return Err(LayoutError::Invalid(format!("block {f} twice in focus stack")));
            }
        }
        if let Some(m) = &self.magnified
            && !blocks.contains(m)
        {
            return Err(LayoutError::Invalid(format!("magnified block {m} not in tree")));
        }
        if let Some(e) = &self.ephemeral
            && blocks.contains(e)
        {
            return Err(LayoutError::Invalid(format!(
                "ephemeral block {e} is also in tree"
            )));
        }
        let mut seen_min = HashSet::with_capacity(self.minimized.len());
        for m in &self.minimized {
            if !seen_min.insert(m) {
                return Err(LayoutError::DuplicateBlock(m.clone()));
            }
            if blocks.contains(m) {
                return Err(LayoutError::Invalid(format!(
                    "minimized block {m} is also in tree"
                )));
            }
            if self.ephemeral.as_ref() == Some(m) {
                return Err(LayoutError::Invalid(format!(
                    "minimized block {m} is also ephemeral"
                )));
            }
        }
        Ok(())
    }

    pub(crate) fn contains(&self, block: &BlockId) -> bool {
        self.root.as_ref().is_some_and(|r| r.contains(block))
    }

    pub(crate) fn require(&self, block: &BlockId) -> Result<(), LayoutError> {
        if self.contains(block) {
            Ok(())
        } else {
            Err(LayoutError::UnknownBlock(block.clone()))
        }
    }

    pub(crate) fn alloc_id(&mut self) -> NodeId {
        let id = self.next_node_id;
        self.next_node_id += 1;
        id
    }

    /// Move `block` (already in the tree) to the front of the MRU stack.
    pub(crate) fn focus_front(&mut self, block: &BlockId) {
        self.focus_stack.retain(|b| b != block);
        self.focus_stack.insert(0, block.clone());
    }

    /// Mutate `self`; may leave it half-updated on error (callers clone first).
    fn apply_in_place(&mut self, a: &LayoutAction) -> Result<(), LayoutError> {
        match a {
            LayoutAction::Insert { block, target, dir } => {
                if self.ephemeral.as_ref() == Some(block) || self.is_minimized(block) {
                    return Err(LayoutError::DuplicateBlock(block.clone()));
                }
                self.insert(block.clone(), target.as_ref(), *dir)?;
                self.focus_front(block);
            }
            LayoutAction::Remove { block } => self.remove(block)?,
            LayoutAction::Focus { block } => {
                self.require(block)?;
                self.focus_front(block);
            }
            LayoutAction::FocusDirection { dir } => {
                let from = self.focused().ok_or(LayoutError::NoFocus)?.clone();
                if let Some(to) = self.neighbor(&from, *dir) {
                    self.focus_front(&to);
                }
            }
            LayoutAction::Resize { node, ratio } => {
                if !ratio.is_finite() {
                    return Err(LayoutError::InvalidRatio(*ratio));
                }
                let n = self
                    .root
                    .as_mut()
                    .and_then(|r| r.find_node_mut(*node))
                    .ok_or(LayoutError::UnknownNode(*node))?;
                match n {
                    LayoutNode::Split { ratio: r, .. } => *r = ratio.clamp(MIN_RATIO, MAX_RATIO),
                    LayoutNode::Leaf { .. } => return Err(LayoutError::NotASplit(*node)),
                }
            }
            LayoutAction::Balance { node } => self.balance(*node)?,
            LayoutAction::Add { block, target, dir } => {
                if self.ephemeral.as_ref() == Some(block) || self.is_minimized(block) {
                    return Err(LayoutError::DuplicateBlock(block.clone()));
                }
                self.add(block.clone(), target.as_ref(), *dir)?;
                self.focus_front(block);
            }
            LayoutAction::Close { block } => self.close(block)?,
            LayoutAction::Place { block } => {
                if self.ephemeral.as_ref() == Some(block) || self.is_minimized(block) {
                    return Err(LayoutError::DuplicateBlock(block.clone()));
                }
                self.place(block.clone())?;
                self.focus_front(block);
            }
            LayoutAction::Swap { a, b } => self.swap(a, b)?,
            LayoutAction::ToggleMagnify { block } => {
                self.require(block)?;
                if self.magnified.as_ref() == Some(block) {
                    self.magnified = None;
                } else {
                    self.magnified = Some(block.clone());
                    self.focus_front(block);
                }
            }
            LayoutAction::SetEphemeral { block } => {
                if self.contains(block) || self.is_minimized(block) {
                    return Err(LayoutError::DuplicateBlock(block.clone()));
                }
                self.ephemeral = Some(block.clone());
            }
            LayoutAction::PromoteEphemeral { dir } => {
                let block = self.ephemeral.take().ok_or(LayoutError::NoEphemeral)?;
                self.insert(block.clone(), None, *dir)?;
                self.focus_front(&block);
            }
            LayoutAction::Move { block, target, zone } => self.move_block(block, target, *zone)?,
            LayoutAction::AddRoot { block, dir } => {
                self.add_root(block.clone(), *dir)?;
                self.focus_front(block);
            }
            LayoutAction::TileGrid { blocks, rows, cols } => self.tile_grid(blocks, *rows, *cols)?,
            LayoutAction::MainSideGrid {
                main,
                side,
                main_ratio,
            } => self.main_side_grid(main, side, *main_ratio)?,
            LayoutAction::Minimize { block } => self.minimize(block)?,
            LayoutAction::Restore { block } => self.restore_minimized(block)?,
            LayoutAction::RemoveFromTab { block } => self.remove_from_tab(block)?,
        }
        Ok(())
    }

    /// Split `target` (default: focused, else the last block) with `block`.
    pub(crate) fn insert(
        &mut self,
        block: BlockId,
        target: Option<&BlockId>,
        dir: Direction,
    ) -> Result<(), LayoutError> {
        if self.contains(&block) {
            return Err(LayoutError::DuplicateBlock(block));
        }
        if self.root.is_none() {
            if let Some(t) = target {
                return Err(LayoutError::UnknownBlock(t.clone()));
            }
            let id = self.alloc_id();
            self.root = Some(LayoutNode::Leaf { id, block });
            return Ok(());
        }
        let target = match target.or_else(|| self.focused()) {
            Some(t) => t.clone(),
            None => self.blocks().pop().ok_or(LayoutError::NoFocus)?,
        };
        let split_id = self.alloc_id();
        let leaf_id = self.alloc_id();
        let leaf = self
            .root
            .as_mut()
            .and_then(|r| r.find_leaf_mut(&target))
            .ok_or_else(|| LayoutError::UnknownBlock(target.clone()))?;
        leaf.split_with(block, dir, split_id, leaf_id);
        Ok(())
    }

    /// Remove `block` from the tree, minimized dock, or ephemeral overlay.
    /// The sole remaining block of a tab cannot be removed ([`LayoutError::LastBlock`]):
    /// closing the last pane closes the tab. When minimized panes remain in the dock,
    /// removing the sole visible pane leaves the tab open with an empty canvas + dock.
    pub(crate) fn remove(&mut self, block: &BlockId) -> Result<(), LayoutError> {
        if self.ephemeral.as_ref() == Some(block) {
            self.ephemeral = None;
            return Ok(());
        }
        if let Some(pos) = self.minimized.iter().position(|b| b == block) {
            if self.root.is_none() && self.minimized.len() == 1 {
                return Err(LayoutError::LastBlock(block.clone()));
            }
            self.minimized.remove(pos);
            return Ok(());
        }
        if matches!(&self.root, Some(LayoutNode::Leaf { block: b, .. }) if b == block) {
            if self.minimized.is_empty() {
                return Err(LayoutError::LastBlock(block.clone()));
            }
            self.root = None;
            self.focus_stack.clear();
            self.magnified = None;
            return Ok(());
        }
        self.remove_from_tree(block)?;
        self.focus_stack.retain(|b| b != block);
        if self.magnified.as_ref() == Some(block) {
            self.magnified = None;
        }
        Ok(())
    }

    /// Detach the leaf for `block`, collapsing its parent split (or clearing `root` when it
    /// is the sole leaf and `allow_empty` is `true`).
    pub(crate) fn remove_from_tree_allow_empty(
        &mut self,
        block: &BlockId,
        allow_empty: bool,
    ) -> Result<(), LayoutError> {
        if matches!(&self.root, Some(LayoutNode::Leaf { block: b, .. }) if b == block) {
            if allow_empty {
                self.root = None;
                return Ok(());
            }
            return Err(LayoutError::LastBlock(block.clone()));
        }
        self.remove_from_tree(block)
    }

    /// Detach the leaf for `block`, collapsing its parent split.
    fn remove_from_tree(&mut self, block: &BlockId) -> Result<(), LayoutError> {
        // A root leaf is never detached (see `remove`), so only splits qualify.
        let removed = self.root.as_mut().is_some_and(|r| r.remove_descendant(block));
        if removed {
            Ok(())
        } else {
            Err(LayoutError::UnknownBlock(block.clone()))
        }
    }

    /// Exchange the blocks shown by two leaves (node ids stay in place).
    fn swap(&mut self, a: &BlockId, b: &BlockId) -> Result<(), LayoutError> {
        let root = self
            .root
            .as_mut()
            .ok_or_else(|| LayoutError::UnknownBlock(a.clone()))?;
        let id_a = root
            .find_leaf(a)
            .map(LayoutNode::id)
            .ok_or_else(|| LayoutError::UnknownBlock(a.clone()))?;
        let id_b = root
            .find_leaf(b)
            .map(LayoutNode::id)
            .ok_or_else(|| LayoutError::UnknownBlock(b.clone()))?;
        if id_a == id_b {
            return Ok(());
        }
        for (id, block) in [(id_a, b), (id_b, a)] {
            if let Some(slot) = root.find_node_mut(id).and_then(LayoutNode::block_mut) {
                *slot = block.clone();
            }
        }
        Ok(())
    }

    /// Drag-and-drop move: side zones re-insert next to `target`, Center swaps.
    fn move_block(&mut self, block: &BlockId, target: &BlockId, zone: DropZone) -> Result<(), LayoutError> {
        if block == target {
            return Err(LayoutError::SameBlock(block.clone()));
        }
        self.require(block)?;
        self.require(target)?;
        let Some(dir) = zone.direction() else {
            return self.swap(block, target);
        };
        self.remove_from_tree(block)?;
        self.insert(block.clone(), Some(target), dir)
    }
}

/// Iterative serializer for [`LayoutNode`] (exact same JSON schema as `#[derive(Serialize)]`,
/// zero recursion even for 1,000+ deep split trees, `PLT-018`).
fn node_to_json_iter(root: &LayoutNode) -> serde_json::Value {
    enum Step<'a> {
        Visit(&'a LayoutNode),
        AssembleSplit { id: NodeId, axis: Axis, ratio: f32 },
    }
    let mut stack = vec![Step::Visit(root)];
    let mut out: Vec<serde_json::Value> = Vec::new();
    while let Some(step) = stack.pop() {
        match step {
            Step::Visit(LayoutNode::Leaf { id, block }) => {
                let mut m = serde_json::Map::with_capacity(3);
                m.insert("type".into(), serde_json::Value::String("leaf".into()));
                m.insert("id".into(), serde_json::Value::from(*id));
                m.insert(
                    "block".into(),
                    serde_json::Value::String(block.as_str().to_owned()),
                );
                out.push(serde_json::Value::Object(m));
            }
            Step::Visit(LayoutNode::Split {
                id,
                axis,
                ratio,
                first,
                second,
            }) => {
                stack.push(Step::AssembleSplit {
                    id: *id,
                    axis: *axis,
                    ratio: *ratio,
                });
                stack.push(Step::Visit(second));
                stack.push(Step::Visit(first));
            }
            Step::AssembleSplit { id, axis, ratio } => {
                let second = out.pop().unwrap_or(serde_json::Value::Null);
                let first = out.pop().unwrap_or(serde_json::Value::Null);
                let mut m = serde_json::Map::with_capacity(6);
                m.insert("type".into(), serde_json::Value::String("split".into()));
                m.insert("id".into(), serde_json::Value::from(id));
                m.insert(
                    "axis".into(),
                    serde_json::to_value(axis).unwrap_or(serde_json::Value::Null),
                );
                m.insert(
                    "ratio".into(),
                    serde_json::to_value(ratio).unwrap_or(serde_json::Value::Null),
                );
                m.insert("first".into(), first);
                m.insert("second".into(), second);
                out.push(serde_json::Value::Object(m));
            }
        }
    }
    out.pop().unwrap_or(serde_json::Value::Null)
}

/// Iterative deserializer for [`LayoutNode`] (zero call-stack recursion even for 1,000+ deep
/// split trees, `PLT-018`).
fn node_from_json_iter(root: &serde_json::Value) -> Result<LayoutNode, LayoutError> {
    enum Step<'a> {
        Parse(&'a serde_json::Value),
        AssembleSplit { id: NodeId, axis: Axis, ratio: f32 },
    }
    let mut stack = vec![Step::Parse(root)];
    let mut out: Vec<LayoutNode> = Vec::new();
    while let Some(step) = stack.pop() {
        match step {
            Step::Parse(val) => {
                let obj = val
                    .as_object()
                    .ok_or_else(|| LayoutError::Json("expected layout node object".into()))?;
                let kind = obj
                    .get("type")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| LayoutError::Json("missing layout node type".into()))?;
                let id = obj
                    .get("id")
                    .ok_or_else(|| LayoutError::Json("missing layout node id".into()))
                    .and_then(|v| NodeId::deserialize(v).map_err(|e| LayoutError::Json(e.to_string())))?;
                match kind {
                    "leaf" => {
                        let block = obj
                            .get("block")
                            .ok_or_else(|| LayoutError::Json("missing leaf block".into()))
                            .and_then(|v| {
                                BlockId::deserialize(v).map_err(|e| LayoutError::Json(e.to_string()))
                            })?;
                        out.push(LayoutNode::Leaf { id, block });
                    }
                    "split" => {
                        let axis = obj
                            .get("axis")
                            .ok_or_else(|| LayoutError::Json("missing split axis".into()))
                            .and_then(|v| {
                                Axis::deserialize(v).map_err(|e| LayoutError::Json(e.to_string()))
                            })?;
                        let ratio = obj
                            .get("ratio")
                            .ok_or_else(|| LayoutError::Json("missing split ratio".into()))
                            .and_then(|v| {
                                f32::deserialize(v).map_err(|e| LayoutError::Json(e.to_string()))
                            })?;
                        let first = obj
                            .get("first")
                            .ok_or_else(|| LayoutError::Json("missing split first child".into()))?;
                        let second = obj
                            .get("second")
                            .ok_or_else(|| LayoutError::Json("missing split second child".into()))?;
                        stack.push(Step::AssembleSplit { id, axis, ratio });
                        stack.push(Step::Parse(second));
                        stack.push(Step::Parse(first));
                    }
                    other => {
                        return Err(LayoutError::Json(format!("unknown layout node type {other:?}")));
                    }
                }
            }
            Step::AssembleSplit { id, axis, ratio } => {
                let second = out
                    .pop()
                    .ok_or_else(|| LayoutError::Json("missing split second node".into()))?;
                let first = out
                    .pop()
                    .ok_or_else(|| LayoutError::Json("missing split first node".into()))?;
                out.push(LayoutNode::Split {
                    id,
                    axis,
                    ratio,
                    first: Box::new(first),
                    second: Box::new(second),
                });
            }
        }
    }
    out.pop()
        .ok_or_else(|| LayoutError::Json("empty layout node".into()))
}
