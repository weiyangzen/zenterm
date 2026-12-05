# pkg/wcore/workspace.go
- source_path: `pkg/wcore/workspace.go`
- source_hash: `b3d48ed87f7025408d4bc1fa1ba52a58e75fe79d62fcc9f496e027503adaa8fd`
- disposition: redesign_clean → plt:zenterm-store+chrome:zenterm-workspace-model
- depth: why

## What
Workspace and tab lifecycle. Workspace: `CreateWorkspace` (insert, create first tab, publish `workspace:update`, then apply name/icon/color), `UpdateWorkspace` (explicit values or defaults: "New Workspace (<oid5>)", first icon, color by count modulo the 7-color palette), `DeleteWorkspace` (refuses saved non-empty workspaces unless forced, deletes all tabs, returns an unclaimed workspace for the window or closes the window), `ListWorkspaces` (saved only) / `ListAllWorkspaces` (incl. scratch), `SetIcon/SetColor/SetName`. Tab: `CreateTab` (auto name `T<max+1>`, LayoutState created with it, optional activate, new-tab layout + tab background preset), `DeleteTab` (delete blocks, pick a neighbor as active, delete Tab + LayoutState, optionally close the window), `SetActiveTab`, `UpdateWorkspaceTabIds` (reorder), `SendActiveTabUpdate` (to Electron).
Data model: Workspace{TabIds, ActiveTabId, Name, Icon, Color}; Tab{BlockIds, LayoutState, Meta}. Risks: several writes ignore errors (`DBInsert`/`DBUpdate` return values dropped) and multi-object operations are not in one transaction.

## How
- Saved vs scratch is derived, not stored: a workspace is "saved" iff Name, Icon and Color are all non-empty; listing never backfills defaults — evidence: `pkg/wcore/workspace.go:386`, `pkg/wcore/workspace.go:427`
- Delete guard: a named workspace with tabs survives a non-forced delete; empty or unnamed ones are deleted — evidence: `pkg/wcore/workspace.go:117`, `pkg/wcore/workspace.go:132`
- Cascade order is workspace → each tab → each block (via `DeleteTab` → `DeleteBlock`), then the workspace row; after deletion the window is handed an unclaimed workspace (preferring one after the deleted one in list order) or closed — evidence: `pkg/wcore/workspace.go:137`, `pkg/wcore/workspace.go:156`, `pkg/wcore/workspace.go:176`
- Tab and its LayoutState are created together with a pre-allocated layout id, and deleted together — evidence: `pkg/wcore/workspace.go:275`, `pkg/wcore/workspace.go:335`
- Active tab after closing the active one = left neighbor (clamped), else empty; empty + recursive closes the window — evidence: `pkg/wcore/workspace.go:325`, `pkg/wcore/workspace.go:339`
- Auto tab names scan existing `T<N>` names (positive N only) and use max+1, so names are never reused while gaps exist — evidence: `pkg/wcore/workspace.go:200`, `pkg/wcore/workspace.go:204`
- Default color cycles the palette by the current saved-workspace count — evidence: `pkg/wcore/workspace.go:108`
- New non-initial tabs get the one-term layout and the configured tab background meta key — evidence: `pkg/wcore/workspace.go:252`, `pkg/wcore/workspace.go:260`

## Why
### Scratch workspaces by convention (unsaved = blank name/icon/color)
- driver: every new window needs a workspace, but users should not accumulate a list entry per window they ever opened.
- alternatives: an explicit `saved` boolean column — worse only marginally; it would need a migration, while the blank-field convention reuses existing fields.
- tradeoff: zero schema cost, but any code path that fills defaults silently "saves" a scratch workspace and defeats GC (the reason the comment forbids backfill).
- significance: listing functions must be pure reads; CLI tooling needs the inclusive variant or live tabs become invisible.
- level: V (`pkg/wcore/workspace.go:386` "Excluding unsaved workspaces here is that same intentional lifecycle ... do not backfill or persist defaults into them")

### Explicit application-level cascade instead of DB foreign keys
- driver: objects are JSON blobs in per-type tables with id lists inside parents; deleting a block must also stop controllers, drop runtime info and emit events.
- alternatives: SQL `ON DELETE CASCADE` — worse because side effects (controller shutdown, `blockclose` events, filestore zones) cannot be triggered from SQLite rows holding opaque JSON.
- tradeoff: full control of side effects, but correctness depends on every caller using the cascade functions, and partial failures can orphan rows.
- significance: zenterm must keep a single cascade entry point per level; a direct row delete would leak PTYs.
- level: I (likely because parent/child links live in JSON arrays (`TabIds`, `BlockIds`) that SQL cannot reference, `pkg/wcore/workspace.go:286`)

### Tab owns exactly one LayoutState, created and destroyed with it
- driver: layout JSON changes at high frequency (resize, focus) while tab metadata changes rarely.
- alternatives: embed the layout inside the Tab object — worse because every resize would bump the Tab version and rebroadcast the tab and its block list.
- tradeoff: one extra object and an id indirection.
- significance: separates hot layout writes from cold tab writes; zenterm keeps a separate `layout_state` row.
- level: I (likely because the frontend persists layout on a 100 ms debounce, `frontend/layout/lib/layoutModel.ts:581`)

### Close-active-tab selects the left neighbor
- driver: predictable browser-like behavior when closing tabs.
- alternatives: MRU tab history — better UX but needs extra persisted state.
- tradeoff: simple and stateless, but ignores recency.
- significance: user-visible invariant that fixtures should pin.
- level: I (likely because the clamp `max(0, min(idx-1, len-1))` is the minimal stateless rule, `pkg/wcore/workspace.go:325`)

## Zenterm mapping
- `zenterm-store` replaces the blank-field convention with a native Layer-1 `Workspace` schema (`root_path`, `connection`, `display_alias`, `accent`, `order`, explicit saved/scratch flag) and Layer-2 `Tab` with kind `Main`/`TermTab`/`GitWorktree` + `worktree_root`/`branch`; no legacy migrations (`DEC-06`).
- Preserve: cascade workspace → tab → layout → block through one API in a single WAL transaction, tab+LayoutState 1:1 lifecycle, left-neighbor active tab on close (optionally upgraded to MRU), `T<max+1>`-style auto naming, pure listing reads.
- `zenterm-workspace-model` owns policy (guarded delete of saved workspaces, dirty-worktree deletion refusal, worktree name regex `^[A-Za-z0-9._-]{1,48}$`); OKLCH accent palette replaces the hex list; Electron active-tab events become GPUI calls.
