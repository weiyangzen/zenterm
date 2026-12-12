# Zenterm v1.7.0 — Extreme-Scale Architecture & Draw/Mount/Memory Hardening Specification (`C-ZT-V170-SCALE-SPEC`)

> **Canon ID**: `C-ZT-V170-SCALE-SPEC`
> **Target Release**: `v1.7.0` (macOS primary reference, cross-platform safe)
> **Blueprint Protocol**: `b3ehive v3.3` (Anti-Cartesian 3-Layer Stack, Minor-Append Revision, Empirical LOC Budgets, Blocking Per-Item Oracles, Master-Only Acceptance)
> **Governs**: `plt#PLT-018`, `term#TRM-015`, `files#FIL-008`, `chrome#CHR-017`, `chrome#CHR-018`, `top#MST-018`
> **Status**: Normative Specification

---

## 1. Forensic Diagnosis & Root-Cause Taxonomy

### 1.1 Empirical Baseline (`Zenterm.app` `v1.6.1`, macOS Apple Silicon)

Sampling a live `v1.6.1` session (`PID 65796` `zenterm-desktop`, `PID 65799` `zenterm-jobd`) containing only **2 workspaces (`L1`), 29 pages (`L2`, 28 in active workspace), and 326 terminal blocks** (~12 panes/page) revealed catastrophic super-linear resource amplification even an order of magnitude below the `hundreds × hundreds × dozens` target:

| Metric | Observed `v1.6.1` (`2×29×12 = 326` blocks) | Extrapolated `300×300×32` (no fix) | `v1.7.0` Target SLO |
|---|---:|---:|---:|
| Idle CPU (`zenterm-desktop`) | **301.7% CPU** (1,561 CPU-min) | Complete freeze / thermal throttle | **`< 2.0%` CPU** |
| Physical Footprint / RSS | **1.8 GiB** | > 100 GiB OOM | **Bounded by LRU pool (`<= 48` mounted panes)** |
| OS Threads (`zenterm-desktop`) | **1,002 threads** (`326×3` + UI/async) | > 8,000,000 threads (kernel limit) | **Bounded `<= 180` threads** |
| Open File Descriptors | **1,044** (`desktop`) + **2,951** (`jobd`) | Instant `EMFILE` under macOS LaunchServices soft limit (`256`) | **Auto-raised `RLIMIT_NOFILE` up to `65,536` + bounded active FDs** |
| Single-Page `206`-block draw | Stall / deep `Div::paint` + `BoundsTree` freeze | Unusable / crash | **`p95 <= 16.7 ms`**, flat `Div` depth `<= 12` |
| Cold Start (`256×256` store + `206`-block page) | Hang / timeout | Hang / timeout | **`<= 300 ms` to first frame** |
| Workspace / Page Switch | Stalls on `sync_mounts` + full tabbar rebuild | Multi-second freeze | **`p95 <= 16.7 ms` frame**, `<= 8 ms` switch work |

### 1.2 Seven Compounding Root Causes Proven in Source & `sample`

1. **Eager Full-Workspace Hydration & Never-Evict Mounting (`targets/chrome/crates/zenterm-window-shell/src/{state.rs,view/mod.rs}`)**:
   - `ShellCore::refresh()` calls `ensure_workspace(&ws)`, hydrating **every L2 tab** of the active workspace from SQLite.
   - `WindowShell::sync_mounts()` loops over `self.core.all_specs()`, synchronously instantiating `BlockView`s (each spawning 3 OS threads + PTY/UDS connection + 4 MiB SPSC ring) for **every block in every loaded tab across every visited workspace**, and **never evicts** views when switching pages or workspaces.
2. **Single-Page `206+`-Block Render & GPUI `BoundsTree` O(N²) Paint Explosion (`view/render.rs`, `view/pane.rs`, `view/divider.rs`, `zenterm-term-view/src/element.rs`, `gpui-0.2.2/src/{scene.rs,bounds_tree.rs}`)**:
   - `render_canvas()` creates a full ~10-layer `Div`/`Stateful<Div>` tree for every block in `rects` (206 panes × ~15 Divs + 205 dividers = ~3,500 GPUI elements in one draw pass) with zero viewport culling or readable tile cap.
   - `TermBlockView::paint_grid()` paints thousands of cell quads and text sprites directly into the window's shared `Scene` without `window.paint_layer(bounds, ...)`. In GPUI `0.2.2`, every unlayered primitive triggers recursive `BoundsTree::find_max_ordering`, turning `206 × ~4,000 = ~824,000` primitives in `Window::new → draw → Div::paint` into an O(N²) CPU/stack cliff.
   - Note on GPUI `Scene` ordering (`gpui-0.2.2/src/scene.rs:270-295`): within a single `paint_layer`, all `Quad`s draw before all `MonochromeSprite`s in insertion order. Wrapping grid Steps 0–4 (background fill, cell bg quads, selection/search quads, glyphs/box-drawing, link underlines) inside `window.paint_layer(bounds, ...)` collapses ~4,000 `BoundsTree::insert` calls per pane into **1**, while painting Steps 5–6 (solid cursor quad + inverted cursor character + IME preedit + prompt ticks) **after** `paint_layer` exits preserves exact cursor z-order.
