//! Headless shell state: the workspace model, one tiling [`LayoutState`] (+ block specs)
//! per Layer-2 tab, persistence through `zenterm-store`, and the hot-CWD bus wiring.
//!
//! Everything here is deterministic and GPUI-free so the behaviour contract (focus → bus,
//! context follows the active tab, layouts round-trip through the store, magnify) is unit
//! tested without a window. The GPUI [`crate::WindowShell`] owns one [`ShellCore`] and
//! mounts views for the blocks it describes.

use anyhow::Context as _;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;
use zenterm_core::{Block, LayoutRecord, Tab, Workspace, new_id};
use zenterm_cwd::{ActiveContext, HotCwdBus, RootRef};
use zenterm_layout::{
    Direction, DropZone, GridOptions, LayoutAction, LayoutError, LayoutSnapshot, LayoutState, PresetRatios,
    Rect, RowWeights, SlotAssignment, map_blocks_to_preset, optimize_grid_dims, preset_slots,
};
use zenterm_view_api::{
    BlockId, BlockSpec, DashboardFilter, LayoutControl, LayoutZone, PageModeOp, PageViewMode, Placement,
    PresetKind, ResizeTarget, TabId, WorkspaceId, view_kind,
};
use zenterm_workspace_model::WorkspaceModel;

/// Tab metadata key storing persisted [`TabSynergyState`] (`CHR-022` / `CHR-023`).
pub const TAB_SYNERGY_META_KEY: &str = "synergy_layout";

/// Per-tab synergy view mode & `zenpi`-compatible preset state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabSynergyState {
    #[serde(default)]
    pub mode: PageViewMode,
    #[serde(default)]
    pub preset_kind: PresetKind,
    #[serde(default)]
    pub ratios: PresetRatios,
    #[serde(default)]
    pub row_weights: RowWeights,
    #[serde(default)]
    pub collapsed: BTreeSet<String>,
    #[serde(default)]
    pub slot_bindings: BTreeMap<String, BlockId>,
    #[serde(default)]
    pub preset_bindings: BTreeMap<PresetKind, BTreeMap<String, BlockId>>,
    #[serde(default)]
    pub dashboard_filter: DashboardFilter,
    #[serde(default = "default_suspend_vt")]
    pub suspend_vt: bool,
}

const fn default_suspend_vt() -> bool {
    true
}

impl Default for TabSynergyState {
    fn default() -> Self {
        Self {
            mode: PageViewMode::Freeform,
            preset_kind: PresetKind::Project,
            ratios: PresetRatios::default(),
            row_weights: RowWeights::default(),
            collapsed: BTreeSet::new(),
            slot_bindings: BTreeMap::new(),
            preset_bindings: BTreeMap::new(),
            dashboard_filter: DashboardFilter::All,
            suspend_vt: true,
        }
    }
}

/// Panes of one Layer-2 tab: the split tree plus the spec of every block in it
/// (tree blocks and the ephemeral overlay), plus its synergy view mode.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabPanes {
    /// Tiling tree, focus stack, magnify and ephemeral state.
    pub layout: LayoutState,
    /// Spec of every block the layout references.
    pub specs: BTreeMap<BlockId, BlockSpec>,
    /// Per-page `Freeform | Preset | Dashboard` synergy layout state (`CHR-022`).
    pub synergy: TabSynergyState,
}

impl TabPanes {
    /// Blocks to mount: tree blocks in order, then the ephemeral overlay.
    pub fn mounted_blocks(&self) -> Vec<BlockId> {
        let mut v = self.layout.blocks();
        v.extend(self.layout.ephemeral.iter().cloned());
        v
    }
}

/// Result of [`ShellCore::close_block`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloseBlock {
    /// The block was removed from its tab.
    Closed {
        /// Tab the block lived in.
        tab: TabId,
    },
    /// It is the last pane of its tab: the caller closes the tab instead.
    LastBlock {
        /// Tab the block lives in.
        tab: TabId,
    },
}

/// Default bound on cached in-memory tab layouts (`CHR-018`). Cold tabs are evicted from
/// RAM while their SQLite `layouts` and `blocks` rows stay untouched and reload on demand.
pub const DEFAULT_MAX_CACHED_TABS: usize = 32;

/// Headless shell state. See the module docs.
pub struct ShellCore {
    model: WorkspaceModel,
    bus: Arc<HotCwdBus>,
    tabs: HashMap<TabId, TabPanes>,
    block_to_tab: HashMap<BlockId, TabId>,
    tab_lru: VecDeque<TabId>,
    max_cached_tabs: usize,
    default_kind: String,
}

impl std::fmt::Debug for ShellCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShellCore")
            .field("tabs", &self.tabs.len())
            .field("cached_blocks", &self.block_to_tab.len())
            .field("default_kind", &self.default_kind)
            .finish_non_exhaustive()
    }
}

impl ShellCore {
    /// Wrap a loaded model. New tabs get one block of `default_kind` (normally `term`).
    pub fn new(model: WorkspaceModel, bus: Arc<HotCwdBus>, default_kind: &str) -> Self {
        Self {
            model,
            bus,
            tabs: HashMap::new(),
            block_to_tab: HashMap::new(),
            tab_lru: VecDeque::new(),
            max_cached_tabs: DEFAULT_MAX_CACHED_TABS,
            default_kind: default_kind.to_owned(),
        }
    }

    /// Override the bounded in-memory cached tab limit (`>= 1`).
    pub fn with_max_cached_tabs(mut self, limit: usize) -> Self {
        self.max_cached_tabs = limit.max(1);
        self
    }

    /// Number of Layer-2 tabs currently hydrated in memory.
    pub fn cached_tab_count(&self) -> usize {
        self.tabs.len()
    }

    fn touch_tab_lru(&mut self, tab: &TabId) {
        if self.tab_lru.back() == Some(tab) {
            return;
        }
        if let Some(pos) = self.tab_lru.iter().position(|t| t == tab) {
            self.tab_lru.remove(pos);
        }
        self.tab_lru.push_back(tab.clone());
    }

    fn evict_cold_tabs(&mut self, keep: Option<&TabId>) {
        let active = self.active_tab_id();
        let mut attempts = self.tab_lru.len();
        while self.tabs.len() > self.max_cached_tabs && attempts > 0 {
            attempts -= 1;
            let Some(cand) = self.tab_lru.pop_front() else {
                break;
            };
            if keep == Some(&cand) || active.as_ref() == Some(&cand) {
                self.tab_lru.push_back(cand);
                continue;
            }
            if let Some(panes) = self.tabs.remove(&cand) {
                for b in panes.specs.keys() {
                    self.block_to_tab.remove(b);
                }
            }
        }
    }

