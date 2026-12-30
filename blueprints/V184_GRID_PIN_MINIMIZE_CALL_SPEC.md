# Zenterm v1.8.4 Specification — Grid/PAGE/TAB Pin, Push-to-Back, Minimize/Restore, Pinned-First Optimize & Right-Rail Call-for-Grid (`b3ehive v3.3`)

> **Canon ID**: `C-ZT-V184-SPEC`
> **Protocol**: `b3ehive v3.3` (`b3ehive-blueprint-stack/v1`, Anti-Cartesian 3-Layer Stack: `1 Master` + `2 Platforms` + `3 Isolated Leaves`, `dag_ordered`, empirical `est_loc`, blocking per-item oracles)
> **Governs**: `plt#PLT-020`, `chrome#CHR-025`, `chrome#CHR-026`, `term#TRM-018`, `top#MST-022`
> **Related Decisions**: [`OPEN_DECISIONS.md#DEC-20`](OPEN_DECISIONS.md), [`OPEN_DECISIONS.md#DEC-21`](OPEN_DECISIONS.md), [`OPEN_DECISIONS.md#DEC-22`](OPEN_DECISIONS.md)
> **Non-Regression**: Preserves every accepted `v1.0`–`v1.8.3` `[x]` receipt (`#![forbid(unsafe_code)]`, zero localhost TCP, secret redaction, `CHR-021` click-drag safety, `CHR-024` flush-left L2 PAGE bar, `v1.8.2` rail close `×` & hidden mode switcher, `TRM-017`/`MST-021` `zenpi` `50.168` DeepSeek & GPT probe).

---

## 1. Product Requirements

Operators managing dozens of live terminal workspaces, pages, and panes (including multi-agent and Antigravity sessions) need structured prioritization and zero-restart pane orchestration across all three hierarchy levels:

1. **Grid / Pane Pin (`AGY GUI`-style) + Same-Tier Mouse Reorder (`PLT-020` + `CHR-026`, `DEC-20`)**:
   - Any tiled pane can be pinned (`grid:pinned = true` persisted in SQLite `blocks.meta`).
   - Pinned panes display an accented pin badge/button (`pane-pin-<id>`) in their 24 px header and stay visually distinguished from normal panes.
   - Mouse drag-and-drop between panes (`on_drag_move` / `on_drop`) respects tier boundaries (`同级别之间依然是可以鼠标调整位置`): pinned panes reorder/swap among pinned panes, and normal panes reorder/swap among normal panes.
2. **Per-PAGE Pane Minimize & Restore (`PLT-020` + `CHR-026`, `DEC-21`)**:
   - Any tiled pane can be minimized in its current PAGE via its header minimize button (`pane-min-<id>`) or `zt pane minimize`.
   - Minimizing removes the pane from the active split tree (proportionally reflowing remaining visible panes) while keeping its `BlockSpec`, mounted `BlockView` (paused via `set_visible(false)`), and durable PTY job alive (**zero PTY restart**).
   - Minimized panes appear in a sleek bottom **Minimized Panes Dock** (`30 px` height, shown only when `!minimized.is_empty()`), displaying `#<grid_num> · <title>` pills with 1-click Restore (`min-restore-<id>`) and `×` close (`min-close-<id>`). Even if every pane on a PAGE is minimized, the PAGE stays open with a calm restore prompt + dock.
3. **One-Click Pinned-First Optimize Layout (`PLT-020` + `CHR-026`, `DEC-21`)**:
   - One-click **Optimize Layout** (right widget rail `rail-optimize-layout`, Command Palette, View menu, and `zt layout optimize`) reflows all **visible (non-minimized)** panes on the active PAGE into a symmetric optimal Bento grid ordered stably as **`[pinned visible panes] ++ [normal visible panes]`**, leaving minimized panes untouched in the dock and restarting zero PTYs.