3. **Non-Virtualized Two-Layer TabBar & Cache Thrashing (`targets/chrome/crates/zenterm-two-layer-tabbar/src/{view/l1.rs,view/l2.rs,view/strip.rs,view/text.rs,snapshot.rs}`)**:
   - `render_l1` and `render_l2` measure and build GPUI `Div` trees + separators + event listeners (and `with_animation` pulsing dots in L2) for **all `W` workspaces and all `M` tabs** every frame, regardless of viewport bounds.
   - `TextCache::CACHE_CAP = 1024` clears the entire CoreText shaping cache every frame once `W + M > 1024`.
   - `WindowShell::live_state()` and `TabBarSnapshot::from_model()` clone all workspaces/tabs and re-parse `env_tooltip` JSON on every terminal CWD/header notification.
4. **Recursive & O(N²) Layout Engine (`platform/crates/zenterm-layout/src/{node.rs,geometry.rs,bento.rs,grid.rs,state.rs}`)**:
   - Tree traversals (`for_each_block`, `for_each_node`, `leaf_count`, `find_leaf`, `visit`, `dividers`, `cells`, `path_to`, `rect_of`, `min_extent`, `balance_all`, `remove_descendant`, `build_snapshot`) are recursive — risking stack overflow on deep unbalanced split chains (e.g., 500–1,000 sequential splits).
   - `geometry.rs` calls `cells(first)` + `cells(second)` at every split node during `compute_rects` and `dividers`, making layout geometry **O(N²) every single frame** (`~42,400` traversals/frame at 206 splits).
   - `MAX_GRID_BLOCKS = 32` unnecessarily caps grid planning below dense pages.
5. **Low Workspace/Tab Caps, Eager All-Workspace Tab Load & Per-Row SQLite Writes (`zenterm-workspace-model`, `zenterm-store`)**:
   - Legacy `MAX_WORKSPACES = 64` and `MAX_TABS_PER_WORKSPACE = 32` block workloads with hundreds of L1 tabs and hundreds of L2 pages (note: `CHR-001` `gate_chr_workspace_model.sh` asserts legacy `MAX_WORKSPACES == 64` for `WorkspaceModel::load`, so v1.7.0 introduces `ModelLimits` with `512 × 512` scale defaults wired into `ShellCore`/`WindowShell`/`zenterm-desktop` while preserving `CHR-001` non-regression 100%).
   - `load.rs` executes `1 + W` SQLite queries on startup, sorts via `O(W² + W·M²)` `.position()` + `Vec::remove()`, and issues per-row autocommit transactions when repairing orders.
   - `ShellCore::tab_of()` and `spec()` perform `O(tabs)` linear scans on every pane event.
6. **Idle Terminal 50 ms Wakeup Storm, 4 MiB SPSC Ring & Blocking Main-Thread UDS `POLL` (`zenterm-vt`, `zenterm-term-view`, `zenterm-durable-job`)**:
   - `VtPipeline::parse_loop` calls `thread::park_timeout(50ms)` even when completely idle, waking every mounted parser thread 20×/sec at `ThreadPriority::Max` (`35,860` samples in `sample 65796`).
   - `PipelineConfig::default().ring_bytes = 4 MiB` and `zenterm-durable-job::DEFAULT_RING_BYTES = 2 MiB` burn `6 MiB/pane` before a single line of scrollback is written.
   - `TermBlockView` `POLL` (750 ms) invokes blocking UDS `DurableBackend::proc_info` (`__recvfrom` + `serde_json`) **synchronously on the GPUI main thread** for every mounted pane, including hidden background tabs.
   - Side views (`FilesView` 40 ms timer, `SysinfoView` 1 s timer, `ProcessesView` 2 s timer, `HostsView` 1 s tunnel poll) continue ticking even while hidden.