    /// The workspace model.
    pub fn model(&self) -> &WorkspaceModel {
        &self.model
    }

    /// The workspace model (mutations must be followed by [`Self::refresh`]).
    pub fn model_mut(&mut self) -> &mut WorkspaceModel {
        &mut self.model
    }

    /// The hot-CWD bus.
    pub fn bus(&self) -> &Arc<HotCwdBus> {
        &self.bus
    }

    /// The active workspace.
    pub fn active_workspace(&self) -> Option<Workspace> {
        self.model.active()
    }

    /// The active tab of the active workspace.
    pub fn active_tab(&self) -> Option<Tab> {
        self.model.active_tab(self.model.active_id()?)
    }

    /// Id of the active tab.
    pub fn active_tab_id(&self) -> Option<TabId> {
        self.active_tab().map(|t| t.id)
    }

    /// Panes of `tab`, if restored.
    pub fn panes(&self, tab: &TabId) -> Option<&TabPanes> {
        self.tabs.get(tab)
    }

    /// Panes of the active tab.
    pub fn active_panes(&self) -> Option<(TabId, &TabPanes)> {
        let id = self.active_tab_id()?;
        self.tabs.get(&id).map(|p| (id, p))
    }

    /// Focused block of the active tab.
    pub fn focused(&self) -> Option<BlockId> {
        self.active_panes().and_then(|(_, p)| p.layout.focused().cloned())
    }

    /// Every block spec of every restored tab.
    pub fn all_specs(&self) -> impl Iterator<Item = &BlockSpec> {
        self.tabs.values().flat_map(|p| p.specs.values())
    }

    /// Spec of a block in any restored tab (O(1) via reverse index).
    pub fn spec(&self, block: &BlockId) -> Option<&BlockSpec> {
        let tab = self.block_to_tab.get(block)?;
        self.tabs.get(tab)?.specs.get(block)
    }

    /// Tab holding `block` (O(1) via reverse index).
    pub fn tab_of(&self, block: &BlockId) -> Option<TabId> {
        self.block_to_tab.get(block).cloned()
    }

    /// Workspace owning `tab` (O(1) via workspace model index).
    pub fn workspace_of(&self, tab: &TabId) -> Option<WorkspaceId> {
        self.model.workspace_of_tab(tab)
    }

    /// Ensure `block`'s owning tab is loaded in memory (waking a hibernated tab from SQLite
    /// on demand) and return its [`TabId`], or `None` if no such block exists in the store.
    pub fn ensure_block_loaded(&mut self, block: &BlockId) -> Option<TabId> {
        if let Some(tab) = self.block_to_tab.get(block).cloned() {
            self.touch_tab_lru(&tab);
            return Some(tab);
        }
        let row = self.model.store().get_block(block).ok().flatten()?;
        self.model.workspace_of_tab(&row.tab_id)?;
        let tab = self.model.store().get_tab(&row.tab_id).ok().flatten()?;
        self.ensure_tab(&tab).ok()?;
        self.block_to_tab.get(block).cloned()
    }

    /// Ensure `tab_id` is hydrated in memory (restoring from SQLite on demand).
    pub fn ensure_tab_by_id(&mut self, tab_id: &TabId) -> anyhow::Result<Option<&TabPanes>> {
        if self.tabs.contains_key(tab_id) {
            self.touch_tab_lru(tab_id);
            return Ok(self.tabs.get(tab_id));
        }
        if self.model.workspace_of_tab(tab_id).is_none() {
            return Ok(None);
        }
        let Some(tab) = self.model.store().get_tab(tab_id)? else {
            return Ok(None);
        };
        self.ensure_tab(&tab).map(Some)
    }

    /// Restore every tab of `ws` (store → layout), creating default panes where none exist.
    pub fn ensure_workspace(&mut self, ws: &WorkspaceId) -> anyhow::Result<()> {
        for tab in self.model.tabs(ws) {
            self.ensure_tab(&tab)?;
        }
        Ok(())
    }

    /// Restore `tab` from the store, or create its default single-pane layout.
    pub fn ensure_tab(&mut self, tab: &Tab) -> anyhow::Result<&TabPanes> {
        if !self.tabs.contains_key(&tab.id) {
            let panes = match self.restore(tab) {
                Ok(Some(p)) => p,
                Ok(None) => self.default_panes(tab)?,
                Err(e) => {
                    tracing::warn!(tab = %tab.id, error = %e, "discarding unreadable layout");
                    self.default_panes(tab)?
                }
            };
            for id in panes.specs.keys() {
                self.block_to_tab.insert(id.clone(), tab.id.clone());
            }
            self.tabs.insert(tab.id.clone(), panes);
        }
        self.touch_tab_lru(&tab.id);
        self.evict_cold_tabs(Some(&tab.id));
        self.tabs
            .get(&tab.id)
            .context("tab panes vanished while restoring")
    }

    /// Read the persisted layout + block rows of `tab`. A layout that references a block
    /// without a row keeps the block with an empty spec (it mounts as a placeholder).
    fn restore(&self, tab: &Tab) -> anyhow::Result<Option<TabPanes>> {
        let store = self.model.store();
        let Some(rec) = store.get_layout(&tab.id)? else {
            return Ok(None);
        };
        let layout = LayoutState::from_json(&rec.tree)?;
        if layout.root.is_none() {
            return Ok(None);
        }
        let mut rows: HashMap<BlockId, Block> = store
            .list_blocks(&tab.id)?
            .into_iter()
            .map(|b| (b.id.clone(), b))
            .collect();
        let mut specs = BTreeMap::new();
        let referenced = layout
            .blocks()
            .into_iter()
            .chain(layout.ephemeral.iter().cloned());
        for id in referenced {
            let spec = match rows.remove(&id) {
                Some(b) => spec_of(b),
                None => BlockSpec::new(id.clone(), ""),
            };
            specs.insert(id, spec);
        }
        for orphan in rows.into_keys() {
            store.delete_block(&orphan)?;
        }
        let mut synergy = tab
            .meta
            .get(TAB_SYNERGY_META_KEY)
            .and_then(|v| serde_json::from_value::<TabSynergyState>(v.clone()).ok())
            .unwrap_or_default();
        // Preset / Dashboard switcher UI is hidden pending b3ehive v3.3 redesign
        // (`blueprints/V182_B3EHIVE_V33_MODES_DISCUSSION.md`); always open persisted tabs
        // in Freeform so no tab saved in v1.8.0/v1.8.1 gets trapped without a switcher.
        synergy.mode = PageViewMode::Freeform;
        Ok(Some(TabPanes {
            layout,
            specs,
            synergy,
        }))
    }

