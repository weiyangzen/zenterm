//! Headless shell state: the workspace model, one tiling [`LayoutState`] (+ block specs)
//! per Layer-2 tab, persistence through `zenterm-store`, and the hot-CWD bus wiring.
//!
//! Everything here is deterministic and GPUI-free so the behaviour contract (focus → bus,
//! context follows the active tab, layouts round-trip through the store, magnify) is unit
//! tested without a window. The GPUI [`crate::WindowShell`] owns one [`ShellCore`] and
//! mounts views for the blocks it describes.

use anyhow::Context as _;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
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

/// Result of [`ShellCore::call_grid_to_active_page`] (`CHR-026`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallGridOutcome {
    pub block_id: BlockId,
    pub grid_num: u32,
    pub from_tab: TabId,
    pub to_tab: TabId,
    pub moved: bool,
    pub restored_from_minimized: bool,
}

/// Result of [`ShellCore::restore_archived_block`]: restoring a minimized block from the
/// dedicated `Archived` TAB directly back into its original Layer-1 TAB and Layer-2 PAGE.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreArchiveOutcome {
    pub primary_block: BlockId,
    pub dest_workspace_id: WorkspaceId,
    pub dest_workspace_alias: String,
    pub dest_tab_id: TabId,
    pub dest_tab_title: String,
    pub restored_count: usize,
}

/// Result of [`ShellCore::archive_block`]: moving a pane into the dedicated `Archived` TAB's
/// minimized space while recording its exact origin TAB and PAGE for direct restore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveBlockOutcome {
    pub block_id: BlockId,
    pub block_title: String,
    pub origin_workspace_alias: String,
    pub origin_tab_title: String,
    pub archive_workspace_id: WorkspaceId,
    pub archive_tab_id: TabId,
    pub archive_tab_title: String,
    pub closed_empty_source_tab: bool,
}

/// Result of [`ShellCore::open_agy_btw_pane`]: opening (or reusing) a `/btw` side-conversation
/// pane inside its parent conversation's PAGE with automatic 60/40 main + portrait layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenBtwOutcome {
    pub block_id: BlockId,
    pub workspace_id: WorkspaceId,
    pub tab_id: TabId,
    pub tab_title: String,
    pub grid_num: u32,
    pub created: bool,
    pub btw_count: usize,
}

