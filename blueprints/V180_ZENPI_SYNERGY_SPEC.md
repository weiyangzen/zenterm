# Zenterm v1.8.0 × Zenpi v0.2.0 — Cross-Project Synergy Specification (`C-ZT-V180-ZENPI-SYNERGY-SPEC`)

> **Canon ID**: `C-ZT-V180-ZENPI-SYNERGY-SPEC`
> **Master Entry**: `zenterm` (`blueprints/00_Master_Blueprint.md#MST-020`, `blueprints/blueprint_stack.json`)
> **Lower Child Stack**: `zenpi` (`../zenpi/blueprints/blueprint_stack.json`, `C-ZPI-V3-SYNERGY-SPEC`, `zpm#ZPM-001..ZPM-003`)
> **Federated Index**: `blueprints/federated_synergy_stack.json`
> **Blueprint Protocol**: `b3ehive v3.3` (Anti-Cartesian 3-Layer Stack, Minor-Append in `zenterm`, Fresh Empirical Stack in `zenpi`, Zero `leaf -> leaf`, Blocking Per-Item Oracles, Master-Only Acceptance)
> **Status**: Normative Draft — Pending Operator Blueprint Review (`[ ]` open; zero accepted `[x]` items mutated)

---

## 1. Strategic Positioning — "求同存异" (Shared Protocol, Distinct Audiences)

`zenterm` and `zenpi` serve **two distinct primary user profiles** and must **never collapse into a single bloated binary**, while **closing each other's proven capability gaps** through versioned, zero-coupling JSON/JSONL contracts:

| Dimension | `zenterm` (Master Desktop Host — GPU / GPUI) | `zenpi` (Lower Agent Runtime — Zero-GPU TUI + Headless JSONL) |
|---|---|---|
| **Core Audience** | Heavy daily-driver desktop engineers (macOS / Linux / Windows) needing 60–120 fps visual craft, multi-machine SSH/SFTP/Tunnels, multi-pane terminals, and visual multi-agent orchestration. | Terminal-native / remote-SSH / headless-fleet / Android-remote users needing a single tiny Rust binary with zero GPU, 2,000-agent concurrent headless execution (`5.8 MiB` p99 RSS), and a hackable 1:1 `pi`-learnable Rust agent kernel. |
| **Existing Superpower (KEEP & DEFEND)** | • Polished GPUI `DesignTokens` (Dark/Light, OKLCH accents)<br>• Two-layer TAB/PAGE chrome + Freeform proportional BentoBox + snap dividers<br>• Hardened `russh` Vault / TOFU / MITM / ProxyJump / Tunnels / Dual-Pane SFTP<br>• `zenterm-jobd` durable crash/disconnect reattach (`0600` UDS/`PEERCRED`)<br>• Extreme-scale `512×512×256` virtualization & 48-pane LRU hibernation | • Owned Rust `pi` agent kernel (`core.rs`, `headless.rs`, `session.rs`, 1:1 learnable back to pinned `pi-mono`/`pi-agent` `bbb61e34a`)<br>• 2,000-agent headless JSONL fleet (`5.8 MiB` p99 RSS, strict approval + `stale_preview`)<br>• Pure 3-column responsive `LayoutPreset` (`Project`/`Goal`/`Learn`/`Review`/`Session`)<br>• File-locked atomic `DagStore` (`.zenpi/dag.json`, parent/child/sibling mailbox + heartbeat)<br>• Detached `/goal` continuation supervisor (`goal_daemon.rs`) |
| **Proven Gap (FILL IN THIS BLUEPRINT)** | 1. **Two-Layer TabBar single-click accidental drag bug** (`CHR-021`)<br>2. **No `zenpi`-style Auto-Format Preset BentoBox mode** (`PLT-019`, `CHR-022`)<br>3. **No Headless Agent Dashboard + Project Agent-Relation DAG mode** ("不看 agent 渲染，只看大盘；无关联独立方块，有关联画好看 DAG", `PLT-019`, `TRM-016`, `CHR-023`)<br>4. **No first-class `zenpi --mode headless` bridge** (`MST-020`) | 1. **TUI visual craft is outdated** (hardcoded ANSI 8 colors, bulky 5-row ASCII logo, 24k-LOC `tui.rs` monolith, BentoBox/Multi-Project/PTY frozen in v2 §7.1 → `ZPP-001`, `ZPT-001`, `ZPT-004`)<br>2. **TUI lacks `zenterm`-parity Freeform BentoBox + Preset + Agent Dashboard/DAG modes** (`ZPP-001`, `ZPP-002`, `ZPT-002`, `ZPT-003`)<br>3. **No real SSH workspace/shell nor disconnect/crash recovery** (`folder_source.rs` is only a 1-shot `ssh ls`; `pty_shell.rs` has CLOEXEC/`putenv`/SIGHUP bugs & no durable reattach → `ZPP-004`, `ZPO-001..003`)<br>4. **Need formal 1:1 `pi` learn-back parity gate** (`ZPP-003`) |

