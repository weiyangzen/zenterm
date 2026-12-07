# Zenterm v1.4.0 — Agentic Layout CRUD, Optimal Geometry Solver & Multi-Pane `zt` CLI Spec

> **Status**: Normative specification (`C-ZT-V14-SPEC`) governing `plt#PLT-012`, `term#TRM-009`, `chrome#CHR-012`, and `top#MST-011` (`v1.4.0` minor append over `v1.3.1`).
> **Triggering Production Incident (`2026-12-07`)**: Orchestrating a 12-lane parallel multi-agent workflow (`2 rows × 6 cols`) over `zt` hit four concrete gaps: (1) `app/zenterm-desktop/src/zt.rs:79` hardcoded every `zt run/term/view/edit/ssh` to `Placement::SplitRight`, hiding already-implemented `SplitDown`, `NewTab`, `ReplaceFocused`, and `HostRequest::CloseBlock`; (2) `zenterm-layout/src/state.rs:268` only splits a single focused leaf, so splitting column 1 vertically and adding 6 panes squeezed 6 lanes into `4×33` strips inside column 1 instead of creating a full-width second row; (3) `zt run/term` returned only `seq`, omitting the created `block_id` and `tab_id`; (4) agents had no read/write/resize/optimize layout CLI to inspect geometry or reflow panes to optimal dimensions.

---

## 1. Security Invariants (Non-Negotiable)

1. **Fail-Closed PTY Keystroke Injection Boundary**: By default (`v1.4.0`), `zt` MUST NOT write arbitrary keystrokes or shell text into an already running terminal PTY (`DEC-02`). Creating a new durable command block (`zt run` / `zt grid`), replacing an explicit idle/target block (`--replace`), moving/resizing/closing blocks, and managing tabs remain strictly structural and argv-based. Explicit opt-in PTY input injection (`zt send`) is governed exclusively by the `v1.4.1` Security safety switch (`blueprints/V141_FIXES_AND_INJECT_SPEC.md`, `term.allow_pty_inject = false` by default, double-confirmed in Settings, UDS-only, never in-band OSC).
2. **UDS `0600` + `PEERCRED` Only**: All new layout, grid, close, tab, and geometry-inspection verbs MUST fail closed when the local UDS daemon is unreachable (never fall back to in-band OSC).
3. **Argv & Env Hygiene**: `zt grid` and `zt run` preserve argv-vector execution (`-c` only when explicitly requested), refuse `ZENTERM_*` overrides, and never leak secret env values in `zt blocks` / `zt layout tree` JSON.

---

## 2. Agentic Layout CRUD + Optimal Geometry Surface

### 2.1 Platform Layer — `plt#PLT-012` (`zenterm-view-api`, `zenterm-layout`, `zenterm-srv`)

