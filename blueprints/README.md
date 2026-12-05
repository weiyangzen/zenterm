# Zenterm (`zenkit-labs/zenterm`) — b3ehive v3.0.0 Blueprint Stack (Rev 1.1 Optimized)

> **Current State**: **BLUEPRINT OPTIMIZED & OPERATOR DECISIONS LOCKED — EXECUTION NOT STARTED (`0 / 31` items `[x]`, `0` GitHub repos created, `0` implementation code written).**
> **Target Repository**: **100% Private Clean-Room Pure-Rust** `zenkit-labs/zenterm` (local path: `/Users/mac/Github/zenterm`; ZERO upstream Go/Electron/React files committed into this repo).
> **1:1 Learning Reference**: Read-only external checkout of `wavetermdev/waveterm` (`v0.14.6-beta.1`, `2583a631`) + `zenpi` (`833c508`) kept outside `zenkit-labs/zenterm`.
> **Core Pillars**: **Performance** (`<= 100 ms` cold start, `<= 45 MB` idle RSS, `<= 4 ms` key-to-photon @ 120 Hz GPUI) · **Security** (`#![forbid(unsafe_code)]` default, `0600` UDS + `PEERCRED`, zero localhost TCP, strict SSH `known_hosts`, OSC 52/8/paste hardening, `cargo-deny`/`cargo-audit`) · **High Visual Craft** (macOS frosted-glass vibrancy, Zed-grade `34px + 30px` two-layer Chrome tabs, golden screenshot gates).
> **b3ehive Version**: `3.0.0` (`b3ehive-blueprint-stack/v1`, Anti-Cartesian 3-Layer Stack: `1 Master` + `2 Platforms` + `3 Isolated Leaves` = **6 Blueprints / 31 Items**).

## Three Product Mandates (All Operator Decisions Locked)

1. **Hot-Window-Linked `files` Explorer (`DEC-05` Locked)**: `files` ALWAYS resolves via the 5-step hot-CWD chain (`focused term -> MRU term -> L2 tab/worktree root -> L1 workspace root -> ~` only if none exist), defaults to **Live Follow ON** across local/SSH/WSL (`<= 100 ms`, zero focus steal), **Auto-Pins** when opening a file to preview/edit, supports manual Pin + 1-click Re-sync, and offers OSC-16162-`ready`-gated bidirectional `cd hot term here`.
2. **`zenpi`-Style High-Craft Two-Layer Chrome Tab Bar (`DEC-04` Locked)**: Compact `~64 px` dual-row frosted-glass Chrome top strip:
   - **Layer 1 (`34 px`, traffic-light aligned)**: Workspaces / Project Folders (alias, accent dot, `!N` `tabular-nums` badge, drag-reorder, inline rename, `[+]` folder/SSH picker, `[×]` single-workspace close + last-workspace safe quit).
   - **Layer 2 (`30 px`, connected `└` Chrome sub-strip)**: Both free **Terminal Tabs** (`[+]`/`Cmd+T`) AND first-class **`git worktree` Tabs** (`[+wt]`/`Cmd+Shift+T`, branch pill, dirty-tree close guard), each with its own binary split layout tree.
3. **Terminal-First Pure Rust (`DEC-01`, `DEC-02`, `DEC-03`, `DEC-06` Locked)**: Clean-room **100% Pure Rust (`GPUI` + `alacritty_terminal` + `russh` + `rusqlite`)** desktop app centered on terminal speed, security, and craft. Zero Electron/Node/WebView/Go baggage, zero Tsunami/VDOM/Wave Cloud AI/Telemetry.

## Stack Layout (`6 Blueprints / 31 Items`)

| ID | Role | Blueprint (Authority) | Read-Only Gantt Projection | Items |
|---|---|---|---|---:|
| `top` | `master` | [`00_Master_Blueprint.md`](00_Master_Blueprint.md) | [`00_Master_Gantt.md`](00_Master_Gantt.md) | 5 |
| `learn` | `platform` | [`01_Learn_WaveTerm_1to1_Blueprint.md`](01_Learn_WaveTerm_1to1_Blueprint.md) | [`01_Learn_WaveTerm_1to1_Gantt.md`](01_Learn_WaveTerm_1to1_Gantt.md) | 6 |
| `plt` | `platform` | [`02_Platform_RustCore_Blueprint.md`](02_Platform_RustCore_Blueprint.md) | [`02_Platform_RustCore_Gantt.md`](02_Platform_RustCore_Gantt.md) | 7 |
| `term` | `leaf` | [`03_Leaf_TermEngine_Wsh_Blueprint.md`](03_Leaf_TermEngine_Wsh_Blueprint.md) | [`03_Leaf_TermEngine_Wsh_Gantt.md`](03_Leaf_TermEngine_Wsh_Gantt.md) | 5 |
| `chrome` | `leaf` | [`04_Leaf_TwoLayerChromeUI_Blueprint.md`](04_Leaf_TwoLayerChromeUI_Blueprint.md) | [`04_Leaf_TwoLayerChromeUI_Gantt.md`](04_Leaf_TwoLayerChromeUI_Gantt.md) | 4 |
| `files` | `leaf` | [`05_Leaf_HotCwdFiles_Widgets_Blueprint.md`](05_Leaf_HotCwdFiles_Widgets_Blueprint.md) | [`05_Leaf_HotCwdFiles_Widgets_Gantt.md`](05_Leaf_HotCwdFiles_Widgets_Gantt.md) | 4 |

## Companion Specifications & Canon

- [`OPEN_DECISIONS.md`](OPEN_DECISIONS.md) — `DEC-01..DEC-08` (core product/architecture/security decisions locked by operator).
- [`ARCHITECTURE_SPEC.md`](ARCHITECTURE_SPEC.md) — Clean-room Rust crate topology, Security Threat Model & Hardening Matrix, Performance Budgets, Visual Craft & Design Token System, Hot-CWD Follow/Pin State Machine, and `zenpi` Two-Layer Chrome Spec.
- [`canon/manifest.tsv`](canon/manifest.tsv) & [`canon/waveterm_and_zenpi_facts.md`](canon/waveterm_and_zenpi_facts.md) — Verified primary-source facts & SHA-256 hashes.
- [`stack_ir.json`](stack_ir.json) — Deterministic b3ehive v3 stack IR (`b3ehive-stack-ir/v1`) with Kahn `topo_witness`.

## Mechanical Validation

```bash
/Users/mac/Github/b3ehive/bin/b3ehive validate stack \
  /Users/mac/Github/zenterm/blueprints/blueprint_stack.json --repo-root /Users/mac/Github/zenterm

/Users/mac/Github/b3ehive/bin/b3ehive validate boundaries \
  /Users/mac/Github/zenterm/blueprints/blueprint_stack.json --repo-root /Users/mac/Github/zenterm
```