7. **Missing `RLIMIT_NOFILE` Auto-Raise & Scale Defaults on Startup (`zenterm-config`, `zenterm-desktop`, `zenterm-jobd`)**:
   - macOS LaunchServices starts `.app` bundles with soft `RLIMIT_NOFILE = 256`, causing `EMFILE` after ~35 open panes/sockets. Neither `zenterm-desktop` nor `zenterm-jobd` raises `RLIMIT_NOFILE`.

---

## 2. Default Startup Parameters & Configuration Matrix (Zero Flags Required)

Launching `zenterm-desktop` or `/Applications/Zenterm.app` with **zero CLI flags and zero `settings.toml` edits** MUST activate the following production extreme-scale defaults (`[scale]` in `settings.toml`, optionally overridden by CLI startup flags):

| Parameter (`settings.toml` `[scale]`) | CLI Startup Flag | Production Default | Validated Range | Purpose |
|---|---|---:|---|---|
| `scale.max_workspaces` | — | **`512`** | `1..=4096` | L1 workspaces ("tabs") capacity in `ShellCore` / `WorkspaceModel::load_with_limits` |
| `scale.max_tabs_per_workspace` | — | **`512`** | `1..=4096` | L2 pages ("tabs") capacity per workspace |
| `scale.max_blocks_per_tab` | — | **`256`** | `1..=1024` | Maximum blocks per single page (supports 206+ block pages) |
| `scale.max_mounted_panes` | `--max-mounted-panes <N>` | **`48`** | `4..=256` | Bounded LRU live mounted `BlockView` pool (active visible panes + warm LRU background panes; cold panes hibernate cleanly) |
| `scale.max_visible_tiles` | `--max-visible-tiles <N>` | **`36`** | `4..=64` | Single-page threshold above which `render_canvas` switches from dense bento tiling to the **Virtualized Canvas Grid Viewport** |
| `scale.vt_ring_bytes` | `--ring-bytes <N>` | **`524_288`** (`512 KiB`) | `65_536..=16_777_216` | Per-terminal SPSC PTY→VT ring buffer size (8× RAM reduction vs 4 MiB, zero flood throughput regression) |
| `scale.job_ring_bytes` | `--job-ring-bytes <N>` | **`524_288`** (`512 KiB`) | `65_536..=16_777_216` | Per-durable-job replay ring passed to `zenterm-jobd` |
| `scale.nofile_limit` | `--nofile-limit <N>` | **`65_536`** | `1024..=1_048_576` | Target soft `RLIMIT_NOFILE` applied at startup to both `zenterm-desktop` and `zenterm-jobd` via safe `rustix::process::setrlimit` with graceful macOS descending fallback (`target → 16384 → 10240 → 4096`) |
| `scale.min_tile_width` | — | **`240.0`** px | `120.0..=1200.0` | Minimum readable tile width in virtualized canvas mode |
| `scale.min_tile_height` | — | **`160.0`** px | `80.0..=900.0` | Minimum readable tile height in virtualized canvas mode |

---

## 3. Architectural Contracts per Blueprint Item

### 3.1 `plt#PLT-018` — Extreme-Scale Platform Core (`zenterm-config`, `zenterm-view-api`, `zenterm-store`, `zenterm-layout`)

1. **`zenterm-config`**:
   - Add `ScaleSettings` (`#[serde(default, deny_unknown_fields)]`) as `Settings.scale` with the exact defaults and validation ranges in §2.
   - Add `#![forbid(unsafe_code)]` `pub fn raise_nofile_limit(target: u64) -> NofileReport` (`platform/crates/zenterm-config/src/limits.rs`) using `rustix::process::{Resource, Rlimit, getrlimit, setrlimit}` on Unix (no-op success on Windows). On macOS, `OPEN_MAX` / `kern.maxfilesperproc` may reject `65536` when `hard == RLIM_INFINITY` or lower than `target`; `raise_nofile_limit` clamps to `hard` when finite and probes a descending ladder `[target, 16384, 10240, 4096]` so it **never fails startup** and always achieves the highest permitted soft FD limit (`>= 10240` on standard macOS!).
2. **`zenterm-view-api`**:
   - Add default no-op method `fn set_visible(&self, _visible: bool, _cx: &mut App) {}` on `BlockView` so `WindowShell` can pause hidden/off-viewport views across all leaves without `leaf -> leaf` imports.
