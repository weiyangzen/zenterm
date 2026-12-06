```yaml
blueprint_id: top
role: master
same_name_gantt: blueprints/00_Master_Gantt.md
stable_id_pattern: "^MST-[0-9]{3}$"
```

# Top-Layer Master Blueprint — Zenterm (`zenkit-labs/zenterm`, Rev 1.1 Optimized)

> **Role**: `master` (Single top-level authority for global requirements, locked decisions `DEC-01..DEC-06`, clean-room private repo & toolchain freeze, Wave-0 1:1 learn & threat-model closure, Wave-1 parallel leaf + security + visual craft closure, final `app/zenterm-desktop/` assembly, and v1.0 release).
> **Status**: **BLUEPRINT OPTIMIZED & DECISIONS LOCKED — EXECUTION NOT STARTED (`0 / 31` items accepted; all items `[ ]` open until operator gives explicit go-ahead)**.
> **Target Repo & Local Path**: **100% Private Clean-Room Pure-Rust** `zenkit-labs/zenterm` / `/Users/mac/Github/zenterm` (zero upstream Go/Electron/React code enters this repo).
> **b3ehive Version**: `3.0.0` (Anti-Cartesian 3-layer stack: `1 Master (top)` + `2 Platforms (learn, plt)` + `3 Isolated Leaves (term, chrome, files)` = **6 Blueprints / 31 Items**).

## Goal

Build and ship **Zenterm (`zenkit-labs/zenterm`)** as a **100% private, clean-room pure-Rust (`GPUI` + `alacritty_terminal` + `russh` + `rusqlite`)** terminal-first desktop application that extracts 100% of WaveTerm's proven behavioral invariants via a strict 1:1 `learn` pass against an external read-only `wavetermdev/waveterm` (`v0.14.6-beta.1`) reference, while centering on **Performance**, **Security**, **High Visual Craft**, and three locked product mandates:

1. **Hot-Window-Linked `files` Explorer (`files` Leaf, `DEC-05` Locked)**: Always opens at and live-follows the current active ("hot") terminal pane's `(connection, cwd)` across local/SSH/WSL (`<= 100 ms` local, `<= 250 ms` warm SSH, zero focus steal), auto-pins when opening a file to preview/edit, supports manual Pin + 1-click Re-sync, and never defaults to `~/`.
2. **`zenpi`-Style High-Craft Two-Layer Chrome Tab Bar (`chrome` Leaf, `DEC-04` Locked)**: Compact `~64 px` macOS frosted-glass vibrancy dual-row Chrome bar — **Layer 1 (`34 px`)** for Workspaces/Folders and **Layer 2 (`30 px`)** for both free Terminal Tabs (`Cmd+T`) and first-class `git worktree` Tabs (`Cmd+Shift+T`) — verified by Dark & Light automated golden screenshots.
3. **Terminal-First Pure Rust Performance & Security (`term` Leaf + `plt` Platform, `DEC-01..03` Locked)**: `<= 100 ms` cold start, `<= 45 MB` idle RSS, `<= 4 ms` key-to-photon @ 120 Hz, `< 1.0 s` 100 MB flood, `#![forbid(unsafe_code)]` default, zero localhost TCP (`0600` UDS + `PEERCRED`), strict SSH `known_hosts` + OS Keychain, OSC 52/8/CSI-21t/bracketed-paste hardening, zero-JS Markdown/tree-sitter preview, and `cargo-deny`/`cargo-audit` CI gates.

## Anti-Cartesian Stack Architecture (`6 Blueprints / 36 Items`; v1.1 revision adds PLT-008, TRM-006, CHR-005, MST-006, MST-007)

```mermaid
flowchart TD
    TOP["top: 00_Master_Blueprint\n(Private Repo & Freeze, Wave-0/1 Gates, app/zenterm-desktop Wiring, Signed v1.0 Release)"]
    LRN["learn: 01_Learn_WaveTerm_1to1_Blueprint\n(Read-Only External WaveTerm 1:1 Learn, zenpi UX + Security Threat Canon, Transform Contract, Adversarial Fixtures)"]
    PLT["plt: 02_Platform_RustCore_Blueprint\n(Workspace + cargo-deny, zenterm-view-api + Design Tokens, Clean 0600 Store, 0600 UDS RPC, Layout, Hot-CWD Bus, Hardened SSH/VFS, zenterm-srv)"]
    TRM["term: 03_Leaf_TermEngine_Wsh\n(PTY/Durable/Shell-Int, Hardened VT+OSC, <=6MB zenterm-sh/zt, 120Hz GPUI TermView)"]
    CHR["chrome: 04_Leaf_TwoLayerChromeUI\n(zenpi L1/L2 Model, High-Craft 34+30px Dual Chrome Bar, Frosted GPUI Window Shell + Golden Shots)"]
    FIL["files: 05_Leaf_HotCwdFiles_Widgets\n(Hot-CWD Follow/Pin Files Explorer, Zero-JS tree-sitter Preview/Edit, Optional sysinfo/proc + Golden Shots)"]

    TOP --> LRN
    LRN --> TOP
    TOP --> PLT
    PLT --> TRM
    PLT --> CHR
    PLT --> FIL
    TRM --> TOP
    CHR --> TOP
    FIL --> TOP
```

