```yaml
blueprint_id: top
role: master
same_name_gantt: blueprints/00_Master_Gantt.md
stable_id_pattern: "^MST-[0-9]{3}$"
```

# Top-Layer Master Blueprint — Zenterm (`zenkit-labs/zenterm`, `b3ehive v3.3`)

> **Role**: `master` (Single top-level authority for global requirements, locked decisions `DEC-01..DEC-22`, clean-room private repo & toolchain freeze, Wave-0 1:1 learn & threat-model closure, Wave-1..v1.8.4 parallel leaf + security + visual craft closure, `app/zenterm-desktop/` assembly, and releases).
> **Status**: **ACTIVE `b3ehive v3.3` STACK (`100 / 101` items `[x]` accepted; `MST-007` operator settings golden session open; `v1.8.4` items `plt#PLT-020`, `chrome#CHR-025`, `chrome#CHR-026`, `term#TRM-018`, `top#MST-022` all `[x]` accepted under `C-ZT-V184-SPEC`)**.
> **Target Repo**: **100% Private Clean-Room Pure-Rust** `weiyangzen/zenterm` (`zenkit-labs/zenterm`; zero upstream Go/Electron/React code).
> **b3ehive Version**: `3.3` (Anti-Cartesian 3-layer stack: `1 Master (top)` + `2 Platforms (learn, plt)` + `3 Isolated Leaves (term, chrome, files)` = **6 Blueprints / 101 Items**).

## Goal

Build and ship **Zenterm (`zenkit-labs/zenterm`)** as a **100% private, clean-room pure-Rust (`GPUI` + `alacritty_terminal` + `russh` + `rusqlite`)** terminal-first desktop application that extracts 100% of WaveTerm's proven behavioral invariants via a strict 1:1 `learn` pass against an external read-only `wavetermdev/waveterm` (`v0.14.6-beta.1`) reference, while centering on **Performance**, **Security**, **High Visual Craft**, and three locked product mandates:

1. **Hot-Window-Linked `files` Explorer (`files` Leaf, `DEC-05` Locked)**: Always opens at and live-follows the current active ("hot") terminal pane's `(connection, cwd)` across local/SSH/WSL (`<= 100 ms` local, `<= 250 ms` warm SSH, zero focus steal), auto-pins when opening a file to preview/edit, supports manual Pin + 1-click Re-sync, and never defaults to `~/`.
2. **`zenpi`-Style High-Craft Two-Layer Chrome Tab Bar (`chrome` Leaf, `DEC-04` Locked)**: Compact `~64 px` macOS frosted-glass vibrancy dual-row Chrome bar — **Layer 1 (`34 px`)** for Workspaces/Folders and **Layer 2 (`30 px`)** for both free Terminal Tabs (`Cmd+T`) and first-class `git worktree` Tabs (`Cmd+Shift+T`) — verified by Dark & Light automated golden screenshots.
3. **Terminal-First Pure Rust Performance & Security (`term` Leaf + `plt` Platform, `DEC-01..03` Locked)**: `<= 100 ms` cold start, `<= 45 MB` idle RSS, `<= 4 ms` key-to-photon @ 120 Hz, `< 1.0 s` 100 MB flood, `#![forbid(unsafe_code)]` default, zero localhost TCP (`0600` UDS + `PEERCRED`), strict SSH `known_hosts` + OS Keychain, OSC 52/8/CSI-21t/bracketed-paste hardening, zero-JS Markdown/tree-sitter preview, and `cargo-deny`/`cargo-audit` CI gates.

## Anti-Cartesian Stack Architecture (`6 Blueprints / 101 Items`; v1.0 base `31` + v1.1..v1.8.3 minor appends `65` + v1.8.4 `PLT-020`, `CHR-025`, `CHR-026`, `TRM-018`, `MST-022`)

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
- Cross-Project Synergy Spec & Federated Manifest (`v1.8.0` × `zenpi v0.2.0`): [`blueprints/V180_ZENPI_SYNERGY_SPEC.md`](V180_ZENPI_SYNERGY_SPEC.md), [`blueprints/federated_synergy_stack.json`](federated_synergy_stack.json) -> lower stack `../zenpi/blueprints/blueprint_stack.json`
- Flush-Left PAGE Bar & `zenpi` `50.168` DeepSeek/GPT Verification Spec (`v1.8.3`): [`blueprints/V183_PAGE_LEFT_AND_ZENPI_50168_SPEC.md`](V183_PAGE_LEFT_AND_ZENPI_50168_SPEC.md)
- Grid/PAGE/TAB Pin, Minimize/Restore, Pinned-First Optimize & Right-Sidebar Call-for-Grid Spec (`v1.8.4`): [`blueprints/V184_GRID_PIN_MINIMIZE_CALL_SPEC.md`](V184_GRID_PIN_MINIMIZE_CALL_SPEC.md)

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
| C-ZT-V12-SPEC | `blueprints/V12_FIXES_SPEC.md` | 2026-12-06 | V | TRM-007, TRM-008, CHR-006, CHR-007, MST-008 |
| C-ZT-V13-SPEC | `blueprints/V13_BENTO_REORDER_SPEC.md` | 2026-12-06 | V | PLT-009, CHR-008, CHR-009, MST-009 |
| C-ZT-V131-SPEC | `blueprints/V131_ENV_PASTE_SPEC.md` | 2026-12-06 | V | PLT-010, PLT-011, CHR-010, CHR-011, MST-010 |
| C-ZT-V14-SPEC | `blueprints/V14_ZT_AGENTIC_LAYOUT_SPEC.md` | 2026-12-07 | V | PLT-012, TRM-009, CHR-012, MST-011 |
| C-ZT-V141-SPEC | `blueprints/V141_FIXES_AND_INJECT_SPEC.md` | 2026-12-07 | V | PLT-013, TRM-010, CHR-013, MST-012 |
| C-ZT-V142-SPEC | `blueprints/V142_PASTE_UX_SPEC.md` | 2026-12-07 | V | TRM-011, MST-013 |
| C-ZT-TERMIUS-SPEC | `blueprints/V15_TERMIUS_REPLACE_SPEC.md` | 2026-12-09 | V | LRN-007, PLT-014..016, TRM-012..013, CHR-014..015, FIL-005..006, MST-014..016 |
| C-ZT-V161-GRILL-SPEC | `blueprints/V161_TERMIUS_GRILL_HARDENING_SPEC.md` | 2026-12-09 | V | PLT-017, TRM-014, CHR-016, FIL-007, MST-017 |
| C-ZT-V170-SCALE-SPEC | `blueprints/V170_EXTREME_SCALE_SPEC.md` | 2026-12-12 | V | PLT-018, TRM-015, FIL-008, CHR-017, CHR-018, MST-018 |
| C-ZT-V171-RENAME-RESIZE-SPEC | `blueprints/V171_RENAME_RESIZE_SPEC.md` | 2026-12-14 | V | CHR-019, CHR-020, MST-019 |
| C-ZT-V180-ZENPI-SYNERGY-SPEC | `blueprints/V180_ZENPI_SYNERGY_SPEC.md` | 2026-12-19 | V | PLT-019, TRM-016, CHR-021, CHR-022, CHR-023, MST-020 |
| C-ZT-V183-SPEC | `blueprints/V183_PAGE_LEFT_AND_ZENPI_50168_SPEC.md` | 2026-12-30 | V | TRM-017, CHR-024, MST-021 |
| C-ZT-V184-SPEC | `blueprints/V184_GRID_PIN_MINIMIZE_CALL_SPEC.md` | 2026-12-30 | V | PLT-020, CHR-025, CHR-026, TRM-018, MST-022 |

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