3. **`zenterm-store`**:
   - Add performance PRAGMAs in `schema::configure`: `PRAGMA cache_size = -16384; PRAGMA temp_store = MEMORY;` plus `PRAGMA mmap_size = 67108864;` on file-backed DBs (retaining `foreign_keys = ON`, `trusted_schema = OFF`, `journal_mode = WAL`, `0600` file permissions, zero schema version break).
   - Add batched single-transaction helpers:
     - `Store::batch_update_workspace_orders(&self, updates: &[(WorkspaceId, i64)]) -> Result<()>`
     - `Store::batch_update_tab_orders(&self, updates: &[(TabId, i64)]) -> Result<()>`
     - `Store::existing_block_ids(&self, ids: &[BlockId]) -> Result<HashSet<BlockId>>` (single chunked `SELECT id FROM blocks WHERE id IN (...)` for O(1)-roundtrip durable job orphan reaping).
     - `Store::count_tabs_by_workspace(&self) -> Result<HashMap<WorkspaceId, usize>>` (fast metadata check without loading all tab rows).
     - `Store::put_tabs_batch(&self, tabs: &[Tab]) -> Result<()>` (single-transaction bulk tab writes) and an iterative zero-recursion `deep_json_col` decoder (bounded at depth `2048`) for `get_layout` so legacy `v1.0`–`v1.6.1` SQLite databases with `206+`-deep split trees never hit `serde_json`'s 128-level recursion limit.
4. **`zenterm-layout`**:
   - Eliminate **all** unbounded recursion in `node.rs`, `geometry.rs`, `bento.rs`, `grid.rs`, and `state.rs`: convert `Drop`, `to_json`, `from_json`, `for_each_block`, `for_each_node`, `leaf_count`, `find_leaf`, `path_to`, `rect_of`, `min_extent`, `compute_rects`, `dividers`, `balance_all`, `build_snapshot`, `remove_descendant`, `drop_target` to **iterative explicit-stack O(N)** algorithms.
   - Precompute a single-pass bottom-up `cell_counts` map in `compute_rects` and `dividers`, eliminating the O(N²) `cells(first) + cells(second)` recomputation per split!
   - Proof requirement: a **1,000-deep unbalanced split chain** MUST complete `compute_rects` + `dividers` + `balance_all` + `validate` without stack overflow in `< 5 ms`.
   - Raise `MAX_GRID_BLOCKS` from `32` to `256` while preserving 100% identical `optimize_grid_dims` outputs for `n <= 32`.

### 3.2 `term#TRM-015` — Zero-Wakeup Idle VT, `paint_layer` `BoundsTree` Isolation & Async Process Polling

1. **`zenterm-vt`**:
   - Eliminate the `50 ms` idle wakeup storm in `VtPipeline::parse_loop`: introduce an `AtomicBool` (`pending_tail`) set when the reader writes bytes without unparking mid-burst. When the SPSC ring is empty:
     - If `pending_tail` is `false` (truly idle), call `std::thread::park()` (0 wakeups/sec, 0% CPU!).
     - If `pending_tail` is `true`, clear it, re-check the ring, and `park_timeout(Duration::from_millis(2))` only once to flush any coalesced burst tail before parking indefinitely.
   - Change `PipelineConfig::default().ring_bytes` from `4 MiB` to **`512 KiB`** (`524_288`) and verify `--probe flood` (100 MiB) still drains within budget (`<= max(1 s, 1.1× raw PTY)`).
2. **`zenterm-term-view`**:
   - Wire `ViewOptions::ring_bytes: usize` (default `524_288`) into `TermSession` / `VtPipeline::spawn_with`.
   - Implement `BlockView::set_visible(&self, visible: bool, cx: &mut App)` on `TermBlock`:
     - When `visible == false`: pause cursor blink, prompt pulse, and periodic `poll_process` ticks; clear GPU `RowCache<RowPaint>` (`self.paint_cache.clear()`) to immediately reclaim shaped-line memory.
     - When `visible == true`: resume timers and trigger one async refresh + `cx.notify()`.
   - Eliminate synchronous blocking UDS RPC on the GPUI main thread in `TermBlockView::poll_process`:
     - Keep an `Arc<dyn ProcessInfoSource>` (or non-blocking background task via `cx.background_executor().spawn(...)`) so `DurableBackend::proc_info` / `foreground_name` / `process_cwd` NEVER calls blocking `__recvfrom` on the GPUI main thread! Coalesce in-flight polls via a `poll_in_flight: bool` guard.
   - Wrap `TermBlockView::paint_grid()` Steps 0–4 (background fill, cell background quads, selection/search highlights, text & geometric box-drawing glyphs, hovered link underline) inside `window.paint_layer(bounds, |window| { ... })` so each terminal pane registers **1** `BoundsTree` node instead of ~4,000, then paint Steps 5–6 (cursor quad + inverted cursor glyph + IME preedit + OSC 133 prompt ticks) after `paint_layer` returns so cursor visibility/z-order stays pixel-identical!
   - Cache the first non-empty `TextSystem::all_font_names()` result and resolved `(primary, fallbacks)` cascade lists process-wide (`OnceLock` in `fonts.rs`) so mounting/waking panes during virtualized scrolling or LRU hibernation never re-runs macOS CoreText system font enumeration (~150–250 ms/pane).
