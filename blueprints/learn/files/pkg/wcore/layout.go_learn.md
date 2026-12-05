# pkg/wcore/layout.go
- source_path: `pkg/wcore/layout.go`
- source_hash: `ee5d21e0cac2b4286c37f24432fabeb71f39358884f750723043c8ecfc9dbacf`
- disposition: redesign_clean → plt:zenterm-store+chrome:zenterm-workspace-model
- depth: why

## What
Backend side of the tiling layout. Defines the layout action vocabulary (`insert`, `insertatindex`, `delete`, `clear`, `replace`, `splithorizontal`, `splitvertical`, `cleanuporphaned`), the `PortableLayout` format (list of `{indexarr, size, blockdef, focused}`), two built-in layouts (starter: term + sysinfo + web + preview; new tab: one focused term with `controller=shell`), and the queueing API: `QueueLayoutAction` appends actions to `LayoutState.PendingBackendActions`, `QueueLayoutActionForTab` resolves the tab's LayoutState id, `ApplyPortableLayout` creates blocks and queues `clear` + `insertatindex` actions, `BootstrapStarterLayout` applies the starter layout to the first window's active tab (called after ToS).
The backend never computes the tree: the frontend layout model consumes the pending queue, mutates `rootnode`, and persists back. Risks: queue growth if no frontend is attached; actions are applied asynchronously, so blocks exist in the DB before they appear in the tree (hence `cleanuporphaned`).

## How
- Actions are addressed by stable ids; any action without one gets a fresh UUID at enqueue time — evidence: `pkg/wcore/layout.go:88`
- Queue is an append-only list stored on the LayoutState object itself, persisted via a normal versioned object update, so it reaches the UI through the standard waveobj update channel — evidence: `pkg/wcore/layout.go:94`, `pkg/wcore/layout.go:100`
- Consumer is at-most-once per action id: the frontend clears its pending copy, drops id-less actions, skips ids it has already processed, then re-persists the tree — evidence: `frontend/layout/lib/layoutModel.ts:392`, `frontend/layout/lib/layoutModel.ts:396`, `frontend/layout/lib/layoutModel.ts:399`
- Portable layout = "clear, then insert each block at a tree index path", with optional node size and one focused leaf; blocks are created first so the actions only reference existing ids — evidence: `pkg/wcore/layout.go:118`, `pkg/wcore/layout.go:122`, `pkg/wcore/layout.go:127`
- New-tab default is exactly one focused shell terminal; starter layout is richer and applied once, after onboarding — evidence: `pkg/wcore/layout.go:63`, `pkg/wcore/layout.go:35`, `pkg/wcore/layout.go:144`
- Tab → LayoutState is a 1:1 indirection by id (`Tab.LayoutState`) — evidence: `pkg/wcore/layout.go:79`

## Why
### Backend queues intent; the frontend owns the tree
- driver: the split tree geometry (sizes, focus, magnify, leaf order) lives in the TypeScript layout model; backend callers (wsh `createblock`, portable layouts, cleanup) need to place blocks without re-implementing tree logic in Go.
- alternatives: backend mutates `rootnode` directly — worse because two writers (Go and TS) would race on the same JSON tree and the Go side would need a full copy of the tree algorithms.
- tradeoff: single tree implementation and simple Go code, at the cost of eventual consistency (block exists before it is placed) and a dependency on a live frontend to drain the queue.
- significance: establishes "one writer per tree"; if the backend started editing the tree, concurrent persist from the UI would silently overwrite it.
- level: I (likely because no Go code reads or writes `RootNode`, while the TS model alone applies actions: `frontend/layout/lib/layoutModel.ts:387`)

### Action ids for idempotent, replay-safe delivery
- driver: the queue travels through object updates that can be re-delivered (reconnect, reload, multiple subscribers).
- alternatives: rely on clearing the queue after read — worse because the clear is itself an async persist, so a re-read before it lands would re-apply inserts and duplicate blocks.
- tradeoff: the consumer must remember processed ids (memory per session) in exchange for at-most-once application.
- significance: any zenterm action log must be keyed by id so deterministic replay (`LRN-006` layout fixtures) does not double-apply.
- level: I (likely because the frontend explicitly dedupes on `actionid` and warns on missing ids: `frontend/layout/lib/layoutModel.ts:396`)

### Portable layout as data (index paths + BlockDefs)
- driver: templates (starter layout, new-tab layout) must be expressible without a live tree.
- alternatives: serialize a full tree snapshot — worse because it embeds node ids and block ids that must be fresh per tab.
- tradeoff: index paths are compact and id-free but depend on insert order semantics of `insertatindex`.
- significance: makes layouts reproducible templates; changing index semantics breaks every stored template.
- level: I (likely because `ApplyPortableLayout` creates fresh blocks and maps each entry to an `insertatindex` action, `pkg/wcore/layout.go:116`)

### Starter layout deferred until after onboarding
- driver: first launch shows an onboarding/ToS modal; blocks (shell, web) should not start before consent.
- alternatives: apply the starter layout at workspace creation — worse because shells and network widgets would spawn behind a modal.
- tradeoff: the first tab is briefly empty and requires a second bootstrap step.
- significance: startup sequencing ties layout to consent; zenterm drops this coupling.
- level: V (`pkg/wcore/workspace.go:251` "No need to apply an initial layout for the initial launch, since the starter layout will get applied after onboarding modal dismissal")

## Zenterm mapping
- `zenterm-layout` (pure Rust binary split tree) becomes the single in-process tree owner; `zenterm-store` persists `LayoutState` (`root`, `focused_node_id_stack`, magnified node, leaf order). The pending-action queue survives only as an in-process typed command channel with action ids for deterministic replay — no JSON queue round-trip through the DB.
- Preserve the action vocabulary (insert, insert-at-index-path, remove, clear, replace, split H/V, cleanup-orphaned) and "new Layer-2 tab = one focused shell term inheriting hot CWD".
- Redesign: starter layout is one terminal in the Layer-1 workspace `root_path` (no sysinfo/web widgets, no ToS gating; `web` view is dropped with the zero-JS mandate).