1. **`zenterm-view-api`**:
   - Extend `Placement` with `SplitRootDown` and `SplitRootRight` (wrapping the tab's entire current root tree into a new outer split so a full-width bottom row or full-height right column can be added at any time).
   - Extend `HostRequest::OpenBlock` (or companion metadata fields) with optional `target_block: Option<BlockId>`, `tab_id: Option<TabId>`, and `tab_title: Option<String>`.
   - Add structured host requests:
     - `HostRequest::OpenGrid { rows: u8, cols: u8, specs: Vec<BlockSpec>, new_tab: bool, tab_title: Option<String> }`
     - `HostRequest::LayoutOp { tab_id: Option<TabId>, op: LayoutControl }` where `LayoutControl` covers:
       - `Move { block: BlockId, target: BlockId, zone: DropZone }`
       - `Swap { a: BlockId, b: BlockId }`
       - `Resize { target: ResizeTarget, ratio: f32 }` (clamped to `[0.10, 0.90]` and honoring pane minimum pixel bounds)
       - `Balance { node: Option<NodeId> }`
       - `Optimize { min_cols: u16, min_rows: u16, target_aspect: f32, rows: Option<u8>, cols: Option<u8> }`
     - `HostRequest::TabOp { op: TabControl }` (`New { title, cwd }`, `Focus { tab_id }`, `Close { tab_id }`).
2. **`zenterm-layout`**:
   - **`LayoutAction::AddRoot { block: BlockId, dir: Direction }`**: Wraps existing `self.root` in a new root `LayoutNode::Split` along `dir.axis()` with balanced shares (`0.5 / 0.5` for a newly added outer row/column, or proportional `1 / n` when the root is already a same-axis chain), placing `block` on the `Right`/`Down` (or `Left`/`Up`) side and focusing it.
   - **`LayoutAction::TileGrid { blocks: Vec<BlockId>, rows: u8, cols: u8 }`**: Validates `rows >= 1`, `cols >= 1`, `!blocks.is_empty()`, `blocks.len() <= (rows as usize) * (cols as usize)`, unique IDs, and constructs a strictly balanced two-level bento tree (`Vertical` chain of `rows` rows, each a `Horizontal` chain of up to `cols` leaves with exact equal weights `1 / r` and `1 / c` via `ratio_divides_chain_content`).
   - **Pure Optimal Geometry Solver (`optimize_grid_dims(n, viewport_px, cell_px, opts) -> GridPlan`)**:
     - Pure deterministic function in `zenterm-layout` (zero GPUI dependency, 100% property-testable).
     - Given `n` blocks (`1..=32`), viewport `(width_px, height_px)`, font cell `(cell_w, cell_h)`, gutter `gap_px`, and constraints (`min_cols`, `min_rows`, `target_aspect`, optional pinned `rows`/`cols`):
       - Evaluates all valid `(r, c)` with `r * c >= n` and minimal empty slots (`r * c - n`);
       - Computes exact per-pane `(cols, rows)` after subtracting gutters/headers;
       - Strongly penalizes any candidate violating `cols < min_cols` or `rows < min_rows` (preventing squished `4×33` panes);
       - Maximizes usable pane area × aspect-ratio fit (`target_aspect`, default `1.6` for terminal width/height readability), breaking ties deterministically toward fewer empty cells and wider columns (e.g., `n=12` on ultrawide `3440×1440` selects `2×6`; on `1920×1080` selects `3×4`).
   - **Tree Snapshot Export (`LayoutSnapshot`)**: Serializable JSON structure returning every node (`node_id`, `kind: split|leaf`, `axis`, `ratio`, `block_id`, pixel `rect { x, y, w, h }`).
3. **`zenterm-srv` / RPC Response Parity**:
   - Synchronous UDS request/reply envelope for `zt` mutating requests returns structured confirmation JSON (`{ "ok": true, "seq": N, "block_id": "...", "block_ids": [...], "tab_id": "...", "layout": {...} }`) rather than fire-and-forget `seq`-only acks.

### 2.2 Terminal / `zt` CLI Layer — `term#TRM-009` (`targets/term/crates/zenterm-sh/`)

1. **Create (增)**:
   - Extend `zt run`, `zt term`, `zt view`, `zt edit`, `zt ssh` with:
     - `--placement <right|down|root-right|root-down|new-tab|replace>` (shorthands: `-d/--down`, `--root-down`, `--root-right`, `-T/--new-tab`, `--replace`);
     - `--target <block-id>` (explicit split/replace anchor; defaults to focused block);
     - `--tab <tab-id>` / `--tab-title <title>`;
     - `--json` outputs `block_id` and `tab_id`.
   - New **`zt grid <R>x<C> [--new-tab] [--tab-title <t>] [--cwd <dir>] [-e K=V]... [--close] [--specs-json <file> | --cmd <shell-cmd>...]`**:
     - Opens up to `R * C` durable command blocks atomically in a strict `R×C` grid (or `auto` via `zt grid auto ...` calling the optimal solver).
     - `--specs-json` accepts a JSON array of `{ "argv": [...], "shell_cmd": "...", "cwd": "...", "title": "...", "env": {...} }` for heterogeneous multi-lane orchestration.
   - New **`zt tab list | new [--title <t>] [--cwd <dir>] | switch <tab-id|title> | close <tab-id>`**.
2. **Read (查)**:
   - Upgrade `zt blocks [--json]` to include `rect { x, y, w, h }`, `grid_size { cols, rows }`, `focused: bool`, `title`, `job_id`, `alive: bool`.
   - New **`zt layout tree [-t <tab-id>] [--json]`** printing full split tree, shares, pixel rects, and terminal `cols×rows`.
3. **Update (改)**:
   - **`zt move <block-id> --target <target-id> --zone <left|right|top|bottom|center>`** (move/re-dock or swap on `center`).
   - **`zt layout resize <node-id|block-id> --ratio <f>`** (and `--width-share <f>` / `--height-share <f>`).
   - **`zt layout balance [-t <tab-id>] [-n <node-id>]`** (equalize splits).
   - **`zt layout optimize [-t <tab-id>] [--min-cols <n>] [--min-rows <n>] [--aspect <f>] [--grid <R>x<C>]`** (reflow all live blocks in the tab into the optimal symmetric grid without restarting any running terminal/job!).
4. **Delete (删)**:
   - **`zt close <block-id>...`** (closes one or more blocks via `HostRequest::CloseBlock`; returns per-block status, refusing illegal last-block close unless tab-close semantics apply).

### 2.3 Chrome Shell Layer — `chrome#CHR-012` (`targets/chrome/crates/zenterm-window-shell/`)

- Wire `Placement::SplitRootDown / SplitRootRight`, `target_block`, `tab_id`, `tab_title`, `HostRequest::OpenGrid`, `HostRequest::LayoutOp` (`Move`, `Swap`, `Resize`, `Balance`, `Optimize`), `HostRequest::TabOp`, and `HostRequest::CloseBlock` inside `ShellCore` and `WindowShell::handle_request`.
- **Zero-Restart Reflow**: `LayoutControl::Optimize` and `Move`/`Swap`/`Balance`/`Resize` operate strictly on the `LayoutState` tree while preserving every live `BlockView` entity, `zenterm-jobd` job, and PTY buffer intact, triggering one clean resize redraw (`cols×rows`) in a single frame.
- **Clean Resource Reaping**: `zt close` removes the block from layout/store AND tears down its view and durable job cleanly (same path as `⌘W`).
- **Live Geometry Query**: Expose current tab viewport bounds, cell metrics, and computed block rects + `cols×rows` to the UDS query handler for `zt blocks` and `zt layout tree`.

### 2.4 Desktop Assembly & Release — `top#MST-011` (`app/zenterm-desktop/`, `packaging/`, `docs/`)

- Replace the hardcoded `Placement::SplitRight` in `app/zenterm-desktop/src/zt.rs` with full request parsing and routing for `placement`, `target`, `tab_title`, `close`, `tab`, `move`, `layout` (`tree`, `resize`, `balance`, `optimize`), and `grid`, returning synchronous `block_id(s)` / `tab_id` / `layout` payloads over UDS.
- End-to-end headless gate (`verify/gates/gate_mst_v14_assembly.sh`):
  - Proves `zt grid 2x6 --new-tab --tab-title "W03"` creates 12 equal-sized `term` blocks (`<= 1 px` width/height variance across all 12 panes) and returns all 12 `block_id`s;
  - Proves `1×6` + `zt run --root-down` expands to a full-width bottom row (never squished into column 1);
  - Proves `zt layout optimize` reflows an unbalanced/squished 12-pane tree into an optimal `2×6` (ultrawide) or `3×4` (16:9) layout with zero job restarts;
  - Proves `zt close` removes idle blocks and reaps jobs cleanly;
  - Proves `zt blocks --json` and `zt layout tree --json` report accurate `rect` and `cols×rows`;
  - Proves zero PTY keystroke injection verb exists, zero in-band fallback for mutating layout ops, and full non-regression of v1.1–v1.3.1 gates + `fmt/clippy/test/deny/audit/unsafe/secret scan` + `1.4.0` release bundle build.
