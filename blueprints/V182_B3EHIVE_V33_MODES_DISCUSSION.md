# Zenterm × Zenpi — `Freeform / Preset / Dashboard` Mode Architecture Redesign (`b3ehive v3.3` Discussion Blueprint)

> **Canon ID**: `C-ZT-V182-MODES-DISCUSSION`
> **Blueprint Protocol**: `b3ehive v3.3` (`b3ehive-blueprint-stack/v1`, Anti-Cartesian 3-Layer Stack)
> **Related Decision**: [`OPEN_DECISIONS.md#DEC-17`](OPEN_DECISIONS.md) (`[OPEN FOR DISCUSSION]`)
> **Supersedes UI Surface Of**: `V180_ZENPI_SYNERGY_SPEC.md` §3.1–§3.2 (`CHR-022`, `CHR-023` floating mode switcher)
> **Status**: **OPEN FOR OPERATOR DISCUSSION** — UI switcher hidden in `v1.8.2` (`527b2a0` → `v1.8.2`); underlying `zenterm-layout` preset math, `AgentGraphSnapshot`, and `zt agents` / `zt dag` CLI schemas remain preserved intact so zero data or CLI compatibility is lost while we lock the redesign.

---

## 1. Why `Freeform | Preset | Dashboard` Was Hidden in `v1.8.2`

During real multi-pane daily usage in `v1.8.0`–`v1.8.1`, two immediate defects forced hiding the mode switcher UI until the underlying product model is redesigned:

1. **Top-Right Floating Chrome Collision (Immediate UX Bug, Fixed in `v1.8.2`)**:
   - `#synergy-mode-switcher` (`targets/chrome/crates/zenterm-window-shell/src/view/preset_bento.rs:93-105`, mounted in `render.rs:605`) floated inside `#tiling-canvas` at `.absolute().top(px(4.0)).right(px(8.0)).h(px(26.0))` with `.on_mouse_down(MouseButton::Left, stop_propagation)`.
   - Every pane opened from the right widget rail (`Files`, `System`, `Processes`, `Hosts`, `Tunnels`, `Snippets`, `Terminal`) splits onto the right edge of the canvas, placing its `24 px` header and `×` close button (`close-{id}`) **directly underneath** the floating switcher pill — making rail-opened panes impossible to close with the mouse.
   - In `v1.8.2`: `#synergy-mode-switcher` is hidden, `#virtual-canvas-hud` is moved to bottom-right, `×` on non-terminal right-rail panes is pinned visible in interactive windows, `header_button` stops `MouseButton::Left` propagation so header drag cannot hijack `×`, and tabs persisted in `preset`/`dashboard` on disk safely open in `Freeform`.

2. **Fundamental Logic Flaws Across `Freeform`, `Preset`, and `Dashboard`**:
   - Hiding the pill alone is only triage; the three modes currently fight each other semantically and structurally. Section 2 enumerates the five code-verified flaws we need to resolve together before re-introducing any mode UI.

---

## 2. Forensic Audit of the 5 Logical Flaws in v1.8.0 Mode Semantics

| # | Flaw | Code Evidence | User-Visible Failure |
|---|---|---|---|
| **F1** | **Scope Mismatch (`Dashboard` is Global/Workspace, stored Per-Page)** | `TabSynergyState` lives in `tab.meta["synergy_layout"]` (`state.rs:26`), yet `render_agent_dashboard` renders the workspace-wide `AgentGraphSnapshot` while hiding all panes of that single page (`suspend_vt = true`), and clicking *Focus* in the Peek Drawer (`agent_dashboard.rs:159`) mutates the page back to `Freeform`. | Switching one L2 PAGE into `Dashboard` blanks that page's terminals to show agents belonging to *other* pages/workspaces; jumping to an agent unexpectedly changes the page's layout mode. |
| **F2** | **Semantic Slot vs Arbitrary Pane Mismatch (`Preset`)** | `map_blocks_to_preset` (`state.rs:967`, `preset_bento.rs:182`) binds arbitrary terminal/widget panes into `zenpi`-named slots (`project_conversation`, `gantt`, `execution`, `diff`, `browser`) purely by positional order. | Opening `Preset` on a 12-pane Codex page dumps 5 live panes into an `Overflow (5)` dock where clicking a chip calls `focus_block` (`preset_bento.rs:284`) **without swapping the pane into any visible slot** — making overflow panes unreachable. Conversely, a 1-pane tab renders 6 dead placeholder boxes (`slot: gantt`, etc.) that cannot be interacted with or populated. |
| **F3** | **Broken Window-Chrome & Overlay Parity in `Preset` / `Dashboard`** | `render_canvas` (`render.rs:457-460`) returns early into `render_preset_canvas` / `render_agent_dashboard` **before** rendering `ephemeral` overlays (`Settings ⌘,`) or `drop_overlay` (`DraggedPane`). | Clicking `Settings` in the right rail while in `Preset` or `Dashboard` opens an invisible overlay that steals keyboard focus; drag-and-drop pane reordering and interactive divider resizing (`column_dividers` are static `1 px` lines at `preset_bento.rs:243`) completely stop working. |
| **F4** | **Two Competing Layout Authorities Diverge Silently** | `Freeform` mutates `TabPanes.layout` (`LayoutState` binary tree), while `Preset` renders from `TabSynergyState.{preset_kind, ratios, collapsed, slot_bindings}`. | Opening a right-rail widget (`Files`, `Hosts`, `Sysinfo`) or splitting/closing a pane in `Preset` mutates the hidden binary tree without explicit slot intent; switching modes produces surprising geometry jumps. |
| **F5** | **Floating Switcher Violates Pane Header Real Estate** | `render_mode_switcher` was overlaid onto `#tiling-canvas` top-right instead of living in dedicated chrome (L2 tab strip trailing slot, right rail, or command palette). | Collides directly with the top-right pane's `24 px` header (`close-{id}`, `Zoomed` badge, location path). |