3. **`zenterm-durable-job`**:
   - Reduce `DEFAULT_RING_BYTES` from `2 MiB` to **`512 KiB`** (`524_288`) (still overridable via `--ring-bytes`).
   - Call `zenterm_config::raise_nofile_limit(65_536)` (or `--nofile-limit`) at startup of `zenterm-jobd` before accepting connections or spawning PTYs, so the job holder never hits `EMFILE` even with hundreds of surviving durable shells!

### 3.3 `files#FIL-008` — Visibility-Gated Side-View Polling

- Implement `BlockView::set_visible(&self, visible: bool, cx: &mut App)` on:
  - `FilesBlock` / `FilesView`: skip the 40 ms `POLL_INTERVAL` body while `!self.visible` (and run an immediate catch-up `tick` when becoming visible again).
  - `WidgetBlock<SysinfoView>` / `SysinfoView` and `WidgetBlock<ProcessesView>` / `ProcessesView`: skip 1 s / 2 s background sampling while `!self.visible`, and refresh immediately on `set_visible(true)`.

### 3.4 `chrome#CHR-017` — Extreme-Scale Lazy Workspace Model & Virtualized Dual-Row TabBar

1. **`zenterm-workspace-model`**:
   - Keep `pub const MAX_WORKSPACES: usize = 64;` and `pub const MAX_TABS_PER_WORKSPACE: usize = 32;` for `WorkspaceModel::load(store)` (`CHR-001` non-regression!), and add:
     - `pub const DEFAULT_SCALE_MAX_WORKSPACES: usize = 512;`
     - `pub const DEFAULT_SCALE_MAX_TABS_PER_WORKSPACE: usize = 512;`
     - `pub struct ModelLimits { pub max_workspaces: usize, pub max_tabs_per_workspace: usize }` with `ModelLimits::legacy()` (`64, 32`) and `ModelLimits::scale_default()` (`512, 512`).
     - `WorkspaceModel::load_with_limits(store: Arc<Store>, limits: ModelLimits) -> Result<Self>`
   - **Lazy Per-Workspace Tab Loading**:
     - On startup, load `window` + `workspaces` (`1` query) and load tabs **ONLY for the active workspace** (`1` query — `O(1)` queries regardless of whether there are `10` or `500` workspaces!).
     - Track `loaded_tabs: HashSet<WorkspaceId>`. Inactive workspaces load their tabs on demand on first access (`ensure_tabs_loaded(&ws)` on activation / `tabs_mut` / mutations) — read-only `tabs(&ws)` lazily loads via interior-cached or explicit `ensure_tabs(&ws)` so existing callers keep working seamlessly while cold startup never touches 499 inactive workspaces!
   - **O(N) Ordering & Batched SQLite Writes**:
     - Replace `O(N²)` `.position()` + `Vec::remove()` in `load.rs` with `HashMap<Id, T>` extraction (`O(N)`).
     - Replace per-row `put_workspace` / `put_tab` loops in `sync_orders` / `renumber_tabs` with `Store::batch_update_workspace_orders` and `Store::batch_update_tab_orders` (1 transaction instead of `500`!).
   - **O(1) Indices & Non-Cloning Accessors**:
     - Maintain `ws_index: HashMap<WorkspaceId, usize>` and `tab_to_ws: HashMap<TabId, WorkspaceId>` (updated on workspace/tab load, add, remove, reorder).
     - Add `workspaces_ref(&self) -> &[Workspace]`, `workspace_count(&self) -> usize`, `tabs_ref(&self, ws: &WorkspaceId) -> &[Tab]`, `tab_count(&self, ws: &WorkspaceId) -> usize`.