---

## 2. Forensic Diagnosis — Issue #1 (`zenterm` Two-Layer TabBar Single-Click Triggers Drag)

Auditing `targets/chrome/crates/zenterm-two-layer-tabbar/src/{metrics.rs,view/mod.rs,view/l1.rs,view/l2.rs,view/strip.rs}` and `targets/chrome/crates/zenterm-window-shell/src/view/divider.rs` identified **four compounding defects** that cause an ordinary single click (especially macOS trackpad Tap-to-Click or clicking an inactive tab) to detach and drag the tab:

1. **Same-Frame Dropped `MouseUpEvent` Race (`view/mod.rs:642-672`)**:
   - `TwoLayerTabBar::drag_listener` returns `None` while `self.l1.press` / `self.l2.press` is `None`.
   - When the user clicks a tab, `on_mouse_down` runs `this.l1.arm(...)` (or `this.l2.arm(...)`) and calls `cx.notify()`.
   - Because `MouseUp` arrives before Frame `N+1` paints `drag_listener` (guaranteed on macOS Tap-to-Click where `leftMouseDown` + `leftMouseUp` fire within `0–5 ms`, AND frequently on physical clicks when `SelectWorkspace`/`SelectTab` synchronously mounts panes before the next paint), **no `MouseUpEvent` listener exists yet**, so `on_release` is **never called** and `press` stays armed permanently!
2. **Missing `pressed_button` Guard on `MouseMoveEvent` (`view/mod.rs:656-661`)**:
   - Once Frame `N+1` paints with stale `press = Some(...)`, `drag_listener` attaches a window-wide `MouseMoveEvent` listener that **never checks `ev.pressed_button == Some(MouseButton::Left)`**.
   - As soon as the user casually moves the pointer `> 4 px` with **no button held**, `on_drag_move` promotes `p.dragging = true` and the tab sticks to the cursor!
3. **Hair-Trigger Threshold & Missing Horizontal-Dominance Check (`metrics.rs:129`, `strip.rs:229-236`)**:
   - `drag_threshold` is `tokens.spacing.xs` (`4.0 px`), which is smaller than routine trackpad/Magic Mouse click micro-jitter, and `Press` tracks only `x` (ignoring vertical `y` movement when moving the mouse down from the tab bar into the terminal right after clicking!).
4. **Identical Anti-Pattern in Sibling Listeners (`view/mod.rs:701-739`, `divider.rs:204-227`)**:
   - `TwoLayerTabBar::rename_drag_listener` and `WindowShell::divider_listener` repeat the exact same conditional-paint `MouseUp` race and omit `ev.pressed_button == Some(MouseButton::Left)` checks.