4. **PAGE (L2) & TAB (L1) Tiered Pin + Non-Destructive Push-to-Back (`CHR-025`, `DEC-20`)**:
   - **TAB (Layer 1)**: `Pin TAB` locks the workspace in the pinned front prefix `[0 .. pinned_count)` with a pin glyph on its card; `Push TAB to Back` (`推到最后`) unpins (if pinned) and moves the workspace to the very end of the L1 strip without archiving or killing any panes.
   - **PAGE (Layer 2)**: `Main` stays permanently locked at index `0`. Non-Main PAGEs support `Pin PAGE` (locked in `[1 .. 1 + pinned_count)` with a pin glyph) and `Push PAGE to Back` (`推到最后`, unpinning if pinned and moving to the end of the L2 strip non-destructively).
   - **Same-Tier Mouse & Keyboard Reordering**: Dragging a pinned TAB or PAGE clamps smoothly to `[pinned_lo ..= pinned_hi]`; dragging a normal TAB or PAGE clamps smoothly to `[normal_lo ..= normal_hi]`. `WorkspaceModel::reorder` and `reorder_tabs` enforce tier integrity while permitting arbitrary within-tier mouse drags and keyboard swaps.
5. **Self-Maintained `#N` Grid Numbers & Right-Rail Call-for-Grid (`PLT-020` + `CHR-026` + `TRM-018`, `DEC-22`)**:
   - Every pane automatically receives a globally unique, monotonically increasing integer grid number `grid:num` (`#1`, `#2`, `#3`, ...) persisted in SQLite `blocks.meta` (lazily backfilled for legacy rows) and rendered as a crisp `#N` pill in every pane header and minimized dock pill.
   - A dedicated right-sidebar button **`Call for Grid`** (`rail-call-grid`, `#` glyph) opens a quick search/input drawer listing grids across other TABs & PAGEs (including hibernated tabs via SQLite `Store::list_all_blocks`). Typing a grid number (e.g. `12` or `#12`) + `Enter` or clicking a row moves that exact grid from its source PAGE to the active PAGE (**zero PTY restart**, preserving its `BlockId`, `#grid_num`, `grid:pinned` state, `BlockView`, and durable job, auto-unminimizing if minimized).
6. **Multi-OS `v1.8.4` Release (`MST-022`, `DEC-22`)**:
   - Ship `v1.8.4` for **all three operating systems**: macOS Apple Silicon (`Zenterm-1.8.4-arm64.dmg` + `zenterm-sh-aarch64-apple-darwin` + `SHA256SUMS`), Linux `x86_64` (`zenterm-1.8.4-x86_64-linux.tar.gz` via `.github/workflows/release-linux.yml`), and Windows `x86_64` (`zenterm-1.8.4-x86_64-windows.zip` via new `.github/workflows/release-windows.yml`).

---

## 2. Engineering Contracts by Layer

### 2.1 `plt#PLT-020` — Persistent Pin/Minimize/Grid-Number & Cross-Page Block Move Primitives
- **Owned Paths**: `platform/crates/zenterm-core/src/`, `platform/crates/zenterm-view-api/src/`, `platform/crates/zenterm-store/src/blocks.rs`, `platform/crates/zenterm-layout/src/action.rs`, `platform/crates/zenterm-layout/src/state.rs`, `platform/crates/zenterm-layout/src/bento.rs`, `verify/gates/gate_plt_v184_grid_primitives.sh`.
- **Contracts**:
  1. `zenterm-core`: `PINNED_META_KEY = "pinned"`, `GRID_NUM_META_KEY = "grid:num"`, `GRID_PINNED_META_KEY = "grid:pinned"`; helpers `Workspace::is_pinned`/`set_pinned`, `Tab::is_pinned`/`set_pinned`, `Block::grid_num`/`set_grid_num`/`is_pinned`/`set_pinned`.
  2. `zenterm-view-api`: `PaneOp` (`TogglePin`, `SetPinned(bool)`, `Minimize`, `Restore`), `HostRequest::PaneOp`, `HostRequest::CallGrid { grid_num: u32 }`, plus `TabControl` pin/send-to-back support.
  3. `zenterm-store`: `Store::list_all_blocks()`, `Store::max_grid_num()`, `Store::move_block_to_tab(&BlockId, &TabId)` (atomic single-transaction SQLite update, zero schema bump, downgrade-safe).
  4. `zenterm-layout`: `LayoutState.minimized: Vec<BlockId>` (persisted in `to_json`/`from_json`, validated disjoint from `root` and `ephemeral`), `LayoutState::all_blocks()`, and atomic `LayoutAction::{Minimize, Restore, RemoveFromTab}`.