- [x] [MST-006] Assemble Zenterm v1.1 (`blueprints/ENV_SETTINGS_SPEC.md`): register the `settings` factory in `app/zenterm-desktop`, give the window shell its env sources (live config dir + `zenterm-secrets`), wire the daemon event pumps on the first frame **or** 500 ms after the window opens (§9, idempotent), add `packaging/author.env` and export it from `packaging/build_release.sh` and both CI workflows, bump the workspace to `1.1.0`, extend the Linux smoke workflow to require `ZT_FIRST_FRAME` on at least one display setup, and pass a headless assembly gate (fmt/clippy/tests, env end-to-end through the in-process daemon, deny/audit/unsafe/secret scan, release build)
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

- [x] [MST-008] Assemble Zenterm v1.2 (`blueprints/V12_FIXES_SPEC.md`): `app/zenterm-desktop` starts `zenterm-jobd` (detached, own process group) when its socket does not answer, uses the durable backend for local terminals unless `term.durable = false`, honours `term.resume_agents`, kills and removes its jobs on a normal quit only (a crash leaves them running), shows the restore toasts; packaging ships `zenterm-jobd` in `.app` `Contents/MacOS/` and the Linux tarball; `docs/COMMUNITY_TESTING.md` gains the v1.2 crash-recovery and shortcut probes; workspace bumped to `1.2.0`; headless assembly gate: holder start/discovery, headless crash (child killed without quit hooks) → restart reattaches the live job with a fake agent still running, normal quit leaves zero jobs, packaging contents, fmt/clippy/tests/deny/audit/unsafe/secret scan, release build
  - layer: L4
  - depends_on: [MST-006, term#TRM-007, term#TRM-008, chrome#CHR-006, chrome#CHR-007]
  - owned_paths: app/zenterm-desktop/, packaging/, .github/workflows/, Cargo.toml, platform/crates/zenterm-config/src/settings.rs, platform/crates/zenterm-config/src/lib.rs, docs/COMMUNITY_TESTING.md, verify/gates/gate_mst_v12_assembly.sh
  - oracle: verify/gates/gate_mst_v12_assembly.sh
  - tier: T2
  - budget: loc<1500
  - est_loc: 700
  - estimate_basis: app/zenterm-desktop app.rs daemon start/quit hooks (on_app_quit at app.rs:253) + factory wiring; packaging/build_release.sh adds one binary; gate ~150 LOC
  - canon: [C-ZT-V12-SPEC, C-B3EHIVE-V3]

- [x] [MST-009] Assemble Zenterm v1.3 (`blueprints/V13_BENTO_REORDER_SPEC.md` §2.3): workspace `1.3.0`; release build `Zenterm-1.3.0-arm64.dmg` / `Zenterm.app` (with `zenterm-jobd`); `docs/COMMUNITY_TESTING.md` v1.3 probes (drag TAB / PAGE, drag + snap a divider, double-click balance, window resize); headless assembly gate: dependencies accepted, crate checks, non-regression of every v1.2 gate plus `gate_plt_bento`, `gate_chr_reorder`, `gate_chr_bento`, deny / audit / unsafe / secret scan, release build + codesign + bundle contents, Linux compile check
  - layer: L4
  - depends_on: [MST-008, plt#PLT-009, chrome#CHR-008, chrome#CHR-009]
  - owned_paths: app/zenterm-desktop/, packaging/, Cargo.toml, docs/COMMUNITY_TESTING.md, verify/gates/gate_mst_v13_assembly.sh
  - oracle: verify/gates/gate_mst_v13_assembly.sh
  - tier: T2
  - budget: loc<800
  - est_loc: 250
  - estimate_basis: version bump + community probes + gate modelled on gate_mst_v12_assembly.sh (~120 LOC); no new app wiring expected (bento and reorder live in the chrome leaf)
  - canon: [C-ZT-V13-SPEC, C-B3EHIVE-V3]
- [x] [MST-010] Assemble and release Zenterm v1.3.1 (`blueprints/V131_ENV_PASTE_SPEC.md` §2.4): workspace `1.3.1`; release build `Zenterm-1.3.1-arm64.dmg` / `Zenterm.app` (with `zenterm-jobd`); desktop passes `ShellDeps::state_file` and reads the theme pin with `read_theme_pin`; `docs/COMMUNITY_TESTING.md` v1.3.1 paste + theme / crash-restore probes; headless assembly gate: dependencies accepted, crate checks, non-regression of every v1.1–v1.3 item gate plus `gate_plt_env_import`, `gate_plt_theme`, `gate_chr_settings_paste`, `gate_chr_theme_state`, deny / audit / unsafe / secret scan, release build + codesign + bundle contents, Linux compile check; then (operator-authorised) commit, push `main`, tag `v1.3.1`, GitHub pre-release with the macOS assets, notes covering v1.2 + v1.3 + v1.3.1
  - layer: L4
  - depends_on: [MST-009, plt#PLT-010, plt#PLT-011, chrome#CHR-010, chrome#CHR-011]
  - owned_paths: app/zenterm-desktop/, packaging/, Cargo.toml, docs/COMMUNITY_TESTING.md, verify/gates/gate_mst_v131_assembly.sh
  - oracle: verify/gates/gate_mst_v131_assembly.sh
  - tier: T2
  - budget: loc<800
  - est_loc: 200
  - estimate_basis: version bump + one community probe + gate modelled on gate_mst_v13_assembly.sh (~70 LOC); release notes; no app wiring (the paste box lives in the settings leaf)
  - canon: [C-ZT-V131-SPEC, C-B3EHIVE-V3]
- [x] [MST-011] Assemble Zenterm v1.4.0 Agentic Layout CRUD & Optimal Grid CLI (`blueprints/V14_ZT_AGENTIC_LAYOUT_SPEC.md` §2.4): workspace `1.4.0`; `app/zenterm-desktop/src/zt.rs` removes hardcoded `Placement::SplitRight` and routes full `placement` (`right|down|root-right|root-down|new-tab|replace`), `target`, `tab_title`, `close`, `tab`, `move`, `layout` (`tree|resize|balance|optimize`), and atomic `grid <R>x<C>`, returning synchronous `block_id(s)`/`tab_id`/`layout` JSON over UDS; release build `Zenterm-1.4.0-arm64.dmg` / `Zenterm.app` (with updated `zenterm-sh` + `zenterm-jobd`); `docs/COMMUNITY_TESTING.md` v1.4 agentic grid/optimize probes; headless assembly gate proving 2x6 atomic grid (`<= 1 px` variance), `1x6 + --root-down` full-width second row, zero-restart `zt layout optimize`, `zt close` reaping, `zt blocks`/`zt layout tree` rect + `colsxrows` parity, fail-closed default PTY injection boundary, and full v1.1–v1.3.1 non-regression + deny/audit/unsafe/secret scan + release build
  - layer: L4
  - depends_on: [MST-010, plt#PLT-012, term#TRM-009, chrome#CHR-012]
  - owned_paths: app/zenterm-desktop/, packaging/, Cargo.toml, docs/COMMUNITY_TESTING.md, verify/gates/gate_mst_v14_assembly.sh
  - oracle: verify/gates/gate_mst_v14_assembly.sh
  - tier: T2
  - budget: loc<1200
  - est_loc: 450
  - estimate_basis: app/zenterm-desktop/src/zt.rs 138 LOC extended with placement/close/tab/move/layout/grid routing + sync UDS reply (~220 LOC); headless e2e tests + assembly gate (~200 LOC)
  - canon: [C-ZT-V14-SPEC, C-B3EHIVE-V3]
- [x] [MST-012] Assemble Zenterm v1.4.1 macOS Nerd Font Fallback, Clean TUI Probes & Opt-In `zt send` Safety Switch (`blueprints/V141_FIXES_AND_INJECT_SPEC.md` §2.4): workspace `1.4.1`; wire `settings.font_family`/`font_size`/`font_fallbacks` into `DesignTokens.typography` at startup and on `TOPIC_CONFIG_CHANGED`; gate UDS `zt.send` synchronously on live `read_pty_inject(&config_dir) == true` (fail-closed `HostError::Refused` when `false`, audit-log byte count only, never expose `send` over in-band OSC 16162); safeguard `packaging/build_release.sh` with `ZT_RELEASE_OUT` and live-running-bundle protection; add v1.4.1 probes to `docs/COMMUNITY_TESTING.md`; headless assembly gate proving OMP Nerd Font BMP-PUA fallback across idle/Working/stats, bare `codex` zero warning toast while T-04 sanitizer still strips OSC 10/11, Settings double-confirm enable + 1-click disable + live `zt send --enter` gated fail-closed by default, full v1.1–v1.4.0 non-regression, deny/audit/unsafe/secret scan, safe release bundle + codesign verify, Linux compile check, and `zt_validate_stack`
  - layer: L4
  - depends_on: [MST-011, plt#PLT-013, term#TRM-010, chrome#CHR-013]
  - owned_paths: app/zenterm-desktop/, packaging/, Cargo.toml, docs/COMMUNITY_TESTING.md, verify/gates/gate_mst_v141_assembly.sh
  - oracle: verify/gates/gate_mst_v141_assembly.sh
  - tier: T2
  - budget: loc<1200
  - est_loc: 420
  - estimate_basis: app.rs typography/security reload wiring + zt.rs send gating (~120 LOC); build_release.sh live-app guard (~25 LOC); desktop e2e tests + assembly gate (~240 LOC)
  - canon: [C-ZT-V141-SPEC, C-B3EHIVE-V3]
- [x] [MST-013] Assemble & release Zenterm v1.4.2 External Paste UX & Bracketed-Paste Fidelity (`blueprints/V142_PASTE_UX_SPEC.md` §2.2): workspace `1.4.2`; update `docs/COMMUNITY_TESTING.md` with v1.4.2 paste probes (direct multi-line/trailing-newline/prose paste into `codex`, CRLF zero double-blank-line parity, screenshot `Cmd+V` image attach, Finder file drop, shell-prompt dangerous-paste guard intact); headless assembly gate proving `gate_trm_v142_paste.sh`, full v1.1–v1.4.1 non-regression (`gate_trm_vt`, `gate_trm_closure`, `gate_trm_v141`, security paste fixtures), deny/audit/unsafe/secret scan, isolated release build (`ZT_RELEASE_OUT=target/release-bundle-1.4.2`), codesign verify, Linux compile check, and `zt_validate_stack`
  - layer: L4
  - depends_on: [MST-012, term#TRM-011]
  - owned_paths: app/zenterm-desktop/, packaging/, Cargo.toml, docs/COMMUNITY_TESTING.md, verify/gates/gate_mst_v142_assembly.sh
  - oracle: verify/gates/gate_mst_v142_assembly.sh
  - tier: T2
  - budget: loc<800
  - est_loc: 180
  - estimate_basis: version bump + community paste probes + assembly gate modelled on gate_mst_v141_assembly.sh (~140 LOC)
  - canon: [C-ZT-V142-SPEC, C-B3EHIVE-V3]
- [x] [MST-014] Assemble Zenterm v1.5.0 Core Termius Desktop Replacement (`blueprints/V15_TERMIUS_REPLACE_SPEC.md` §2.6, GitHub Issue `#2` Phase 1 / P0): workspace `1.5.0`; wire production `ConnManager` (shared Tokio runtime, `SshConnection` pool, `TunnelManager`, `TransferEngine`, `ConnVfsFactory::register_ssh`, `InteractiveChallenge` UI bridge) and `zenterm-vault` in `app/zenterm-desktop`; register `HostsViewFactory` & `TunnelsViewFactory`; update `docs/COMMUNITY_TESTING.md`; headless loopback E2E gate proving multi-hop SSH jump host, 2FA keyboard-interactive, MITM fail-closed + TOFU accept, `-L`/`-R`/`-D` port forwarding, Dual-Pane `Local↔Remote` & `Remote↔Remote` streaming SFTP + `chmod`, BYO `.ztvault` encrypt/merge, `~/.ssh/config` `Include` discovery/export, full `v1.1`–`v1.4.2` non-regression, security audits, release bundle, and Linux compile check
  - layer: L4
  - depends_on: [MST-013, plt#PLT-015, term#TRM-012, chrome#CHR-014, files#FIL-005]
  - owned_paths: app/zenterm-desktop/, Cargo.toml, docs/COMMUNITY_TESTING.md, verify/gates/gate_mst_v15_assembly.sh
  - oracle: verify/gates/gate_mst_v15_assembly.sh
  - tier: T2
  - budget: loc<2200
  - est_loc: 1100
  - estimate_basis: app/zenterm-desktop ConnManager + factory wiring (~550 LOC) + loopback E2E gate (~450 LOC) + version bump & docs (~100 LOC)
  - canon: [C-ZT-TERMIUS-SPEC, C-B3EHIVE-V3]
- [x] [MST-015] Assemble Zenterm v1.6.0 Full Desktop Termius Parity (`blueprints/V15_TERMIUS_REPLACE_SPEC.md` §3.5, GitHub Issue `#2` Phase 2 / P1): workspace `1.6.0`; wire Serial, Telnet (red cleartext badge), and Mosh channels, Snippets + Multi-Host Parallel Runner, Broadcast Input, Host Group → Bento Grid + Workspace Templates, and Remote SSH live `Sysinfo`/`Processes` into `app/zenterm-desktop`; update `docs/COMMUNITY_TESTING.md`; headless E2E gate proving PTY serial-pair, mock Telnet, parallel multi-host runner, Broadcast synchronization, remote stats, full non-regression, security audits, release build, and Linux check
  - layer: L4
  - depends_on: [MST-014, plt#PLT-016, term#TRM-013, chrome#CHR-015, files#FIL-006]
  - owned_paths: app/zenterm-desktop/, Cargo.toml, docs/COMMUNITY_TESTING.md, verify/gates/gate_mst_v16_assembly.sh
  - oracle: verify/gates/gate_mst_v16_assembly.sh
  - tier: T2
  - budget: loc<1800
  - est_loc: 800
  - estimate_basis: desktop P1 wiring (~300 LOC) + P1 E2E gate (~400 LOC) + version bump & docs (~100 LOC)
  - canon: [C-ZT-TERMIUS-SPEC, C-B3EHIVE-V3]
- [x] [MST-016] Zenterm v2.0.0–v3.0.0 Long-Term Termius Roadmap Closure (`blueprints/V15_TERMIUS_REPLACE_SPEC.md` §4, `DEC-14`, `DEC-16`, Phase 3 & Phase 4): expand child blueprints and execute `v2.0.0` (AWS EC2/DigitalOcean read-only inventory sync, Docker/Kubernetes/Tailscale channels, Windows GPUI/DX12 + WSL2 VFS) and `v3.0.0` (`zenterm-mobile-ffi` UniFFI bridge for iOS/Android native clients + self-hostable zero-knowledge E2EE Team Vault sync server `zenterm-sync-srv` with RBAC/key rotation/audit)
  - layer: L4
  - depends_on: [MST-015]
  - owned_paths: blueprints/reports/termius_roadmap_p2_p3.md, verify/gates/gate_mst_v2_v3_roadmap.sh
  - oracle: verify/gates/gate_mst_v2_v3_roadmap.sh
  - tier: T2
  - budget: loc<2000
  - est_loc: 600
  - estimate_basis: roadmap expansion report & gate harness once v1.6.0 desktop parity closes
  - canon: [C-ZT-TERMIUS-SPEC, C-B3EHIVE-V3]
- [x] [MST-017] Assemble Zenterm v1.6.1 Adversarial Grill Hardening (`blueprints/V161_TERMIUS_GRILL_HARDENING_SPEC.md` §1–§3): workspace `1.6.1`; wire `ConnManager` MITM Red-Alert modal dispatch (strict fail-closed, zero 1-click bypass), interactive `PasswordPrompt`/`PassphrasePrompt` fallback, dead-connection eviction on reconnect, and lazy SFTP auto-connect; fix `zt ssh` native transport key alignment (preserving legacy test), `zt tunnel start/stop`, and `zt broadcast on` all-panes activation; prove real non-deadlocking async GPUI TOFU/MITM/Password/SFTP/Hosts CRUD/CLI end-to-end flows; update `docs/COMMUNITY_TESTING.md`; pass full v1.1–v1.6.1 non-regression, `cargo-deny`/`cargo-audit`/`unsafe_audit`/`secret_scan`, isolated release build (`ZT_RELEASE_OUT=target/release-bundle-1.6.1`), codesign verify, Linux compile check, and `zt_validate_stack`
  - layer: L4
  - depends_on: [MST-016, plt#PLT-017, term#TRM-014, chrome#CHR-016, files#FIL-007]
  - owned_paths: app/zenterm-desktop/, Cargo.toml, docs/COMMUNITY_TESTING.md, blueprints/V161_TERMIUS_GRILL_HARDENING_SPEC.md, verify/gates/gate_mst_v161_assembly.sh
  - oracle: verify/gates/gate_mst_v161_assembly.sh
  - tier: T2
  - budget: loc<2400
  - est_loc: 950
  - estimate_basis: ConnManager MITM/Password/Passphrase/SFTP auto-connect + zt.rs ssh/tunnel/broadcast fixes (~320) + headless GPUI E2E tests (~420) + gate & docs (~210)
  - canon: [C-ZT-V161-GRILL-SPEC, C-B3EHIVE-V3]
- [x] [MST-018] Assemble & Release Zenterm v1.7.0 Extreme-Scale Architecture (`blueprints/V170_EXTREME_SCALE_SPEC.md` §1–§4, `b3ehive v3.3`): bump workspace to `1.7.0`; activate all extreme-scale defaults on zero-flag startup (`zenterm_config::raise_nofile_limit` before daemon/GPUI/jobd, `[scale]` `512×512×256` limits, `max_mounted_panes = 48`, `max_visible_tiles = 36`, `512 KiB` VT/job rings, optional CLI flags `--max-mounted-panes`, `--max-visible-tiles`, `--nofile-limit`, `--ring-bytes`); pass `job_ring_bytes`/`nofile_limit` to `zenterm-jobd` and batch `start_reaper` lookups via `Store::existing_block_ids`; make `zt` seamlessly support hibernated panes and grids up to `256`; add `--probe extreme-scale` (256 L1 × 256 L2 = 65,536 pages + 206-block active page, proving fast cold open, `<= 16.7 ms` p95 frame/switch, bounded mounted panes `<= 48`, bounded threads, raised `RLIMIT_NOFILE`); update `docs/COMMUNITY_TESTING.md` & `packaging/build_release.sh`; pass `gate_plt_v170_scale`, `gate_trm_v170_scale`, `gate_fil_v170_scale`, `gate_chr_v170_model_tabbar`, `gate_chr_v170_shell_canvas`, full non-regression + live macOS probes (`extreme-scale`, `stress`, `flood`, `latency`), `unsafe_audit`/`boundary_check`/`secret_scan`, isolated macOS `1.7.0` release bundle (`ZT_RELEASE_OUT=target/release-bundle-1.7.0`, `codesign --verify --deep --strict`, `hdiutil verify`), and `zt_validate_stack`
  - layer: L4
  - depends_on: [MST-017, plt#PLT-018, term#TRM-015, chrome#CHR-018, files#FIL-008]
  - owned_paths: app/zenterm-desktop/, packaging/, Cargo.toml, docs/COMMUNITY_TESTING.md, blueprints/V170_EXTREME_SCALE_SPEC.md, verify/gates/gate_mst_v170_assembly.sh
  - oracle: verify/gates/gate_mst_v170_assembly.sh
  - tier: T2
  - budget: loc<2200
  - est_loc: 780
  - estimate_basis: desktop CLI/startup nofile+scale wiring + batch reaper + zt hibernation (~220) + probe extreme-scale (~220) + packaging/docs (~80) + assembly gate (~260)
  - canon: [C-ZT-V170-SCALE-SPEC, C-B3EHIVE-V3]
- [x] [MST-019] Assemble & Release Zenterm v1.7.1 Cross-Platform Tab/Page Rename UX & Linux/Windows Window Resize (`blueprints/V171_RENAME_RESIZE_SPEC.md` §1–§3, `b3ehive v3.3`): bump workspace to `1.7.1`; update `README.md` & `docs/COMMUNITY_TESTING.md` with `v1.7.1` rename UX (IME, caret/selection, clipboard, error popover, focus return) and Linux CSD / Windows top-edge resize verification checks; pass `gate_chr_v171_rename`, `gate_chr_v171_resize`, full workspace `fmt`/`clippy -D warnings`/`cargo test`, `unsafe_audit`/`boundary_check`/`secret_scan`, `zt_validate_stack`, isolated macOS `1.7.1` release bundle (`ZT_RELEASE_OUT=target/release-bundle-1.7.1`, `codesign --verify --deep --strict`, `hdiutil verify`, `SHA256SUMS`) + live macOS probes, Linux `x86_64` build & headless Wayland/X11 verification, Windows `x86_64-pc-windows-msvc` `cargo-xwin` check, and publish GitHub Release `v1.7.1`
  - layer: L4
  - depends_on: [MST-018, chrome#CHR-019, chrome#CHR-020]
  - owned_paths: Cargo.toml, README.md, docs/COMMUNITY_TESTING.md, blueprints/V171_RENAME_RESIZE_SPEC.md, packaging/, verify/gates/gate_mst_v171_assembly.sh
  - oracle: verify/gates/gate_mst_v171_assembly.sh
  - tier: T2
  - budget: loc<900
  - est_loc: 280
  - estimate_basis: version bump + README & COMMUNITY_TESTING updates (~80) + gate_mst_v171_assembly.sh modelled on gate_mst_v170_assembly.sh (~120) + packaging polish (~80)
  - canon: [C-ZT-V171-RENAME-RESIZE-SPEC, C-B3EHIVE-V3]
- [x] [MST-020] Assemble & Verify Zenterm v1.8.0 × Zenpi v0.2.0 Cross-Project Synergy (`blueprints/V180_ZENPI_SYNERGY_SPEC.md`, `blueprints/federated_synergy_stack.json`, child stack `../zenpi/blueprints/blueprint_stack.json` `zpm#ZPM-001..ZPM-003`): wire `HeadlessAgentBridge` v1 (`app/zenterm-desktop/src/zenpi_bridge.rs`) spawning & supervising local/SSH `zenpi --mode headless` workers with JSONL `from_sequence` disconnect resume and `DagStore` ingestion; wire `zt layout mode` / `zt agents` / `zt dag` into `app/zenterm-desktop/src/zt.rs`; verify cross-repo schema round-trip (`BentoLayoutSpec` v1, `AgentGraphSnapshot` v1, `HeadlessAgentBridge` v1) against the lower `zenpi` blueprint stack; bump `zenterm` workspace to `1.8.0`, update `README.md` & `docs/COMMUNITY_TESTING.md`, pass `gate_synergy_blueprints.sh`, all v1.8.0 leaf/platform gates (`CHR-021..023`, `PLT-019`, `TRM-016`), workspace `fmt`/`clippy -D warnings`/`test`/`unsafe`/`boundary`/`secret`, and cross-platform macOS/Linux/Windows release verification
  - layer: L4
  - depends_on: [MST-019, plt#PLT-019, term#TRM-016, chrome#CHR-021, chrome#CHR-022, chrome#CHR-023]
  - owned_paths: app/zenterm-desktop/src/zt.rs, app/zenterm-desktop/src/zenpi_bridge.rs, Cargo.toml, README.md, docs/COMMUNITY_TESTING.md, blueprints/V180_ZENPI_SYNERGY_SPEC.md, blueprints/federated_synergy_stack.json, verify/gates/gate_mst_v180_synergy.sh
  - oracle: verify/gates/gate_mst_v180_synergy.sh
  - tier: T2
  - budget: loc<1400
  - est_loc: 720
  - estimate_basis: zenpi_bridge.rs stdio/SSH JSONL headless lifecycle & resume (~280) + zt.rs layout mode / dag / agents routing (~160) + cross-repo interop test harness & gate_mst_v180_synergy.sh (~220) + version/docs (~60)
  - canon: [C-ZT-V180-ZENPI-SYNERGY-SPEC, C-B3EHIVE-V3]
- [x] [MST-021] Assemble & Release Zenterm v1.8.3 Flush-Left PAGE Bar & `zenpi` `50.168` DeepSeek/GPT Model Verification (`blueprints/V183_PAGE_LEFT_AND_ZENPI_50168_SPEC.md`, `b3ehive v3.3`): extend `ZenpiBridge` (`app/zenterm-desktop/src/zenpi_bridge.rs`) with `spawn_local_with_env` & `send_prompt_and_wait` (zero secrets logged/persisted); add `zenterm-desktop --probe zenpi-models` (`app/zenterm-desktop/src/probe/zenpi_models.rs`, wired in `probe/mod.rs` & `lib.rs`) verifying real `zenpi` inside BOTH `ZenpiBridge` (headless JSONL v2) AND a real Zenterm PTY/VT `TermBlockView` across both **DeepSeek series** (`deepseek-flash`, `deepseek-v4-pro` via `chat_completions`) and **GPT/Codex series** (`gpt-6.3-astra`, `gpt-6.2-sol` via `responses`) — deterministic hermetic loopback by default in CI and live `192.168.50.168:18080` verification under `ZT_ZENPI_50168_LIVE=1` (single-turn + `read` tool-call + multi-turn recall + clean PTY/VT + zero secret leakage); add integration test `app/zenterm-desktop/tests/zenpi_50168_models.rs`; bump workspace to `1.8.3` (`Cargo.toml`, `Cargo.lock`, `README.md`, `docs/COMMUNITY_TESTING.md`); refresh all 6 same-name Gantts & `stack_ir.json`; pass `gate_mst_v183_release.sh` (covering `TRM-017`, `CHR-024`, `v1.8.2` rail close, full workspace `fmt`/`clippy -D warnings`/`cargo test`, `unsafe_audit`/`boundary_check`/`secret_scan`, `gate_synergy_blueprints.sh`, isolated signed macOS `1.8.3` `.app`/`.dmg`/`SHA256SUMS`, and live `192.168.50.168:18080` DeepSeek + GPT `--probe zenpi-models`) and publish GitHub Release `v1.8.3`
  - layer: L4
  - depends_on: [MST-020, term#TRM-017, chrome#CHR-024]
  - owned_paths: app/zenterm-desktop/src/zenpi_bridge.rs, app/zenterm-desktop/src/probe/zenpi_models.rs, app/zenterm-desktop/src/probe/mod.rs, app/zenterm-desktop/src/lib.rs, app/zenterm-desktop/tests/desktop.rs, app/zenterm-desktop/tests/synergy_interop.rs, app/zenterm-desktop/tests/zenpi_50168_models.rs, Cargo.toml, Cargo.lock, README.md, docs/COMMUNITY_TESTING.md, blueprints/V183_PAGE_LEFT_AND_ZENPI_50168_SPEC.md, blueprints/OPEN_DECISIONS.md, blueprints/README.md, blueprints/00_Master_Blueprint.md, verify/gates/gate_mst_v183_release.sh
  - oracle: verify/gates/gate_mst_v183_release.sh
  - tier: T2
  - budget: loc<1800
  - est_loc: 840
  - estimate_basis: zenpi_bridge env & response wait (~80) + probe/zenpi_models.rs loopback+live dual-path PTY/bridge verifier (~340) + tests/zenpi_50168_models.rs (~220) + docs/version/gate (~200)
  - canon: [C-ZT-V183-SPEC, C-ZT-V180-ZENPI-SYNERGY-SPEC, C-B3EHIVE-V3]
- [x] [MST-022] Assemble & Release Zenterm v1.8.4 Grid/PAGE/TAB Pin, Minimize/Restore, Pinned-First Optimize & Right-Rail Call-for-Grid Across macOS, Linux & Windows (`blueprints/V184_GRID_PIN_MINIMIZE_CALL_SPEC.md`, `b3ehive v3.3`): wire `zt` UDS execution for `pane` (pin/unpin/minimize/restore), `call` (summon grid `#N`), `tab` (pin/unpin/back), `workspace` (pin/unpin/back), and enriched `blocks` (`grid_num`, `pinned`, `minimized`) in `app/zenterm-desktop/src/zt.rs`; add `.github/workflows/release-windows.yml` so GitHub Releases ship `macOS arm64` + `Linux x86_64` + `Windows x86_64` artifacts on every tag; bump workspace to `1.8.4` (`Cargo.toml`, `Cargo.lock`, `README.md`, `docs/COMMUNITY_TESTING.md`), refresh all 6 Gantts & `stack_ir.json`, pass `verify/gates/gate_mst_v184_release.sh`, build & sign isolated `target/release-bundle-1.8.4`, and publish GitHub Release `v1.8.4` for all three OSes
  - layer: L4
  - depends_on: [MST-021, plt#PLT-020, chrome#CHR-025, chrome#CHR-026, term#TRM-018]
  - owned_paths: app/zenterm-desktop/src/zt.rs, app/zenterm-desktop/tests/desktop.rs, .github/workflows/release-windows.yml, Cargo.toml, Cargo.lock, README.md, docs/COMMUNITY_TESTING.md, blueprints/V184_GRID_PIN_MINIMIZE_CALL_SPEC.md, blueprints/OPEN_DECISIONS.md, blueprints/README.md, blueprints/00_Master_Blueprint.md, verify/gates/gate_mst_v184_release.sh
  - oracle: verify/gates/gate_mst_v184_release.sh
  - tier: T2
  - budget: loc<1200
  - est_loc: 420
  - estimate_basis: zt.rs v1.8.4 UDS verbs & blocks enrichment (~160) + release-windows.yml (~85) + desktop tests/docs/version/gate (~175)
  - canon: [C-ZT-V184-SPEC, C-ZT-V183-SPEC, C-B3EHIVE-V3]

## Decisions

- DECIDE repo_model=clean_room_private_pure_rust because operator ruled `DEC-01` all-private with zero upstream WaveTerm code retained while performing 1:1 `learn` against an external read-only WaveTerm reference (`~/.cache/zenterm-ref/waveterm`); else carrying 165k LOC of Go/Electron inside `zenterm` adds cutover churn and repo bloat.
- DECIDE ui_and_security_stack=pure_rust_gpui_plus_uds_peercred because operator prioritized performance and security (`DEC-02`), and GPUI + `alacritty_terminal` + `0600` UDS/`PEERCRED` eliminates the entire Chromium/Electron/Node.js CVE and localhost-HTTP CSRF surface while achieving `<= 100 ms` cold start, `<= 45 MB` RSS, and `<= 4 ms` input latency; else Tauri/WebView inherits browser memory overhead and JS terminal latency.
- DECIDE shared_design_tokens_in_platform=zenterm_view_api_tokens because `term`, `chrome`, and `files` all require coherent frosted-glass surfaces, hairlines, semantic colors, and typography to satisfy "做漂亮点" (`DEC-04`) without breaking `leaf ↛ leaf` isolation; else each leaf drifts into mismatched styles.
- DECIDE formal_verifier=off_initially because host probe verified `elan`/`lean`/`lake` are absent on this M1 Ultra while `validate_blueprint_stack.py` enforces all six stack/boundary/Rule-of-Two/strict-disjoint invariants; else install Lean `v4.34.0` per `DEC-08` and enable `b3elean --cert`.
- DECIDE v1_1_revision=minor_append (operator, 2026-12-06) because layered env + Settings + Linux first-frame fix extend v1.0 without changing any accepted item; new ids only, accepted items stay `[x]` and are protected by non-regression in the MST-006 gate; else re-opening accepted items invalidates their receipts.
- DECIDE v1_2_revision=minor_append (operator, 2026-12-06) because shortcut gaps, the Settings variable save bug and crash recovery (`V12_FIXES_SPEC.md`) extend v1.1 without changing accepted items; new ids only, protected by non-regression in the MST-008 gate.
- DECIDE agent_resume_scope=crash_and_quit (2026-12-06, `V12_FIXES_SPEC.md` §4.2) because an agentic terminal must bring back the agent that was running when the app stopped, crash or quit; `term.resume_agents = false` opts out and closing a pane forgets it.
- DECIDE v1_3_revision=minor_append (operator, 2026-12-06) because TAB/PAGE drag reorder and bento-box sizing (`V13_BENTO_REORDER_SPEC.md`) extend v1.2 without changing accepted contracts; new ids PLT-009, CHR-008, CHR-009, MST-009, protected by non-regression in the MST-009 gate.
- DECIDE v1_3_1_revision=minor_append (operator, 2026-12-06: "可以改第三段版本号（fix） 1.3.1，然后release") because the bash paste import extends Settings without changing accepted contracts; the theme switch and crash-safe UI state extend the chrome the same way; new ids PLT-010, PLT-011, CHR-010, CHR-011, MST-010, protected by non-regression in the MST-010 gate; v1.2.0 and v1.3.0 were never published, so 1.3.1 is the first public build carrying them.
- DECIDE v1_4_revision=minor_append (operator, 2026-12-07: "我的zenterm 需要agentic的增删改查，调整长宽到最优") because agentic layout CRUD, root-level splits, atomic `R×C` grids, and optimal geometry reflow extend `zenterm-layout`, `zt`, and `zenterm-window-shell` without altering accepted v1.0–v1.3.1 contracts or weakening the fail-closed default PTY-injection security boundary; new ids `PLT-012`, `TRM-009`, `CHR-012`, `MST-011` protected by non-regression in `MST-011`.
- DECIDE v1_4_1_revision=minor_append (operator, 2026-12-07: Issue #1 OMP Nerd Font PUA fallback, bare `codex` OSC 10/11 toast, opt-in double-confirmed `zt send` safety switch) because all three fixes extend `v1.4.0` cleanly without weakening accepted contracts or Threat Model T-04/T-05; new ids `PLT-013`, `TRM-010`, `CHR-013`, `MST-012` protected by non-regression in `MST-012`.
- DECIDE pty_inject_opt_in_double_confirm=true (operator, 2026-12-07: "设计为可开关的安全开关，settings里面打开允许劫持的情况下需要用户再确认一次") because default-off (`term.allow_pty_inject = false`) keeps local PTYs safe against accidental injection while letting power users explicitly opt in via a two-step Settings confirmation over UDS-only (`0600` + `PEERCRED`, never in-band OSC); else either automation is impossible or local injection is silently enabled without informed consent.
- DECIDE v1_4_2_revision=minor_append (operator, 2026-12-07: "复制进codex窗口能直接粘贴么 还要提示不是多此一举？你看看外部复制进去行为有哪里不对的 从最新版检查，发现问题补一次blueprint，修好， 然后commit push release 1.4.2吧") because fixing bracketed-paste confirmation, Composer target classification, CRLF normalization, clipboard image `Cmd+V` forwarding, Finder file drops, and `Cmd+Enter` sheet confirmation extends `v1.4.1` cleanly without weakening Threat Model T-05 or reopening accepted items; new ids `TRM-011`, `MST-013` protected by non-regression in `MST-013`.
- DECIDE termius_replacement_blueprint=phased_minor_append_v15_to_v30 (operator, 2026-12-09, GitHub Issue `#2` & `DEC-09..DEC-16`) because full Termius replacement splits cleanly into P0 `v1.5.0` (core `russh` wiring, mobile/team-ready `zenterm-vault` + BYO `.ztvault`, Hosts/Identities/2FA/TOFU/MITM, Jump Hosts/Proxies, `-L`/`-R`/`-D` Tunnels, Dual-Pane Streaming SFTP + `chmod`), P1 `v1.6.0` (Serial/Telnet/Mosh, Snippets + Multi-Host Runner, Broadcast Input, Group→Bento Grid + Workspace Templates, Remote Sysinfo), P2 `v2.0.0` (Cloud/Docker/K8s/Windows), and P3 `v3.0.0` (iOS/Android mobile via UniFFI + self-hostable E2EE Team Vaults); all new items remain `[ ]` open pending operator blueprint review while `LRN-007` locks the 1:1 Learn canon.
- DECIDE v1_6_1_grill_hardening=minor_append_3rounds (operator, 2026-12-09: 3-round adversarial user-feel grill → blueprint patch → code fix) because eliminating the GPUI main-thread TOFU/2FA deadlock (`R1`), wiring MITM Red-Alert & interactive Password/Passphrase prompts (`R2`), completing Hosts/Tunnels/Snippets/Identities/Ed25519-Keygen/`.ztvault` interactive UI (`R3`), repairing `zt ssh/tunnel/broadcast` CLI wiring (`R4`), and fixing Dual-Pane SFTP scroll/auto-connect/async polling (`R5`) plus `Y1`–`Y9` UX polish hardens `v1.6.0` into daily-driver quality without reopening accepted `[x]` items; new ids `PLT-017`, `TRM-014`, `CHR-016`, `FIL-007`, `MST-017`.
- DECIDE v1_7_0_extreme_scale=minor_append_b3ehive_v3_3 (operator, 2026-12-12: hundreds of L1 tabs × hundreds of L2 pages × dozens of panes + 206-block single-page draw freeze fix) because forensic sampling of live `Zenterm.app` `1.6.1` (`PID 65796`: `301.7%` CPU, `1.8 GiB` RAM, `1,002` threads, `2,951` jobd FDs on just 326 blocks) plus `Window::new -> draw -> Div::paint` / `BoundsTree` analysis proved seven compounding bottlenecks across platform, term, files, chrome, and desktop startup; appending `PLT-018`, `TRM-015`, `FIL-008`, `CHR-017`, `CHR-018`, `MST-018` onto the original 6-blueprint stack with empirical LOC estimates and per-item blocking oracles resolves all seven root causes without reopening any accepted `[x]` item.
- DECIDE extreme_scale_default_startup_zero_flags=true (operator, 2026-12-12: "并且默认启动参数要能支持") because macOS `.app` launches via Finder/LaunchServices pass no CLI flags and inherit soft `RLIMIT_NOFILE = 256`; auto-raising `RLIMIT_NOFILE` via safe `rustix::process` + defaulting `[scale]` to `512×512×256`, `max_mounted_panes = 48`, `max_visible_tiles = 36`, `512 KiB` VT/job rings guarantees extreme-scale stability out of the box while optional `[scale]` TOML keys and CLI flags remain available for power tuning.
- DECIDE v1_7_1_rename_resize=minor_append_b3ehive_v3_3 (operator, 2026-12-14: consolidate dev onto local Mac; fix Mac/Linux/Windows tab & page rename UX; fix Linux CSD window resize and Windows top-edge resize; release `v1.7.1`) because forensic audit proved all three platforms share the `TwoLayerTabBar` inline-rename defects, Linux CSD lacked `start_window_resize` edge handles, and Windows `l1-drag-region`/`l1-window-controls` blocked top-edge `HTTOP` hit-testing; appending `CHR-019`, `CHR-020`, `MST-019` under `V171_RENAME_RESIZE_SPEC.md` preserves every accepted `[x]` item and non-regression gate intact.
- DECIDE federated_master_in_zenterm_child_in_zenpi=true (operator, 2026-12-19: "先整理个b3ehive v3.3 blueprint ，主入口在zenterm，然后 他放一个下层blueprint在zenpi项目里") because `zenterm` (GPUI desktop) and `zenpi` (zero-GPU TUI + Rust `pi` headless runtime) live in separate repositories and serve distinct audiences; keeping `zenterm/blueprints/00_Master_Blueprint.md#MST-020` + `federated_synergy_stack.json` as the master coordination entry while placing a self-validating empirical `b3ehive v3.3` lower stack at `../zenpi/blueprints/blueprint_stack.json` preserves repo-relative path validation, independent CI, and strict zero-coupling JSON/JSONL interop.
- DECIDE synergy_blueprint_review_first=true (operator, 2026-12-19: "先整理个b3ehive v3.3 blueprint") because the dual-project overhaul spans both repositories across four waves; all new items (`CHR-021..023`, `PLT-019`, `TRM-016`, `MST-020`, and child `ZPM/ZPP/ZPT/ZPO`) start `[ ]` open pending operator blueprint review while Wave 0 (`CHR-021` single-click drag hotfix) is ready for immediate execution upon approval.
- DECIDE v1_8_2_hide_modes_pending_b3ehive_v3_3=hide_ui_keep_schemas_open_dec_17 (operator, 2026-12-22) because the floating `Freeform | Preset | Dashboard` pill occluded the top-right pane `×` close button (breaking closing right-rail panes) and the three-mode semantics (global Dashboard vs per-page mode, positional Preset slot binding / unreachable Overflow, missing ephemeral overlays in Preset/Dashboard) require architectural alignment in `blueprints/V182_B3EHIVE_V33_MODES_DISCUSSION.md` (`DEC-17`) before re-exposing UI controls.
- DECIDE l2_page_bar_flush_left=8px_no_l1_indent (operator, 2026-12-30, `DEC-18`) because indenting the Layer-2 PAGE row beneath the active Layer-1 TAB's accent dot wasted leading chrome width and shifted PAGE tabs on every TAB switch; permanently pinning Layer-2 `tabs_x = 8 px` (`vp_left = 2 px` preserving the `6 px` left concave flare of `Main`) keeps PAGE tabs anchored flush-left across all platforms and window states while the connected L1 silhouette parents the strip.
- DECIDE zenterm_zenpi_50168_dual_probe=hermetic_plus_live (operator, 2026-12-30, `DEC-19`) because verifying `zenpi` running `192.168.50.168:18080` DeepSeek (`deepseek-flash`, `deepseek-v4-pro`) and GPT (`gpt-6.3-astra`, `gpt-6.2-sol`) models inside Zenterm requires both a zero-network deterministic loopback harness for CI and a live-LAN (`ZT_ZENPI_50168_LIVE=1`) probe exercising real `ZenpiBridge` v2 JSONL + real Zenterm PTY/VT with zero credential leakage.
- DECIDE tiered_pin_push_back_same_tier_drag=all_three_levels (operator, 2026-12-30, `DEC-20`) because operators manage high-density TAB, PAGE, and Grid hierarchies needing pinned front locks and non-destructive push-to-back without losing mouse drag reorder among peers in the same tier; storing pin flags in existing JSON `meta` maps preserves zero-migration SQLite compatibility.
- DECIDE per_page_minimize_dock_and_pinned_first_optimize=zero_pty_restart (operator, 2026-12-30, `DEC-21`) because minimizing panes into `LayoutState.minimized` keeps live durable PTYs untouched while clearing canvas clutter, and stably sorting visible panes `[pinned] ++ [normal]` on one-click Optimize respects pinned priority without disturbing minimized panes.
- DECIDE self_maintained_grid_num_and_call_grid_plus_all_os_release=v184 (operator, 2026-12-30, `DEC-22`) because globally unique `#N` grid numbers + right-sidebar Call-for-Grid let operators summon any live terminal pane across PAGEs/TABs in one keystroke with zero PTY restart, and adding `release-windows.yml` alongside macOS and Linux delivers full 3-OS releases on `v1.8.4`.
