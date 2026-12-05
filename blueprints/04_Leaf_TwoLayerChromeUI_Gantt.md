# 04_Leaf_TwoLayerChromeUI — Read-Only Gantt Projection

> **READ-ONLY PROJECTION** generated from `blueprints/04_Leaf_TwoLayerChromeUI_Blueprint.md` (`blueprint_id: chrome`, `sha256: 4708de0d8735336e`).
> Do not edit manually or parse back as authority (b3ehive Law 1).

- Items: **4** | Accepted `[x]`: **2** | Submitted `[_]`: **0** | Open `[ ]`: **2**

| Layer | Mark | ID | Title | Est / Budget | Depends On | Oracle |
|:---:|:---:|:---:|---|:---:|---|---|
| `L2` | `[x]` | `CHR-001` | Build `zenterm-workspace-model` (`#![forbid(unsafe_code)]`): `zenpi`-faithful two-layer workspace & sub-tab state engine backed by `zenterm-store` (`Layer-1` workspaces with canonicalized path identity, display alias, curated OKLCH accent token, `MAX_WORKSPACES = 64`, duplicate-folder select-existing, single-workspace close & last-workspace quit guard, atomic `0600` checkpoint; `Layer-2` tabs supporting `Main`, `TermTab`, and `GitWorktree` via argv-only `git worktree add/remove` with strict `^[A-Za-z0-9._-]{1,48}$` name validation and dirty-tree refusal per `DEC-04`) | `loc<3500` | `[top#MST-001, top#MST-002, plt#PLT-001, plt#PLT-007]` | `verify/gates/gate_chr_workspace_model.sh` |
| `L2` | `[x]` | `CHR-002` | Build `zenterm-two-layer-tabbar` (`#![forbid(unsafe_code)]`): high-craft `~64 px` (`34 px + 30 px`) dual-row Chrome top bar powered by `zenterm-view-api::DesignTokens` — Layer-1 frosted vibrancy workspace strip (macOS traffic-light safe insets, drag region, connected Chrome active-tab silhouette, OKLCH dot, `tabular-nums` `!N` badges, `120 ms` spring-eased drag-reorder, inline double-click rename, overflow scroll, `[+]` directory/SSH picker, `[×]` close) + Layer-2 connected `└` sub-tab/worktree strip (`⎇ branch` pill, live CWD chip, busy/error dot, `[+]` term tab & `[+wt]` worktree action, `[×]` close) + non-colliding `Cmd+Opt+*` (L1) vs `Cmd+*` (L2) shortcut router passing all plain `Ctrl+*` straight to terminal | `loc<4500` | `[CHR-001]` | `verify/gates/gate_chr_tabbar.sh` |
| `L3` | `[ ]` | `CHR-003` | Build `zenterm-window-shell` (`#![forbid(unsafe_code)]`): native GPUI desktop window shell (macOS vibrancy, OS menus, Retina DPI/fullscreen, Reduce Motion compliance), Wave binary tiling split-pane canvas driven by `zenterm-layout` (crisp `1.5 px` active-pane focus ring, `60%` dimmed inactive headers, smooth drag-to-split/swap drop overlay, `Cmd+M` zoom, ephemeral overlay, arbitrary `BlockViewFactory` slot mounting), and slim collapsible right term-first widget rail (`terminal`, `files`, optional `sysinfo`/`processes`, settings) | `loc<4500` | `[CHR-002]` | `verify/gates/gate_chr_window_shell.sh` |
| `L3` | `[ ]` | `CHR-004` | Two-Layer Chrome UI, Security & Visual Craft Closure Gate: deterministic suite using mock `BlockViewFactory` stubs verifying Layer-1 CRUD + duplicate-select + last-workspace guard, Layer-2 terminal & `git worktree` lifecycle + malicious worktree-name injection rejection + dirty-refuse-close, zero shortcut collision (`L1` vs `L2` vs terminal `Ctrl+*`), split/magnify/focus-stack invariance, `#![forbid(unsafe_code)]` check, AND automated **Dark + Light GPUI golden screenshot renders** across 1/4/12 workspaces, overflow, worktree pills, and macOS traffic-light insets | `loc<2500` | `[CHR-003]` | `verify/gates/gate_chr_closure.sh` |

```mermaid
flowchart LR
    CHR_001["CHR-001 [x]"]
    CHR_002["CHR-002 [x]"]
    CHR_003["CHR-003 [ ]"]
    CHR_004["CHR-004 [ ]"]
    CHR_001 --> CHR_002
    CHR_002 --> CHR_003
    CHR_003 --> CHR_004
```