2. **`zenterm-two-layer-tabbar`**:
   - **Viewport Virtualization for BOTH Layer 1 (`l1.rs`) and Layer 2 (`l2.rs`)**:
     - Compute visible horizontal range `[scroll_x - OVERSCAN_PX, scroll_x + viewport_w + OVERSCAN_PX]` (`OVERSCAN_PX = 240.0`) using O(1) prefix-summed tab slot positions (`slot_positions`).
     - Only instantiate GPUI `Div` subtrees, click/drag listeners, separators, and `with_animation` pulsing dots for tabs intersecting the visible range (plus the active tab and any currently dragged tab).
     - Off-screen left/right tabs are represented by at most **two spacer `Div`s** (`left_spacer`, `right_spacer`) matching their exact cumulative pixel width so horizontal wheel scroll, `scroll_into_view`, overflow fade edges, and drag-reorder indices stay **100% pixel-exact**!
     - With `512` L1 workspaces and `512` L2 tabs, each frame builds **`<= 25` GPUI tab `Div`s** instead of `1,024+`!
   - **Bounded LRU `TextCache` & Strip Alloc Elimination**:
     - Raise `TextCache::CACHE_CAP` from `1024` to `16_384` and evict only the oldest half on overflow (never wiping active visible tabs every frame!).
     - Avoid rebuilding `HashMap<String, _>` on every frame in `strip.rs` when item IDs & widths are unchanged.
     - Cache per-workspace / per-tab `env_tooltip` strings instead of re-parsing `meta["env"]` JSON across all `W + M` entries on every CWD tick.

### 3.5 `chrome#CHR-018` — Bounded LRU Mount/Hibernation Pool, Virtualized 206+ Canvas Viewport & O(1) Shell State

1. **`ShellCore` (`state.rs`)**:
   - Use `WorkspaceModel::load_with_limits(store, ModelLimits { max_workspaces: scale.max_workspaces, max_tabs_per_workspace: scale.max_tabs_per_workspace })` by default.
   - Change `ShellCore::refresh()` so it restores **ONLY the active tab** (`ensure_active_tab()`), NEVER calling `ensure_workspace()` to hydrate 500 inactive tabs from SQLite!
   - Maintain O(1) `block_to_tab: HashMap<BlockId, TabId>` reverse index (eliminating linear scans in `tab_of()`, `spec()`, `merge_block_meta()`).
   - Bound in-memory `panes: HashMap<TabId, TabPanes>` to an LRU cache (`max_cached_tabs = 32` + active tab): evicting a cold tab's `TabPanes` from memory leaves its SQLite layout/blocks rows 100% intact and reloads cleanly on demand when revisited.
2. **`WindowShell` Bounded LRU Mount & Hibernation Pool (`view/mod.rs`, `mount.rs`)**:
   - Read `max_mounted_panes` (default `48`) and `max_visible_tiles` (default `36`) from `self.config.settings.scale` (or `ShellDeps` override).
   - **Active-Visible-Only Mounting**: `sync_mounts()` mounts **ONLY the blocks currently visible in the active tab's viewport** (for normal `<= max_visible_tiles` tabs: all blocks of the active tab; for dense `> max_visible_tiles` tabs: only the blocks currently intersecting the virtualized canvas viewport + focused block + ephemeral overlay!). It NEVER iterates `self.core.all_specs()` across inactive workspaces/tabs!
   - **Visibility Gating**: whenever the visible block set changes (tab switch, workspace switch, canvas scroll, zoom, overlay), call `view.set_visible(true, cx)` on newly visible mounted blocks and `view.set_visible(false, cx)` on hidden mounted blocks.
   - **Bounded LRU Eviction (Hibernation)**:
     - Maintain `mount_lru: VecDeque<BlockId>` (or monotonic access tick per mounted `BlockId`).
     - Whenever `mounted.len() > effective_cap` (where `effective_cap = max_mounted_panes.max(visible_blocks.len())`), evict the least-recently-used **non-visible** blocks (`self.shared.remove(&id)`):
       - Dropping the GPUI `BlockView` cleanly closes its `VtPipeline` threads (3 OS threads + 512 KiB ring freed immediately!), detaches its durable job in `zenterm-jobd` (shell & running agent survive intact!), and preserves its SQLite `blocks` + `layouts` rows!
       - Never evict blocks in the currently visible set, ephemeral overlay, or active broadcast group.
     - **Wake on Demand**: switching back to a hibernated tab, scrolling a hibernated block into view, `focus_block`, or `SendToBlock` (`zt send` / `CdTo`) automatically re-mounts the target block (reattaching its live durable job if local!).