    /// One block of the default kind rooted at the tab folder.
    fn default_panes(&self, tab: &Tab) -> anyhow::Result<TabPanes> {
        let spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), &self.default_kind)
            .with_cwd(&tab.root_path);
        let mut panes = TabPanes::default();
        panes.layout.apply(&LayoutAction::Insert {
            block: spec.block_id.clone(),
            target: None,
            dir: Direction::Right,
        })?;
        self.persist_block(&tab.id, &spec)?;
        panes.specs.insert(spec.block_id.clone(), spec);
        self.persist_layout(&tab.id, &panes.layout)?;
        Ok(panes)
    }

    /// Apply a layout action to `tab` and persist it. Focus changes in the active tab are
    /// reported to the hot-CWD bus.
    pub fn apply(&mut self, tab: &TabId, action: &LayoutAction) -> anyhow::Result<()> {
        let panes = self.tabs.get_mut(tab).context("unknown tab")?;
        panes.layout.apply(action)?;
        let layout = panes.layout.clone();
        self.persist_layout(tab, &layout)?;
        if self.active_tab_id().as_ref() == Some(tab) {
            self.bus.set_focus(layout.focused().cloned());
        }
        Ok(())
    }

    /// Add a block to `tab` at `placement` (relative to the focused block) and persist it.
    /// [`Placement::NewTab`] is treated as a split right; the caller creates the tab.
    pub fn add_block(&mut self, tab: &TabId, spec: BlockSpec, placement: Placement) -> anyhow::Result<()> {
        self.add_block_targeted(tab, spec, placement, None)
    }

    /// Add a block to `tab` at `placement`, optionally anchored to an explicit `target_block`.
    pub fn add_block_targeted(
        &mut self,
        tab: &TabId,
        spec: BlockSpec,
        placement: Placement,
        target_block: Option<&BlockId>,
    ) -> anyhow::Result<()> {
        let id = spec.block_id.clone();
        let panes = self.tabs.get(tab).context("unknown tab")?;
        if let Some(target) = target_block
            && !panes.specs.contains_key(target)
        {
            anyhow::bail!("unknown target block {target} in tab {tab}");
        }
        let replaced = match placement {
            Placement::ReplaceFocused => target_block.cloned().or_else(|| panes.layout.focused().cloned()),
            _ => None,
        };
        let old_overlay = match placement {
            Placement::Ephemeral => panes.layout.ephemeral.clone(),
            _ => None,
        };
        let action = match placement {
            // Interactive splits are proportional (V13 §2.2): the new pane gets 1 / n of its row.
            Placement::SplitDown => LayoutAction::Add {
                block: id.clone(),
                target: target_block.cloned(),
                dir: Direction::Down,
            },
            Placement::SplitRootDown => LayoutAction::AddRoot {
                block: id.clone(),
                dir: Direction::Down,
            },
            Placement::SplitRootRight => LayoutAction::AddRoot {
                block: id.clone(),
                dir: Direction::Right,
            },
            Placement::Ephemeral => LayoutAction::SetEphemeral { block: id.clone() },
            Placement::SplitRight | Placement::NewTab | Placement::ReplaceFocused => LayoutAction::Add {
                block: id.clone(),
                target: target_block.cloned(),
                dir: Direction::Right,
            },
        };
        self.persist_block(tab, &spec)?;
        if let Err(e) = self.apply(tab, &action) {
            self.model.store().delete_block(&id)?;
            return Err(e);
        }
        if let Some(panes) = self.tabs.get_mut(tab) {
            panes.specs.insert(id.clone(), spec);
            self.block_to_tab.insert(id, tab.clone());
        }
        if let Some(old) = old_overlay {
            // `SetEphemeral` already dropped it from the layout.
            self.discard_spec(tab, &old)?;
        }
        if let Some(old) = replaced {
            self.close_block(&old)?;
        }
        Ok(())
    }

    /// Open `specs` atomically in a strictly balanced `rows × cols` bento grid inside `tab`.
    ///
    /// When `replace_existing` is `true` (or existing blocks + new specs exceed `rows * cols`),
    /// previous blocks in `tab` are cleanly replaced and removed from the store. Otherwise,
    /// existing live blocks stay intact and the new `specs` join them in the tiled grid.
    pub fn open_grid(
        &mut self,
        tab: &TabId,
        rows: u8,
        cols: u8,
        specs: Vec<BlockSpec>,
        replace_existing: bool,
    ) -> anyhow::Result<Vec<BlockId>> {
        if specs.is_empty() {
            anyhow::bail!("open_grid requires at least one block spec");
        }
        let capacity = (rows as usize).saturating_mul(cols as usize);
        if specs.len() > capacity {
            anyhow::bail!("{} specs exceed {rows}x{cols} grid capacity", specs.len());
        }
        let existing: Vec<BlockId> = self.tabs.get(tab).context("unknown tab")?.layout.blocks();
        let keep_existing = !replace_existing && existing.len() + specs.len() <= capacity;
        let mut all_blocks: Vec<BlockId> =
            Vec::with_capacity(specs.len() + if keep_existing { existing.len() } else { 0 });
        if keep_existing {
            all_blocks.extend(existing.iter().cloned());
        }
        let new_ids: Vec<BlockId> = specs.iter().map(|s| s.block_id.clone()).collect();
        all_blocks.extend(new_ids.iter().cloned());

        let mut persisted: Vec<BlockId> = Vec::with_capacity(specs.len());
        for spec in &specs {
            if let Err(e) = self.persist_block(tab, spec) {
                for id in &persisted {
                    let _ = self.model.store().delete_block(id);
                }
                return Err(e);
            }
            persisted.push(spec.block_id.clone());
        }

        if let Err(e) = self.apply(
            tab,
            &LayoutAction::TileGrid {
                blocks: all_blocks,
                rows,
                cols,
            },
        ) {
            for id in &persisted {
                let _ = self.model.store().delete_block(id);
            }
            return Err(e);
        }

        if !keep_existing {
            for old in existing {
                self.discard_spec(tab, &old)?;
            }
        }
        if let Some(panes) = self.tabs.get_mut(tab) {
            for spec in specs {
                let id = spec.block_id.clone();
                panes.specs.insert(id.clone(), spec);
                self.block_to_tab.insert(id, tab.clone());
            }
        }
        Ok(new_ids)
    }

    /// Apply a structured [`LayoutControl`] mutation to `tab` without restarting any live blocks.
    /// Returns `Some((rows, cols))` when [`LayoutControl::Optimize`] chose a grid geometry.
    pub fn apply_layout_op(
        &mut self,
        tab: &TabId,
        op: &LayoutControl,
        area: Rect,
        gap: f32,
        header_px: f32,
        cell_px: (f32, f32),
    ) -> anyhow::Result<Option<(u8, u8)>> {
        let to_drop = |z: LayoutZone| match z {
            LayoutZone::Left => DropZone::Left,
            LayoutZone::Right => DropZone::Right,
            LayoutZone::Top => DropZone::Top,
            LayoutZone::Bottom => DropZone::Bottom,
            LayoutZone::Center => DropZone::Center,
        };
        match op {
            LayoutControl::Move { block, target, zone } => {
                self.move_block(block, target, to_drop(*zone))?;
                Ok(None)
            }
            LayoutControl::Swap { a, b } => {
                self.move_block(a, b, DropZone::Center)?;
                Ok(None)
            }
            LayoutControl::Resize { target, ratio } => {
                let panes = self.tabs.get(tab).context("unknown tab")?;
                let node = match target {
                    ResizeTarget::Node(id) => *id,
                    ResizeTarget::Block(block) => panes
                        .layout
                        .parent_split(block)
                        .with_context(|| format!("block {block} has no parent split to resize"))?,
                };
                self.apply(
                    tab,
                    &LayoutAction::Resize {
                        node,
                        ratio: ratio.clamp(0.10, 0.90),
                    },
                )?;
                Ok(None)
            }
            LayoutControl::Balance { node } => {
                self.apply(tab, &LayoutAction::Balance { node: *node })?;
                Ok(None)
            }
            LayoutControl::Optimize {
                min_cols,
                min_rows,
                target_aspect,
                rows,
                cols,
            } => {
                let blocks = self.tabs.get(tab).context("unknown tab")?.layout.blocks();
                if blocks.is_empty() {
                    anyhow::bail!("tab {tab} has no blocks to optimize");
                }
                let plan = optimize_grid_dims(
                    blocks.len(),
                    (area.w.max(1.0), area.h.max(1.0)),
                    cell_px,
                    GridOptions {
                        gap_px: gap,
                        header_px,
                        min_cols: *min_cols,
                        min_rows: *min_rows,
                        target_aspect: *target_aspect,
                        rows: *rows,
                        cols: *cols,
                        ..GridOptions::default()
                    },
                );
                self.apply(
                    tab,
                    &LayoutAction::TileGrid {
                        blocks,
                        rows: plan.rows,
                        cols: plan.cols,
                    },
                )?;
                Ok(Some((plan.rows, plan.cols)))
            }
        }
    }

    /// Serializable layout snapshot of `tab` inside `bounds`.
    pub fn layout_snapshot(&self, tab: &TabId, bounds: Rect, gap: f32) -> anyhow::Result<LayoutSnapshot> {
        let panes = self.tabs.get(tab).context("unknown tab")?;
        Ok(panes.layout.snapshot(bounds, gap))
    }

    /// Forget a block's spec, store row and bus state.
    fn discard_spec(&mut self, tab: &TabId, block: &BlockId) -> anyhow::Result<()> {
        if let Some(p) = self.tabs.get_mut(tab) {
            p.specs.remove(block);
        }
        self.block_to_tab.remove(block);
        self.model.store().delete_block(block)?;
        self.bus.remove_block(block);
        Ok(())
    }

    /// Close `block`. The last pane of a tab is never removed here.
    pub fn close_block(&mut self, block: &BlockId) -> anyhow::Result<CloseBlock> {
        let tab = self.ensure_block_loaded(block).context("unknown block")?;
        // The freed space is shared proportionally among the row (V13 §2.2).
        match self.apply(&tab, &LayoutAction::Close { block: block.clone() }) {
            Ok(()) => {}
            Err(e) if matches!(e.downcast_ref::<LayoutError>(), Some(LayoutError::LastBlock(_))) => {
                return Ok(CloseBlock::LastBlock { tab });
            }
            Err(e) => return Err(e),
        }
        self.discard_spec(&tab, block)?;
        Ok(CloseBlock::Closed { tab })
    }

    /// Focus `block` in its tab (moving it to the MRU front) and tell the bus.
    pub fn focus(&mut self, block: &BlockId) -> anyhow::Result<()> {
        let tab = self.ensure_block_loaded(block).context("unknown block")?;
        let panes = self.tabs.get(&tab).context("unknown tab")?;
        if panes.layout.ephemeral.as_ref() == Some(block) {
            // The overlay is not part of the focus stack; it still becomes the hot block.
            self.bus.set_focus(Some(block.clone()));
            return Ok(());
        }
        if panes.layout.focused() == Some(block) {
            self.bus.set_focus(Some(block.clone()));
            return Ok(());
        }
        self.apply(&tab, &LayoutAction::Focus { block: block.clone() })
    }

    /// `Cmd+M`: magnify / un-magnify the focused pane of the active tab. Returns whether a
    /// pane is magnified afterwards.
    pub fn toggle_magnify(&mut self) -> anyhow::Result<bool> {
        let (tab, panes) = self.active_panes().context("no active tab")?;
        let block = panes.layout.focused().cloned().context("no focused pane")?;
        self.apply(&tab, &LayoutAction::ToggleMagnify { block })?;
        Ok(self.tabs.get(&tab).is_some_and(|p| p.layout.magnified.is_some()))
    }

    /// Drag-and-drop: move `block` next to `target` (side zones: a proportional close and
    /// add, V13 §2.2) or swap (centre).
    pub fn move_block(&mut self, block: &BlockId, target: &BlockId, zone: DropZone) -> anyhow::Result<()> {
        let tab = self.ensure_block_loaded(block).context("unknown block")?;
        match zone.direction() {
            Some(dir) if block != target => self.apply_all(
                &tab,
                &[
                    LayoutAction::Close { block: block.clone() },
                    LayoutAction::Add {
                        block: block.clone(),
                        target: Some(target.clone()),
                        dir,
                    },
                ],
            ),
            _ => self.apply(
                &tab,
                &LayoutAction::Move {
                    block: block.clone(),
                    target: target.clone(),
                    zone,
                },
            ),
        }
    }

    /// Promote the ephemeral overlay of the active tab into the tree (proportional add).
    pub fn promote_ephemeral(&mut self) -> anyhow::Result<()> {
        let (tab, panes) = self.active_panes().context("no active tab")?;
        let block = panes.layout.ephemeral.clone().context("no overlay")?;
        self.apply_all(
            &tab,
            &[
                LayoutAction::Remove { block: block.clone() },
                LayoutAction::Add {
                    block,
                    target: None,
                    dir: Direction::Right,
                },
            ],
        )
    }

    /// Apply `actions` to `tab` as one step (all or nothing) and persist once.
    pub fn apply_all(&mut self, tab: &TabId, actions: &[LayoutAction]) -> anyhow::Result<()> {
        let panes = self.tabs.get_mut(tab).context("unknown tab")?;
        let mut next = panes.layout.clone();
        for a in actions {
            next.apply(a)?;
        }
        panes.layout = next.clone();
        self.persist_layout(tab, &next)?;
        if self.active_tab_id().as_ref() == Some(tab) {
            self.bus.set_focus(next.focused().cloned());
        }
        Ok(())
    }

    /// Add a block with no explicit target (rail launchers, `Cmd+E`): WaveTerm grid fill —
    /// a new column while the row has fewer than five, then rows (V13 §2.2).
    pub fn place_block(&mut self, tab: &TabId, spec: BlockSpec) -> anyhow::Result<()> {
        let id = spec.block_id.clone();
        self.persist_block(tab, &spec)?;
        if let Err(e) = self.apply(tab, &LayoutAction::Place { block: id.clone() }) {
            self.model.store().delete_block(&id)?;
            return Err(e);
        }
        if let Some(panes) = self.tabs.get_mut(tab) {
            panes.specs.insert(id.clone(), spec);
            self.block_to_tab.insert(id, tab.clone());
        }
        Ok(())
    }

    /// Divider drag: set split `node`'s ratio in memory only (one store write per drag, on
    /// [`commit_layout`](Self::commit_layout)).
    pub fn resize_live(
        &mut self,
        tab: &TabId,
        node: zenterm_layout::NodeId,
        ratio: f32,
    ) -> anyhow::Result<()> {
        let panes = self.tabs.get_mut(tab).context("unknown tab")?;
        panes.layout.apply(&LayoutAction::Resize { node, ratio })?;
        Ok(())
    }

    /// Persist `tab`'s current layout (end of a divider drag).
    pub fn commit_layout(&mut self, tab: &TabId) -> anyhow::Result<()> {
        let layout = self.tabs.get(tab).context("unknown tab")?.layout.clone();
        self.persist_layout(tab, &layout)
    }

    /// Balance the chain of split `node` (`None`: every chain) in the active tab.
    pub fn balance(&mut self, node: Option<zenterm_layout::NodeId>) -> anyhow::Result<()> {
        let tab = self.active_tab_id().context("no active tab")?;
        self.apply(&tab, &LayoutAction::Balance { node })
    }

    /// Pane rects of the active tab inside `bounds`.
    pub fn rects(&self, bounds: Rect, gap: f32) -> Vec<(BlockId, Rect)> {
        self.active_panes()
            .map(|(_, p)| p.layout.compute_rects(bounds, gap))
            .unwrap_or_default()
    }

    /// Record a terminal's new cwd in its spec (so it restores there). Returns `true` if
    /// the stored spec changed.
    pub fn note_cwd(&mut self, block: &BlockId, cwd: &str) -> anyhow::Result<bool> {
        let Some(tab) = self.tab_of(block) else {
            return Ok(false);
        };
        let Some(spec) = self.tabs.get_mut(&tab).and_then(|p| p.specs.get_mut(block)) else {
            return Ok(false);
        };
        if spec.cwd.as_deref() == Some(cwd) {
            return Ok(false);
        }
        spec.cwd = Some(cwd.to_owned());
        let spec = spec.clone();
        self.persist_block(&tab, &spec)?;
        Ok(true)
    }

    /// Merge `updates` into `block`'s spec meta (`null` removes a key) and persist atomically
    /// to SQLite without overwriting unrelated columns (`cwd`, `connection`, other meta keys).
    /// Returns `false` for unknown blocks.
    pub fn merge_meta(
        &mut self,
        block: &BlockId,
        updates: &serde_json::Map<String, serde_json::Value>,
    ) -> anyhow::Result<bool> {
        let Some(tab) = self.ensure_block_loaded(block) else {
            return Ok(false);
        };
        let Some(spec) = self.tabs.get_mut(&tab).and_then(|p| p.specs.get_mut(block)) else {
            return Ok(false);
        };
        for (k, v) in updates {
            match v {
                serde_json::Value::Null => spec.meta.remove(k),
                v => spec.meta.insert(k.clone(), v.clone()),
            };
        }
        if !self.model.store().merge_block_meta(block, updates)? {
            let spec = spec.clone();
            self.persist_block(&tab, &spec)?;
        }
        Ok(true)
    }

    /// Update only the in-memory cached `spec.meta` for `block` when SQLite has already been
    /// updated synchronously via [`Store::merge_block_meta`].
    pub fn merge_meta_cached(
        &mut self,
        block: &BlockId,
        updates: &serde_json::Map<String, serde_json::Value>,
    ) {
        let Some(tab) = self.tab_of(block) else {
            return;
        };
        let Some(spec) = self.tabs.get_mut(&tab).and_then(|p| p.specs.get_mut(block)) else {
            return;
        };
        for (k, v) in updates {
            match v {
                serde_json::Value::Null => spec.meta.remove(k),
                v => spec.meta.insert(k.clone(), v.clone()),
            };
        }
    }

    /// The bus context for the active workspace / tab.
    pub fn active_context(&self) -> ActiveContext {
        let Some(ws) = self.model.active() else {
            return ActiveContext::default();
        };
        let tab = self.model.active_tab(&ws.id);
        let tab_term_blocks = tab
            .as_ref()
            .and_then(|t| self.tabs.get(&t.id))
            .map(|p| {
                p.mounted_blocks()
                    .into_iter()
                    .filter(|b| p.specs.get(b).is_some_and(|s| s.view == view_kind::TERM))
                    .collect()
            })
            .unwrap_or_default();
        ActiveContext {
            tab: tab.map(|t| RootRef {
                id: t.id.to_string(),
                connection: ws.connection.clone(),
                git_branch: t.branch().map(str::to_owned),
                root: t.root_path,
            }),
            workspace: Some(RootRef {
                id: ws.id.to_string(),
                connection: ws.connection,
                root: ws.root_path,
                git_branch: None,
            }),
            tab_term_blocks,
        }
    }

    /// Restore ONLY the active tab (never eagerly hydrating all 512 tabs of a workspace,
    /// `CHR-018`) and push the active context + focused block to the bus.
    pub fn refresh(&mut self) -> anyhow::Result<()> {
        if let Some(tab) = self.active_tab() {
            self.ensure_tab(&tab)?;
        }
        self.bus.set_context(self.active_context());
        self.bus.set_focus(self.focused());
        Ok(())
    }

    /// Drop panes of tabs the model no longer has; returns their blocks (to unmount).
    pub fn forget_closed(&mut self) -> Vec<BlockId> {
        let dead: Vec<TabId> = self
            .tabs
            .keys()
            .filter(|t| self.model.workspace_of_tab(t).is_none())
            .cloned()
            .collect();
        let mut gone = Vec::new();
        if dead.is_empty() {
            return gone;
        }
        for t in &dead {
            if let Some(p) = self.tabs.remove(t) {
                for b in p.specs.into_keys() {
                    self.block_to_tab.remove(&b);
                    self.bus.remove_block(&b);
                    gone.push(b);
                }
            }
        }
        self.tab_lru.retain(|t| self.tabs.contains_key(t));
        gone
    }

    fn persist_layout(&self, tab: &TabId, layout: &LayoutState) -> anyhow::Result<()> {
        self.model
            .store()
            .put_layout(&LayoutRecord::new(tab.clone(), layout.to_json()))?;
        Ok(())
    }

    fn persist_block(&self, tab: &TabId, spec: &BlockSpec) -> anyhow::Result<()> {
        let mut b = Block::new(tab.clone(), &spec.view);
        b.id = spec.block_id.clone();
        b.connection = spec.connection.clone();
        b.cwd = spec.cwd.clone();
        b.meta = spec.meta.clone();
        self.model.store().put_block(&b)?;
        Ok(())
    }

    /// Return the active tab's synergy view state (`Freeform` default).
    pub fn active_synergy(&self) -> TabSynergyState {
        self.active_panes()
            .map(|(_, p)| p.synergy.clone())
            .unwrap_or_default()
    }

    /// Compute the deterministic slot-binding & overflow list for `tab` in `Preset` mode.
    pub fn preset_assignment(&self, tab: &TabId) -> Option<SlotAssignment> {
        let p = self.tabs.get(tab)?;
        let blocks = p.layout.blocks();
        Some(map_blocks_to_preset(
            p.synergy.preset_kind,
            &p.synergy.slot_bindings,
            &blocks,
        ))
    }

    /// Apply a [`PageModeOp`] to `tab` with ZERO block removals or PTY restarts, persisting
    /// the updated [`TabSynergyState`] inside `tab.meta["synergy_layout"]`.
    pub fn apply_page_mode_op(&mut self, tab: &TabId, op: PageModeOp) -> anyhow::Result<TabSynergyState> {
        let Some(p) = self.tabs.get_mut(tab) else {
            anyhow::bail!("tab {tab} not hydrated");
        };
        let mut next = p.synergy.clone();
        match op {
            PageModeOp::SetFreeform => {
                next.mode = PageViewMode::Freeform;
            }
            PageModeOp::SetPreset { kind } => {
                if !next.slot_bindings.is_empty() {
                    next.preset_bindings
                        .insert(next.preset_kind, next.slot_bindings.clone());
                }
                next.mode = PageViewMode::Preset;
                next.preset_kind = kind;
                let seed = next.preset_bindings.get(&kind).unwrap_or(&next.slot_bindings);
                let assigned = map_blocks_to_preset(kind, seed, &p.layout.blocks());
                next.preset_bindings.insert(kind, assigned.bindings.clone());
                next.slot_bindings = assigned.bindings;
            }
            PageModeOp::SetDashboard {
                filter,
                headless_suspend_vt,
            } => {
                next.mode = PageViewMode::Dashboard;
                next.dashboard_filter = filter;
                next.suspend_vt = headless_suspend_vt;
            }
            PageModeOp::SetPresetRatios { left, center, right } => {
                let ratios = PresetRatios { left, center, right };
                if !ratios.is_valid() {
                    anyhow::bail!("invalid preset ratios: {ratios:?} (each 5..=90, sum 100)");
                }
                next.ratios = ratios;
            }
            PageModeOp::ToggleCollapseSlot { slot } => {
                if !preset_slots(next.preset_kind).iter().any(|s| s.id == slot) {
                    anyhow::bail!("unknown slot `{slot}` for preset `{}`", next.preset_kind);
                }
                if !next.collapsed.remove(&slot) {
                    next.collapsed.insert(slot);
                }
            }
        }
        p.synergy = next.clone();
        self.persist_synergy(tab, &next)?;
        Ok(next)
    }

    fn persist_synergy(&self, tab_id: &TabId, synergy: &TabSynergyState) -> anyhow::Result<()> {
        let store = self.model.store();
        if let Some(mut tab) = store.get_tab(tab_id)? {
            tab.meta
                .insert(TAB_SYNERGY_META_KEY.to_owned(), serde_json::to_value(synergy)?);
            store.put_tab(&tab)?;
        }
        Ok(())
    }
}