### Normative Fix Contract (`chrome#CHR-021`)
1. Attach `.on_mouse_up(MouseButton::Left, ...)` directly on `l1-tab`, `l2-tab`, `zenterm-two-layer-tabbar` (plus `on_mouse_up_out`), and `pane-divider` so same-frame clicks ALWAYS clear `press` / `selecting` / `divider_drag` even before Frame `N+1` paints.
2. Register the tabbar's global `MouseMoveEvent` / `MouseUpEvent` fallback listener cleanly and **require `ev.pressed_button == Some(MouseButton::Left)`** on every `MouseMoveEvent`: if `ev.pressed_button != Some(MouseButton::Left)` while `press.is_some()` (or `selecting` or `divider_drag.is_some()`), immediately invoke `on_release` / clear state instead of dragging!
3. Raise `ChromeMetrics::drag_threshold` from `4.0 px` (`s.xs`) to `8.0 px` (`s.sm`), store `(start_x, start_y)` in `Press`, and promote `p.dragging = true` ONLY when `(cur_x - start_x).abs() > threshold && (cur_x - start_x).abs() >= (cur_y - start_y).abs()` (moving vertically down to the terminal after clicking a tab NEVER starts a horizontal tab drag!).
4. Guard `l1_tab` / `l2_tab` `on_mouse_down` with `cx.stop_propagation()` on normal click so no click leaks to `l1-drag-region`.
5. Prove via headless GPUI closure tests (`targets/chrome/tests/closure/tests/closure/v180_click_drag.rs`):
   - Same-frame `MouseDown + MouseUp` (no intermediate render) followed by `MouseMove(pressed_button: None, dx = +80 px)` MUST NOT drag or reorder any L1 or L2 tab.
   - `MouseDown + MouseMove(pressed_button: Some(Left), dx = 5 px)` (micro-jitter `<= 8 px`) MUST NOT start drag.
   - `MouseDown + MouseMove(pressed_button: Some(Left), dx = 10 px, dy = 24 px)` (diagonal move down to terminal) MUST NOT start drag.
   - Genuine horizontal drag (`pressed_button: Some(Left), dx = 60 px, dy = 2 px`) + `MouseUp` MUST still reorder cleanly (`gate_chr_reorder.sh` 100% non-regression!).

---

## 3. Shared Cross-Project Schemas (Zero Repo/Crate Coupling)

`zenterm` and `zenpi` communicate strictly via **versioned, bounded JSON/JSONL schemas** (`schema_version = 1`), keeping both Rust workspaces independently buildable while guaranteeing 1:1 interoperability:

### 3.1 `BentoLayoutSpec` v1 (`zenterm-layout` ↔ `zenpi/src/synergy/bento.rs`)

Every Layer-2 PAGE in BOTH `zenterm` (GPUI) and `zenpi` (Ratatui TUI) owns an explicit `PageViewMode`:

```json
{
  "schema_version": 1,
  "mode": "freeform | preset | dashboard",
  "preset": {
    "kind": "project | goal | learn | review | session",
    "ratios": { "left": 28, "center": 42, "right": 30 },
    "row_weights": { "gantt": 70, "execution": 30 },
    "collapsed": ["browser"],
    "slot_bindings": {
      "project_conversation": "blk-01...",
      "gantt": "blk-02...",
      "terminal": "blk-03..."
    }
  },
  "freeform": {
    "root": { "kind": "split", "axis": "horizontal", "ratio": 0.5, "first": "...", "second": "..." },
    "magnified": null
  },
  "dashboard": {
    "filter": "all | running | attention | linked | standalone",
    "selected_agent": "agent-01...",
    "headless_suspend_vt": true
  }
}
```

- **Mode Semantics (Identical in `zenterm` GUI and `zenpi` TUI)**:
  1. **`Freeform`**: Full proportional binary-split BentoBox (`Add`, `Close`, `Place` 1–5 col grid, `Balance`, `AddRoot`, `TileGrid R×C`, `Optimize`, draggable dividers with `k/n` snap, `Magnify`).
  2. **`Preset(Project | Goal | Learn | Review | Session)`**: Auto-formats the page into `zenpi`'s responsive 3-column (`Left / Center / Right`, breakpoints `Narrow / Compact / Standard / Wide`) named-slot bento preset!
     - Switching `Freeform ↔ Preset` **NEVER kills or restarts running PTYs or headless agents**: existing blocks bind into matching preset slots (conversation/agent, files/resources, blueprint/gantt/dag, execution/checks/diff, terminal), unmapped extra blocks park cleanly in an overflow dock or secondary row, and switching back to `Freeform` restores the saved split tree intact.
  3. **`Dashboard` (Headless Agent Overview + Relation DAG)**:
     - Agents run **headless** (`zenpi --mode headless` JSONL or `zenterm-jobd` detached jobs); full terminal VT rendering is suspended (`BlockView::set_visible(false)`) while in Dashboard mode so monitoring 50–200 agents costs minimal GPU/CPU!
     - Clicking/pressing `Enter` on any agent card or DAG node opens an **ephemeral Peek Drawer** (live tail / transcript / approval diff / steer prompt) or **Attach**es into a full pane on demand.