/// Directory entry returned by [`ShellCore::list_all_grids`] for the right-rail `Call for Grid` drawer (`CHR-026`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridDirectoryEntry {
    pub grid_num: u32,
    pub block_id: BlockId,
    pub view: String,
    pub workspace_id: WorkspaceId,
    pub workspace_name: String,
    pub tab_id: TabId,
    pub tab_title: String,
    pub cwd: Option<String>,
    pub pinned: bool,
    pub minimized: bool,
    pub in_active_tab: bool,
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
    /// Next globally unique positive `#N` grid number to assign (`CHR-026`).
    next_grid_num: u32,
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
        let next_grid_num = model
            .store()
            .max_grid_num()
            .unwrap_or(0)
            .saturating_add(1)
            .max(1);
        Self {
            model,
            bus,
            tabs: HashMap::new(),
            block_to_tab: HashMap::new(),
            tab_lru: VecDeque::new(),
            max_cached_tabs: DEFAULT_MAX_CACHED_TABS,
            default_kind: default_kind.to_owned(),
            next_grid_num,
        }
    }

    /// Allocate the next globally unique positive `#N` grid number (`CHR-026`).
    pub fn alloc_grid_num(&mut self) -> u32 {
        let num = self.next_grid_num.max(1);
        self.next_grid_num = num.saturating_add(1);
        num
    }

    /// Guarantee `spec` carries a valid positive `grid:num`, assigning one if missing (`CHR-026`).
    fn ensure_grid_num(&mut self, spec: &mut BlockSpec) -> u32 {
        if let Some(n) = spec.grid_num() {
            if n >= self.next_grid_num {
                self.next_grid_num = n.saturating_add(1);
            }
            n
        } else {
            let n = self.alloc_grid_num();
            spec.set_grid_num(n);
            n
        }
    }

    /// Assigned positive `#N` grid number of a hydrated block, if known (`CHR-026`).
    pub fn block_grid_num(&self, block: &BlockId) -> Option<u32> {
        self.spec(block).and_then(BlockSpec::grid_num)
    }

    /// Whether `block` is pinned (`AGY GUI`-style) within its PAGE (`CHR-026`).
    pub fn is_block_pinned(&self, block: &BlockId) -> bool {
        self.spec(block).is_some_and(BlockSpec::is_pinned)
    }

    /// Set or clear the pinned state of `block` and persist it atomically (`CHR-026`).
    pub fn set_block_pinned(&mut self, block: &BlockId, pinned: bool) -> anyhow::Result<bool> {
        let tab = self.ensure_block_loaded(block).context("unknown block")?;
        if let Some(spec) = self.tabs.get_mut(&tab).and_then(|p| p.specs.get_mut(block)) {
            spec.set_pinned(pinned);
        }
        let mut updates = serde_json::Map::new();
        updates.insert(
            zenterm_view_api::META_GRID_PINNED.into(),
            if pinned {
                serde_json::Value::Bool(true)
            } else {
                serde_json::Value::Null
            },
        );
        self.merge_meta(block, &updates)?;
        Ok(pinned)
    }

    /// Toggle the pinned state of `block` and return the new pinned flag (`CHR-026`).
    pub fn toggle_block_pin(&mut self, block: &BlockId) -> anyhow::Result<bool> {
        let _ = self.ensure_block_loaded(block).context("unknown block")?;
        let next = !self.is_block_pinned(block);
        self.set_block_pinned(block, next)
    }

    /// Whether `ws` is the dedicated minimized `Archived` Layer-1 TAB.
    fn is_archived_workspace(ws: &Workspace) -> bool {
        ws.meta
            .get("agy:archived_tab")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
            || ws.display_name().eq_ignore_ascii_case("Archived")
    }

    /// Whether the currently active Layer-1 TAB is the dedicated `Archived` TAB.
    pub fn is_active_workspace_archived(&self) -> bool {
        self.active_workspace()
            .as_ref()
            .is_some_and(Self::is_archived_workspace)
    }

    /// Refresh the trailing `(N)` count on an archived category PAGE title if present.
    fn refresh_archived_page_count(&mut self, tab_id: &TabId, origin_alias: &str) {
        let primary_count = self.tabs.get(tab_id).map_or(0, |panes| {
            panes
                .layout
                .minimized()
                .iter()
                .filter(|bid| {
                    panes.specs.get(*bid).is_none_or(|sp| {
                        sp.meta.get("agy:role").and_then(serde_json::Value::as_str) != Some("btw")
                    })
                })
                .count()
        });
        let desired = format!("{origin_alias} ({primary_count})");
        let _ = self.model.rename_tab(tab_id, &desired);
    }

    /// Move `block` out of its active PAGE into the dedicated `Archived` Layer-1 TAB's
    /// minimized space (under the matching origin category PAGE), recording all
    /// `archive:origin_*` metadata so clicking Restore later returns it straight back to
    /// its original TAB and PAGE.
    pub fn archive_block(&mut self, block: &BlockId) -> anyhow::Result<ArchiveBlockOutcome> {
        use zenterm_view_api::{
            ConnectionRef, META_ARCHIVE_GROUP_ID, META_ARCHIVE_ORIGIN_CWD,
            META_ARCHIVE_ORIGIN_PINNED, META_ARCHIVE_ORIGIN_TAB_TITLE,
            META_ARCHIVE_ORIGIN_WORKSPACE_ALIAS, META_ARCHIVE_ORIGIN_WORKSPACE_ID,
        };

        let source_tab = self.ensure_block_loaded(block).context("unknown block")?;
        let source_ws_id = self
            .model
            .workspace_of_tab(&source_tab)
            .context("source workspace not found")?;
        let source_ws = self
            .model
            .workspaces()
            .into_iter()
            .find(|w| w.id == source_ws_id)
            .context("source workspace missing")?;
        if Self::is_archived_workspace(&source_ws) {
            anyhow::bail!("pane is already in the Archived tab");
        }
        let source_tab_row = self
            .model
            .tabs(&source_ws_id)
            .into_iter()
            .find(|t| t.id == source_tab)
            .context("source PAGE missing")?;
        let mut spec = self
            .tabs
            .get(&source_tab)
            .and_then(|p| p.specs.get(block))
            .cloned()
            .context("block spec missing")?;

        let origin_ws_alias = source_ws.display_name().to_owned();
        let origin_tab_title = source_tab_row.title.clone();
        let origin_cwd = spec
            .cwd
            .clone()
            .unwrap_or_else(|| source_tab_row.root_path.clone());
        let origin_pinned = source_tab_row.is_pinned() || spec.is_pinned();
        let block_title = spec
            .meta
            .get("title")
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| origin_tab_title.clone());
        let group_id = spec
            .meta
            .get("agy:parent_id")
            .or_else(|| spec.meta.get("agy:conversation_id"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| block.to_string());

        // 1. Find or create the dedicated `Archived` Layer-1 TAB (pushed to the back).
        let archive_workspace_id = if let Some(ws) = self
            .model
            .workspaces()
            .into_iter()
            .find(Self::is_archived_workspace)
        {
            ws.id
        } else {
            let arch_dir = std::env::var_os("HOME")
                .map(|h| std::path::PathBuf::from(h).join(".zenterm-agy-tabs/archived"))
                .unwrap_or_else(|| std::path::PathBuf::from("/tmp/zenterm-archived"));
            let _ = std::fs::create_dir_all(&arch_dir);
            let outcome = self.model.open_folder(&arch_dir, ConnectionRef::Local)?;
            let wid = match outcome {
                zenterm_workspace_model::OpenOutcome::Opened(id)
                | zenterm_workspace_model::OpenOutcome::Selected(id) => id,
                zenterm_workspace_model::OpenOutcome::LimitReached => {
                    anyhow::bail!("cannot create Archived tab: workspace limit reached");
                }
            };
            let _ = self.model.rename(&wid, "Archived");
            if let Some(mut ws_row) = self.model.store().get_workspace(&wid)? {
                ws_row
                    .meta
                    .insert("agy:archived_tab".into(), serde_json::Value::Bool(true));
                ws_row
                    .meta
                    .insert("pushed_to_back".into(), serde_json::Value::Bool(true));
                let _ = self.model.store().put_workspace(&ws_row);
            }
            let _ = self.model.send_workspace_to_back(&wid);
            // Keep the user on their original workspace.
            let _ = self.model.activate(&source_ws_id);
            wid
        };

        // 2. Find or create the matching origin-category PAGE inside `Archived`.
        let existing_arch_tab = self
            .model
            .tabs(&archive_workspace_id)
            .into_iter()
            .find(|t| {
                t.meta
                    .get(META_ARCHIVE_ORIGIN_WORKSPACE_ID)
                    .and_then(serde_json::Value::as_str)
                    == Some(source_ws_id.as_str())
                    || t.meta
                        .get(META_ARCHIVE_ORIGIN_WORKSPACE_ALIAS)
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|a| a.eq_ignore_ascii_case(&origin_ws_alias))
                    || t.title.eq_ignore_ascii_case(&origin_ws_alias)
                    || t.title
                        .to_ascii_lowercase()
                        .starts_with(&format!("{} (", origin_ws_alias.to_ascii_lowercase()))
            });

        let (archive_tab_id, mut archive_tab_title) = if let Some(tab) = existing_arch_tab {
            let _ = self.ensure_tab_by_id(&tab.id)?;
            (tab.id, tab.title)
        } else {
            let new_tab = self.model.new_term_tab(&archive_workspace_id)?;
            let desired = format!("{origin_ws_alias} (1)");
            let final_title = if self.model.rename_tab(&new_tab, &desired).is_ok() {
                desired
            } else {
                let _ = self.model.rename_tab(&new_tab, &origin_ws_alias);
                origin_ws_alias.clone()
            };
            if let Some(mut trow) = self.model.store().get_tab(&new_tab)? {
                trow.meta.insert(
                    META_ARCHIVE_ORIGIN_WORKSPACE_ID.into(),
                    serde_json::json!(source_ws_id.as_str()),
                );
                trow.meta.insert(
                    META_ARCHIVE_ORIGIN_WORKSPACE_ALIAS.into(),
                    serde_json::json!(origin_ws_alias),
                );
                let _ = self.model.store().put_tab(&trow);
            }
            self.tabs.insert(new_tab.clone(), TabPanes::default());
            self.touch_tab_lru(&new_tab);
            (new_tab, final_title)
        };

        // 3. Persist archive:origin_* metadata on the block and move it into Archived minimized space.
        let mut updates = serde_json::Map::new();
        updates.insert(
            META_ARCHIVE_ORIGIN_WORKSPACE_ID.into(),
            serde_json::json!(source_ws_id.as_str()),
        );
        updates.insert(
            META_ARCHIVE_ORIGIN_WORKSPACE_ALIAS.into(),
            serde_json::json!(origin_ws_alias),
        );
        updates.insert(
            META_ARCHIVE_ORIGIN_TAB_TITLE.into(),
            serde_json::json!(origin_tab_title),
        );
        updates.insert(
            META_ARCHIVE_ORIGIN_CWD.into(),
            serde_json::json!(origin_cwd),
        );
        updates.insert(
            META_ARCHIVE_ORIGIN_PINNED.into(),
            serde_json::json!(origin_pinned),
        );
        updates.insert(META_ARCHIVE_GROUP_ID.into(), serde_json::json!(group_id));
        if spec.meta.contains_key("agy:conversation_id") || spec.meta.contains_key("agy:archived") {
            updates.insert("agy:archived".into(), serde_json::Value::Bool(true));
        }
        for (k, v) in &updates {
            spec.meta.insert(k.clone(), v.clone());
        }
        self.model.store().merge_block_meta(block, &updates)?;
        if !self
            .model
            .store()
            .move_block_to_tab(block, &archive_tab_id)?
        {
            anyhow::bail!("pane no longer exists in store");
        }

        // 4. Detach from source PAGE and park inside Archived PAGE's minimized dock (root stays null).
        self.apply(
            &source_tab,
            &LayoutAction::RemoveFromTab {
                block: block.clone(),
            },
        )?;
        if let Some(src) = self.tabs.get_mut(&source_tab) {
            src.specs.remove(block);
        }
        if let Some(dst) = self.tabs.get_mut(&archive_tab_id) {
            dst.specs.insert(block.clone(), spec);
            if !dst.layout.minimized.iter().any(|b| b == block) {
                dst.layout.minimized.push(block.clone());
            }
            let tree = dst.layout.to_json();
            let version = self
                .model
                .store()
                .get_layout(&archive_tab_id)?
                .map_or(1, |r| r.version + 1);
            self.model.store().put_layout(&LayoutRecord {
                tab_id: archive_tab_id.clone(),
                tree,
                version,
            })?;
        }
        self.block_to_tab
            .insert(block.clone(), archive_tab_id.clone());

        self.refresh_archived_page_count(&archive_tab_id, &origin_ws_alias);
        if let Some(t) = self
            .model
            .tabs(&archive_workspace_id)
            .into_iter()
            .find(|t| t.id == archive_tab_id)
        {
            archive_tab_title = t.title;
        }

        // 5. If the source PAGE is now empty and another PAGE exists in the TAB, close the ghost PAGE cleanly.
        let source_empty = self.tabs.get(&source_tab).is_some_and(|p| {
            p.layout.root.is_none()
                && p.layout.minimized.is_empty()
                && p.layout.ephemeral.is_none()
        });
        let mut closed_empty_source_tab = false;
        if source_empty
            && matches!(
                self.model.close_tab(&source_tab, true),
                Ok(zenterm_workspace_model::TabCloseOutcome::Closed)
            )
        {
            self.tabs.remove(&source_tab);
            closed_empty_source_tab = true;
        }
        let _ = self.model.activate(&source_ws_id);
        self.bus.set_context(self.active_context());
        self.bus.set_focus(self.focused());

        Ok(ArchiveBlockOutcome {
            block_id: block.clone(),
            block_title,
            origin_workspace_alias: origin_ws_alias,
            origin_tab_title,
            archive_workspace_id,
            archive_tab_id,
            archive_tab_title,
            closed_empty_source_tab,
        })
    }

    /// Whether `block` carries archive-origin metadata (lives in the minimized `Archived` space).
    pub fn is_block_archived(&self, block: &BlockId) -> bool {
        self.spec(block).is_some_and(|s| {
            s.meta.contains_key(zenterm_view_api::META_ARCHIVE_ORIGIN_WORKSPACE_ID)
                || s.meta.contains_key(zenterm_view_api::META_ARCHIVE_ORIGIN_WORKSPACE_ALIAS)
        })
    }

    /// Restore an archived block (and any sibling `/btw` blocks sharing its `archive:group_id`)
    /// from the dedicated `Archived` TAB directly back into its original Layer-1 TAB and
    /// Layer-2 PAGE. Returns `Ok(None)` for ordinary non-archived minimized panes so callers
    /// fall back to in-place [`Self::restore_block`].
    pub fn restore_archived_block(
        &mut self,
        block: &BlockId,
    ) -> anyhow::Result<Option<RestoreArchiveOutcome>> {
        use zenterm_view_api::{
            ConnectionRef, META_ARCHIVE_GROUP_ID, META_ARCHIVE_ORIGIN_CWD,
            META_ARCHIVE_ORIGIN_PINNED, META_ARCHIVE_ORIGIN_TAB_TITLE,
            META_ARCHIVE_ORIGIN_WORKSPACE_ALIAS, META_ARCHIVE_ORIGIN_WORKSPACE_ID,
        };

        let source_tab = self.ensure_block_loaded(block).context("unknown block")?;
        let Some(anchor_spec) = self
            .tabs
            .get(&source_tab)
            .and_then(|p| p.specs.get(block))
            .cloned()
        else {
            return Ok(None);
        };

        let origin_ws_id = anchor_spec
            .meta
            .get(META_ARCHIVE_ORIGIN_WORKSPACE_ID)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let origin_ws_alias = anchor_spec
            .meta
            .get(META_ARCHIVE_ORIGIN_WORKSPACE_ALIAS)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        if origin_ws_id.is_none() && origin_ws_alias.is_none() {
            return Ok(None);
        }

        let origin_tab_title = anchor_spec
            .meta
            .get(META_ARCHIVE_ORIGIN_TAB_TITLE)
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .or_else(|| {
                anchor_spec
                    .meta
                    .get("title")
                    .and_then(serde_json::Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "Restored Session".to_owned());
        let origin_cwd = anchor_spec
            .meta
            .get(META_ARCHIVE_ORIGIN_CWD)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .or_else(|| anchor_spec.cwd.clone());
        let origin_pinned = anchor_spec
            .meta
            .get(META_ARCHIVE_ORIGIN_PINNED)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let group_id = anchor_spec
            .meta
            .get(META_ARCHIVE_GROUP_ID)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);

        // Collect all blocks in the same archived PAGE that belong to this session group.
        let mut group_blocks: Vec<(bool, u32, BlockId)> = Vec::new();
        if let Some(panes) = self.tabs.get(&source_tab)
            && let Some(ref gid) = group_id
        {
            for (bid, sp) in &panes.specs {
                let same = sp
                    .meta
                    .get(META_ARCHIVE_GROUP_ID)
                    .and_then(serde_json::Value::as_str)
                    == Some(gid.as_str());
                if same && !sp.is_hidden_background_agent() {
                    let is_main = sp.meta.get("agy:role").and_then(serde_json::Value::as_str)
                        == Some("main")
                        || bid == block;
                    group_blocks.push((!is_main, sp.grid_num().unwrap_or(u32::MAX), bid.clone()));
                }
            }
        }
        if group_blocks.is_empty() {
            group_blocks.push((false, anchor_spec.grid_num().unwrap_or(0), block.clone()));
        } else {
            group_blocks.sort_by(|a, b| (a.0, a.1, a.2.as_str()).cmp(&(b.0, b.1, b.2.as_str())));
        }
        let ordered_ids: Vec<BlockId> = group_blocks.into_iter().map(|(_, _, id)| id).collect();
        let primary_block = ordered_ids[0].clone();

        // 1. Locate destination Layer-1 TAB (by origin WorkspaceId, then alias, then folder).
        let existing_workspaces = self.model.workspaces();
        let dest_ws = origin_ws_id
            .as_deref()
            .and_then(|wid| existing_workspaces.iter().find(|w| w.id.as_str() == wid))
            .or_else(|| {
                origin_ws_alias.as_deref().and_then(|alias| {
                    existing_workspaces
                        .iter()
                        .find(|w| w.display_name().eq_ignore_ascii_case(alias))
                })
            })
            .cloned();

        let (dest_workspace_id, dest_workspace_alias) = if let Some(ws) = dest_ws {
            (ws.id.clone(), ws.display_name().to_owned())
        } else {
            let folder = origin_cwd
                .as_deref()
                .filter(|p| std::path::Path::new(p).is_dir())
                .map(std::path::PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(std::path::PathBuf::from))
                .unwrap_or_else(|| std::path::PathBuf::from("/"));
            let outcome = self.model.open_folder(&folder, ConnectionRef::Local)?;
            let wid = match outcome {
                zenterm_workspace_model::OpenOutcome::Opened(id)
                | zenterm_workspace_model::OpenOutcome::Selected(id) => id,
                zenterm_workspace_model::OpenOutcome::LimitReached => {
                    anyhow::bail!("cannot restore archived session: workspace limit reached");
                }
            };
            if let Some(ref alias) = origin_ws_alias {
                let _ = self.model.rename(&wid, alias);
            }
            let name = self
                .model
                .workspaces()
                .into_iter()
                .find(|w| w.id == wid)
                .map(|w| w.display_name().to_owned())
                .or(origin_ws_alias)
                .unwrap_or_else(|| "Workspace".to_owned());
            (wid, name)
        };

        // 2. Find or create the destination Layer-2 PAGE inside `dest_workspace_id`.
        let existing_tab = self
            .model
            .tabs(&dest_workspace_id)
            .into_iter()
            .find(|t| t.title == origin_tab_title);

        let (dest_tab_id, dest_tab_title) = if let Some(tab) = existing_tab {
            let _ = self.ensure_tab_by_id(&tab.id)?;
            (tab.id, tab.title)
        } else {
            let new_tab = self.model.new_term_tab(&dest_workspace_id)?;
            let mut final_title = origin_tab_title.clone();
            if self.model.rename_tab(&new_tab, &final_title).is_err() {
                for n in 2..=99 {
                    let cand = format!("{origin_tab_title} #{n}");
                    if self.model.rename_tab(&new_tab, &cand).is_ok() {
                        final_title = cand;
                        break;
                    }
                }
            }
            if origin_pinned {
                let _ = self.model.pin_tab(&new_tab, true);
            }
            self.tabs.insert(new_tab.clone(), TabPanes::default());
            self.touch_tab_lru(&new_tab);
            (new_tab, final_title)
        };

        // 3. Clear archive:* metadata and move every block in the group from Archived -> origin PAGE.
        let mut clear_updates = serde_json::Map::new();
        for key in [
            META_ARCHIVE_ORIGIN_WORKSPACE_ID,
            META_ARCHIVE_ORIGIN_WORKSPACE_ALIAS,
            META_ARCHIVE_ORIGIN_TAB_TITLE,
            META_ARCHIVE_ORIGIN_CWD,
            META_ARCHIVE_ORIGIN_PINNED,
            META_ARCHIVE_GROUP_ID,
        ] {
            clear_updates.insert(key.into(), serde_json::Value::Null);
        }
        clear_updates.insert("agy:archived".into(), serde_json::Value::Bool(false));

        let mut moved_ids = Vec::with_capacity(ordered_ids.len());
        for bid in ordered_ids {
            let Some(mut spec) = self
                .tabs
                .get(&source_tab)
                .and_then(|p| p.specs.get(&bid))
                .cloned()
            else {
                continue;
            };
            for key in [
                META_ARCHIVE_ORIGIN_WORKSPACE_ID,
                META_ARCHIVE_ORIGIN_WORKSPACE_ALIAS,
                META_ARCHIVE_ORIGIN_TAB_TITLE,
                META_ARCHIVE_ORIGIN_CWD,
                META_ARCHIVE_ORIGIN_PINNED,
                META_ARCHIVE_GROUP_ID,
            ] {
                spec.meta.remove(key);
            }
            if spec.meta.contains_key("agy:archived") {
                spec.meta
                    .insert("agy:archived".into(), serde_json::Value::Bool(false));
            }
            let _ = self.model.store().merge_block_meta(&bid, &clear_updates);
            if !self.model.store().move_block_to_tab(&bid, &dest_tab_id)? {
                continue;
            }
            self.apply(
                &source_tab,
                &LayoutAction::RemoveFromTab { block: bid.clone() },
            )?;
            if let Some(src) = self.tabs.get_mut(&source_tab) {
                src.specs.remove(&bid);
            }
            if let Some(dst) = self.tabs.get_mut(&dest_tab_id) {
                dst.specs.insert(bid.clone(), spec);
            }
            self.block_to_tab.insert(bid.clone(), dest_tab_id.clone());
            self.apply(&dest_tab_id, &LayoutAction::Place { block: bid.clone() })?;
            moved_ids.push(bid);
        }

        // Tile multi-pane restored sessions (main 60% left + /btw portrait columns on right 40%).
        let total_visible = self
            .tabs
            .get(&dest_tab_id)
            .map_or(0, |p| p.layout.blocks().len());
        if total_visible > 1 && !self.maybe_apply_main_side_layout(&dest_tab_id) && moved_ids.len() > 1 {
            let _ = self.apply(
                &dest_tab_id,
                &LayoutAction::MainSideGrid {
                    main: moved_ids[0].clone(),
                    side: moved_ids[1..].to_vec(),
                    main_ratio: 0.60,
                },
            );
        }

        // 4. Refresh count on source archived category PAGE & switch directly to restored TAB/PAGE.
        self.refresh_archived_page_count(&source_tab, &dest_workspace_alias);
        let _ = self.model.activate(&dest_workspace_id);
        let _ = self.model.activate_tab(&dest_tab_id);
        let _ = self.focus(&primary_block);
        self.bus.set_context(self.active_context());
        self.bus.set_focus(Some(primary_block.clone()));

        Ok(Some(RestoreArchiveOutcome {
            primary_block,
            dest_workspace_id,
            dest_workspace_alias,
            dest_tab_id,
            dest_tab_title,
            restored_count: moved_ids.len(),
        }))
    }

    /// If `tab` has a clear primary `main` pane (`agy:role == "main"` or a single pinned pane)
    /// alongside `>= 1` sibling panes (`/btw`s), arrange it as 60% left `main` + 40% right
    /// vertically-elongated portrait columns. Returns `true` if applied.
    fn maybe_apply_main_side_layout(&mut self, tab: &TabId) -> bool {
        let Some((main, side)) = self.tabs.get(tab).and_then(|panes| {
            let visible = panes.layout.blocks();
            if visible.len() < 2 {
                return None;
            }
            let main_by_role: Vec<BlockId> = visible
                .iter()
                .filter(|id| {
                    panes
                        .specs
                        .get(*id)
                        .and_then(|sp| sp.meta.get("agy:role"))
                        .and_then(serde_json::Value::as_str)
                        == Some("main")
                })
                .cloned()
                .collect();
            let main_id = if main_by_role.len() == 1 {
                main_by_role[0].clone()
            } else {
                let pinned: Vec<BlockId> = visible
                    .iter()
                    .filter(|id| panes.specs.get(*id).is_some_and(BlockSpec::is_pinned))
                    .cloned()
                    .collect();
                if pinned.len() == 1 {
                    pinned[0].clone()
                } else {
                    return None;
                }
            };
            let side: Vec<BlockId> = visible
                .into_iter()
                .filter(|id| id != &main_id)
                .collect();
            if side.is_empty() {
                None
            } else {
                Some((main_id, side))
            }
        }) else {
            return false;
        };
        self.apply(
            tab,
            &LayoutAction::MainSideGrid {
                main,
                side,
                main_ratio: 0.60,
            },
        )
        .is_ok()
    }

    /// Open (or reuse idempotently) an Antigravity `/btw` side-conversation pane inside its
    /// parent conversation's PAGE, applying the 60/40 main + portrait `/btw`s layout and
    /// refreshing the PAGE's `(+N)` counter.
    pub fn open_agy_btw_pane(
        &mut self,
        parent_conv_id: &str,
        btw_conv_id: &str,
        title: String,
        argv: Vec<String>,
        cwd: Option<String>,
        source_block: Option<BlockId>,
    ) -> anyhow::Result<OpenBtwOutcome> {
        let all_blocks = self.model.store().list_all_blocks()?;

        // 1. Idempotency: if a pane for `btw_conv_id` already exists anywhere, reuse it.
        if let Some(existing) = all_blocks.iter().find(|b| {
            b.meta
                .get("agy:conversation_id")
                .and_then(serde_json::Value::as_str)
                == Some(btw_conv_id)
        }) {
            let tab_id = existing.tab_id.clone();
            let block_id = existing.id.clone();
            let _ = self.ensure_tab_by_id(&tab_id)?;
            if self
                .tabs
                .get(&tab_id)
                .is_some_and(|p| p.layout.minimized().contains(&block_id))
            {
                let _ = self.apply(&tab_id, &LayoutAction::Restore { block: block_id.clone() });
            }
            let _ = self.maybe_apply_main_side_layout(&tab_id);
            let ws_id = self
                .model
                .workspace_of_tab(&tab_id)
                .or_else(|| self.model.active_id().cloned())
                .context("workspace not found for existing btw pane")?;
            let tab_title = self
                .model
                .tabs(&ws_id)
                .into_iter()
                .find(|t| t.id == tab_id)
                .map(|t| t.title)
                .unwrap_or_default();
            let btw_count = self.tabs.get(&tab_id).map_or(0, |p| {
                p.specs
                    .values()
                    .filter(|sp| {
                        sp.meta.get("agy:role").and_then(serde_json::Value::as_str) == Some("btw")
                    })
                    .count()
            });
            let grid_num = self.block_grid_num(&block_id).unwrap_or(0);
            return Ok(OpenBtwOutcome {
                block_id,
                workspace_id: ws_id,
                tab_id,
                tab_title,
                grid_num,
                created: false,
                btw_count,
            });
        }

        // 2. Locate the parent conversation's PAGE (prefer non-archived `agy:conversation_id`
        //    match, then explicit `source_block` from `$ZENTERM_BLOCK`, else active tab).
        let archived_ws_ids: HashSet<WorkspaceId> = self
            .model
            .workspaces()
            .into_iter()
            .filter(Self::is_archived_workspace)
            .map(|w| w.id)
            .collect();

        let parent_match = all_blocks
            .iter()
            .filter(|b| {
                b.meta
                    .get("agy:conversation_id")
                    .and_then(serde_json::Value::as_str)
                    == Some(parent_conv_id)
            })
            .min_by_key(|b| {
                let is_archived = self
                    .model
                    .workspace_of_tab(&b.tab_id)
                    .is_some_and(|w| archived_ws_ids.contains(&w));
                let is_main = b
                    .meta
                    .get("agy:role")
                    .and_then(serde_json::Value::as_str)
                    == Some("main");
                (is_archived, !is_main)
            })
            .map(|b| (b.tab_id.clone(), Some(b.id.clone()), b.cwd.clone()));

        let (tab_id, anchor_block, fallback_cwd) = if let Some(found) = parent_match {
            found
        } else if let Some(src) = source_block.as_ref()
            && let Some(tab) = self.ensure_block_loaded(src)
        {
            // Tag ad-hoc parent pane with `agy:role = main` + `agy:conversation_id` if unset
            // so the 60/40 main + portrait `/btw` layout applies automatically.
            let mut updates = serde_json::Map::new();
            let needs_tag = self.spec(src).is_some_and(|sp| {
                !sp.meta.contains_key("agy:role") || !sp.meta.contains_key("agy:conversation_id")
            });
            if needs_tag {
                updates.insert("agy:role".into(), serde_json::json!("main"));
                updates.insert(
                    "agy:conversation_id".into(),
                    serde_json::json!(parent_conv_id),
                );
                let _ = self.merge_meta(src, &updates);
            }
            let c = self.spec(src).and_then(|s| s.cwd.clone());
            (tab, Some(src.clone()), c)
        } else {
            let tab = self
                .active_tab_id()
                .context("no parent PAGE or active PAGE available for /btw")?;
            let foc = self.focused();
            let c = foc.as_ref().and_then(|b| self.spec(b)).and_then(|s| s.cwd.clone());
            (tab, foc, c)
        };

        let _ = self.ensure_tab_by_id(&tab_id)?;
        let ws_id = self
            .model
            .workspace_of_tab(&tab_id)
            .context("workspace not found for /btw parent PAGE")?;
        let tab_root = self
            .model
            .tabs(&ws_id)
            .into_iter()
            .find(|t| t.id == tab_id)
            .map(|t| t.root_path);

        // 3. Build the new `/btw` pane spec and insert it into the parent PAGE.
        let btw_block_id = BlockId::new(new_id(BlockId::PREFIX));
        let existing_btw_count = self.tabs.get(&tab_id).map_or(0, |p| {
            p.specs
                .values()
                .filter(|sp| {
                    sp.meta.get("agy:role").and_then(serde_json::Value::as_str) == Some("btw")
                })
                .count()
        });
        let next_idx = existing_btw_count + 1;
        let final_title = if title.trim().is_empty() {
            format!("btw #{next_idx} · {}", &btw_conv_id[..btw_conv_id.len().min(8)])
        } else if title.trim().starts_with("btw #") {
            title.trim().to_owned()
        } else {
            format!("btw #{next_idx} · {}", title.trim())
        };

        let mut spec = BlockSpec::new(btw_block_id.clone(), view_kind::TERM);
        spec.cwd = cwd.filter(|s| !s.trim().is_empty()).or(fallback_cwd).or(tab_root);
        spec.meta
            .insert("argv".into(), serde_json::json!(argv));
        spec.meta
            .insert("title".into(), serde_json::json!(final_title));
        spec.meta
            .insert("agy:conversation_id".into(), serde_json::json!(btw_conv_id));
        spec.meta
            .insert("agy:parent_id".into(), serde_json::json!(parent_conv_id));
        spec.meta
            .insert("agy:role".into(), serde_json::json!("btw"));
        let grid_num = self.ensure_grid_num(&mut spec);

        self.add_block_targeted(&tab_id, spec, Placement::SplitRight, anchor_block.as_ref())?;
        let _ = self.maybe_apply_main_side_layout(&tab_id);
        // Keep focus on the parent pane if the user is actively typing there, or focus the new btw
        // when opened from a non-focused tab.
        if let Some(anchor) = anchor_block.as_ref()
            && self.active_tab_id().as_ref() == Some(&tab_id)
        {
            let _ = self.apply(&tab_id, &LayoutAction::Focus { block: anchor.clone() });
        }

        // 4. Refresh trailing `(+N)` counter on the parent PAGE title.
        let new_btw_count = existing_btw_count + 1;
        let mut tab_title = self
            .model
            .tabs(&ws_id)
            .into_iter()
            .find(|t| t.id == tab_id)
            .map(|t| t.title)
            .unwrap_or_default();
        if !tab_title.is_empty() {
            let stripped = match tab_title.rfind(" (+") {
                Some(idx) if tab_title.ends_with(')') => tab_title[..idx].trim_end(),
                _ => tab_title.as_str(),
            };
            let suffix = format!(" (+{new_btw_count})");
            let max_base = 48usize.saturating_sub(suffix.chars().count()).max(8);
            let base: String = if stripped.chars().count() > max_base {
                let mut s: String = stripped.chars().take(max_base.saturating_sub(1)).collect();
                s.push('…');
                s
            } else {
                stripped.to_owned()
            };
            let desired = format!("{base}{suffix}");
            if self.model.rename_tab(&tab_id, &desired).is_ok() {
                tab_title = desired;
            }
        }

        Ok(OpenBtwOutcome {
            block_id: btw_block_id,
            workspace_id: ws_id,
            tab_id,
            tab_title,
            grid_num,
            created: true,
            btw_count: new_btw_count,
        })
    }

    /// Minimize `block` inside its current PAGE (hides from split tree into bottom dock
    /// without destroying its spec or PTY, `CHR-026`).
    pub fn minimize_block(&mut self, block: &BlockId) -> anyhow::Result<TabId> {
        let tab = self.ensure_block_loaded(block).context("unknown block")?;
        self.apply(&tab, &LayoutAction::Minimize { block: block.clone() })?;
        Ok(tab)
    }

    /// Restore a minimized `block` back into its PAGE's split tree and focus it (`CHR-026`).
    /// When the PAGE has a single primary/pinned `main` pane alongside restored `/btw` panes,
    /// keeps `main` at 60% left and evenly tiles the `/btw`s in right-side portrait columns.
    pub fn restore_block(&mut self, block: &BlockId) -> anyhow::Result<TabId> {
        let tab = self.ensure_block_loaded(block).context("unknown block")?;
        self.apply(&tab, &LayoutAction::Restore { block: block.clone() })?;
        if self.maybe_apply_main_side_layout(&tab) {
            let _ = self.apply(&tab, &LayoutAction::Focus { block: block.clone() });
        }
        Ok(tab)
    }

    /// Minimized blocks currently docked in `tab` (`CHR-026`).
    pub fn minimized_blocks(&self, tab: &TabId) -> Vec<BlockId> {
        self.tabs
            .get(tab)
            .map_or_else(Vec::new, |p| p.layout.minimized().to_vec())
    }

    /// List all grids across every workspace & PAGE (including hibernated tabs via SQLite)
    /// for the right-rail `Call for Grid` drawer (`CHR-026`). Lazily backfills `#N` numbers
    /// for legacy rows so every pane is callable.
    pub fn list_all_grids(&mut self) -> Vec<GridDirectoryEntry> {
        let store = self.model.store().clone();
        let active_tab = self.active_tab_id();
        let Ok(rows) = store.list_all_blocks() else {
            return Vec::new();
        };
        let mut ws_names: HashMap<WorkspaceId, String> = HashMap::new();
        let mut tab_info: HashMap<TabId, (WorkspaceId, String)> = HashMap::new();
        for ws in self.model.workspaces() {
            ws_names.insert(ws.id.clone(), ws.display_name().to_owned());
            for tab in self.model.tabs(&ws.id) {
                tab_info.insert(tab.id.clone(), (ws.id.clone(), tab.title.clone()));
            }
        }
        let mut minimized_by_tab: HashMap<TabId, HashSet<BlockId>> = HashMap::new();
        for (tid, panes) in &self.tabs {
            minimized_by_tab.insert(tid.clone(), panes.layout.minimized().iter().cloned().collect());
        }
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let Some((ws_id, tab_title)) = tab_info.get(&row.tab_id).cloned() else {
                continue;
            };
            let ws_name = ws_names.get(&ws_id).cloned().unwrap_or_default();
            let grid_num = if let Some(n) = row.grid_num() {
                if n >= self.next_grid_num {
                    self.next_grid_num = n.saturating_add(1);
                }
                n
            } else {
                let n = self.alloc_grid_num();
                let mut up = serde_json::Map::new();
                up.insert(zenterm_view_api::META_GRID_NUM.into(), serde_json::json!(n));
                let _ = store.merge_block_meta(&row.id, &up);
                self.merge_meta_cached(&row.id, &up);
                n
            };
            let min_set = minimized_by_tab.entry(row.tab_id.clone()).or_insert_with(|| {
                store
                    .get_layout(&row.tab_id)
                    .ok()
                    .flatten()
                    .and_then(|r| LayoutState::from_json(&r.tree).ok())
                    .map(|l| l.minimized().iter().cloned().collect())
                    .unwrap_or_default()
            });
            let pinned = row.is_pinned();
            let minimized = min_set.contains(&row.id);
            let cwd = self
                .bus
                .block_state(&row.id)
                .map(|s| s.cwd)
                .or(row.cwd);
            out.push(GridDirectoryEntry {
                grid_num,
                block_id: row.id,
                view: row.view,
                workspace_id: ws_id,
                workspace_name: ws_name,
                in_active_tab: active_tab.as_ref() == Some(&row.tab_id),
                tab_id: row.tab_id,
                tab_title,
                cwd,
                pinned,
                minimized,
            });
        }
        out.sort_by_key(|e| (e.in_active_tab, e.grid_num));
        out
    }

    /// Summon grid `#grid_num` from any PAGE/TAB into the active PAGE with ZERO PTY restart
    /// (`CHR-026`, `DEC-22`). Preserves `BlockId`, `grid:num`, `grid:pinned`, and durable job;
    /// auto-unminimizes if it was minimized.
    pub fn call_grid_to_active_page(&mut self, grid_num: u32) -> anyhow::Result<CallGridOutcome> {
        if grid_num == 0 {
            anyhow::bail!("grid number must be >= 1");
        }
        let target_tab = self.active_tab_id().context("no active tab")?;
        self.move_grid_to_tab(&format!("#{grid_num}"), &target_tab)
    }

    /// Move a grid identified by `#N`, `N`, or `blk-...` from ANY PAGE/TAB into `target_tab`
    /// with ZERO PTY restart. Preserves `BlockId`, `grid:num`, `grid:pinned`, and durable job;
    /// auto-unminimizes if minimized, applies 60/40 layout if appropriate, and closes an empty
    /// source PAGE when another PAGE exists in its TAB.
    pub fn move_grid_to_tab(
        &mut self,
        grid_ref: &str,
        target_tab: &TabId,
    ) -> anyhow::Result<CallGridOutcome> {
        let trimmed = grid_ref.trim();
        if trimmed.is_empty() {
            anyhow::bail!("grid ID cannot be empty");
        }
        if !self.tabs.contains_key(target_tab) {
            let _ = self.ensure_tab_by_id(target_tab)?;
        }

        let parsed_num: Option<u32> = trimmed
            .strip_prefix('#')
            .unwrap_or(trimmed)
            .parse::<u32>()
            .ok()
            .filter(|&n| n > 0);

        let mut found_block: Option<BlockId> = None;
        if let Some(num) = parsed_num {
            found_block = self
                .tabs
                .values()
                .flat_map(|p| p.specs.values())
                .find(|s| s.grid_num() == Some(num))
                .map(|s| s.block_id.clone());
            if found_block.is_none() {
                for row in self.model.store().list_all_blocks()? {
                    if row.grid_num() == Some(num) && self.model.workspace_of_tab(&row.tab_id).is_some() {
                        found_block = Some(row.id);
                        break;
                    }
                }
            }
        } else {
            let needle = BlockId::new(trimmed.to_owned());
            if self.tabs.values().any(|p| p.specs.contains_key(&needle)) {
                found_block = Some(needle);
            } else if let Some(row) = self.model.store().get_block(&needle)?
                && self.model.workspace_of_tab(&row.tab_id).is_some()
            {
                found_block = Some(row.id);
            } else {
                // Allow unique prefix match on `blk-...` for convenient pasting.
                let mut matches: Vec<BlockId> = self
                    .model
                    .store()
                    .list_all_blocks()?
                    .into_iter()
                    .filter(|r| {
                        r.id.as_str().starts_with(trimmed)
                            && self.model.workspace_of_tab(&r.tab_id).is_some()
                    })
                    .map(|r| r.id)
                    .collect();
                if matches.len() == 1 {
                    found_block = matches.pop();
                }
            }
        }

        let block_id = found_block.with_context(|| format!("grid {trimmed:?} not found"))?;
        let source_tab = self
            .ensure_block_loaded(&block_id)
            .with_context(|| format!("source tab for grid {trimmed:?} not found"))?;
        let grid_num = self.block_grid_num(&block_id).unwrap_or(0);

        if &source_tab == target_tab {
            let was_min = self
                .tabs
                .get(target_tab)
                .is_some_and(|p| p.layout.is_minimized(&block_id));
            if was_min {
                self.apply(target_tab, &LayoutAction::Restore { block: block_id.clone() })?;
            } else {
                self.focus(&block_id)?;
            }
            return Ok(CallGridOutcome {
                block_id,
                grid_num,
                from_tab: source_tab,
                to_tab: target_tab.clone(),
                moved: false,
                restored_from_minimized: was_min,
            });
        }

        let was_min = self
            .tabs
            .get(&source_tab)
            .is_some_and(|p| p.layout.is_minimized(&block_id));
        let spec = self
            .tabs
            .get(&source_tab)
            .and_then(|p| p.specs.get(&block_id))
            .cloned()
            .with_context(|| format!("missing spec for grid {trimmed:?}"))?;

        // 1. Reassign ownership in SQLite atomically first (validates FK).
        if !self.model.store().move_block_to_tab(&block_id, target_tab)? {
            anyhow::bail!("grid {trimmed:?} no longer exists in store");
        }
        // 2. Detach from source PAGE layout & persist source layout.
        self.apply(
            &source_tab,
            &LayoutAction::RemoveFromTab {
                block: block_id.clone(),
            },
        )?;
        if let Some(src) = self.tabs.get_mut(&source_tab) {
            src.specs.remove(&block_id);
        }
        // 3. Insert into target PAGE layout & update reverse index.
        if let Some(dst) = self.tabs.get_mut(target_tab) {
            dst.specs.insert(block_id.clone(), spec);
        }
        self.block_to_tab.insert(block_id.clone(), target_tab.clone());
        self.apply(
            target_tab,
            &LayoutAction::Place {
                block: block_id.clone(),
            },
        )?;
        let _ = self.maybe_apply_main_side_layout(target_tab);
        let _ = self.apply(target_tab, &LayoutAction::Focus { block: block_id.clone() });
        self.bus.set_context(self.active_context());
        self.bus.set_focus(Some(block_id.clone()));

        Ok(CallGridOutcome {
            block_id,
            grid_num,
            from_tab: source_tab,
            to_tab: target_tab.clone(),
            moved: true,
            restored_from_minimized: was_min,
        })
    }

    /// Move an entire Layer-2 PAGE (`tab_id`, or unique prefix of `tab-...`) into `dest_ws`
    /// with ZERO PTY restart. Keeps all hydrated panes and durable jobs attached in place.
    pub fn move_page_to_workspace(
        &mut self,
        tab_ref: &str,
        dest_ws: &WorkspaceId,
    ) -> anyhow::Result<zenterm_workspace_model::MoveTabOutcome> {
        let trimmed = tab_ref.trim();
        if trimmed.is_empty() {
            anyhow::bail!("PAGE ID cannot be empty");
        }
        let mut resolved: Option<TabId> = None;
        let exact = TabId::new(trimmed.to_owned());
        if self.model.workspace_of_tab(&exact).is_some() {
            resolved = Some(exact);
        } else {
            let mut prefix_matches = Vec::new();
            for ws in self.model.workspaces() {
                for t in self.model.tabs(&ws.id) {
                    if t.id.as_str().starts_with(trimmed) {
                        prefix_matches.push(t.id);
                    }
                }
            }
            if prefix_matches.len() == 1 {
                resolved = prefix_matches.pop();
            }
        }
        let tab_id = resolved.with_context(|| format!("PAGE {trimmed:?} not found"))?;
        let out = self.model.move_tab_to_workspace(&tab_id, dest_ws)?;
        let _ = self.ensure_tab_by_id(&out.tab_id);
        self.bus.set_context(self.active_context());
        self.bus.set_focus(self.focused());
        Ok(out)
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
    /// Preserves minimized panes (`PLT-020`) and lazily assigns `#N` grid numbers (`CHR-026`).
    fn restore(&mut self, tab: &Tab) -> anyhow::Result<Option<TabPanes>> {
        let store = self.model.store().clone();
        let Some(rec) = store.get_layout(&tab.id)? else {
            return Ok(None);
        };
        let mut layout = LayoutState::from_json(&rec.tree)?;
        if layout.root.is_none() && layout.minimized.is_empty() {
            return Ok(None);
        }
        let mut rows: HashMap<BlockId, Block> = store
            .list_blocks(&tab.id)?
            .into_iter()
            .map(|b| (b.id.clone(), b))
            .collect();
        let mut specs = BTreeMap::new();
        let mut hidden_ids = Vec::new();
        let referenced = layout
            .all_blocks()
            .into_iter()
            .chain(layout.ephemeral.iter().cloned());
        for id in referenced {
            if let Some(mut spec) = rows.remove(&id).map(spec_of) {
                if spec.is_hidden_background_agent() {
                    hidden_ids.push(id);
                    continue;
                }
                if spec.grid_num().is_none() && !spec.view.is_empty() {
                    let n = self.ensure_grid_num(&mut spec);
                    let mut up = serde_json::Map::new();
                    up.insert(zenterm_view_api::META_GRID_NUM.into(), serde_json::json!(n));
                    let _ = store.merge_block_meta(&id, &up);
                } else if let Some(n) = spec.grid_num()
                    && n >= self.next_grid_num
                {
                    self.next_grid_num = n.saturating_add(1);
                }
                specs.insert(id, spec);
            } else {
                specs.insert(id.clone(), BlockSpec::new(id, ""));
            }
        }
        if !hidden_ids.is_empty() {
            for hid in &hidden_ids {
                let _ = layout.apply(&LayoutAction::RemoveFromTab { block: hid.clone() });
            }
            if layout.root.is_none() && layout.minimized.is_empty() {
                return Ok(None);
            }
            let visible = layout.blocks();
            if visible.len() >= 2 {
                let mains: Vec<BlockId> = visible
                    .iter()
                    .filter(|id| {
                        specs
                            .get(*id)
                            .and_then(|sp| sp.meta.get("agy:role"))
                            .and_then(serde_json::Value::as_str)
                            == Some("main")
                    })
                    .cloned()
                    .collect();
                if mains.len() == 1 {
                    let main = mains[0].clone();
                    let side: Vec<BlockId> = visible.into_iter().filter(|id| id != &main).collect();
                    let _ = layout.apply(&LayoutAction::MainSideGrid {
                        main,
                        side,
                        main_ratio: 0.60,
                    });
                }
            }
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
    fn default_panes(&mut self, tab: &Tab) -> anyhow::Result<TabPanes> {
        let mut spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), &self.default_kind)
            .with_cwd(&tab.root_path);
        self.ensure_grid_num(&mut spec);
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
        mut spec: BlockSpec,
        placement: Placement,
        target_block: Option<&BlockId>,
    ) -> anyhow::Result<()> {
        self.ensure_grid_num(&mut spec);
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
        mut specs: Vec<BlockSpec>,
        replace_existing: bool,
    ) -> anyhow::Result<Vec<BlockId>> {
        if specs.is_empty() {
            anyhow::bail!("open_grid requires at least one block spec");
        }
        for spec in &mut specs {
            self.ensure_grid_num(spec);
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
                // One-click Pinned-First Optimize (`CHR-026`, `DEC-21`): stably partition all
                // visible (non-minimized) panes as `[pinned] ++ [normal]`, leaving minimized
                // panes untouched in the dock with zero PTY restarts.
                let blocks = {
                    let panes = self.tabs.get(tab).context("unknown tab")?;
                    let visible = panes.layout.blocks();
                    let (mut pinned, normal): (Vec<BlockId>, Vec<BlockId>) = visible
                        .into_iter()
                        .partition(|id| panes.specs.get(id).is_some_and(BlockSpec::is_pinned));
                    pinned.extend(normal);
                    pinned
                };
                if blocks.is_empty() {
                    anyhow::bail!("tab {tab} has no visible blocks to optimize");
                }
                if rows.is_none() && cols.is_none() && self.maybe_apply_main_side_layout(tab) {
                    let side_n = blocks.len().saturating_sub(1);
                    let side_cols: u8 = match side_n {
                        0 => 0,
                        1 => 1,
                        2..=6 => 2,
                        7..=12 => 3,
                        13..=20 => 4,
                        k => u8::try_from(((k as f32 * 0.75).sqrt().ceil() as usize).max(4))
                            .unwrap_or(u8::MAX),
                    };
                    let side_rows = if side_cols == 0 {
                        1
                    } else {
                        u8::try_from(side_n.div_ceil(usize::from(side_cols))).unwrap_or(u8::MAX)
                    };
                    return Ok(Some((side_rows, 1u8.saturating_add(side_cols))));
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
    /// add, V13 §2.2) or swap (centre). Respects same-tier boundaries (`CHR-026`, `DEC-20`):
    /// pinned panes reorder among pinned panes and normal panes reorder among normal panes.
    pub fn move_block(&mut self, block: &BlockId, target: &BlockId, zone: DropZone) -> anyhow::Result<()> {
        let tab = self.ensure_block_loaded(block).context("unknown block")?;
        if block != target && self.is_block_pinned(block) != self.is_block_pinned(target) {
            anyhow::bail!("cannot reorder across pinned and normal pane tiers");
        }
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
    pub fn place_block(&mut self, tab: &TabId, mut spec: BlockSpec) -> anyhow::Result<()> {
        self.ensure_grid_num(&mut spec);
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

    #[test]
    fn restore_archived_block_returns_group_to_origin_tab_and_page() {
        use zenterm_view_api::{
            META_ARCHIVE_GROUP_ID, META_ARCHIVE_ORIGIN_CWD, META_ARCHIVE_ORIGIN_PINNED,
            META_ARCHIVE_ORIGIN_TAB_TITLE, META_ARCHIVE_ORIGIN_WORKSPACE_ALIAS,
            META_ARCHIVE_ORIGIN_WORKSPACE_ID,
        };

        let mut f = fixture(2);
        let workspaces = f.core.model().workspaces();
        let origin_ws = workspaces[0].clone();
        let archive_ws = workspaces[1].clone();
        f.core.model_mut().rename(&origin_ws.id, "NGP & AI Research").unwrap();
        f.core.model_mut().rename(&archive_ws.id, "Archived").unwrap();

        // Activate the Archived TAB and add two minimized panes sharing an archive:group_id.
        f.core.model_mut().activate(&archive_ws.id).unwrap();
        f.core.refresh().unwrap();
        let archive_tab = f.core.active_tab_id().expect("archive tab");

        let mut main_spec = BlockSpec::new(BlockId::from(new_id("blk")), view_kind::TERM)
            .with_cwd("/tmp");
        main_spec.meta.insert(
            META_ARCHIVE_ORIGIN_WORKSPACE_ID.into(),
            serde_json::json!(origin_ws.id.as_str()),
        );
        main_spec.meta.insert(
            META_ARCHIVE_ORIGIN_WORKSPACE_ALIAS.into(),
            serde_json::json!("NGP & AI Research"),
        );
        main_spec.meta.insert(
            META_ARCHIVE_ORIGIN_TAB_TITLE.into(),
            serde_json::json!("Analyze arXiv 2612.31513 (+1)"),
        );
        main_spec
            .meta
            .insert(META_ARCHIVE_ORIGIN_CWD.into(), serde_json::json!("/tmp"));
        main_spec
            .meta
            .insert(META_ARCHIVE_ORIGIN_PINNED.into(), serde_json::json!(true));
        main_spec
            .meta
            .insert(META_ARCHIVE_GROUP_ID.into(), serde_json::json!("grp-arxiv"));
        main_spec
            .meta
            .insert("agy:role".into(), serde_json::json!("main"));
        main_spec
            .meta
            .insert("agy:archived".into(), serde_json::json!(true));
        let main_id = main_spec.block_id.clone();

        let mut btw_spec = BlockSpec::new(BlockId::from(new_id("blk")), view_kind::TERM)
            .with_cwd("/tmp");
        btw_spec.meta.insert(
            META_ARCHIVE_ORIGIN_WORKSPACE_ID.into(),
            serde_json::json!(origin_ws.id.as_str()),
        );
        btw_spec.meta.insert(
            META_ARCHIVE_ORIGIN_WORKSPACE_ALIAS.into(),
            serde_json::json!("NGP & AI Research"),
        );
        btw_spec.meta.insert(
            META_ARCHIVE_ORIGIN_TAB_TITLE.into(),
            serde_json::json!("Analyze arXiv 2612.31513 (+1)"),
        );
        btw_spec
            .meta
            .insert(META_ARCHIVE_GROUP_ID.into(), serde_json::json!("grp-arxiv"));
        btw_spec
            .meta
            .insert("agy:role".into(), serde_json::json!("btw"));
        let btw_id = btw_spec.block_id.clone();

        f.core.add_block(&archive_tab, main_spec, Placement::SplitRight).unwrap();
        f.core.add_block(&archive_tab, btw_spec, Placement::SplitRight).unwrap();
        f.core.minimize_block(&main_id).unwrap();
        f.core.minimize_block(&btw_id).unwrap();
        assert!(f.core.is_block_archived(&main_id));

        // Restoring the archived main block restores both blocks to origin TAB + new PAGE.
        let outcome = f
            .core
            .restore_archived_block(&main_id)
            .unwrap()
            .expect("archived restore outcome");
        assert_eq!(outcome.dest_workspace_id, origin_ws.id);
        assert_eq!(outcome.dest_tab_title, "Analyze arXiv 2612.31513 (+1)");
        assert_eq!(outcome.restored_count, 2);
        assert_eq!(f.core.model().active_id(), Some(&origin_ws.id));
        assert_eq!(f.core.active_tab_id(), Some(outcome.dest_tab_id.clone()));
        assert!(!f.core.is_block_archived(&main_id));
        assert!(!f.core.is_block_archived(&btw_id));
        let dest_panes = f.core.panes(&outcome.dest_tab_id).expect("dest panes");
        assert_eq!(dest_panes.layout.blocks().len(), 2);
        assert!(dest_panes.layout.minimized().is_empty());
    }

    #[test]
    fn archive_block_and_restore_roundtrip_to_origin_tab_and_page() {
        let mut f = fixture(2);
        let workspaces = f.core.model().workspaces();
        let origin_ws = workspaces[0].clone();
        let archive_ws = workspaces[1].clone();
        f.core.model_mut().rename(&origin_ws.id, "NGP & AI Research").unwrap();
        f.core.model_mut().rename(&archive_ws.id, "Archived").unwrap();

        f.core.model_mut().activate(&origin_ws.id).unwrap();
        let page_id = f.core.model_mut().new_term_tab(&origin_ws.id).unwrap();
        f.core.model_mut().rename_tab(&page_id, "Test Grok 5").unwrap();
        f.core.model_mut().activate_tab(&page_id).unwrap();
        f.core.refresh().unwrap();

        let blk = f.core.focused().expect("active pane");
        let archived = f.core.archive_block(&blk).expect("archive_block");
        assert_eq!(archived.origin_workspace_alias, "NGP & AI Research");
        assert_eq!(archived.origin_tab_title, "Test Grok 5");
        assert_eq!(archived.archive_workspace_id, archive_ws.id);
        assert!(archived.closed_empty_source_tab);
        assert!(f.core.is_block_archived(&blk));
        let arch_panes = f.core.panes(&archived.archive_tab_id).expect("arch panes");
        assert!(arch_panes.layout.root.is_none());
        assert_eq!(arch_panes.layout.minimized(), std::slice::from_ref(&blk));

        // Now restore directly back from Archived -> NGP & AI Research / Test Grok 5!
        let restored = f
            .core
            .restore_archived_block(&blk)
            .expect("restore")
            .expect("archive restore outcome");
        assert_eq!(restored.dest_workspace_id, origin_ws.id);
        assert_eq!(restored.dest_tab_title, "Test Grok 5");
        assert_eq!(restored.restored_count, 1);
        assert!(!f.core.is_block_archived(&blk));
        assert_eq!(f.core.model().active_id(), Some(&origin_ws.id));
        assert_eq!(f.core.active_tab_id(), Some(restored.dest_tab_id));
    }

    #[test]
    fn open_agy_btw_pane_places_in_parent_page_60_40_and_is_idempotent() {
        let mut f = fixture(1);
        let ws = f.core.model().workspaces()[0].id.clone();
        let tab = f.core.active_tab_id().expect("active tab");
        f.core.model_mut().rename_tab(&tab, "Compare A100 INT4").unwrap();
        let main_blk = f.core.focused().expect("main block");

        let mut tag = serde_json::Map::new();
        tag.insert("agy:conversation_id".into(), serde_json::json!("a59f588f-main"));
        tag.insert("agy:role".into(), serde_json::json!("main"));
        f.core.merge_meta(&main_blk, &tag).unwrap();

        let argv = vec![
            "/Applications/Gemini.app/Contents/Helpers/agy".into(),
            "--dangerously-skip-permissions".into(),
            "--resume".into(),
            "e26f4f21-btw".into(),
        ];
        let out = f
            .core
            .open_agy_btw_pane(
                "a59f588f-main",
                "e26f4f21-btw",
                "check A100 datasheet".into(),
                argv.clone(),
                None,
                None,
            )
            .expect("open btw");
        assert!(out.created);
        assert_eq!(out.workspace_id, ws);
        assert_eq!(out.tab_id, tab);
        assert_eq!(out.btw_count, 1);
        assert_eq!(out.tab_title, "Compare A100 INT4 (+1)");

        // Layout must be 60/40 horizontal split with main on the left.
        let panes = f.core.panes(&tab).expect("panes");
        let rects = panes
            .layout
            .compute_rects(Rect::new(0.0, 0.0, 1500.0, 1000.0), 0.0);
        let rm = rects.iter().find(|(id, _)| id == &main_blk).unwrap().1;
        let rb = rects.iter().find(|(id, _)| id == &out.block_id).unwrap().1;
        assert!((rm.w - 900.0).abs() < 2.0, "main should take 60% width: {rm:?}");
        assert!((rb.w - 600.0).abs() < 2.0 && rb.h > rb.w, "btw should be portrait 40%: {rb:?}");

        // Second call with same btw_conv_id is strictly idempotent (zero duplicate pane).
        let out2 = f
            .core
            .open_agy_btw_pane(
                "a59f588f-main",
                "e26f4f21-btw",
                "check A100 datasheet".into(),
                argv,
                None,
                None,
            )
            .expect("idempotent btw");
        assert!(!out2.created);
        assert_eq!(out2.block_id, out.block_id);
        assert_eq!(f.core.panes(&tab).unwrap().layout.blocks().len(), 2);
    }

    #[test]
    fn move_grid_to_tab_by_num_or_block_id_and_move_page_to_workspace() {
        let mut f = fixture(2);
        let wss = f.core.model().workspaces();
        let ws0 = wss[0].id.clone();
        let ws1 = wss[1].id.clone();

        f.core.model_mut().activate(&ws0).unwrap();
        f.core.refresh().unwrap();
        let page_a = f.core.active_tab_id().unwrap();
        let blk_a = f.core.focused().unwrap();
        let gnum_a = f.core.block_grid_num(&blk_a).unwrap();

        let _page_b = f.core.model_mut().new_term_tab(&ws0).unwrap();
        f.core.refresh().unwrap();
        let blk_b = f.core.focused().unwrap();

        // Move grid from page_b into page_a by BlockId string.
        let mv1 = f.core.move_grid_to_tab(blk_b.as_str(), &page_a).expect("move by block id");
        assert!(mv1.moved);
        assert_eq!(mv1.to_tab, page_a);
        assert_eq!(f.core.tab_of(&blk_b), Some(page_a.clone()));
        assert_eq!(f.core.panes(&page_a).unwrap().layout.blocks().len(), 2);

        // Move grid back out into a new page_c by `#N` grid number.
        let page_c = f.core.model_mut().new_term_tab(&ws0).unwrap();
        f.core.refresh().unwrap();
        let mv2 = f
            .core
            .move_grid_to_tab(&format!("#{gnum_a}"), &page_c)
            .expect("move by #N");
        assert!(mv2.moved);
        assert_eq!(mv2.block_id, blk_a);
        assert_eq!(f.core.tab_of(&blk_a), Some(page_c.clone()));

        // Move entire page_c (with blk_a intact) from ws0 into ws1!
        let pm = f.core.move_page_to_workspace(page_c.as_str(), &ws1).expect("move page");
        assert!(pm.moved);
        assert_eq!(pm.tab_id, page_c);
        assert_eq!(pm.to_ws, ws1);
        assert_eq!(f.core.model().workspace_of_tab(&page_c), Some(ws1.clone()));
        assert_eq!(f.core.tab_of(&blk_a), Some(page_c));
    }
}
