# Verified Primary-Source Canon Facts — WaveTerm, `zenpi`, and Host Environment

> **Retrieved**: `2026-12-05` | All entries verified (`[V]`) directly from source files, GitHub API, and host probes.

## 1. Upstream WaveTerm (`wavetermdev/waveterm`)

- **Latest Upstream HEAD (`C-WAVETERM-UPSTREAM`)**: `2583a631b799234aa378f2ed9c3afbbf2b9558af` (`chore: bump package version to 0.14.6-beta.1`, `2026-12-05T06:44:08Z`), Apache-2.0, 22,795 stars.
- **Key Upstream Changes Since May 2026 Checkout (`021db67e`, 95 commits behind)**:
  - PR `#3627` / `#3628`: Removed Wave AI cloud provider (BYOK-only).
  - PR `#3636`: Temporarily disabled Windows build in CI.
  - Remaining commits are dependency/security bumps and v0.14.6 docs cleanup.
- **Root-Directory Collision Hazard on macOS APFS**: WaveTerm contains lowercase `docs/` (Docusaurus site) and root `README.md`. All Zenterm planning artifacts stay inside `blueprints/` (non-existent in upstream WaveTerm) to prevent APFS case-insensitive collisions.
- **Defect Explaining Requirement 1 (`C-WAVE-WIDGETS`, `C-WAVE-PREVIEW`, `C-WAVE-OSC`)**:
  - `pkg/wconfig/defaultconfig/widgets.json:13-23` defines `defwidget@files` with `"blockdef": { "meta": { "view": "preview", "file": "~" } }`.
  - `frontend/app/workspace/widgets.tsx:58-61` invokes `env.createBlock(widget.blockdef, widget.magnified)` verbatim without resolving the hot terminal's `cmd:cwd` or `connection`.
  - `frontend/app/view/preview/preview-model.tsx:380-386` defaults empty `meta.file` to `"~"` and never subscribes to active terminal focus/CWD changes.
  - By contrast, `frontend/app/store/keymodel.ts:361-375` ALREADY reads `focusedNode -> blockData.meta["cmd:cwd"]` and `blockData.meta.connection` when splitting a new terminal, and `frontend/app/view/term/osc-handlers.ts:221-282` already parses OSC 7 into `block.meta["cmd:cwd"]` + `rtInfo["shell:hascurcwd"] = true`, while lines `284-385` parse OSC 16162 (`A`/`C`/`M`/`D`/`I`/`R`) including CLI agent detection (`claude`, `opencode`).
- **Single-Row Tab Bottleneck Explaining Requirement 2 (`C-WAVE-TABBAR`, `C-WAVE-WS-SWITCH`, `C-WAVE-OBJ`)**:
  - `pkg/waveobj/wtype.go:147-196` already models `Window -> Workspace (TabIds, ActiveTabId) -> Tab (LayoutState, BlockIds) -> Block`.
  - However, `frontend/app/tab/workspaceswitcher.tsx:110-154` hides all workspaces inside a single dropdown popover, leaving only one horizontal Chrome-tab row (`frontend/app/tab/tabbar.tsx:600-675`) for the active workspace's tabs.
- **Existing Local WaveTerm Research Reference**: `/Users/mac/_from_50.14/weiyangzen/waveterm/Docs/researches/` contains a prior May 2026 research run (`73` groups, `021db67e`). Under `learn-cron-builder` rules, `LRN-001` locks a fresh `source_manifest.tsv` against pinned `2583a631` (`v0.14.6-beta.1`) with strict `what`/`how`/`why` depth checks and `transform` mapping contracts rather than blindly trusting stale May notes.

## 2. `zenpi` Two-Layer Tab Model (`C-ZENPI-WS`, `C-ZENPI-TUI`)

- **Repository Snapshot**: `/Users/mac/_from_50.14/Github/zenpi`, commit `833c508` (`fix(tui): layer-1 workspace close acts on one folder; closing the last quits`).
- **Layer-1 Workspace Invariants (`src/project_workspace.rs:14-199`, `src/tui.rs:3691-3770`, `3949`, `4080`, `10532-10631`)**:
  - Bounded capacity (`MAX_PROJECT_TABS = 64`), validated UTF-8 directory paths (`<= 4096` bytes), immutable `ProjectId` hashed from canonical directory path.
  - Opening an already-open folder via directory picker selects the existing Layer-1 workspace (`OpenOutcome::Selected`) instead of duplicating it.
  - Display alias rename (`rename_project_display`) never mutates the underlying folder or ID.
  - Attention badges (`!N`) aggregate pending attention across a workspace's sessions/tabs.
  - Closing a Layer-1 workspace acts on that single workspace; closing the last workspace quits cleanly (`833c508`).
  - Atomic checkpoint serialization (`from_json_bytes` validates all-or-nothing without creating directories).
- **Layer-2 Sub-Tab / Worktree Invariants (`src/tui.rs:3520-3749`, `10606-10789`)**:
  - Rendered directly below Layer 1 with a tree connector (`└ ...`).
  - Default `main` sub-tab stays at index `0` rooted at the Layer-1 workspace folder; additional sub-tabs support isolated `git worktree` checkouts (`.zenpi-worktrees/<name>` created via `add_worktree`, safely removed via `remove_worktree` on close) or in-place isolated tabs.
  - Independent reorder, rename, select, add `[+]`, and close `[-]` hit targets and persistence per Layer-1 workspace.

## 3. Host Environment & GitHub Org (`C-HOST-M1ULTRA`)

- **Host**: Apple M1 Ultra, 20 CPU cores, 64 GiB RAM, macOS `26.5.2` (Build `25F84`).
- **Toolchains**:
  - Rust: `/opt/homebrew/opt/rustup/bin/rustc 1.97.1` / `cargo 1.97.1` (default stable; `1.98.0` and `1.86.0` also present).
  - Go: `go1.26.5 darwin/arm64` (available for differential fixture generation against upstream WaveTerm).
  - Node / pnpm: `v26.5.1` / `pnpm 11.15.0`.
  - GitHub CLI: `/opt/homebrew/bin/gh` authenticated as `weiyangzen` (SSH protocol, scopes `repo`, `read:org`, `gist`).
  - Lean 4 (`elan`/`lean`/`lake`): **not installed** → `B3_FORMAL_VERIFIER=off` unless provisioned per `DEC-08`.
- **GitHub `@zenkit-labs` Org Status**: 15 existing repositories, **15/15 private**; `zenkit-labs/zenterm` does not exist yet (zero premature mutations made).
