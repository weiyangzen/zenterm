```yaml
blueprint_id: chrome
role: leaf
same_name_gantt: blueprints/04_Leaf_TwoLayerChromeUI_Gantt.md
stable_id_pattern: "^CHR-[0-9]{3}$"
```

# Leaf Blueprint 2 — High-Craft `zenpi`-Style Two-Layer Chrome Tab Bar & Frosted Window Shell (`targets/chrome/`)

> **Role**: `leaf` (Isolated target under `targets/chrome/`. ZERO dependencies on or imports from sibling leaves `targets/term/` or `targets/files/`).
> **Mandate 2 ("上面chrome tab like的东西应该像 zenpi一样座两层") + High Craft (`DEC-04` "做漂亮点")**: Compact `~64 px` macOS frosted-glass vibrancy dual-row Chrome top bar consuming `DesignTokens` from `platform/crates/zenterm-view-api/` — **Layer 1 (`34 px`)** for Workspaces/Folders and **Layer 2 (`30 px`)** for unified Terminal Tabs (`[+]`/`Cmd+T`) + first-class `git worktree` Tabs (`[+wt]`/`Cmd+Shift+T`) — verified by Dark & Light automated GPUI golden screenshots.
> **Memory & Command Safety (`DEC-02`)**: `#![forbid(unsafe_code)]` across all `targets/chrome/` crates; zero shell interpolation when spawning `git worktree` (strict ASCII name allowlist + `Command::args` argv array only).

## Goal

Deliver the complete `#![forbid(unsafe_code)]` two-layer workspace & worktree state engine (`CHR-001`), the high-craft `34 px + 30 px` dual-row Chrome top bar with vibrancy, connected active-tab silhouette, OKLCH accent dots, `tabular-nums` `!N` badges, `120 ms` eased drag-reorder, inline double-click rename, and non-colliding Layer-1/Layer-2 shortcuts (`CHR-002`), the GPUI frosted-glass desktop window shell & Wave binary split-pane canvas (`CHR-003`), and deterministic functional + security + Dark/Light golden-screenshot closure (`CHR-004`).

## Visual Craft & Interaction Contract (`zenpi` Fidelity × Native Desktop Polish)

| Layer | Height & Surface | Controls & Visual Details | Safety & Persistence Invariants |
|---|---|---|---|
| **Layer 1 (Row 1)** | **`34 px`**, macOS `NSVisualEffectView` frosted vibrancy rail, aligned vertically with traffic lights | Connected Chrome active-workspace pill; curated OKLCH accent dot; folder basename or display alias (double-click inline rename `<= 32` chars); `tabular-nums` `!N` attention badge; `120 ms` eased drag-reorder; `[+]` native directory/SSH picker; `[×]` close | `MAX_WORKSPACES = 64`; duplicate folder selects existing workspace (`zenpi` `OpenOutcome::Selected`); closing one Layer-1 workspace closes only its children; closing the last workspace quits cleanly w/ confirm (`zenpi` `833c508`); atomic `0600` checkpoint |
| **Layer 2 (Row 2)** | **`30 px`**, stepped-luminance connected workspace strip (`└` subtle connector, `1 px` hairline separator) | Chrome sub-tabs (`main` rooted at Layer-1 folder + free Terminal Tabs `[+]`/`Cmd+T` + `git worktree` Tabs `[+wt]`/`Cmd+Shift+T` with `⎇ branch` pill), live active-CWD chip & subtle running/error dot, drag-reorder, double-click rename, `[×]` close | Strict worktree name regex `^[A-Za-z0-9._-]{1,48}$` (zero shell injection); dirty `git worktree` close refuses silent data loss; Layer-1 switch swaps Layer-2 + split layout instantaneously while background PTYs stay live in `zenterm-srv` |

## Checklist