/// A persisted block row as a view spec.
fn spec_of(b: Block) -> BlockSpec {
    BlockSpec {
        block_id: b.id,
        view: b.view,
        connection: b.connection,
        cwd: b.cwd,
        meta: b.meta,
        env: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_store::Store;
    use zenterm_view_api::{ConnectionRef, ThemeMode};
    use zenterm_workspace_model::OpenOutcome;

    struct Fixture {
        core: ShellCore,
        store: Arc<Store>,
        _dirs: Vec<tempfile::TempDir>,
    }

    fn fixture(workspaces: usize) -> Fixture {
        let store = Arc::new(Store::open_in_memory().expect("store"));
        let mut model = WorkspaceModel::load(store.clone()).expect("model");
        let dirs: Vec<_> = (0..workspaces)
            .map(|_| tempfile::tempdir().expect("tmp"))
            .collect();
        for d in &dirs {
            let out = model.open_folder(d.path(), ConnectionRef::Local).expect("open");
            assert!(matches!(out, OpenOutcome::Opened(_)));
        }
        let bus = HotCwdBus::new("/home/fixture");
        let mut core = ShellCore::new(model, bus, view_kind::TERM);
        core.refresh().expect("refresh");
        Fixture {
            core,
            store,
            _dirs: dirs,
        }
    }

    fn split(core: &mut ShellCore, kind: &str, placement: Placement) -> BlockId {
        let tab = core.active_tab_id().expect("tab");
        let spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), kind);
        let id = spec.block_id.clone();
        core.add_block(&tab, spec, placement).expect("add");
        id
    }

    #[test]
    fn new_tab_gets_one_default_block_at_its_root() {
        let f = fixture(1);
        let (tab, panes) = f.core.active_panes().expect("panes");
        assert_eq!(panes.layout.blocks().len(), 1);
        let spec = panes.specs.values().next().expect("spec");
        assert_eq!(spec.view, view_kind::TERM);
        let root = f.core.model().tabs(&f.core.workspace_of(&tab).expect("ws"))[0]
            .root_path
            .clone();
        assert_eq!(spec.cwd.as_deref(), Some(root.as_str()));
    }

    #[test]
    fn focus_sets_hot_cwd_focus() {
        let mut f = fixture(1);
        let first = f.core.focused().expect("focused");
        let second = split(&mut f.core, view_kind::TERM, Placement::SplitRight);
        assert_eq!(
            f.core.bus().state().focused(),
            Some(&second),
            "new pane is focused"
        );
        f.core.focus(&first).expect("focus");
        assert_eq!(f.core.focused().as_ref(), Some(&first));
        assert_eq!(f.core.bus().state().focused(), Some(&first));
        // Focusing a non-terminal still reports it; the bus keeps the hot terminal itself.
        let files = split(&mut f.core, view_kind::FILES, Placement::SplitDown);
        f.core.focus(&files).expect("focus files");
        assert_eq!(f.core.bus().state().focused(), Some(&files));
    }

    #[test]
    fn context_follows_active_tab() {
        let mut f = fixture(2);
        let ws = f.core.model().active_id().cloned().expect("ws");
        let term_tab = f.core.model_mut().new_term_tab(&ws).expect("tab");
        f.core.refresh().expect("refresh");
        let ctx = f.core.bus().state().context().clone();
        assert_eq!(ctx.tab.as_ref().map(|t| t.id.as_str()), Some(term_tab.as_str()));
        assert_eq!(ctx.workspace.as_ref().map(|w| w.id.as_str()), Some(ws.as_str()));
        assert_eq!(
            ctx.tab_term_blocks.len(),
            1,
            "the tab's terminal is an MRU candidate"
        );

        let main = f.core.model().tabs(&ws)[0].id.clone();
        f.core.model_mut().activate_tab(&main).expect("activate");
        f.core.refresh().expect("refresh");
        let ctx = f.core.bus().state().context().clone();
        assert_eq!(ctx.tab.as_ref().map(|t| t.id.as_str()), Some(main.as_str()));

        let other = f
            .core
            .model()
            .workspaces()
            .into_iter()
            .find(|w| w.id != ws)
            .expect("other ws");
        f.core.model_mut().activate(&other.id).expect("activate ws");
        f.core.refresh().expect("refresh");
        let ctx = f.core.bus().state().context().clone();
        assert_eq!(ctx.workspace.as_ref().map(|w| &w.root), Some(&other.root_path));
        let focused = f.core.focused();
        assert_eq!(f.core.bus().state().focused(), focused.as_ref());
    }

    #[test]
    fn layout_persist_roundtrip() {
        let mut f = fixture(1);
        let first = f.core.focused().expect("focused");
        let b = split(&mut f.core, view_kind::FILES, Placement::SplitRight);
        let c = split(&mut f.core, view_kind::TERM, Placement::SplitDown);
        f.core.focus(&first).expect("focus");
        f.core.toggle_magnify().expect("magnify");
        f.core.note_cwd(&c, "/tmp/elsewhere").expect("cwd");
        let (tab, before) = f.core.active_panes().map(|(t, p)| (t, p.clone())).expect("panes");

        let model = WorkspaceModel::load(f.store.clone()).expect("reload");
        let mut again = ShellCore::new(model, HotCwdBus::new("/h"), view_kind::TERM);
        again.refresh().expect("refresh");
        let after = again.panes(&tab).expect("restored").clone();
        assert_eq!(after, before);
        assert_eq!(after.layout.magnified.as_ref(), Some(&first));
        assert_eq!(after.specs[&b].view, view_kind::FILES);
        assert_eq!(after.specs[&c].cwd.as_deref(), Some("/tmp/elsewhere"));
        assert_eq!(again.bus().state().focused(), Some(&first));
    }

    #[test]
    fn block_meta_merges_and_persists() {
        let mut f = fixture(1);
        let b = f.core.focused().expect("focused");
        let set = |v: serde_json::Value| v.as_object().cloned().expect("object");
        assert!(
            f.core
                .merge_meta(&b, &set(serde_json::json!({"k": 1, "gone": true})))
                .expect("merge")
        );
        assert!(
            f.core
                .merge_meta(&b, &set(serde_json::json!({"gone": null})))
                .expect("merge")
        );
        assert!(
            !f.core
                .merge_meta(&BlockId::new("nope"), &set(serde_json::json!({})))
                .expect("unknown")
        );
        let tab = f.core.tab_of(&b).expect("tab");
        let model = WorkspaceModel::load(f.store.clone()).expect("reload");
        let mut again = ShellCore::new(model, HotCwdBus::new("/h"), view_kind::TERM);
        again.refresh().expect("refresh");
        let meta = &again.panes(&tab).expect("restored").specs[&b].meta;
        assert_eq!(meta.get("k"), Some(&serde_json::json!(1)));
        assert!(!meta.contains_key("gone"), "null removes a key");
    }

    #[test]
    fn appearance_maps_to_theme() {
        use crate::view::mode_of_appearance;
        use gpui::WindowAppearance;
        assert_eq!(mode_of_appearance(WindowAppearance::VibrantDark), ThemeMode::Dark);
        assert_eq!(mode_of_appearance(WindowAppearance::Light), ThemeMode::Light);
    }

    #[test]
    fn magnify_toggle() {
        let mut f = fixture(1);
        let bounds = Rect::new(0.0, 0.0, 1000.0, 600.0);
        split(&mut f.core, view_kind::TERM, Placement::SplitRight);
        assert_eq!(f.core.rects(bounds, 4.0).len(), 2);
        assert!(f.core.toggle_magnify().expect("on"));
        let rects = f.core.rects(bounds, 4.0);
        assert_eq!(rects.len(), 1);
        assert_eq!(rects[0].1, bounds);
        assert_eq!(Some(&rects[0].0), f.core.focused().as_ref());
        assert!(!f.core.toggle_magnify().expect("off"));
        assert_eq!(f.core.rects(bounds, 4.0).len(), 2);
    }

    #[test]
    fn last_block_is_never_removed_and_close_forgets_the_spec() {
        let mut f = fixture(1);
        let only = f.core.focused().expect("focused");
        assert!(matches!(
            f.core.close_block(&only).expect("close"),
            CloseBlock::LastBlock { .. }
        ));
        let b = split(&mut f.core, view_kind::TERM, Placement::SplitRight);
        assert!(matches!(
            f.core.close_block(&b).expect("close"),
            CloseBlock::Closed { .. }
        ));
        assert!(f.core.spec(&b).is_none());
        assert!(f.store.get_block(&b).expect("get").is_none());
        assert_eq!(f.core.focused(), Some(only));
    }

    #[test]
    fn ephemeral_replaces_and_promotes() {
        let mut f = fixture(1);
        let e1 = split(&mut f.core, "settings", Placement::Ephemeral);
        let e2 = split(&mut f.core, "settings", Placement::Ephemeral);
        let (_, p) = f.core.active_panes().expect("panes");
        assert_eq!(p.layout.ephemeral.as_ref(), Some(&e2));
        assert!(!p.specs.contains_key(&e1), "previous overlay is closed");
        assert_eq!(f.core.rects(Rect::new(0.0, 0.0, 100.0, 100.0), 0.0).len(), 2);
        f.core.promote_ephemeral().expect("promote");
        let (_, p) = f.core.active_panes().expect("panes");
        assert!(p.layout.ephemeral.is_none());
        assert_eq!(p.layout.blocks().len(), 2);
        assert_eq!(f.core.focused(), Some(e2));
    }

    #[test]
    fn replace_focused_swaps_in_place() {
        let mut f = fixture(1);
        let old = f.core.focused().expect("focused");
        let new = split(&mut f.core, view_kind::FILES, Placement::ReplaceFocused);
        let (_, p) = f.core.active_panes().expect("panes");
        assert_eq!(p.layout.blocks(), vec![new.clone()]);
        assert!(!p.specs.contains_key(&old));
    }

    #[test]
    fn drag_move_and_swap() {
        let mut f = fixture(1);
        let a = f.core.focused().expect("a");
        let b = split(&mut f.core, view_kind::TERM, Placement::SplitRight);
        f.core.move_block(&a, &b, DropZone::Center).expect("swap");
        let (_, p) = f.core.active_panes().expect("panes");
        assert_eq!(p.layout.blocks(), vec![b.clone(), a.clone()]);
        f.core.move_block(&a, &b, DropZone::Top).expect("move");
        let rects = f.core.rects(Rect::new(0.0, 0.0, 100.0, 100.0), 0.0);
        let ra = rects.iter().find(|(id, _)| id == &a).expect("a").1;
        assert!(ra.y < 1.0 && ra.w > 99.0, "a now spans the top");
    }

    #[test]
    fn closed_tabs_are_forgotten() {
        let mut f = fixture(1);
        let ws = f.core.model().active_id().cloned().expect("ws");
        let t = f.core.model_mut().new_term_tab(&ws).expect("tab");
        f.core.refresh().expect("refresh");
        let blocks = f.core.panes(&t).expect("panes").mounted_blocks();
        f.core.model_mut().close_tab(&t, false).expect("close");
        f.core.refresh().expect("refresh");
        assert_eq!(f.core.forget_closed(), blocks);
        assert!(f.core.panes(&t).is_none());
    }

    #[test]
    fn refresh_restores_only_active_tab_and_evicts_cold_tabs_lru() {
        use zenterm_workspace_model::ModelLimits;
        let store = Arc::new(Store::open_in_memory().expect("store"));
        let dir = tempfile::tempdir().expect("tmp");
        let mut model =
            WorkspaceModel::load_with_limits(store.clone(), ModelLimits::scale_default()).expect("model");
        let ws = match model.open_folder(dir.path(), ConnectionRef::Local).expect("open") {
            OpenOutcome::Opened(id) => id,
            _ => panic!("expected Opened"),
        };
        let mut tab_ids = vec![model.active_tab(&ws).expect("main").id];
        for _ in 0..49 {
            tab_ids.push(model.new_term_tab(&ws).expect("tab"));
        }
        assert_eq!(tab_ids.len(), 50);

        // Cold open with 50 tabs in SQLite: refresh() must hydrate ONLY the active tab (1, not 50!).
        let cold_model =
            WorkspaceModel::load_with_limits(store.clone(), ModelLimits::scale_default()).expect("reload");
        let mut core = ShellCore::new(cold_model, HotCwdBus::new("/h"), view_kind::TERM);
        core.refresh().expect("refresh");
        assert_eq!(
            core.cached_tab_count(),
            1,
            "refresh() must hydrate ONLY the active tab"
        );

        // Remember the block on tab 0, then cycle through all 50 tabs.
        core.model_mut().activate_tab(&tab_ids[0]).expect("act 0");
        core.refresh().expect("refresh 0");
        let block0 = core.focused().expect("block 0");
        for tid in &tab_ids[1..] {
            core.model_mut().activate_tab(tid).expect("act");
            core.refresh().expect("refresh");
            assert!(
                core.cached_tab_count() <= DEFAULT_MAX_CACHED_TABS,
                "cached tabs {} exceeded cap {}",
                core.cached_tab_count(),
                DEFAULT_MAX_CACHED_TABS
            );
        }
        // Tab 0 was evicted from RAM cache, but SQLite rows survive and wake on demand.
        assert!(core.panes(&tab_ids[0]).is_none());
        assert_eq!(core.ensure_block_loaded(&block0), Some(tab_ids[0].clone()));
        assert!(core.spec(&block0).is_some());
    }

    #[test]
    fn synergy_preserves_per_preset_bindings_and_rejects_unknown_collapse_slot() {
        let mut f = fixture(1);
        let tab = f.core.active_tab_id().expect("tab");
        let b1 = f.core.focused().expect("b1");
        let b2 = split(&mut f.core, view_kind::TERM, Placement::SplitRight);

        // Bind under Project preset.
        let proj = f
            .core
            .apply_page_mode_op(
                &tab,
                PageModeOp::SetPreset {
                    kind: PresetKind::Project,
                },
            )
            .expect("set project");
        assert_eq!(proj.slot_bindings.len(), 2);
        let proj_map = proj.slot_bindings.clone();

        // Unknown slot for Project is rejected.
        assert!(
            f.core
                .apply_page_mode_op(&tab, PageModeOp::ToggleCollapseSlot { slot: "diff".into() },)
                .is_err()
        );

        // Switch to Review, then back to Project -> Project bindings preserved.
        let rev = f
            .core
            .apply_page_mode_op(
                &tab,
                PageModeOp::SetPreset {
                    kind: PresetKind::Review,
                },
            )
            .expect("set review");
        assert_eq!(rev.preset_bindings.get(&PresetKind::Project), Some(&proj_map));

        let back = f
            .core
            .apply_page_mode_op(
                &tab,
                PageModeOp::SetPreset {
                    kind: PresetKind::Project,
                },
            )
            .expect("back to project");
        assert_eq!(back.slot_bindings, proj_map);
        assert!(back.slot_bindings.values().any(|id| id == &b1));
        assert!(back.slot_bindings.values().any(|id| id == &b2));
    }
}
