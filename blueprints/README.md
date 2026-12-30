# Zenterm (`weiyangzen/zenterm`) — `b3ehive v3.3` Blueprint Stack

> **Current State**: **ACTIVE `b3ehive v3.3` STACK (`100 / 101` items `[x]` accepted; `MST-007` operator settings golden session open; `v1.8.4` items `PLT-020`, `CHR-025`, `CHR-026`, `TRM-018`, `MST-022` all `[x]` accepted under [`V184_GRID_PIN_MINIMIZE_CALL_SPEC.md`](V184_GRID_PIN_MINIMIZE_CALL_SPEC.md)).**
> **Target Repository**: **100% Clean-Room Pure-Rust** `weiyangzen/zenterm` (ZERO upstream Go/Electron/React files committed into this repo).
> **Core Pillars**: **Performance** (`<= 100 ms`–`300 ms` cold start, `<= 110 MB` idle RSS, `<= 4 ms` key-to-photon @ 120 Hz GPUI) · **Security** (`#![forbid(unsafe_code)]` default, `0600` UDS + `PEERCRED`, zero localhost TCP, strict SSH `known_hosts`, OSC 52/8/paste hardening, `cargo-deny`/`cargo-audit`) · **High Visual Craft** (macOS frosted-glass vibrancy, `34 px` L1 + flush-left `30 px` L2 two-layer Chrome tabs, tiered Pin/Push-to-Back/Minimize/Call-for-Grid, `zenpi` live model verification).
> **b3ehive Version**: `3.3` (`b3ehive-blueprint-stack/v1`, Anti-Cartesian 3-Layer Stack: `1 Master` + `2 Platforms` + `3 Isolated Leaves` = **6 Blueprints / 101 Items**).

## Three Product Mandates (All Operator Decisions Locked)

1. **Hot-Window-Linked `files` Explorer (`DEC-05` Locked)**: `files` ALWAYS resolves via the 5-step hot-CWD chain (`focused term -> MRU term -> L2 tab/worktree root -> L1 workspace root -> ~` only if none exist), defaults to **Live Follow ON** across local/SSH/WSL (`<= 100 ms`, zero focus steal), **Auto-Pins** when opening a file to preview/edit, supports manual Pin + 1-click Re-sync, and offers OSC-16162-`ready`-gated bidirectional `cd hot term here`.
2. **`zenpi`-Style High-Craft Two-Layer Chrome Tab Bar (`DEC-04` Locked)**: Compact `~64 px` dual-row frosted-glass Chrome top strip:
   - **Layer 1 (`34 px`, traffic-light aligned)**: Workspaces / Project Folders (alias, accent dot, `!N` `tabular-nums` badge, drag-reorder, inline rename, `[+]` folder/SSH picker, `[×]` single-workspace close + last-workspace safe quit).
   - **Layer 2 (`30 px`, flush-left connected Chrome sub-strip)**: Both free **Terminal Tabs** (`[+]`/`Cmd+T`) AND first-class **`git worktree` Tabs** (`[+wt]`/`Cmd+Shift+T`, branch pill, dirty-tree close guard), each with its own binary split layout tree.
3. **Terminal-First Pure Rust (`DEC-01`, `DEC-02`, `DEC-03`, `DEC-06` Locked)**: Clean-room **100% Pure Rust (`GPUI` + `alacritty_terminal` + `russh` + `rusqlite`)** desktop app centered on terminal speed, security, and craft. Zero Electron/Node/WebView/Go baggage, zero Tsunami/VDOM/Wave Cloud AI/Telemetry.

## Stack Layout (`6 Blueprints / 101 Items`)

| ID | Role | Blueprint (Authority) | Read-Only Gantt Projection | Items |
|---|---|---|---|---:|
| `top` | `master` | [`00_Master_Blueprint.md`](00_Master_Blueprint.md) | [`00_Master_Gantt.md`](00_Master_Gantt.md) | 22 |
| `learn` | `platform` | [`01_Learn_WaveTerm_1to1_Blueprint.md`](01_Learn_WaveTerm_1to1_Blueprint.md) | [`01_Learn_WaveTerm_1to1_Gantt.md`](01_Learn_WaveTerm_1to1_Gantt.md) | 7 |
| `plt` | `platform` | [`02_Platform_RustCore_Blueprint.md`](02_Platform_RustCore_Blueprint.md) | [`02_Platform_RustCore_Gantt.md`](02_Platform_RustCore_Gantt.md) | 20 |
| `term` | `leaf` | [`03_Leaf_TermEngine_Wsh_Blueprint.md`](03_Leaf_TermEngine_Wsh_Blueprint.md) | [`03_Leaf_TermEngine_Wsh_Gantt.md`](03_Leaf_TermEngine_Wsh_Gantt.md) | 18 |
| `chrome` | `leaf` | [`04_Leaf_TwoLayerChromeUI_Blueprint.md`](04_Leaf_TwoLayerChromeUI_Blueprint.md) | [`04_Leaf_TwoLayerChromeUI_Gantt.md`](04_Leaf_TwoLayerChromeUI_Gantt.md) | 26 |
| `files` | `leaf` | [`05_Leaf_HotCwdFiles_Widgets_Blueprint.md`](05_Leaf_HotCwdFiles_Widgets_Blueprint.md) | [`05_Leaf_HotCwdFiles_Widgets_Gantt.md`](05_Leaf_HotCwdFiles_Widgets_Gantt.md) | 8 |

## Companion Specifications & Canon

- [`OPEN_DECISIONS.md`](OPEN_DECISIONS.md) — `DEC-01..DEC-22` (product, architecture, security, synergy, flush-left PAGE bar, live `50.168` model verification, and `v1.8.4` grid/page/tab pin, minimize & call-for-grid decisions locked by operator).
- [`ARCHITECTURE_SPEC.md`](ARCHITECTURE_SPEC.md) — Clean-room Rust crate topology, Security Threat Model & Hardening Matrix, Performance Budgets, Visual Craft & Design Token System, Hot-CWD Follow/Pin State Machine, and `zenpi` Two-Layer Chrome Spec.
- [`V183_PAGE_LEFT_AND_ZENPI_50168_SPEC.md`](V183_PAGE_LEFT_AND_ZENPI_50168_SPEC.md) — `v1.8.3` Flush-Left Layer-2 PAGE Bar (`CHR-024`) & Live/Loopback `zenpi` `50.168` DeepSeek + GPT Model Verification (`TRM-017`, `MST-021`).
- [`V184_GRID_PIN_MINIMIZE_CALL_SPEC.md`](V184_GRID_PIN_MINIMIZE_CALL_SPEC.md) — `v1.8.4` Grid/PAGE/TAB Pin, Push-to-Back, Minimize/Restore, Pinned-First Optimize, `#N` Grid IDs & Right-Rail Call-for-Grid (`PLT-020`, `CHR-025`, `CHR-026`, `TRM-018`, `MST-022`).
- [`canon/manifest.tsv`](canon/manifest.tsv) & [`canon/waveterm_and_zenpi_facts.md`](canon/waveterm_and_zenpi_facts.md) — Verified primary-source facts & SHA-256 hashes.
- [`stack_ir.json`](stack_ir.json) — Deterministic `b3ehive v3.3` stack IR (`b3ehive-stack-ir/v1`) with Kahn `topo_witness`.

## Mechanical Validation

```bash
bash verify/gates/gate_synergy_blueprints.sh
bash verify/gates/gate_mst_v183_release.sh
```