### 3.2 `AgentGraphSnapshot` v1 (`zenterm` ↔ `zenpi` ↔ `zt dag`)

```json
{
  "schema_version": 1,
  "project_root": "/Users/.../zenterm",
  "generated_ms": 1797610000000,
  "agents": [
    {
      "id": "ag-master",
      "label": "Master Coordinator",
      "kind": "zenpi_headless | zenterm_job | claude | codex | shell",
      "runtime_mode": "headless | attached_pty | remote_ssh",
      "host": "local | ssh://user@host",
      "cwd": "/Users/.../zenterm",
      "worktree": "main | wt-1",
      "status": "running | idle | waiting_approval | green | red | disconnected",
      "summary": "Validating CHR-021 closure tests",
      "attention": 0,
      "heartbeat_ms": 1797609999200,
      "session_ref": "path/or/job-id",
      "block_id": "blk-01..."
    }
  ],
  "edges": [
    {
      "from": "ag-master",
      "to": "ag-chr021",
      "kind": "spawn | depends_on | handoff | worktree_of | shared_goal",
      "label": "CHR-021",
      "pending_messages": 1
    }
  ]
}
```

- **Strict Relation Discovery & Graph Rule**:
  - **Sources** (read-only, bounded, never executing untrusted commands):
    1. `zenpi` `DagStore` (`<project_root>/.zenpi/dag.json`): explicit `parent`/`children` (`spawn`), mailbox `from -> to` (`handoff`), `worker_heartbeat_ms`, `status`.
    2. `b3ehive` Stack IR (`<project_root>/blueprints/stack_ir.json` + `verify/receipts/acceptance.tsv`): item `depends_on` edges (`depends_on`) mapped to active workers tagged with `ZENPI_DAG_NODE` / `ZENTERM_ITEM_ID`.
    3. `zenterm` / `zenpi` Runtime Metadata (`zenterm-jobd`, `HotCwdBus`, `WorkspaceModel`, `goal_daemon`): `ZENTERM_PARENT_BLOCK_ID` (`spawn`), git worktree origin (`worktree_of`), shared `goal_id` (`shared_goal`).
  - **Visual Partition Rule (Normative)**:
    - Compute connected components of `(agents, edges)`:
      - **Isolated components (`deg(v) == 0`, no edges)**: rendered in the **Independent Agents Grid** as clean standalone **Bento Cards ("独立方块")** — zero fake edges, zero wasted graph whitespace!
      - **Connected components (`|V| >= 2`, has edges)**: laid out by the pure deterministic **Layered Sugiyama DAG Solver** (`assign_ranks` via longest-path topological layering, barycenter crossing minimization, deterministic `(x, y)` coordinates + routed orthogonal/Bezier edge waypoints) and rendered as a **Visual DAG ("好看的 DAG")**:
        - In `zenterm` GPUI: token-styled rounded cards (`DesignTokens` surface/accent/status dot), smooth curved/orthogonal arrows colored by edge kind (`spawn`, `depends_on`, `handoff`, `worktree_of`), pan/zoom, click-to-inspect/attach/approve.
        - In `zenpi` TUI & `zt dag` CLI: crisp Unicode box-drawing (`╭─╮│╰─╯`, `──▶`, `┬`, `┴`, `├`, `└`) with TrueColor/256-color `DesignTokens` and `NO_COLOR` ASCII fallback!

### 3.3 `HeadlessAgentBridge` v1 (`zenterm` ↔ `zenpi --mode headless`)

- `zenterm` spawns `zenpi --mode headless --session <path>` over stdio pipes (locally or over `zenterm-conn` `russh` exec channel — zero TCP sockets!).
- Streams strict LF-delimited JSONL (`prompt`, `command`, `steer`, `cancel`, `approve`, `status`, `handoff`, `resume` with `from_sequence`, `shutdown`), directly consuming `zenpi`'s battle-tested v2 event stream without re-implementing an LLM runtime in `zenterm`.
- On SSH disconnect or `zenterm` restart, `zenterm` reconnects and issues `{"type":"resume","from_sequence":N}` against `zenpi`'s durable journal/daemon — zero duplicate tool execution!