---

## 3. Discussion Agenda & Architectural Options (`DEC-17`)

Before scheduling any `b3ehive v3.3` implementation items, we should align on **four core product decisions**:

### Q1 — Where Should the Agent Dashboard / Relation DAG Live?
| Option | Model | Pros | Trade-offs |
|---|---|---|---|
| **A (Recommended)** | **Dedicated Workspace-Level / L2 View (or Right-Rail Drawer/Tab)** — e.g. an Agent Dashboard tab/view (`view_kind::DASHBOARD` or pinned L2 overview pill on the left of the L2 strip) | Matches true scope (1 Dashboard overlooks all pages/agents in the workspace); never blanks or mutates an active terminal page; clicking an agent cleanly switches to that agent's L2 page & focuses its block; `Settings` overlay works natively. | Needs a clear visual anchor in L1/L2 chrome or the right widget rail. |
| **B** | **Dedicated Block View (`view_kind::DASHBOARD`)** opened like `Hosts` / `Files` from the right rail | Can be tiled side-by-side with live terminals (overview on left, focused agent terminal on right!) AND closed with `×` like every other rail pane; zero mode-switching state machine needed. | Does not automatically suspend VT painting on other panes unless zoomed (`⌘M`). |
| **C** | **Per-Page Mode Toggle** (current v1.8.0 model, repaired) | Keeps 1-click toggle per page with `suspend_vt`. | Retains the page-vs-workspace scope contradiction unless Dashboard is strictly filtered to agents inside that single page. |

### Q2 — What Should `Preset` Actually Be in Zenterm?
| Option | Model | Pros | Trade-offs |
|---|---|---|---|
| **A (Recommended)** | **One-Shot Layout Templates / Auto-Arrange into `Freeform`'s Single `LayoutState` Tree** (e.g. `2×6 Grid`, `3-Col Dev`, `zenpi Project 3-Col`, `Side-by-Side`, `Focus + Rail`) | **Single source of truth** (`LayoutState` binary tree): draggable dividers, `DraggedPane` drag-swap, `×` close, `⌘M` zoom, `Settings` overlay, and right-rail widgets ALL work 100% natively with zero second renderer and zero unreachable `Overflow` dock! | No persistent named-slot placeholder boxes unless explicitly spawned as typed blocks. |
| **B** | **Dedicated `zenpi` Workspace Template Launcher** (creates real typed panes: `term`, `files`, `preview`, `dag`) | Preserves full semantic roles (`project_conversation`, `gantt`, `diff`, `terminal`) using real Zenterm `BlockView`s inside standard `Freeform` tiling. | Requires mapping each `zenpi` role to a concrete Zenterm `BlockView` or headless bridge pane. |
| **C** | **Persistent Named-Slot Mode** (repaired v1.8.0 `Preset`) | Matches `zenpi` TUI's 3-column slot model 1:1. | Must add draggable preset dividers, interactive slot assignment, working Overflow swap-in, empty-slot spawn menus, and `ephemeral` overlay rendering inside `render_preset_canvas`. |

### Q3 — Chrome Placement Rule (Non-Negotiable Invariant)
- **Rule**: No mode switcher, HUD, or layout picker may EVER float over the top-right corner (or any `24 px` pane header strip) of `#tiling-canvas`.
- **Candidate Chrome Anchors**:
  1. **L2 TabBar trailing action cluster** (next to `[+]` / `[+wt]`, cleanly above the canvas).
  2. **Right Widget Rail** (dedicated Dashboard icon & Layout Template menu button).
  3. **`⌘K` Command Palette** (zero permanent visual clutter for infrequent layout templates).

### Q4 — `zenpi` Synergy & `zt` CLI Continuity During Redesign
- Keep `zenterm-layout` preset geometry functions, `AgentGraphSnapshot`, `DagStore`, `zt agents`, `zt dag`, and `zt layout mode` schemas intact in `v1.8.2` so headless `zenpi` interop (`app/zenterm-desktop/tests/synergy_interop.rs`) and CLI contracts stay green while the desktop UI design is finalized under `DEC-17`.

---

## 4. Candidate `b3ehive v3.3` Follow-Up Items (Draft — Blocked on `DEC-17`)

Once operator rulings for **Q1–Q4** are locked in `DEC-17`, expand via standard `b3ehive v3.3` minor-append (zero mutation of accepted `[x]` items):

- `[ ] [CHR-024]` Implement locked `DEC-17` Layout Template / Dashboard UI chrome (zero canvas header occlusion, full `ephemeral` overlay & `DraggedPane` parity, interactive close/resize/overflow).
- `[ ] [MST-021]` Re-align `zenterm` × `zenpi` synergy spec (`V180_ZENPI_SYNERGY_SPEC.md` rev 2) with locked `DEC-17` decisions and verify end-to-end GPUI + `zenpi` headless closure gates.