- [x] [CHR-001] Build `zenterm-workspace-model` (`#![forbid(unsafe_code)]`): `zenpi`-faithful two-layer workspace & sub-tab state engine backed by `zenterm-store` (`Layer-1` workspaces with canonicalized path identity, display alias, curated OKLCH accent token, `MAX_WORKSPACES = 64`, duplicate-folder select-existing, single-workspace close & last-workspace quit guard, atomic `0600` checkpoint; `Layer-2` tabs supporting `Main`, `TermTab`, and `GitWorktree` via argv-only `git worktree add/remove` with strict `^[A-Za-z0-9._-]{1,48}$` name validation and dirty-tree refusal per `DEC-04`)
  - layer: L2
  - depends_on: [top#MST-001, top#MST-002, plt#PLT-001, plt#PLT-007]
  - owned_paths: targets/chrome/crates/zenterm-workspace-model/, verify/gates/gate_chr_workspace_model.sh
  - oracle: verify/gates/gate_chr_workspace_model.sh
  - tier: T1
  - budget: loc<3500
  - capability: [clean-object-store, secure-uds-rpc-config, two-layer-workspace-model]
  - canon: [C-ZENPI-WS, C-ZENPI-TUI, C-WAVE-WS-SWITCH]

- [x] [CHR-002] Build `zenterm-two-layer-tabbar` (`#![forbid(unsafe_code)]`): high-craft `~64 px` (`34 px + 30 px`) dual-row Chrome top bar powered by `zenterm-view-api::DesignTokens` — Layer-1 frosted vibrancy workspace strip (macOS traffic-light safe insets, drag region, connected Chrome active-tab silhouette, OKLCH dot, `tabular-nums` `!N` badges, `120 ms` spring-eased drag-reorder, inline double-click rename, overflow scroll, `[+]` directory/SSH picker, `[×]` close) + Layer-2 connected `└` sub-tab/worktree strip (`⎇ branch` pill, live CWD chip, busy/error dot, `[+]` term tab & `[+wt]` worktree action, `[×]` close) + non-colliding `Cmd+Opt+*` (L1) vs `Cmd+*` (L2) shortcut router passing all plain `Ctrl+*` straight to terminal
  - layer: L2
  - depends_on: [CHR-001]
  - owned_paths: targets/chrome/crates/zenterm-two-layer-tabbar/, verify/gates/gate_chr_tabbar.sh
  - oracle: verify/gates/gate_chr_tabbar.sh
  - tier: T1
  - budget: loc<4500
  - capability: [view-api-design-tokens, hot-cwd-bus, two-layer-chrome-tabbar]
  - canon: [C-ZENPI-TUI, C-WAVE-TABBAR]

- [x] [CHR-003] Build `zenterm-window-shell` (`#![forbid(unsafe_code)]`): native GPUI desktop window shell (macOS vibrancy, OS menus, Retina DPI/fullscreen, Reduce Motion compliance), Wave binary tiling split-pane canvas driven by `zenterm-layout` (crisp `1.5 px` active-pane focus ring, `60%` dimmed inactive headers, smooth drag-to-split/swap drop overlay, `Cmd+M` zoom, ephemeral overlay, arbitrary `BlockViewFactory` slot mounting), and slim collapsible right term-first widget rail (`terminal`, `files`, optional `sysinfo`/`processes`, settings)
  - layer: L3
  - depends_on: [CHR-002]
  - owned_paths: targets/chrome/crates/zenterm-window-shell/, verify/gates/gate_chr_window_shell.sh
  - oracle: verify/gates/gate_chr_window_shell.sh
  - tier: T2
  - budget: loc<4500
  - capability: [view-api-design-tokens, tiling-layout-engine, native-window-shell]
  - canon: [C-WAVE-TABBAR, C-HOST-M1ULTRA]

- [x] [CHR-004] Two-Layer Chrome UI, Security & Visual Craft Closure Gate: deterministic suite using mock `BlockViewFactory` stubs verifying Layer-1 CRUD + duplicate-select + last-workspace guard, Layer-2 terminal & `git worktree` lifecycle + malicious worktree-name injection rejection + dirty-refuse-close, zero shortcut collision (`L1` vs `L2` vs terminal `Ctrl+*`), split/magnify/focus-stack invariance, `#![forbid(unsafe_code)]` check, AND automated **Dark + Light GPUI golden screenshot renders** across 1/4/12 workspaces, overflow, worktree pills, and macOS traffic-light insets
  - layer: L3
  - depends_on: [CHR-003]
  - owned_paths: targets/chrome/tests/, verify/gates/gate_chr_closure.sh
  - oracle: verify/gates/gate_chr_closure.sh
  - tier: T2
  - budget: loc<2500
  - capability: [b3-gate-lib, chrome-leaf-closure]
  - canon: [C-ZENPI-WS, C-ZENPI-TUI]

- [ ] [CHR-005] Build `zenterm-settings-view` (`#![forbid(unsafe_code)]`, `BlockViewFactory` for `view = "settings"`, `blueprints/ENV_SETTINGS_SPEC.md` §7–§8) and wire env into the window shell: Environment section (GLOBAL / TAB / PAGE scope control, per-variable rows with op + masked secret + validation, effective preview, "applies to new terminals" note, saves via `env.set`), About section (version + git hash, Apache-2.0, repository link, build-time author contacts validated in `build.rs`, WeChat ID copy, `Open settings.toml`), `Cmd+,`/`Ctrl+,` and TAB/PAGE context-menu "Environment…" entry points, `ENV` indicator on TAB/PAGE with names-only tooltip, and `zenterm-window-shell` filling `BlockSpec.env` at mount from the GLOBAL (current config) + workspace + tab layers through `zenterm_config::env::resolve`
  - layer: L3
  - depends_on: [CHR-004, plt#PLT-008]
  - owned_paths: targets/chrome/crates/zenterm-settings-view/, targets/chrome/crates/zenterm-window-shell/, targets/chrome/crates/zenterm-two-layer-tabbar/, verify/gates/gate_chr_settings.sh
  - oracle: verify/gates/gate_chr_settings.sh
  - tier: T2
  - budget: loc<4000
  - capability: [layered-env, settings-view]
  - canon: [C-ZT-ENV-SPEC, C-ZENPI-TUI]

## Decisions

- DECIDE dual_chrome_craft_geometry=34px_vibrancy_L1_plus_30px_connected_L2 because `34 px` aligns centered with macOS traffic lights while `30 px` keeps Layer-2 sub-tabs crisp and scannable (`64 px` total), delivering native macOS craft ("做漂亮点") without cramping terminal rows (`主体还是term`); else taller headers waste viewport and flat unstyled strips look cluttered.
- DECIDE visual_craft_golden_screenshots=blocking_gate_in_CHR004 because aesthetic quality regresses silently without visual checks, and headless GPUI golden renders across Dark/Light themes + overflow + split states make "做漂亮点" mechanically auditable; else polish degrades during fast refactors.
- DECIDE worktree_git_invocation=argv_only_strict_regex because worktree tab names come from user input and must never reach a shell interpreter (`DEC-02`); else spaces, `;`, or `../` in worktree names allow command or path injection.
- DECIDE settings_scope_1_1=env_plus_about (operator, 2026-12-06) because the operator wants Settings to manage only layered environment variables plus an About/author section in this revision; all other preferences stay in `settings.toml`; else a sprawling half-finished preferences UI.
- DECIDE env_layer_naming=TAB_is_L1_PAGE_is_L2 (operator, 2026-12-06) because the operator's vocabulary is TAB = first row (code: Workspace) and PAGE = second row (code: Tab); the Settings UI uses GLOBAL / TAB / PAGE while code keeps Workspace/Tab types; else the UI contradicts the operator's mental model.
- DECIDE author_contacts=build_time_env because the operator fills `packaging/author.env` once and the values are compiled in (`option_env!`, validated in `build.rs`), with no runtime config to tamper with; else contacts drift between builds.
- DECIDE settings_goldens=operator_session_only because golden renders open real windows and take focus on the operator's desktop; CHR-005's oracle is headless (view-model + GPUI test-platform tests), and its goldens are rendered and approved in the operator-scheduled MST-007 session; else gates fight the operator for the desktop.