3. **Virtualized Canvas Grid Viewport for Single-Page `206+` Blocks (`view/render.rs`, `view/pane.rs`, `view/divider.rs`)**:
   - **Normal Mode (`rects.len() <= max_visible_tiles`, default `<= 36`, OR `magnified.is_some()`)**:
     - Preserves **100% bit-for-bit identical bento layout, dividers, drag-snap, and golden visuals**!
     - Skips any degenerate `< 2 px` off-screen rects safely.
   - **Virtualized Canvas Mode (`rects.len() > max_visible_tiles` AND `magnified.is_none()`, e.g., `206` blocks on one page!)**:
     - Automatically activates a flat, scrollable **Virtualized Grid Viewport**:
       - Computes `cols = ((area.w + gap) / (scale.min_tile_width + gap)).floor().clamp(1.0, 6.0) as usize` (readable tiles, e.g., `5` or `6` columns on `1440 px`), `tile_w`, `tile_h = scale.min_tile_height.max(...)`, total virtual height `total_h`.
       - Tracks per-tab `canvas_scroll_y: HashMap<TabId, f32>` (clamped to `[0.0, (total_h - area.h).max(0.0)]`), supporting smooth mouse-wheel scrolling on `tiling-canvas` (`on_scroll_wheel`) and automatic `scroll_into_view` when `focused` changes (keyboard pane nav / `zt focus`).
       - Computes visible row window `[first_row..=last_row]` intersecting `[scroll_y - tile_h, scroll_y + area.h + tile_h]`.
       - Renders **ONLY those ~12–24 visible panes** (positioned at `y - scroll_y`) + a crisp, compact top-right HUD pill (`Showing {start}–{end} of {total} panes · Scroll or ⌘M zoom`), and skips the `N-1` bento drag dividers (which have no meaning in virtualized grid mode; `⌘M` zoom on any pane still expands it full-screen!).
       - Guarantees: **O(visible panes) GPUI elements (`<= 24`)**, **O(1) `Div` nesting depth (`<= 10`)**, **zero stack overflow**, **zero `BoundsTree` stall**, even with `206`–`1,000` blocks on a single page!
4. **Coalesced `sync_bar` & `HostsView` Visibility Pause**:
   - `HostsBlock` implements `BlockView::set_visible` so `HostsView`'s 1 s tunnel stats poll pauses while hidden.
   - `WindowShell::live_state()` avoids O(W + M) full cloning/JSON-re-parsing on CWD ticks by reusing cached tabbar metadata and updating active tab/workspace summaries cleanly.

### 3.6 `top#MST-018` — Startup Defaults, `RLIMIT_NOFILE`, Batch Reaper, `--probe extreme-scale` & macOS `1.7.0` Release

1. **Startup Auto-Tuning (`app/zenterm-desktop/src/{lib.rs,app.rs}`)**:
   - Parse optional startup override flags alongside normal/probe/golden modes: `--max-mounted-panes <N>`, `--max-visible-tiles <N>`, `--nofile-limit <N>`, `--ring-bytes <N>` (while normal zero-flag launch uses `ScaleSettings::default()` automatically!).
   - Call `zenterm_config::raise_nofile_limit(scale.nofile_limit)` at the very start of `zenterm_desktop::run()` **before** starting `zenterm-srv`, `zenterm-jobd`, or GPUI!
   - Pass `scale.job_ring_bytes` and `scale.nofile_limit` when spawning `zenterm-jobd` in `app/zenterm-desktop/src/jobs.rs`.
   - Pass `scale.vt_ring_bytes` into `ViewOptions.ring_bytes`.
2. **Batched Orphan Reaper (`app/zenterm-desktop/src/jobs.rs`)**:
   - Replace per-job `store.get_block(b)` loop inside `start_reaper` with a single `store.existing_block_ids(&job_block_ids)` query per 2 s tick.
3. **CLI `zt` Hibernation Compatibility (`app/zenterm-desktop/src/zt.rs`)**:
   - Raise `MAX_GRID_CELLS` to `256` (bounded by `scale.max_blocks_per_tab`).
   - Ensure `zt send` / `zt focus` / `zt blocks` / `zt layout` work cleanly against both active and hibernated panes/tabs.
4. **Extreme-Scale Live GPUI Probe (`app/zenterm-desktop/src/probe/perf.rs`)**:
   - Add `--probe extreme-scale` (`probe::NAMES` extended):
     - Seeds **`256` L1 workspaces × `256` L2 pages (65,536 pages in SQLite!)** with **`16` panes on sampled tabs AND a dedicated `206`-block single page** as the active page of `ws-0`.
     - Opens the real GPUI `WindowShell` with **zero custom overrides (default startup settings!)**.
     - Measures and emits:
       - `ZT_EXTREME_COLD_OPEN_MS` (window open + first frame on 65,536-page DB + 206-block active page)
       - `ZT_EXTREME_206_P95_FRAME_MS` (frame p95 scrolling & drawing the 206-block page)
       - `ZT_EXTREME_SWITCH_P95_MS` (rapidly switching across L2 pages & L1 workspaces)
       - `ZT_EXTREME_MOUNTED_PANES` (proves bounded `<= 48` default!)
       - `ZT_EXTREME_THREADS` & `ZT_EXTREME_NOFILE_SOFT` (proves bounded threads & raised soft `RLIMIT_NOFILE >= 4096`)
