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

- [x] [CHR-005] Build `zenterm-settings-view` (`#![forbid(unsafe_code)]`, `BlockViewFactory` for `view = "settings"`, `blueprints/ENV_SETTINGS_SPEC.md` §7–§8) and wire env into the window shell: Environment section (GLOBAL / TAB / PAGE scope control, per-variable rows with op + masked secret + validation, effective preview, "applies to new terminals" note, saves via `env.set`), About section (version + git hash, Apache-2.0, repository link, build-time author contacts validated in `build.rs`, WeChat ID copy, `Open settings.toml`), `Cmd+,`/`Ctrl+,` and TAB/PAGE context-menu "Environment…" entry points, `ENV` indicator on TAB/PAGE with names-only tooltip, and `zenterm-window-shell` filling `BlockSpec.env` at mount from the GLOBAL (current config) + workspace + tab layers through `zenterm_config::env::resolve`
  - layer: L3
  - depends_on: [CHR-004, plt#PLT-008]
  - owned_paths: targets/chrome/crates/zenterm-settings-view/, targets/chrome/crates/zenterm-window-shell/, targets/chrome/crates/zenterm-two-layer-tabbar/, verify/gates/gate_chr_settings.sh
  - oracle: verify/gates/gate_chr_settings.sh
  - tier: T2
  - budget: loc<4000
  - capability: [layered-env, settings-view]
  - canon: [C-ZT-ENV-SPEC, C-ZENPI-TUI]

- [x] [CHR-006] Chrome and pane shortcut gaps (`blueprints/V12_FIXES_SPEC.md` §2, chrome table): `zenterm-two-layer-tabbar` grammar adds `⌃⇥`/`⌃⇧⇥` next/previous PAGE (the single Ctrl exception, DECIDE `ctrl_tab_exception=chrome`), `⌘]`/`⌘[` next/previous pane, `⌘⌥←→↑↓` directional pane focus, `⌘⇧W` close PAGE, `⌘⇧↩` magnify alias; `zenterm-window-shell` implements pane focus cycling and directional focus over `zenterm-layout` rects; `docs/SHORTCUTS.md` lists every pane/chrome/menu binding with its WaveTerm/iTerm2 reference and the gate checks it against `bindings()`; the CHR-004 collision proof is extended (every other Ctrl chord still reaches the PTY)
  - layer: L3
  - depends_on: [CHR-005]
  - owned_paths: targets/chrome/crates/zenterm-two-layer-tabbar/src/keys.rs, targets/chrome/crates/zenterm-two-layer-tabbar/src/events.rs, targets/chrome/crates/zenterm-window-shell/src/keys.rs, targets/chrome/crates/zenterm-window-shell/src/view/mod.rs, targets/chrome/tests/closure/tests/closure/shortcuts.rs, docs/SHORTCUTS.md, verify/gates/gate_chr_keys.sh
  - oracle: verify/gates/gate_chr_keys.sh
  - tier: T1
  - budget: loc<1500
  - est_loc: 600
  - estimate_basis: tabbar keys.rs bindings() table (~40 rows) + window-shell keys.rs plan_route + view/mod.rs run_plan (1155 LOC, ~120 touched) + closure shortcuts.rs proof
  - capability: [chrome-shortcuts]
  - canon: [C-ZT-V12-SPEC, C-ZENPI-TUI]

- [x] [CHR-007] Fix Settings "+ Variable" so new variables save (`blueprints/V12_FIXES_SPEC.md` §3): reproduce with a headless GPUI interaction test that mounts the real `SettingsView` through the real `zenterm-window-shell` (click `+ Variable`, type, `Tab`, type, `Enter`; click elsewhere; switch scope; reopen), fix the root cause wherever it is (settings view, shell focus/key routing or the env backend), commit-and-save on every exit path, name-only rows saved as `NAME=""`, per-row error text that never discards typed input; regression tests for GLOBAL (`settings.toml` `[env]` through the real daemon), TAB and PAGE persistence and for a new terminal resolving the variable
  - layer: L3
  - depends_on: [CHR-006]
  - owned_paths: targets/chrome/crates/zenterm-settings-view/src/, targets/chrome/crates/zenterm-window-shell/src/env.rs, targets/chrome/crates/zenterm-window-shell/src/view/mod.rs, targets/chrome/crates/zenterm-window-shell/src/view/pane.rs, targets/chrome/tests/closure/tests/closure/settings_env.rs, targets/chrome/tests/closure/tests/closure/main.rs, targets/chrome/tests/closure/Cargo.toml, targets/chrome/tests/closure/Cargo.lock, verify/gates/gate_chr_settings_env.sh
  - oracle: verify/gates/gate_chr_settings_env.sh
  - tier: T1
  - budget: loc<1500
  - est_loc: 600
  - estimate_basis: settings-view view/mod.rs 554 + view/env.rs 648 + model.rs 629 LOC (fix is local); new headless interaction test ~400 LOC on the existing TestAppContext harness (closure/mounting.rs)
  - capability: [layered-env]
  - canon: [C-ZT-V12-SPEC, C-ZT-ENV-SPEC]

- [x] [CHR-008] TAB / PAGE drag reorder that works in the app (`blueprints/V13_BENTO_REORDER_SPEC.md` §2.1): reproduce with a headless GPUI pointer test (press, move, release through `simulate_event`) over the real `TwoLayerTabBar` inside the real `WindowShell`, fix the root cause and record it in the spec §3; TAB and PAGE follow the pointer, neighbours glide, release commits and persists (`window.workspace_order` / `workspace.tab_order`), `Main` pinned, click / double-click never reorder, `Esc` cancels, tracking continues outside the strip; PAGE keyboard move `⌘⇧←/→`; `docs/SHORTCUTS.md` updated
  - layer: L3
  - depends_on: [CHR-007]
  - owned_paths: targets/chrome/crates/zenterm-two-layer-tabbar/src/, targets/chrome/crates/zenterm-window-shell/src/view/mod.rs, targets/chrome/crates/zenterm-window-shell/src/keys.rs, targets/chrome/tests/closure/tests/closure/reorder.rs, targets/chrome/tests/closure/tests/closure/main.rs, docs/SHORTCUTS.md, verify/gates/gate_chr_reorder.sh
  - oracle: verify/gates/gate_chr_reorder.sh
  - tier: T1
  - budget: loc<1500
  - est_loc: 500
  - estimate_basis: tabbar view/mod.rs 391 + view/strip.rs 433 LOC (drag state exists; fix is local) + keys.rs PAGE move rows; headless pointer test ~350 LOC on the CHR-007 harness
  - capability: [two-layer-chrome]
  - canon: [C-ZT-V13-SPEC, C-ZENPI-TUI]

- [x] [CHR-009] Bento-box panes in the window shell (`blueprints/V13_BENTO_REORDER_SPEC.md` §2.2): dividers over every gutter (8 px hit band, resize cursor, drawn above panes), live drag resize from `plt#PLT-009` `ratio_at`, snap to chain equalisers / midpoint within 8 px (`⌥` disables), one layout persist per drag, minimum pane 120 × 64 px, double-click divider balances its chain, `⇧⌘E` and View ▸ "Balance Panes" balance the tree; WaveTerm-style add / remove (§1 item 3): every split, close and drop goes through `plt#PLT-009` `Add` / `Close` (proportional; balanced rows stay balanced), rail launchers use `Place` (grid fill), new panes take focus, close falls back to MRU then first pane, the last pane of `Main` routes to the TAB close flow; proportional rescale on window / rail resize (ratios only, no cached pixels)
  - layer: L3
  - depends_on: [CHR-008, plt#PLT-009]
  - owned_paths: targets/chrome/crates/zenterm-window-shell/src/, targets/chrome/crates/zenterm-two-layer-tabbar/src/keys.rs, targets/chrome/crates/zenterm-two-layer-tabbar/src/events.rs, targets/chrome/tests/closure/tests/closure/bento.rs, targets/chrome/tests/closure/tests/closure/main.rs, docs/SHORTCUTS.md, verify/gates/gate_chr_bento.sh
  - oracle: verify/gates/gate_chr_bento.sh
  - tier: T1
  - budget: loc<2500
  - est_loc: 900
  - estimate_basis: window-shell view/mod.rs 1211 + view/pane.rs 408 + state.rs 755 LOC; new view/divider.rs ~250 LOC, state auto-balance ~80 LOC, headless bento test ~400 LOC
  - capability: [two-layer-chrome, tiling-layout-engine]
  - canon: [C-ZT-V13-SPEC]
- [x] [CHR-010] Settings → Environment paste box (`blueprints/V131_ENV_PASTE_SPEC.md` §2.2): multi-line **Paste bash** box above the rows (`⌘V`, typing, newline, arrows, `⌫`/`⌦`/`⌘⌫`, `⌘↩` imports, `Esc` leaves), live lint lines and a parsed preview (name, op, masked value, target layer chip, new / changed / same) from `plt#PLT-010`, **Import N variables** merges per layer (same name replaced, other rows kept) with one `env.set` per touched layer, `# @tab` / `# @page` markers fill the other layers (Error when that layer is missing), secrets to the keychain (plain with a warning where unavailable), **Copy as bash** for the selected layer; `+ Variable` stays as the secondary path
  - layer: L3
  - depends_on: [CHR-007, CHR-009, plt#PLT-010]
  - owned_paths: targets/chrome/crates/zenterm-settings-view/src/, targets/chrome/tests/closure/tests/closure/settings_paste.rs, targets/chrome/tests/closure/tests/closure/settings_env.rs, targets/chrome/tests/closure/tests/closure/main.rs, verify/gates/gate_chr_settings_paste.sh
  - oracle: verify/gates/gate_chr_settings_paste.sh
  - tier: T1
  - budget: loc<2500
  - est_loc: 1000
  - estimate_basis: settings-view view/env.rs 673 + view/mod.rs 706 + model.rs 657 + view/input.rs 129 LOC; multi-line buffer ~180 LOC, paste card + preview ~350 LOC, model merge ~120 LOC, headless interaction test ~350 LOC
  - capability: [two-layer-chrome, layered-env]
  - canon: [C-ZT-V131-SPEC]
- [x] [CHR-011] Theme switch and crash-safe UI state (`blueprints/V131_ENV_PASTE_SPEC.md` §2.3): rail theme button (moon / sun, one click pins the other theme), View ▸ Theme ▸ System / Light / Dark, Settings **Appearance** `[System | Light | Dark]` through `plt#PLT-011` `HostRequest::SetTheme`; applied live; persisted at once with `write_theme`; `ShellDeps::state_file` (`ui-state.json`: rail collapsed on toggle, window bounds / maximized / full-screen 300 ms after the last change; temp file + rename, 0600) restored at open (bounds only when on a display, else defaults; corrupt file → defaults); after a crash the next start shows the same theme, rail and window
  - layer: L3
  - depends_on: [CHR-009, CHR-010, plt#PLT-011]
  - owned_paths: targets/chrome/crates/zenterm-window-shell/src/, targets/chrome/crates/zenterm-settings-view/src/, targets/chrome/tests/closure/tests/closure/theme_state.rs, targets/chrome/tests/closure/tests/closure/settings_env.rs, targets/chrome/tests/closure/tests/closure/main.rs, verify/gates/gate_chr_theme_state.sh
  - oracle: verify/gates/gate_chr_theme_state.sh
  - tier: T1
  - budget: loc<2000
  - est_loc: 700
  - estimate_basis: window-shell window.rs 200 + view/rail.rs + view/mod.rs set_theme_override; new view/ui_state.rs ~150 LOC, rail button + menu ~120 LOC, settings Appearance section ~120 LOC, headless crash/restore test ~300 LOC
  - capability: [two-layer-chrome]
  - canon: [C-ZT-V131-SPEC]
- [x] [CHR-012] WindowShell execution of agentic layout CRUD, zero-restart optimal reflow & live geometry inspection (`blueprints/V14_ZT_AGENTIC_LAYOUT_SPEC.md` §2.3): handle `Placement::{SplitRootDown, SplitRootRight}`, explicit `target_block`/`tab_id`/`tab_title`, `HostRequest::OpenGrid` (single-frame atomic `R×C` creation), `HostRequest::LayoutOp` (`Move`, `Swap`, `Resize`, `Balance`, `Optimize` reflowing live panes without restarting any running `BlockView`/`zenterm-jobd` job), `HostRequest::TabOp` (`New`, `Focus`, `Close` preserving pinned `Main`), and `HostRequest::CloseBlock` (clean layout + store + durable-job teardown); expose live pane pixel `rect` and `cols×rows` grid metrics for `zt blocks` and `zt layout tree`
  - layer: L3
  - depends_on: [CHR-011, plt#PLT-012]
  - owned_paths: targets/chrome/crates/zenterm-window-shell/src/, targets/chrome/tests/closure/tests/closure/agentic_layout.rs, targets/chrome/tests/closure/tests/closure/main.rs, verify/gates/gate_chr_agentic_layout.sh
  - oracle: verify/gates/gate_chr_agentic_layout.sh
  - tier: T1
  - budget: loc<2200
  - est_loc: 950
  - estimate_basis: window-shell state.rs + host.rs + view/mod.rs handlers for OpenGrid/LayoutOp/TabOp/CloseBlock (~450 LOC) + live rect/cols×rows query (~150 LOC) + headless closure tests (~350 LOC)
  - capability: [two-layer-chrome, tiling-layout-engine]
  - canon: [C-ZT-V14-SPEC]
- [x] [CHR-013] Settings Security safety switch (double confirmation for `zt send`) & live typography propagation (`blueprints/V141_FIXES_AND_INJECT_SPEC.md` §2.3): `zenterm-settings-view` adds a **Security** card (`view/security.rs`, updating `ABOUT_ITEM`) with the **"Allow external PTY input (`zt send`)"** switch defaulting to `OFF`, where clicking while `OFF` opens an explicit inline warning confirmation (`Confirm enable` / `Cancel` / `Esc`) before emitting `HostRequest::SetPtyInject(true)` and clicking while `ON` disables immediately in 1 click; `zenterm-window-shell` persists `HostRequest::SetPtyInject` via `zenterm_config::write_pty_inject` and adds `set_typography` to propagate `font_family`/`font_size`/`font_fallbacks` changes across all mounted views
  - layer: L3
  - depends_on: [CHR-012, plt#PLT-013]
  - owned_paths: targets/chrome/crates/zenterm-settings-view/src/, targets/chrome/crates/zenterm-window-shell/src/, targets/chrome/tests/closure/tests/closure/v141_security_switch.rs, targets/chrome/tests/closure/tests/closure/main.rs, verify/gates/gate_chr_v141_security.sh
  - oracle: verify/gates/gate_chr_v141_security.sh
  - tier: T1
  - budget: loc<1400
  - est_loc: 460
  - estimate_basis: settings-view security.rs (~180 LOC) + window-shell SetPtyInject & set_typography (~100 LOC) + headless GPUI closure tests (~180 LOC)
  - capability: [two-layer-chrome]
  - canon: [C-ZT-V141-SPEC]
- [x] [CHR-014] Hosts/Vault/Identities/Known-Hosts UI, Port Forwarding Manager, `⌘K` Quick Connect & Auth/TOFU/MITM Modals (`blueprints/V15_TERMIUS_REPLACE_SPEC.md` §2.4, `DEC-09`, `DEC-11`, `DEC-12`, `DEC-13`): create `targets/chrome/crates/zenterm-hosts-view/` (`#![forbid(unsafe_code)]`) implementing Hosts (nested Groups tree with inheritance badges, Tags/Favorites/Recents, Host editor drawer, live `~/.ssh/config` discovery + 1-click import/export), Identities & Keygen, Known Hosts inspector, BYO `.ztvault` Export/Import/Merge panel, and visual Port Forwarding (`-L`/`-R`/`-D`) manager; extend `zenterm-window-shell` with Rail launchers, collision-free `⌘K` Command Palette & Quick Connect, Layer-1 `[+]` Local + SSH picker, and strict Interactive Auth / TOFU / red-alert MITM modals
  - layer: L3
  - depends_on: [CHR-013, plt#PLT-015]
  - owned_paths: targets/chrome/crates/zenterm-hosts-view/, targets/chrome/crates/zenterm-window-shell/src/, targets/chrome/crates/zenterm-two-layer-tabbar/src/, docs/SHORTCUTS.md, verify/gates/gate_chr_v15_hosts.sh
  - oracle: verify/gates/gate_chr_v15_hosts.sh
  - tier: T2
  - budget: loc<4500
  - est_loc: 3100
  - estimate_basis: zenterm-hosts-view (hosts/groups/drawer ~1100, identities/known_hosts/sync ~650, tunnels ~450) + window-shell Cmd+K palette + L1 [+] SSH menu + auth/TOFU/MITM modals (~600) + headless GPUI tests (~300)
  - capability: [two-layer-chrome, encrypted-vault-core, ssh-tunnels-sftp-engine]
  - canon: [C-ZT-TERMIUS-SPEC]
- [x] [CHR-015] Snippets Library, Multi-Host Parallel Runner Report, Broadcast Toolbar, Group→Bento Grid & Workspace Templates UI (`blueprints/V15_TERMIUS_REPLACE_SPEC.md` §3.3, `DEC-15`): extend `zenterm-hosts-view` with foldered Snippets view (`{{var}}` fill modal, Startup Snippet binding, Multi-Host parallel execution report drawer with per-host exit badges & output diff/export), **"Open Group in Bento Grid"** action, and **Workspace Templates** save/launch UI; wire `WindowShell` Broadcast Input coordinator + tab toolbar toggle
  - layer: L3
  - depends_on: [CHR-014, plt#PLT-016]
  - owned_paths: targets/chrome/crates/zenterm-hosts-view/src/, targets/chrome/crates/zenterm-window-shell/src/, verify/gates/gate_chr_v16_ops.sh
  - oracle: verify/gates/gate_chr_v16_ops.sh
  - tier: T2
  - budget: loc<3000
  - est_loc: 1750
  - estimate_basis: snippets + variable prompt + multi-host report view (~850) + workspace templates + Group->Bento Grid (~400) + Broadcast coordinator (~250) + GPUI closure tests (~250)
  - capability: [two-layer-chrome, encrypted-vault-core, ssh-tunnels-sftp-engine]
  - canon: [C-ZT-TERMIUS-SPEC]
- [x] [CHR-016] Interactive `HostsView` Full CRUD, Ed25519 Keygen, `.ztvault` UI, Scroll Containers & `WindowShell` Paste/Logging/Broadcast Polish (`blueprints/V161_TERMIUS_GRILL_HARDENING_SPEC.md` §1–§3): render complete DesignTokens-styled interactive forms in `zenterm-hosts-view` (Host Editor Drawer with Create/Edit/Delete/Favorite/Protocol/Group/Identity/Jump/Serial Port picker, `+ Group`, `+ Tunnel` + 1 s live TX/RX poll, `+ Snippet` + `{{var}}` inputs + Multi-Host checkboxes, `+ Identity` + Ed25519 Keygen + copy public key, `.ztvault` Export/Import + `Copy ~/.ssh/config`, Templates naming/Delete/`refresh()`, Search bar, `.overflow_y_scroll()` everywhere, remove `.take(12)` truncation, preserve alias on `~/.ssh/config` Connect); upgrade `zenterm-window-shell` with `⌘V` paste + `⌘A`/clear in `⇧⌘K` Palette & `AuthModalState`, `session_logging` → `term:log_path` (`0600`), and `SetBroadcastActiveTab` / `ToggleBroadcastPane`
  - layer: L3
  - depends_on: [CHR-015, plt#PLT-017]
  - owned_paths: targets/chrome/crates/zenterm-hosts-view/src/, targets/chrome/crates/zenterm-window-shell/src/, verify/gates/gate_chr_v161_grill.sh
  - oracle: verify/gates/gate_chr_v161_grill.sh
  - tier: T2
  - budget: loc<3200
  - est_loc: 1450
  - estimate_basis: HostsView CRUD forms + keygen + .ztvault + scroll + live poll (~1050) + WindowShell paste/logging/broadcast (~200) + GPUI tests & gate (~200)
  - capability: [two-layer-chrome, encrypted-vault-core, ssh-tunnels-sftp-engine]
  - canon: [C-ZT-V161-GRILL-SPEC]
- [x] [CHR-017] Lazy Extreme-Scale `WorkspaceModel` (`512×512`) & Viewport-Virtualized Dual-Row `TabBar` (`blueprints/V170_EXTREME_SCALE_SPEC.md` §3.4): add `ModelLimits` (`DEFAULT_SCALE_MAX_WORKSPACES = 512`, `DEFAULT_SCALE_MAX_TABS_PER_WORKSPACE = 512`, preserving legacy `MAX_WORKSPACES = 64` for `WorkspaceModel::load` / `CHR-001` non-regression), lazy per-workspace tab loading (`O(1)` SQLite startup queries loading only active workspace tabs until inactive workspaces are accessed), O(N) `HashMap` ordering in `load.rs`, single-transaction batched `sync_orders`/`renumber_tabs`, O(1) `ws_index`/`tab_to_ws` indices and non-cloning slice accessors; virtualize both Layer-1 (`l1.rs`) and Layer-2 (`l2.rs`) strips in `zenterm-two-layer-tabbar` so only tabs intersecting `[scroll - overscan, scroll + viewport + overscan]` (plus active/dragged) construct GPUI `Div` trees and pulsing animations (with exact left/right pixel spacers), raise `TextCache` cap to `16_384` with half-eviction instead of full-wipe thrashing, and eliminate per-frame strip `HashMap` rebuilds
  - layer: L3
  - depends_on: [CHR-016, plt#PLT-018]
  - owned_paths: targets/chrome/crates/zenterm-workspace-model/src/, targets/chrome/crates/zenterm-two-layer-tabbar/src/, verify/gates/gate_chr_v170_model_tabbar.sh
  - oracle: verify/gates/gate_chr_v170_model_tabbar.sh
  - tier: T1
  - budget: loc<2200
  - est_loc: 780
  - estimate_basis: workspace-model ModelLimits + lazy tabs + O(N) load + batch writes + indices (~340) + tabbar L1/L2 virtualization + TextCache LRU + strip cache (~280) + unit tests & gate (~160)
  - capability: [two-layer-chrome, extreme-scale-runtime]
  - canon: [C-ZT-V170-SCALE-SPEC]
- [x] [CHR-018] `WindowShell` Bounded LRU Mount/Hibernation Pool, Virtualized `206+`-Block Canvas Viewport & O(1) Shell State (`blueprints/V170_EXTREME_SCALE_SPEC.md` §3.5): wire `ModelLimits` from `config.settings.scale` in `ShellCore::open`, restore ONLY the active tab in `ShellCore::refresh` (never `ensure_workspace` hydrating 500 tabs), add O(1) `block_to_tab` index and LRU `TabPanes` eviction; replace never-evict `sync_mounts()` across `all_specs()` with active-visible-only mounting + bounded LRU hibernation pool (`max_mounted_panes = 48` default, calling `BlockView::set_visible` on visibility transitions, evicting cold hidden views without deleting SQLite/durable jobs, waking on demand for tab switch/scroll/focus/`zt send`); add Virtualized Canvas Grid Viewport in `render_canvas` when `rects.len() > max_visible_tiles` (`36` default) and `!magnified` (wheel-scrollable flat grid rendering only ~12–24 visible panes + `Showing X–Y of N panes` HUD pill, preserving bit-for-bit bento tiling & dividers for normal `<= 36`-pane pages); pause `HostsView` tunnel poll when hidden via `BlockView::set_visible`; cache tabbar `env_tooltip` metadata in `live_state()`
  - layer: L3
  - depends_on: [CHR-017, plt#PLT-018]
  - owned_paths: targets/chrome/crates/zenterm-window-shell/src/, targets/chrome/crates/zenterm-hosts-view/src/, targets/chrome/tests/closure/, verify/gates/gate_chr_v170_shell_canvas.sh
  - oracle: verify/gates/gate_chr_v170_shell_canvas.sh
  - tier: T2
  - budget: loc<2800
  - est_loc: 960
  - estimate_basis: ShellCore lazy active-tab restore + block_to_tab + LRU TabPanes (~220) + WindowShell bounded LRU mount/hibernate + set_visible (~260) + render_canvas virtualized 206+ viewport + HUD + scroll (~260) + HostsView set_visible + closure tests & gate (~220)
  - capability: [two-layer-chrome, tiling-layout-engine, extreme-scale-runtime]
  - canon: [C-ZT-V170-SCALE-SPEC]
- [x] [CHR-019] Cross-Platform Tab/Page Inline Rename Overhaul (macOS, Linux, Windows) (`blueprints/V171_RENAME_RESIZE_SPEC.md` §2.1): upgrade `RenameBuffer` in `zenterm-two-layer-tabbar` with byte cursor, selection anchor, IME marked range, `RENAME_BUFFER_MAX_BYTES = 192`, arrow/word/home/end/shift-selection motions, forward delete, word/line delete, clipboard copy/cut/paste sanitization, undo-to-initial, and UTF-16 range conversions while preserving legacy `RenameBuffer` API compatibility; implement GPUI `EntityInputHandler` on `TwoLayerTabBar` with shaped-line canvas rendering, horizontal cursor-follow scrolling, click/drag/double-click/triple-click selection, `IBeam` cursor, IME preedit underline & candidate popup anchoring, dynamic tab expansion while renaming, `on_mouse_down_out` click-away commit, ghost-rename snapshot guard, and token-styled validation error popover; emit `TabBarEvent::RenameEnded` and update `WindowShell` (`view/mod.rs`) to bypass capture-phase chrome shortcuts while `tabbar.is_renaming()` and restore focus to the active terminal pane on explicit `Enter`/`Escape` exit
  - layer: L3
  - depends_on: [CHR-018]
  - owned_paths: targets/chrome/crates/zenterm-two-layer-tabbar/src/, targets/chrome/crates/zenterm-window-shell/src/view/mod.rs, targets/chrome/tests/closure/tests/closure/v171_rename_resize.rs, targets/chrome/tests/closure/tests/closure/main.rs, verify/gates/gate_chr_v171_rename.sh
  - oracle: verify/gates/gate_chr_v171_rename.sh
  - tier: T1
  - budget: loc<1800
  - est_loc: 820
  - estimate_basis: RenameBuffer cursor/selection/IME/word motions (~260) + TwoLayerTabBar EntityInputHandler, shaped rename canvas, error pill, dynamic width & click-out (~340) + WindowShell rename capture guard & focus return (~40) + headless GPUI closure tests & gate (~180)
  - capability: [two-layer-chrome]
  - canon: [C-ZT-V171-RENAME-RESIZE-SPEC]
- [x] [CHR-020] Linux CSD 8-Direction Window Resize & Windows Top-Edge Resize Fix (`blueprints/V171_RENAME_RESIZE_SPEC.md` §2.2): add `#![forbid(unsafe_code)]` `targets/chrome/crates/zenterm-window-shell/src/resize.rs` defining tiling/maximized/fullscreen-aware 8-direction `ResizeEdge` geometry (`active_resize_edges`, `resize_edge_at`, `cursor_for_resize_edge`); mount transparent `.occlude()` perimeter resize handles calling `window.start_window_resize(edge)` with matching `CursorStyle::Resize*` and subtle `1 px` `hairline_strong` outer frame in `WindowShell::render` whenever `window.window_decorations()` is `Decorations::Client { tiling }` (fixing Linux GNOME Wayland / Sway floating / X11 CSD resize without touching macOS or SSD goldens); add `win_top_resize_inset` in `zenterm-two-layer-tabbar/src/view/l1.rs` offsetting `WindowControlArea::{Drag, Min, Max, Close}` hit areas by `6 px` from the top edge on unmaximized Windows windows so `WM_NCHITTEST` reaches `HTTOP`/`HTTOPLEFT`/`HTTOPRIGHT`
  - layer: L3
  - depends_on: [CHR-019]
  - owned_paths: targets/chrome/crates/zenterm-window-shell/src/resize.rs, targets/chrome/crates/zenterm-window-shell/src/lib.rs, targets/chrome/crates/zenterm-window-shell/src/view/render.rs, targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l1.rs, targets/chrome/tests/closure/tests/closure/v171_rename_resize.rs, verify/gates/gate_chr_v171_resize.sh
  - oracle: verify/gates/gate_chr_v171_resize.sh
  - tier: T1
  - budget: loc<1000
  - est_loc: 380
  - estimate_basis: window-shell resize.rs geometry & tests (~140) + render.rs 8-edge CSD overlay & frame (~110) + l1.rs Windows top resize inset (~30) + closure tests & gate (~100)
  - capability: [two-layer-chrome]
  - canon: [C-ZT-V171-RENAME-RESIZE-SPEC]
- [x] [CHR-021] Fix Two-Layer TabBar Single-Click Accidental Drag Bug (`blueprints/V180_ZENPI_SYNERGY_SPEC.md` §2): eliminate the same-frame dropped `MouseUpEvent` race and missing `pressed_button` guard in `TwoLayerTabBar::drag_listener`, `rename_drag_listener`, and `WindowShell::divider_listener` by attaching direct `.on_mouse_up(MouseButton::Left, ...)` + `.on_mouse_up_out(...)` handlers on L1/L2 tabs, the tab bar root, and dividers; require `ev.pressed_button == Some(MouseButton::Left)` on every `MouseMoveEvent` (immediately releasing/cancelling stale armed presses when no button is held); raise `ChromeMetrics::drag_threshold` from `4 px` (`s.xs`) to `8 px` (`s.sm`) with horizontal-dominant drag promotion (`|dx| > threshold && |dx| >= |dy|`) so fast clicks, macOS Tap-to-Click, micro-jitter, and diagonal mouse exits into the canvas never trigger drag visuals while genuine horizontal tab reorders remain smooth
  - layer: L3
  - depends_on: [CHR-020]
  - owned_paths: targets/chrome/crates/zenterm-two-layer-tabbar/src/metrics.rs, targets/chrome/crates/zenterm-two-layer-tabbar/src/view/mod.rs, targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l1.rs, targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l2.rs, targets/chrome/crates/zenterm-two-layer-tabbar/src/view/strip.rs, targets/chrome/crates/zenterm-window-shell/src/view/divider.rs, targets/chrome/tests/closure/tests/closure/v180_click_drag.rs, verify/gates/gate_chr_v180_click_drag.sh
  - oracle: verify/gates/gate_chr_v180_click_drag.sh
  - tier: T1
  - budget: loc<700
  - est_loc: 280
  - estimate_basis: strip.rs Press (start_x, start_y) & horizontal-dominant guard (~40) + l1/l2/mod.rs/divider.rs MouseUp + pressed_button guards (~90) + metrics.rs 8px threshold (~10) + headless GPUI same-frame click/tap/jitter closure suite & gate (~140)
  - capability: [two-layer-chrome]
  - canon: [C-ZT-V180-ZENPI-SYNERGY-SPEC]
- [x] [CHR-022] `zenpi` Auto-Format Preset BentoBox Mode in `WindowShell` (`blueprints/V180_ZENPI_SYNERGY_SPEC.md` §3.1): add per-page `PageViewMode` (`Freeform` ↔ `Preset(Project | Goal | Learn | Review | Session)`) in `ShellCore` & `WindowShell` with a compact mode pill in L2/Command Palette (`⇧⌘K`) and `zt layout mode` support; when in `Preset` mode, auto-format live panes into `zenpi`'s responsive 3-column named-slot Bento geometry (`Left / Center / Right` ratios + row weights + collapsible optional slots) with zero PTY/job restarts, parking unmapped extra panes in a clean overflow slot, and restoring the exact `Freeform` split tree when toggling back
  - layer: L3
  - depends_on: [CHR-021, plt#PLT-019]
  - owned_paths: targets/chrome/crates/zenterm-window-shell/src/view/preset_bento.rs, targets/chrome/crates/zenterm-window-shell/src/state.rs, targets/chrome/crates/zenterm-window-shell/src/view/mod.rs, targets/chrome/crates/zenterm-window-shell/src/view/render.rs, targets/chrome/tests/closure/tests/closure/v180_preset_bento.rs, verify/gates/gate_chr_v180_preset_bento.sh
  - oracle: verify/gates/gate_chr_v180_preset_bento.sh
  - tier: T1
  - budget: loc<1800
  - est_loc: 1020
  - estimate_basis: preset_bento.rs responsive slot renderer & column divider wiring (~440) + state.rs/view/mod.rs/render.rs PageViewMode persistence & zero-restart slot binding (~310) + headless GPUI closure tests & gate (~270)
  - capability: [two-layer-chrome, zenpi-synergy-bento-dag]
  - canon: [C-ZT-V180-ZENPI-SYNERGY-SPEC]
- [x] [CHR-023] Headless Agent Dashboard & Interactive Relation DAG Canvas in `WindowShell` (`blueprints/V180_ZENPI_SYNERGY_SPEC.md` §3.2): add per-page `Dashboard` mode ("不看 agent 渲染，只看大盘") that suspends terminal VT painting (`BlockView::set_visible(false)`) for headless agents and renders the live `AgentGraphSnapshot` v1 inside GPUI — partitioning isolated (`deg == 0`) agents into a clean token-styled Independent Bento Cards grid and connected (`|V| >= 2`) project agents into an interactive Sugiyama layered DAG canvas (smooth Bezier/orthogonal edges styled by `spawn | depends_on | handoff | worktree_of | shared_goal`, status pulse, heartbeat, pending approval badges, pan/zoom) with click-to-peek ephemeral transcript/approval drawer and 1-click Attach/Steer/Pause
  - layer: L3
  - depends_on: [CHR-022, plt#PLT-019]
  - owned_paths: targets/chrome/crates/zenterm-window-shell/src/view/agent_dashboard.rs, targets/chrome/crates/zenterm-window-shell/src/view/dag_canvas.rs, targets/chrome/crates/zenterm-window-shell/src/view/mod.rs, targets/chrome/crates/zenterm-window-shell/src/view/render.rs, targets/chrome/tests/closure/tests/closure/v180_agent_dashboard.rs, verify/gates/gate_chr_v180_agent_dashboard.sh
  - oracle: verify/gates/gate_chr_v180_agent_dashboard.sh
  - tier: T1
  - budget: loc<2400
  - est_loc: 1480
  - estimate_basis: agent_dashboard.rs independent cards grid + peek/approval drawer (~560) + dag_canvas.rs GPUI layered node & Bezier edge painter + pan/zoom hit-testing (~580) + view wiring & headless GPUI closure tests + gate (~340)
  - capability: [two-layer-chrome, zenpi-synergy-bento-dag]
  - canon: [C-ZT-V180-ZENPI-SYNERGY-SPEC]
- [x] [CHR-024] Flush-Left Layer-2 PAGE Strip Alignment (`blueprints/V183_PAGE_LEFT_AND_ZENPI_50168_SPEC.md` §2.2, `DEC-18`): pin Layer-2 PAGE tabs permanently flush-left at `ChromeMetrics::l2_tabs_leading()` (`8.0 px`, symmetrical with `inset_trailing = 8.0 px`, `vp_left = 2.0 px` preserving the `6.0 px` left concave flare of active `Main` without clipping) instead of indenting Layer 2 beneath the active Layer-1 TAB's accent dot; remove the L1-dot horizontal offset and `└` connector in `zenterm-two-layer-tabbar/src/view/l2.rs` so switching L1 TABs never shifts PAGE tabs horizontally and L2 gains full strip width across macOS, Linux, Windows, and fullscreen; preserve `Main` pin, drag-reorder, `CHR-019` inline rename, `CHR-021` click-drag safety, and `v1.8.2` rail close `×`; verify via headless GPUI closure tests (`targets/chrome/tests/closure/tests/closure/v183_page_left_align.rs`) and `verify/gates/gate_chr_v183_page_left_align.sh`
  - layer: L3
  - depends_on: [CHR-023]
  - owned_paths: targets/chrome/crates/zenterm-two-layer-tabbar/src/metrics.rs, targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l1.rs, targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l2.rs, targets/chrome/crates/zenterm-two-layer-tabbar/src/view/mod.rs, targets/chrome/crates/zenterm-two-layer-tabbar/src/view/paint.rs, targets/chrome/tests/closure/tests/closure/v183_page_left_align.rs, targets/chrome/tests/closure/tests/closure/main.rs, verify/gates/gate_chr_v183_page_left_align.sh
  - oracle: verify/gates/gate_chr_v183_page_left_align.sh
  - tier: T1
  - budget: loc<600
  - est_loc: 220
  - estimate_basis: metrics.rs l2_tabs_leading & tests (~30) + l1/l2/mod/paint.rs flush-left cleanup (~50) + v183_page_left_align.rs GPUI bounds invariance closure suite (~110) + gate (~30)
  - capability: [two-layer-chrome]
  - canon: [C-ZT-V183-SPEC]
- [x] [CHR-025] Tiered TAB (L1) & PAGE (L2) Pin, Non-Destructive Push-to-Back & Same-Tier Mouse/Keyboard Reorder (`blueprints/V184_GRID_PIN_MINIMIZE_CALL_SPEC.md` §2.2, `DEC-20`): add `pin_workspace`, `send_workspace_to_back`, `pin_tab`, and `send_tab_to_back` in `zenterm-workspace-model` enforcing strict pinned-prefix tier ordering (`Main` locked at PAGE index 0, pinned TABs in `[0..pinned_count)`, pinned PAGEs in `[1..1+pinned_count)`, newly opened TABs inserted after the pinned prefix, and `reorder`/`reorder_tabs` allowing full within-tier permutation while blocking cross-tier drops); add `L1Card.pinned`/`L2Item.pinned`, accented pin glyphs, tier-clamped mouse drag ranges `(drag_lo, drag_hi)` in `StripState`, tier-scoped keyboard reorder in `events.rs`, and `TabBarEvent::{TogglePinWorkspace, SendWorkspaceToBack, TogglePinTab, SendTabToBack}` in `zenterm-two-layer-tabbar`
  - layer: L3
  - depends_on: [CHR-024, plt#PLT-020]
  - owned_paths: targets/chrome/crates/zenterm-workspace-model/src/, targets/chrome/crates/zenterm-two-layer-tabbar/src/, verify/gates/gate_chr_v184_tiered_tab_page_pin.sh
  - oracle: verify/gates/gate_chr_v184_tiered_tab_page_pin.sh
  - tier: T1
  - budget: loc<1200
  - est_loc: 460
  - estimate_basis: workspace-model layer1/layer2 pin+send_to_back+tier validation (~210) + tabbar snapshot/events/strip/l1/l2/paint tier drag & pin badges (~190) + unit tests & gate (~60)
  - capability: [two-layer-chrome]
  - canon: [C-ZT-V184-SPEC]
- [x] [CHR-026] AGY-Style Pane Pin, Per-PAGE Minimize/Restore Dock, Self-Maintained `#N` Grid IDs, Pinned-First Optimize & Right-Sidebar Call-for-Grid (`blueprints/V184_GRID_PIN_MINIMIZE_CALL_SPEC.md` §2.3, `DEC-20..DEC-22`): wire monotonic global `grid:num` auto-assignment & backfill, `set_block_pinned`, `minimize_block`, `restore_block`, `call_grid_to_active_page`, `list_all_grids`, same-tier pane drag-drop (`pinned <-> pinned`, `normal <-> normal`), and pinned-first non-minimized `LayoutControl::Optimize` in `zenterm-window-shell/src/state.rs`; render `#N` header badges, AGY-style `Pin` & `Minimize` header buttons, bottom `30 px` Minimized Panes Dock (`min-restore-<id>` / `min-close-<id>`), TAB/PAGE context-menu `Pin` & `Push to Back` entries, right-rail **`Optimize Grid Layout`** (`rail-optimize-layout`) and **`Call for Grid`** (`rail-call-grid`) opening a live `#N` summon drawer (`call-grid-overlay`) moving grids across PAGEs/TABs with zero PTY restart; verify all flows via headless GPUI closure suite (`v184_grid_pin_min_call.rs`)
  - layer: L3
  - depends_on: [CHR-025, plt#PLT-020]
  - owned_paths: targets/chrome/crates/zenterm-window-shell/src/, targets/chrome/tests/closure/tests/closure/v184_grid_pin_min_call.rs, targets/chrome/tests/closure/tests/closure/main.rs, verify/gates/gate_chr_v184_grid_pin_min_call.sh
  - oracle: verify/gates/gate_chr_v184_grid_pin_min_call.sh
  - tier: T1
  - budget: loc<2200
  - est_loc: 960
  - estimate_basis: window-shell state.rs grid_num/pin/minimize/restore/call_grid/optimize (~310) + pane.rs/render.rs/rail.rs/menu.rs/overlays.rs/icons.rs/view/mod.rs UI & Call-for-Grid drawer (~410) + headless GPUI closure tests v184_grid_pin_min_call.rs & gate (~240)
  - capability: [two-layer-chrome]
  - canon: [C-ZT-V184-SPEC]

## Decisions

- DECIDE dual_chrome_craft_geometry=34px_vibrancy_L1_plus_30px_connected_L2 because `34 px` aligns centered with macOS traffic lights while `30 px` keeps Layer-2 sub-tabs crisp and scannable (`64 px` total), delivering native macOS craft ("做漂亮点") without cramping terminal rows (`主体还是term`); else taller headers waste viewport and flat unstyled strips look cluttered.
- DECIDE visual_craft_golden_screenshots=blocking_gate_in_CHR004 because aesthetic quality regresses silently without visual checks, and headless GPUI golden renders across Dark/Light themes + overflow + split states make "做漂亮点" mechanically auditable; else polish degrades during fast refactors.
- DECIDE worktree_git_invocation=argv_only_strict_regex because worktree tab names come from user input and must never reach a shell interpreter (`DEC-02`); else spaces, `;`, or `../` in worktree names allow command or path injection.
- DECIDE settings_scope_1_1=env_plus_about (operator, 2026-12-06) because the operator wants Settings to manage only layered environment variables plus an About/author section in this revision; all other preferences stay in `settings.toml`; else a sprawling half-finished preferences UI.
- DECIDE env_layer_naming=TAB_is_L1_PAGE_is_L2 (operator, 2026-12-06) because the operator's vocabulary is TAB = first row (code: Workspace) and PAGE = second row (code: Tab); the Settings UI uses GLOBAL / TAB / PAGE while code keeps Workspace/Tab types; else the UI contradicts the operator's mental model.
- DECIDE author_contacts=build_time_env because the operator fills `packaging/author.env` once and the values are compiled in (`option_env!`, validated in `build.rs`), with no runtime config to tamper with; else contacts drift between builds.
- DECIDE settings_goldens=operator_session_only because golden renders open real windows and take focus on the operator's desktop; CHR-005's oracle is headless (view-model + GPUI test-platform tests), and its goldens are rendered and approved in the operator-scheduled MST-007 session; else gates fight the operator for the desktop.
- DECIDE v1_2_revision=minor_append (operator, 2026-12-06) because CHR-006/CHR-007 fix gaps without changing accepted contracts; CHR-001..005 stay `[x]` under non-regression.
- DECIDE ctrl_tab_exception=chrome (2026-12-06, `V12_FIXES_SPEC.md` §2) because the legacy encoding cannot distinguish `⌃⇥` from `⇥`, so the PTY loses nothing; every other Ctrl chord still reaches the terminal.
- DECIDE pane_nav=cmd_opt_arrows (2026-12-06, §2) because WaveTerm's `Ctrl+Shift+Arrows` breaks terminal supremacy and `⌘⌥Arrows` (iTerm2) is free next to Layer 1's `⌘⌥⇧←/→`.
- DECIDE pane_add_close=proportional_waveterm because the operator asked for automatic balancing ("自动配平"), hand-dragged sizes and WaveTerm-like add / remove; giving a new pane `1 / n` of its chain and sharing a closed pane's extent proportionally (WaveTerm's equal default weight and weight-proportional redistribution) keeps balanced rows balanced and hand-sized rows proportional; else halving on split / sibling-takes-all on close produce 50 / 25 / 12.5 % rows, and re-balancing on every change would undo manual resizes.
- DECIDE main_last_pane_close=close_tab because WaveTerm closes the tab when its last block closes and `Main` itself cannot close; routing `⌘W` on Main's last pane to the TAB close flow (with its confirmations) replaces a dead-end toast; else the shortcut silently does nothing.
- DECIDE divider_snap=chain_equalisers_plus_midpoint_8px_alt_off because "吸附到等分长宽" means the divider should land on the equal division of its row/column; `k / n` lines of the chain plus the split's own midpoint cover every equal layout, 8 px is two gutters, and `⌥` is the macOS convention for suspending snapping; else free dragging makes exact equal panes unreachable by hand.
- DECIDE page_main_pinned=true because the model invariant `reorder_tabs` keeps `Main` first (it is the workspace root tab); PAGE drag reorders the other PAGEs only; else dropping before `Main` breaks the L2 contract and restore order.
- DECIDE balance_shortcut=cmd_shift_e because `⌘=` / `⌘-` / `⌘0` are pane font zoom (TRM-007), `⌘⌥=` is the macOS accessibility zoom, the chrome grammar holds no `Ctrl` chord besides `⌃⇥` (CHR-004 collision proof) and pane chords may use `⌥` only for bare `⌘⌥`+arrow focus (CHR-006 layer grammar; `⌘⌥0` failed `zero_shortcut_collision`); `⇧⌘E` is free, sits next to `⌘E` (Files) and reads as "even out"; else the binding collides.
- DECIDE page_move_shortcut=cmd_shift_arrows because iTerm2 moves tabs with `⌘⇧←/→`, the terminal never receives `cmd-shift-left/right` (TRM-007 key table) and TAB already uses `⌘⌥⇧←/→`; else PAGE order has no keyboard path.
- DECIDE paste_merges=true because a paste usually adds a few variables to a layer that already has some; replacing the whole layer would silently delete the others; rows are still deleted one by one; else a paste of one line would wipe a layer.
- DECIDE paste_errors_skip_statement=true because a paste from `.zshrc` mixes exports with aliases and functions; blocking the whole import on one `$(…)` line would make the box useless for the common case; every skipped statement stays listed with its reason; else users would hand-edit pastes to get anything in.
- DECIDE paste_box_primary_rows_secondary=true (operator, 2026-12-06: "应该是粘贴一段bash…而不是现在一个个加") because text is how variables arrive; `+ Variable` stays for single edits and keeps CHR-007's accepted behaviour; else the accepted row editor would regress.
- DECIDE ui_state_file=data_dir_ui_state_json because rail and window bounds are machine-local state, not configuration: they must not land in `settings.toml` (which users edit and sync, and whose writes trigger config reloads) nor need a store schema migration (v1 schema, downgrade-safe); a small atomic JSON file written on change survives a crash; else a crash restarts with the rail open and the window centred.
- DECIDE theme_toggle_in_rail=true (operator, 2026-12-06: "黑白 style开关我没找到") because the rail is always visible next to the gear; one click pins the opposite of what is shown; System stays reachable from View ▸ Theme and Settings; else the switch stays hidden in a menu.
- DECIDE atomic_grid_single_frame=true (2026-12-07, `V14_ZT_AGENTIC_LAYOUT_SPEC.md` §2.3) because `HostRequest::OpenGrid` and `LayoutControl::Optimize` build the final bento tree in one state mutation and re-attach existing `BlockView` entities without respawning PTYs; else sequential splits flash 12 intermediate layouts and risk killing live agent turns.
- DECIDE security_switch_inline_double_confirm=true (2026-12-07, `V141_FIXES_AND_INJECT_SPEC.md` §2.3) because an inline warning confirmation inside Settings → Security requires an explicit second user click (`Confirm enable`, with `Cancel` and `Esc` aborting cleanly) before writing `term.allow_pty_inject = true`, while disabling takes 1 click; else an accidental click could enable local PTY input injection without informed consent.
- DECIDE workspace_model_limits_preserve_chr001=true (2026-12-12, `V170_EXTREME_SCALE_SPEC.md` §3.4) because accepted oracle `CHR-001` (`gate_chr_workspace_model.sh`) directly asserts legacy `MAX_WORKSPACES == 64` on `WorkspaceModel::load`; introducing `ModelLimits` (`scale_default() = 512 × 512`) wired by `ShellCore::open` from `Settings.scale` delivers `512 × 512` default capacity to every user while preserving 100% `CHR-001` non-regression.
- DECIDE tabbar_l1_l2_viewport_virtualization=true (2026-12-12, `V170_EXTREME_SCALE_SPEC.md` §3.4) because rendering GPUI `Div` trees and pulsing animations for `512` L1 workspaces and `512` L2 tabs every frame causes O(W + M) draw cost and `TextCache` thrashing; virtualizing both strips with left/right pixel spacers keeps per-frame chrome elements bounded at `<= 25` regardless of total tab count.
- DECIDE bounded_lru_mount_hibernation_pool=48_default (2026-12-12, `V170_EXTREME_SCALE_SPEC.md` §3.5) because mounting `all_specs()` across hundreds of tabs spawned thousands of threads and gigabytes of rings; mounting only active visible panes and evicting LRU hidden views above `max_mounted_panes` (`48` default) bounds memory/threads/FDs in O(1) while preserving SQLite rows and live `zenterm-jobd` shells cleanly across hibernation.
- DECIDE dense_canvas_virtualized_viewport_over_36=true (2026-12-12, `V170_EXTREME_SCALE_SPEC.md` §1.2 & §3.5) because drawing `206+` full pane + divider `Div` trees simultaneously in one frame triggers deep `Div::paint` / `BoundsTree` stalls and unreadable sub-pixel panes; switching automatically to a flat scrollable virtualized grid viewport above `max_visible_tiles` (`36` default) bounds per-frame rendered panes to `<= 24` and `Div` depth to `<= 10` while keeping normal `<= 36`-pane bento layouts bit-for-bit unchanged.
- DECIDE tabbar_rename_entity_input_handler=true (2026-12-14, `V171_RENAME_RESIZE_SPEC.md` §2.1) because `on_key_down`-only append-only editing broke CJK IME, cursor navigation, partial editing, clipboard paste, and focus return across macOS/Linux/Windows; implementing GPUI `EntityInputHandler` + full caret/selection `RenameBuffer` + shaped-line horizontal scroll + validation popover + `WindowShell` capture guard/focus return delivers native inline rename across all three OSes without leaving the tab bar.
- DECIDE linux_csd_perimeter_resize_overlay=true (2026-12-14, `V171_RENAME_RESIZE_SPEC.md` §2.2) because Linux GNOME Wayland (Mutter) and composited CSD windows strip native WM resize borders while `WindowBackgroundAppearance::Opaque` cannot rely on transparent shadow margins; mounting 8 `.occlude()` perimeter hit-zones calling `window.start_window_resize(edge)` with OS resize cursors (only when `Decorations::Client { tiling }` and unmaximized/non-fullscreen) plus a `6 px` top `WindowControlArea` inset on unmaximized Windows restores full 8-direction resizing on Linux and Windows with zero macOS/SSD visual regression.
- DECIDE tabbar_click_drag_requires_held_button_and_8px_horizontal=true (2026-12-19, `V180_ZENPI_SYNERGY_SPEC.md` §2) because conditional `drag_listener` mounting dropped same-frame `MouseUp` events on fast clicks and macOS Tap-to-Click, and omitting `ev.pressed_button == Some(MouseButton::Left)` on `MouseMove` with a `4 px` threshold caused single clicks to detach and drag tabs; unconditional element `MouseUp`, held-button checks on `MouseMove`, and an `8 px` horizontal-dominant threshold fix L1, L2, rename selection, and divider drags simultaneously.
- DECIDE zenterm_dual_bento_mode_freeform_plus_zenpi_preset=true (2026-12-19, `V180_ZENPI_SYNERGY_SPEC.md` §3.1) because `zenterm`'s freeform bento tree excels at ad-hoc splits while `zenpi`'s 5 named 3-column presets (`Project`/`Goal`/`Learn`/`Review`/`Session`) excel at structured agent workflows; exposing `PageViewMode` (`Freeform | Preset | Dashboard`) per page lets users switch modes with zero PTY restarts while preserving full freeform power.
- DECIDE headless_dashboard_suspends_vt_rendering=true (2026-12-19, `V180_ZENPI_SYNERGY_SPEC.md` §3.2) because operators running dozens of background agents want a calm overview ("不看 agent 渲染，只看大盘") without paying per-pane terminal paint cost; toggling `Dashboard` calls `set_visible(false)` on VT panes and renders either independent Bento Cards or a Sugiyama relation DAG with click-to-peek attach on demand.