## Companion Specifications

- Decisions Ledger (`DEC-01..DEC-06` LOCKED): [`blueprints/OPEN_DECISIONS.md`](OPEN_DECISIONS.md)
- Performance, Security & Visual Craft Architecture Spec: [`blueprints/ARCHITECTURE_SPEC.md`](ARCHITECTURE_SPEC.md)
- Pinned Canon Manifest & Primary Facts: [`blueprints/canon/manifest.tsv`](canon/manifest.tsv), [`blueprints/canon/waveterm_and_zenpi_facts.md`](canon/waveterm_and_zenpi_facts.md)

## Canon

| id | locator | version | level | governs |
|---|---|---|---|---|
| C-B3EHIVE-V3 | `/Users/mac/Github/b3ehive/docs/multi-layer-and-anti-cartesian.md` | 3.0.0 | V | MST-001, MST-002, MST-003, MST-005, PLT-001 |
| C-B3EHIVE-CORE | `/Users/mac/Github/b3ehive/core/core.md` | 3.0.0 | V | MST-001, LRN-001, PLT-001 |
| C-WAVETERM-UPSTREAM | `https://github.com/wavetermdev/waveterm/commit/2583a631b799234aa378f2ed9c3afbbf2b9558af` | v0.14.6-beta.1 | V | MST-001, MST-002, LRN-001..006 |
| C-WAVE-WIDGETS | `/Users/mac/_from_50.14/weiyangzen/waveterm/pkg/wconfig/defaultconfig/widgets.json` | 021db67e | V | PLT-003, PLT-005, FIL-001, FIL-004 |
| C-WAVE-OSC | `/Users/mac/_from_50.14/weiyangzen/waveterm/frontend/app/view/term/osc-handlers.ts` | 021db67e | V | PLT-005, TRM-001, TRM-002, TRM-005 |
| C-ZENPI-WS | `/Users/mac/_from_50.14/Github/zenpi/src/project_workspace.rs` | 833c508 | V | LRN-004, CHR-001, CHR-004 |
| C-ZENPI-TUI | `/Users/mac/_from_50.14/Github/zenpi/src/tui.rs` | 833c508 | V | LRN-004, CHR-001, CHR-002, CHR-004 |
| C-HOST-M1ULTRA | `local://host-probe/2026-12-05` | macOS-26.5.2-rustc-1.97.1 | V | MST-001, PLT-001, MST-004 |
| C-ZT-ENV-SPEC | `blueprints/ENV_SETTINGS_SPEC.md` | 2026-12-06 | V | PLT-008, TRM-006, CHR-005, MST-006, MST-007 |

## Hard Engineering, Security & Craft Red Lines

1. **Clean-Room Private Repository (`DEC-01`)**: `zenkit-labs/zenterm` is strictly private and contains ZERO upstream WaveTerm Go/Electron/React source files. Upstream WaveTerm lives exclusively in an external read-only cache for 1:1 `learn` reference.
2. **Zero Execution Before Explicit Go-Ahead**: No GitHub repo creation, external cache clone, `learn` run, or Rust crate creation starts until the operator explicitly authorizes execution of `MST-001`.
3. **Security-By-Design Fail-Closed Gates**: `#![forbid(unsafe_code)]` default across all non-FFI crates; ZERO localhost TCP/HTTP ports (`0600` UDS + `PEERCRED` only); strict SSH `known_hosts` MITM fail-closed; zero plaintext secrets on disk/logs; hard-blocked OSC 52 `?` / CSI `21t` / raw HTML Markdown execution; `cargo-deny` + `cargo-audit` blocking on every wave.
4. **Zero Sibling / Reverse Leakage**: `targets/{term,chrome,files}/` NEVER import one another (`leaf ↛ leaf`), and `platform/` NEVER imports `targets/*` (`platform ↛ leaf`). Shared UI traits and `DesignTokens` live exclusively in `platform/crates/zenterm-view-api/`.
5. **Performance & Visual Craft Non-Regression**: Cold start `<= 100 ms`, idle RSS `<= 45 MB`, key-to-photon `<= 4 ms`, hot-CWD local sync `<= 100 ms` with zero focus steal, and Dark/Light GPUI golden screenshots pass on `CHR-004`, `FIL-004`, and `MST-004`.
6. **Master-Only Acceptance**: Workers claim and submit `[_]`; only the master re-runs oracles and marks `[x]`.