---

## 4. `zenterm` Master-Side Work Items (`v1.8.0`)

| Item ID | Blueprint | Layer | Depends On | Summary | Budget / Est | Oracle |
|---|---|---|---|---|---|---|
| `CHR-021` | `chrome` | `L3` | `CHR-020` | **Fix Two-Layer TabBar single-click accidental drag** (+ `rename_drag_listener` & `divider_listener` same-frame `MouseUp` + `pressed_button` + `8 px` horizontal-dominant threshold) | `loc<700` / `280` | `verify/gates/gate_chr_v180_click_drag.sh` |
| `PLT-019` | `plt` | `L2` | `PLT-018` | **Dual-Mode Bento Preset Solver + `AgentGraphSnapshot` v1 + Pure Sugiyama DAG Layout + `zenpi` DagStore/JSONL Ingest** in `zenterm-layout`, `zenterm-view-api`, `zenterm-srv` | `loc<2400` / `1450` | `verify/gates/gate_plt_v180_synergy.sh` |
| `TRM-016` | `term` | `L3` | `TRM-015, plt#PLT-019` | **Headless Agent Job Runner & Terminal DAG Tool (`zt agents` / `zt dag` / `zt layout mode`)** — standalone terminal renderer (independent blocks vs layered Unicode DAG) + headless `zenpi`/agent spawn without VT allocation | `loc<2000` / `1180` | `verify/gates/gate_trm_v180_agent_dag_cli.sh` |
| `CHR-022` | `chrome` | `L3` | `CHR-021, plt#PLT-019` | **`zenpi` Auto-Format Preset BentoBox Mode in `WindowShell`** (`Freeform` ↔ `Preset(Project\|Goal\|Learn\|Review\|Session)` per-page switcher, zero-restart slot binding, responsive breakpoints) | `loc<1800` / `1020` | `verify/gates/gate_chr_v180_preset_bento.sh` |
| `CHR-023` | `chrome` | `L3` | `CHR-022, plt#PLT-019` | **Headless Agent Dashboard & Visual Relation DAG Canvas in `WindowShell`** (suspends VT rendering for headless agents; independent cards + interactive GPUI Sugiyama DAG + click-to-peek/attach/approve drawer) | `loc<2400` / `1480` | `verify/gates/gate_chr_v180_agent_dashboard.sh` |
| `MST-020` | `top` | `L4` | `MST-019, plt#PLT-019, term#TRM-016, chrome#CHR-021..023` | **v1.8.0 Cross-Project Synergy Assembly & Dual-Repo Interop Closure** (`zenpi --mode headless` bridge, schema round-trip gate against `../zenpi`, macOS/Linux/Windows verification & `v1.8.0` release) | `loc<1400` / `720` | `verify/gates/gate_mst_v180_synergy.sh` |

---

## 5. Lower Child Blueprint Stack in `zenpi` (`../zenpi/blueprints/`)

Maintained as an independent, empirically validated `b3ehive v3.3` stack (`zenkit-labs-zenpi-synergy-v3`) governed by `C-ZPI-V3-SYNERGY-SPEC` and linked upward to `zenterm/blueprints/00_Master_Blueprint.md#MST-020`:

- **Master (`00_Zenpi_Master_Blueprint.md`)**: `ZPM-001` (Canon lock & §7.1 unfreeze), `ZPM-002` (Dual-project live interop with `zenterm`), `ZPM-003` (`zenpi v0.2.0` assembly & 2,000-agent load non-regression).
- **Platform (`01_Platform_PiCore_Contracts_Blueprint.md`)**: `ZPP-001` (Unified Freeform+Preset Bento engine & `zenterm` `DesignTokens` palette), `ZPP-002` (`AgentGraphSnapshot` v1 + Sugiyama/card solver), `ZPP-003` (Rust `pi` kernel 1:1 learn-back parity audit against pinned `pi-mono`/`pi-agent` `bbb61e34a`), `ZPP-004` (Fix `pty_shell.rs` CLOEXEC/fork/SIGHUP + durable local/session reattach supervisor).
- **Leaf TUI (`02_Leaf_TuiCraft_Bento_Blueprint.md`)**: `ZPT-001` (Full TUI visual craft overhaul — TrueColor/256-color `DesignTokens`, sleek 2-row L1/L2 chrome, inline rename), `ZPT-002` (TUI Freeform + Preset dual BentoBox with split/balance/snap/zoom), `ZPT-003` (TUI Headless Agent Dashboard + Unicode Relation DAG), `ZPT-004` (Modular `tui.rs` integration, command palette, hot-CWD preview & Ratatui `TestBackend` visual goldens).
- **Leaf SSH & Recovery Ops (`03_Leaf_SshRecovery_Ops_Blueprint.md`)**: `ZPO-001` (Hardened SSH transport, `~/.ssh/config` + `ProxyJump`, fail-closed `known_hosts` TOFU/MITM, SFTP read), `ZPO-002` (Non-blocking SSH disconnect detection, auto-reconnect, durable PTY/headless `from_sequence` scene recovery), `ZPO-003` (Remote headless fleet in Dashboard + `.ztvault` read-only host interop).

---

## 6. Joint Co-Debugging ("双项目联调") Execution Waves

1. **Wave 0 (Immediate Hotfix, Zero Cross-Repo Wait)**: Execute `zenterm` `CHR-021` (fix L1/L2 tabbar single-click drag bug immediately).
2. **Wave 1 (Parallel Schema & Core Foundations)**:
   - `zenterm`: `PLT-019` (Bento Preset + `AgentGraphSnapshot` + Sugiyama DAG solver).
   - `zenpi`: `ZPM-001` → `ZPP-001`, `ZPP-002`, `ZPP-003` (Rust `pi` 1:1 learn-back parity), `ZPP-004` (durable PTY/session recovery).
3. **Wave 2 (Parallel Cross-Project Feature Realization)**:
   - `zenterm`: `TRM-016` (`zt dag` / headless runner), `CHR-022` (Preset BentoBox), `CHR-023` (GPUI Agent Dashboard & DAG Canvas).
   - `zenpi`: `ZPT-001..ZPT-004` (TUI aesthetic overhaul + Freeform/Preset Bento + TUI Dashboard/DAG) **in parallel with** `ZPO-001..ZPO-003` (SSH + TOFU/MITM + Disconnect Scene Recovery + Fleet).
4. **Wave 3 (Joint Interop & Release)**:
   - Run `zenterm` `MST-020` and `zenpi` `ZPM-002` + `ZPM-003` against live cross-project JSON/JSONL golden fixtures (spawning real `zenpi --mode headless` workers inside `zenterm`'s Agent Dashboard, switching `Freeform ↔ Preset ↔ Dashboard` in both apps, and killing/reconnecting SSH & TUI mid-turn to prove zero lost context!).

---

## 7. Security & Non-Regression Invariants (Both Repositories)

1. **`#![forbid(unsafe_code)]`**: Zero new `unsafe` code in `zenterm` chrome/layout/CLI or `zenpi` synergy/TUI/SSH modules (fixing `zenpi/src/pty_shell.rs` pre-exec safety inside its audited unix PTY boundary only).
2. **Fail-Closed SSH & Local IPC**: Zero TCP control listeners for local IPC (`0600` UDS + `PEERCRED` only); strict `known_hosts` MITM fail-closed; zero inline SSH passwords; SSH agent forwarding OFF by default.
3. **Zero Silent PTY Injection & Stale-Preview Guard**: `zenterm`'s `term.allow_pty_inject = false` default and `zenpi`'s approval `stale_preview` + 256 MiB journal cap remain strictly enforced.
4. **Performance Budgets**: `zenterm` keeps `<= 48` mounted panes & `<= 36` visible tiles (`V170_EXTREME_SCALE_SPEC.md`); `zenpi` keeps 2,000-agent headless idle RSS `<= 6 MiB` p99 (`G-LOAD`).
5. **Token-Only Styling**: Zero hard-coded hex colors in `zenterm` chrome crates and zero ad-hoc raw `Color::Yellow`/`Color::Magenta` literals in `zenpi/src/tui/{theme,chrome,bento,dashboard}.rs`.