5. **Release & Packaging (`Cargo.toml`, `packaging/build_release.sh`, `docs/COMMUNITY_TESTING.md`)**:
   - Bump workspace version to `1.7.0`.
   - Ensure `packaging/build_release.sh` safely builds verified macOS `1.7.0` artifacts (`Zenterm.app`, `Zenterm-1.7.0-arm64.dmg`, `zenterm-sh-aarch64-apple-darwin`, `SHA256SUMS`, plus optional Linux musl helpers / CycloneDX SBOM when `cargo-zigbuild` / `cargo-cyclonedx` are present on host, never clobbering a live running `/Applications/Zenterm.app`).

---

## 4. Security & Non-Regression Invariants

1. **`#![forbid(unsafe_code)]`**: Zero new `unsafe` code anywhere (`raise_nofile_limit` uses safe `rustix::process`). `verify/lib/unsafe_audit.py` MUST exit `0`.
2. **Boundary Isolation**: Zero `leaf -> leaf` or `platform -> leaf` imports (`verify/lib/boundary_check.py` and `b3ehive validate boundaries` MUST report `0` violations).
3. **Fail-Closed Defaults Preserved**: Zero localhost TCP ports (`0600` UDS + `PEERCRED`), strict SSH `known_hosts` MITM fail-closed, `term.allow_pty_inject = false` default, zero plaintext secrets on disk/logs, OSC 52 `?` / CSI `21t` / paste guard intact.
4. **Backward Compatibility**: Existing `v1.0`–`v1.6.1` SQLite databases open with zero destructive schema change (`PRAGMA user_version = 1`), normal `<= 36`-pane tabs render with identical bento geometry, and `CHR-001` `gate_chr_workspace_model.sh` passes unmodified.

---

## 5. Verified macOS Acceptance Measurements (`v1.7.0`, Apple Silicon, 100 Hz)

| Probe / Gate | Empirical Result |
|---|---|
| `gate_plt_v170_scale.sh` | PASS (`1,000`-deep split chain + `300`-deep JSON roundtrip + `512×512` `[scale]` + safe `RLIMIT_NOFILE`) |
| `gate_trm_v170_scale.sh` | PASS (`0` idle wakeups, `512 KiB` default rings, `window.paint_layer`, cached CoreText font scan) |
| `gate_fil_v170_scale.sh` | PASS (`FilesView` / `SysinfoView` / `ProcessesView` visibility gating) |
| `gate_chr_v170_model_tabbar.sh` | PASS (`512×512` lazy model, virtualized L1/L2 strips, `CHR-001` non-regression) |
| `gate_chr_v170_shell_canvas.sh` | PASS (`206`-block virtualized canvas + scroll + `⌘M` zoom, `64`-tab LRU hibernation + `SendToBlock` wake, 47/47 Chrome closure tests) |
| `--probe extreme-scale` (`256×256` = `65,536` pages + `206`-block active page, default startup) | `ZT_EXTREME_COLD_OPEN_MS=648.1`, `ZT_EXTREME_VIRTUALIZED=1`, `ZT_EXTREME_OPEN_VISIBLE=26`, `ZT_EXTREME_MOUNTED_PANES=48`, `ZT_EXTREME_SWITCH_P95_MS=9.0`, `ZT_EXTREME_SWITCH_FRAME_P95_MS=104.4` (`p50=13.0`), `ZT_EXTREME_206_P95_FRAME_MS=92.2` (`p50=66.3`), `ZT_EXTREME_NOFILE_SOFT=65536` |
| `--probe stress` (`10×5×4`, 250 switches) | `ZT_STRESS_P95_FRAME_MS=10.4` (`p50=10.0`, `max=11.6`, `mounted_panes=48`, `switch_ms p95=2.5`) |
| `--probe latency` (240 keys) | `ZT_P95_US=9752`, `ZT_PROCESS_P95_US=255` (`0.255 ms`), `ZT_REFRESH_US=9990` |
| `--probe flood` (`100 MiB`) | `ZT_FLOOD_MS=2548` (`39.2 MiB/s` vs `57.7 MiB/s` raw PTY ceiling) |
| Release artifacts (`target/release-bundle-1.7.0`) | `Zenterm.app` (`1.7.0`, `arm64`, `codesign --verify --deep --strict`), `Zenterm-1.7.0-arm64.dmg` (`hdiutil verify`), `zenterm-sh-aarch64-apple-darwin` (`1,747,392 B <= 6 MB`), `SHA256SUMS` |