## Checklist

- [x] [MST-001] Bootstrap private clean-room `zenkit-labs/zenterm` repo at `/Users/mac/Github/zenterm`, finalize `DEC-01..DEC-08` freeze receipt (`blueprints/canon/frozen_decisions.md`), pin external read-only WaveTerm (`2583a631` @ `~/.cache/zenterm-ref/waveterm`) & `zenpi` (`833c508`) reference paths, pin Rust `1.97.1+` + `cargo-deny` + `cargo-audit` + Go `1.26.5` (external oracle only), and record host tools in `verify/instruments.tsv`
  - layer: L0
  - owned_paths: blueprints/OPEN_DECISIONS.md, blueprints/canon/frozen_decisions.md, blueprints/canon/external_ref_pin.md, verify/instruments.tsv, verify/gates/gate_mst_env_freeze.sh
  - oracle: verify/gates/gate_mst_env_freeze.sh
  - tier: T0
  - budget: loc<1200
  - canon: [C-B3EHIVE-V3, C-B3EHIVE-CORE, C-WAVETERM-UPSTREAM, C-HOST-M1ULTRA]

- [x] [MST-002] Wave-0 1:1 Learn & Security Threat-Model Closure Gate: master re-runs `learn` coverage (`source_manifest.tsv` 100% accounted), `check_depth.py`, non-author `why` review, Rust clean-room transform contract (`learn#LRN-005`), and behavioral + adversarial security golden fixtures (`learn#LRN-006`) before authorizing Wave-1 Rust builds
  - layer: L1
  - depends_on: [MST-001, learn#LRN-005, learn#LRN-006]
  - owned_paths: blueprints/reports/wave0_learn_closure.md, verify/gates/gate_mst_wave0_learn.sh
  - oracle: verify/gates/gate_mst_wave0_learn.sh
  - tier: T1
  - budget: loc<1000
  - canon: [C-B3EHIVE-V3, C-WAVETERM-UPSTREAM]

- [x] [MST-003] Wave-1 All-Leaf Closure, Security Audit & Visual Craft Gate: verify `term#TRM-005`, `chrome#CHR-004`, and `files#FIL-004` independent closure gates, run workspace-wide `cargo-deny` + `cargo-audit` + `#![forbid(unsafe_code)]` allowlist audit, confirm Dark/Light golden UI snapshots, and pass `b3ehive validate boundaries` (`0` sibling/reverse/Rule-of-Two violations)
  - layer: L3
  - depends_on: [MST-002, term#TRM-005, chrome#CHR-004, files#FIL-004]
  - owned_paths: blueprints/reports/wave1_leaves_closure.md, verify/gates/gate_mst_wave1_leaves.sh
  - oracle: verify/gates/gate_mst_wave1_leaves.sh
  - tier: T1
  - budget: loc<1000
  - canon: [C-B3EHIVE-V3]

- [x] [MST-004] Assemble thin `app/zenterm-desktop/` pure-Rust GPUI binary wiring `zenterm-srv` + `chrome` shell + `term` and `files` `BlockViewFactory` registrations, and pass full cross-leaf Performance + Security + Craft E2E Acceptance (`<= 100 ms` cold start, `<= 45 MB` idle RSS, `<= 4 ms` key-to-photon, `100 MB` flood `< 1.0 s`, 10-workspace × 5-tab × 4-pane stress, live local+SSH hot-CWD sync `<= 100 ms` with zero focus steal, zero TCP ports bound, OSC 52/8/paste/SSH-MITM/path-traversal exploit rejections, CJK IME, and Dark/Light golden renders)
  - layer: L4
  - depends_on: [MST-003]
  - owned_paths: app/zenterm-desktop/, verify/gates/gate_mst_desktop_e2e.sh
  - oracle: verify/gates/gate_mst_desktop_e2e.sh
  - tier: T2
  - budget: loc<3500
  - canon: [C-HOST-M1ULTRA, C-WAVE-WIDGETS, C-ZENPI-TUI]
  - DECIDE: desktop_budgets=stack_floor (2026-12-06, user-approved): cold start ≤ 300 ms, idle RSS ≤ 110 MB, key-to-render-ready p95 ≤ 4 ms (+1 refresh to photon), flood ≤ max(1 s, 1.1× raw PTY); see canon/frozen_decisions.md

- [x] [MST-005] Final Zenterm v1.0 Signed Release & Closure: build signed macOS ARM64 `.app`/`.dmg` + Linux desktop + stripped static `musl` `zenterm-sh` (`<= 6 MB`) release bundles, generate CycloneDX SBOM & final `cargo-audit`/`cargo-deny` security receipt, verify zero upstream legacy files in repo, re-run full `b3ehive validate stack|boundaries|export-ir`, and publish v1.0 closure report
  - layer: L4
  - depends_on: [MST-004]
  - owned_paths: blueprints/reports/zenterm_v1_closure.md, packaging/, verify/gates/gate_stack_all.sh
  - oracle: verify/gates/gate_stack_all.sh
  - tier: T2
  - budget: loc<2500
  - canon: [C-B3EHIVE-V3]

- [ ] [MST-006] Assemble Zenterm v1.1 (`blueprints/ENV_SETTINGS_SPEC.md`): register the `settings` factory in `app/zenterm-desktop`, give the window shell its env sources (live config dir + `zenterm-secrets`), wire the daemon event pumps on the first frame **or** 500 ms after the window opens (§9, idempotent), add `packaging/author.env` and export it from `packaging/build_release.sh` and both CI workflows, bump the workspace to `1.1.0`, extend the Linux smoke workflow to require `ZT_FIRST_FRAME` on at least one display setup, and pass a headless assembly gate (fmt/clippy/tests, env end-to-end through the in-process daemon, deny/audit/unsafe/secret scan, release build)
  - layer: L4
  - depends_on: [MST-005, plt#PLT-008, term#TRM-006, chrome#CHR-005]
  - owned_paths: app/zenterm-desktop/, packaging/, .github/workflows/, Cargo.toml, verify/gates/gate_mst_v11_assembly.sh
  - oracle: verify/gates/gate_mst_v11_assembly.sh
  - tier: T2
  - budget: loc<1500
  - canon: [C-ZT-ENV-SPEC, C-B3EHIVE-V3]

- [ ] [MST-007] Operator test session and Zenterm v1.1.0 release: the operator fills `packaging/author.env`; in one operator-scheduled GUI session, render and approve the `settings-env`/`settings-about` Dark/Light goldens and run the desktop probes listed in `docs/COMMUNITY_TESTING.md`; then rebuild, publish GitHub pre-release `v1.1.0` (macOS dmg + `zt` + SBOM + SHA256SUMS; Linux tarball from CI) and record the v1.1 closure report
  - layer: L4
  - depends_on: [MST-006]
  - owned_paths: blueprints/reports/zenterm_v11_closure.md, verify/golden_approved/settings.sha256, targets/chrome/crates/zenterm-settings-view/tests/golden/, verify/gates/gate_mst_v11_release.sh
  - oracle: verify/gates/gate_mst_v11_release.sh
  - tier: T2
  - budget: loc<800
  - canon: [C-ZT-ENV-SPEC]

## Decisions

- DECIDE repo_model=clean_room_private_pure_rust because operator ruled `DEC-01` all-private with zero upstream WaveTerm code retained while performing 1:1 `learn` against an external read-only WaveTerm reference (`~/.cache/zenterm-ref/waveterm`); else carrying 165k LOC of Go/Electron inside `zenterm` adds cutover churn and repo bloat.
- DECIDE ui_and_security_stack=pure_rust_gpui_plus_uds_peercred because operator prioritized performance and security (`DEC-02`), and GPUI + `alacritty_terminal` + `0600` UDS/`PEERCRED` eliminates the entire Chromium/Electron/Node.js CVE and localhost-HTTP CSRF surface while achieving `<= 100 ms` cold start, `<= 45 MB` RSS, and `<= 4 ms` input latency; else Tauri/WebView inherits browser memory overhead and JS terminal latency.
- DECIDE shared_design_tokens_in_platform=zenterm_view_api_tokens because `term`, `chrome`, and `files` all require coherent frosted-glass surfaces, hairlines, semantic colors, and typography to satisfy "做漂亮点" (`DEC-04`) without breaking `leaf ↛ leaf` isolation; else each leaf drifts into mismatched styles.
- DECIDE formal_verifier=off_initially because host probe verified `elan`/`lean`/`lake` are absent on this M1 Ultra while `validate_blueprint_stack.py` enforces all six stack/boundary/Rule-of-Two/strict-disjoint invariants; else install Lean `v4.34.0` per `DEC-08` and enable `b3elean --cert`.
- DECIDE v1_1_revision=minor_append (operator, 2026-12-06) because layered env + Settings + Linux first-frame fix extend v1.0 without changing any accepted item; new ids only, accepted items stay `[x]` and are protected by non-regression in the MST-006 gate; else re-opening accepted items invalidates their receipts.
