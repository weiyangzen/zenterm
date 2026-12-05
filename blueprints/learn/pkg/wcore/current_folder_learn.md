# pkg/wcore
- folder: `pkg/wcore`
- depth: why

## What
The domain coordinator ("wave core application coordinator") between the object store and the two front doors. It owns every multi-object lifecycle in the Client → Window → Workspace → Tab → (LayoutState, Block → SubBlock) graph and turns them into store writes plus events.
- `wcore.go`: startup bootstrap (`EnsureInitialData`, `InitMainServer`), client access, full-object update events, block-prefix lookup.
- `window.go`: window create/close/switch-workspace/focus-MRU and startup repair.
- `workspace.go`: workspace create/update/delete (saved vs scratch), list variants, tab create/delete/activate/reorder, palettes.
- `block.go`: block and sub-block create/delete with transactional parent-list maintenance and upward cascade.
- `layout.go`: layout action vocabulary, portable/starter layouts, pending-action queue on LayoutState.
- `badge.go`: transient in-memory attention badges.
- `workspace_test.go`: real-SQLite tests for the list-without-mutation contract.
Consumers: `pkg/service/*` (frontend HTTP services), `pkg/wshrpc/wshserver` (wsh/RPC), `pkg/jobcontroller`, `cmd/server`, and AI tools.

## How
- Package comment states the role: coordinate actions across storage, pubsub and RPC — evidence: `pkg/wcore/wcore.go:28`
- Single-object-plus-parent-list writes run inside a store transaction; multi-level cascades are sequences of such transactions — evidence: `pkg/wcore/block.go:134`, `pkg/wcore/workspace.go:137`
- Cascade chain: DeleteWorkspace → DeleteTab → DeleteBlock (post-order sub-blocks) with optional upward cascade back to tab/window — evidence: `pkg/wcore/workspace.go:139`, `pkg/wcore/workspace.go:314`, `pkg/wcore/block.go:187`
- Layout changes are never computed here, only queued as id-tagged actions on the tab's LayoutState — evidence: `pkg/wcore/layout.go:82`
- Events are published after writes (`blockclose`, `workspace:update`, `waveobj:update`) and Electron is notified via the eventbus — evidence: `pkg/wcore/block.go:247`, `pkg/wcore/workspace.go:150`, `pkg/wcore/window.go:163`
- Self-healing startup compensates for non-atomic cascades (window without workspace, workspace without tabs) — evidence: `pkg/wcore/window.go:171`

## Why
### One domain layer shared by two transports
- driver: the same operations (create block, close tab, switch workspace) are invoked both by the React frontend over HTTP services and by `wsh`/RPC handlers.
- alternatives: put lifecycle logic in each transport handler — worse because cascades and invariants (tab+LayoutState pairing, parent lists) would be duplicated and drift.
- tradeoff: an extra package layer and some thin pass-through wrappers in services.
- significance: dependency direction is transport → wcore → wstore/wps; inverting it (store calling transport) would create import cycles and make cascades transport-specific.
- level: I (likely because both `pkg/service/objectservice/objectservice.go:90` and `pkg/wshrpc/wshserver/wshserver.go:290` call into wcore for the same operations)

### Store stays dumb; lifecycle and side effects live in wcore
- driver: deleting a block must also clear runtime info, delete filestore zones, publish events, and possibly close tabs and windows.
- alternatives: SQL foreign keys/triggers in `wstore` — worse because objects are opaque JSON with id arrays, and side effects (PTY shutdown, events) are outside SQLite.
- tradeoff: correctness depends on all callers using wcore entry points; non-atomic sequences need repair at startup.
- significance: zenterm must keep exactly one cascade API per level; a bypass leaks controllers and orphan rows.
- level: I (likely because `wstore` exposes only generic per-object CRUD while all cascade code lives here, `pkg/wcore/block.go:198`)

### Layout ownership delegated to the UI via a queue
- driver: the tiling tree algorithms exist once, in the frontend layout model.
- alternatives: a Go tree implementation — worse because two tree writers would race over the same persisted JSON.
- tradeoff: eventual consistency and a need for orphan cleanup.
- significance: "one writer per tree" principle that zenterm keeps by giving the tree to `zenterm-layout`.
- level: I (likely because no Go code in this folder reads `RootNode`; only `PendingBackendActions` is appended, `pkg/wcore/layout.go:97`)

## Zenterm mapping
- Split by Occam: persistent invariants (transactional parent lists, tab+LayoutState 1:1, cascade API, ORef/version, update collection) go to `zenterm-store`/`zenterm-core`; user-facing policy (saved vs scratch Layer-1 workspaces, Layer-2 `Main`/`TermTab`/`GitWorktree` tabs, auto-naming, close-tab neighbor rule, badges) goes to `zenterm-workspace-model`; tree logic to `zenterm-layout`.
- Each cascade runs in one `0600` SQLite WAL transaction, removing the need for startup repair; native schema with no legacy migrations (`DEC-06`).
- Dropped: telemetry, wcloud, JWT keypair (auth is UDS + PEERCRED), AI block-prefix helper, Electron eventbus.