### 2.2 `chrome#CHR-025` — Tiered TAB & PAGE Pin, Push-to-Back & Same-Tier Mouse Drag
- **Owned Paths**: `targets/chrome/crates/zenterm-workspace-model/src/`, `targets/chrome/crates/zenterm-two-layer-tabbar/src/`, `verify/gates/gate_chr_v184_tiered_tab_page_pin.sh`.
- **Contracts**:
  1. `WorkspaceModel`: `pin_workspace(id, pinned)`, `send_workspace_to_back(id)`, `pin_tab(tab, pinned)`, `send_tab_to_back(tab)`; `reorder` & `reorder_tabs` validate permutation + `Main` at 0 + pinned-before-normal tier integrity; `open_folder` inserts new unpinned workspaces after the pinned prefix.
  2. `TwoLayerTabBar`: `L1Card.pinned` & `L2Item.pinned`, crisp pin indicator glyph (`paint::pin`), tier-bounded drag range `(drag_lo, drag_hi)` in `StripState::frame`/`release` so pinned items drag freely among pinned items and normal items drag freely among normal items, tier-scoped keyboard reorder in `events.rs`, and `TabBarEvent::{TogglePinWorkspace, SendWorkspaceToBack, TogglePinTab, SendTabToBack}`.

### 2.3 `chrome#CHR-026` — Pane Pin, Minimize Dock, `#N` Grid IDs, Tiered Optimize & Right-Rail Call-for-Grid
- **Owned Paths**: `targets/chrome/crates/zenterm-window-shell/src/`, `targets/chrome/tests/closure/tests/closure/v184_grid_pin_min_call.rs`, `targets/chrome/tests/closure/tests/closure/main.rs`, `verify/gates/gate_chr_v184_grid_pin_min_call.sh`.
- **Contracts**:
  1. `ShellCore`: self-maintained `next_grid_num` assignment & legacy backfill, `set_block_pinned`, `minimize_block`, `restore_block`, `call_grid_to_active_page(grid_num)`, `list_all_grids()`, tier-respecting `move_block`, and pinned-first non-minimized `LayoutControl::Optimize`.
  2. `WindowShell` UI:
     - Pane header displays `#N` pill, `Pin` button (`pane-pin-<id>`), `Minimize` button (`pane-min-<id>`), and `Close` button (`close-<id>`).
     - Bottom **Minimized Panes Dock** renders `#N · <title>` restore pills (`min-restore-<id>`) + close (`min-close-<id>`) whenever panes are minimized in the current PAGE.
     - Right widget rail adds **`Call for Grid`** (`rail-call-grid`) opening the searchable `#N` summon overlay (`call-grid-overlay`) and **`Optimize Grid Layout`** (`rail-optimize-layout`).
     - TAB / PAGE right-click context menu adds `Pin/Unpin` and `Push to Back`.
  3. Headless GPUI closure suite (`v184_grid_pin_min_call.rs`) tests every single invariant end-to-end.

### 2.4 `term#TRM-018` — `zt` CLI Support for Grid Pin, Minimize/Restore, Push-to-Back & Call-for-Grid
- **Owned Paths**: `targets/term/crates/zenterm-sh/src/cmd/`, `verify/gates/gate_trm_v184_grid_cli.sh`.
- **Contracts**: Add `zt call <grid_num>`, `zt pane pin|unpin|minimize|restore <target>`, `zt tab pin|unpin|back <tab>`, and `zt workspace pin|unpin|back <ws>` over authenticated local UDS only (`zero OSC 16162`), keeping static `zenterm-sh` `<= 6 MB`.

### 2.5 `top#MST-022` — Assembly, Multi-OS Release (`macOS + Linux + Windows`) & Verification
- **Owned Paths**: `app/zenterm-desktop/src/zt.rs`, `app/zenterm-desktop/tests/desktop.rs`, `.github/workflows/release-windows.yml`, `Cargo.toml`, `Cargo.lock`, `README.md`, `docs/COMMUNITY_TESTING.md`, `blueprints/V184_GRID_PIN_MINIMIZE_CALL_SPEC.md`, `blueprints/OPEN_DECISIONS.md`, `blueprints/README.md`, `blueprints/00_Master_Blueprint.md`, `verify/gates/gate_mst_v184_release.sh`.
- **Contracts**: Wire all `v1.8.4` UDS verbs in `zt.rs` (including enriched `blocks` with `grid_num`, `pinned`, `minimized`), add `.github/workflows/release-windows.yml`, bump workspace to `1.8.4`, pass `gate_mst_v184_release.sh`, build signed macOS `target/release-bundle-1.8.4`, and publish GitHub Release `v1.8.4` with macOS + Linux + Windows artifacts.
