# frontend/layout/lib/layoutModel.ts
- source_path: `frontend/layout/lib/layoutModel.ts`
- source_hash: `22f8e7cec61b5344a85d0860fa25e94a61f7ce951e7f6f75c89f77652365b7a0`
- disposition: port_p0 → plt:zenterm-layout
- depth: why

## What
`LayoutModel`, the stateful per-tab controller of the tiling layout. Holds the authoritative `treeState` plus jotai atoms for leafs, leaf order, computed per-node geometry, resize handles, pending (preview) action, ephemeral node, magnify state, and readiness. Entry points: `treeReducer` (dispatch), `updateTree` (balance + layout pass), backend sync (`initializeFromWaveObject`, `onBackendUpdate`, `processPendingBackendActions`, debounced `persistToBackend`), focus (`focusNode`, `switchNodeFocusInDirection`, `switchNodeFocusByBlockNum`, the private `focusedNodeIdStack`), magnify, ephemeral nodes, close, resize-handle drag, and per-leaf `NodeModel` creation. Side effects: writes the `layout` WOS object to wavesrv, calls `onNodeDelete` (block deletion) and FocusManager.

## How
- Single dispatch path: every mutation goes through `treeReducer`, then `updateTree`, publish a shallow copy to the atom, and debounce-persist — evidence: `frontend/layout/lib/layoutModel.ts:697`
- Persistence is debounced 100 ms and writes root, focus, magnify, leaf order and pending actions back to the `layout` object — evidence: `frontend/layout/lib/layoutModel.ts:581`
- Backend actions are applied at most once by tracking `actionid` in a set; actions without an id are dropped — evidence: `frontend/layout/lib/layoutModel.ts:395`
- Layout pass: children get rects proportional to `size / pixelToSizeRatio`, n-1 resize handles are placed between siblings, and each leaf gets a `treeKey` path used for reading order — evidence: `frontend/layout/lib/layoutModel.ts:833`
- Leaf order (Cmd+1..9 numbering) is leafs sorted by `treeKey`, i.e. depth-first visual order — evidence: `frontend/layout/lib/layoutModel.ts:1576`
- Focus stack (MRU): on any focus change, stale or duplicate ids are purged against the current leaf order; if focus was cleared (e.g. deletion) the next stack entry is popped, else the first leaf; the new focus is pushed to the front — evidence: `frontend/layout/lib/layoutModel.ts:908`
- Magnify geometry: the magnified leaf is re-transformed to a centered rect sized by the `window:magnifiedblocksize` setting; magnify is auto-cleared when only one leaf remains — evidence: `frontend/layout/lib/layoutModel.ts:798`
- Ephemeral node lives outside the tree in its own atom, rendered above everything (smaller when something is magnified); `addEphemeralNodeToLayout` promotes it by un-magnifying and inserting it normally — evidence: `frontend/layout/lib/layoutModel.ts:1338`
- Resize drag precomputes a context (start sizes, pixel ratio) per handle, rejects moves that would shrink either neighbour below 40 px, and stages the result as a pending action committed on release — evidence: `frontend/layout/lib/layoutModel.ts:1454`
- Directional focus walks a probe point from the current pane's center in 10 px steps until it enters another pane or exits the container, reporting which edge was hit — evidence: `frontend/layout/lib/layoutModel.ts:1183`

## Why
### MRU focus stack instead of a single focused id
- driver: closing the focused pane must return focus to the previously used pane, not an arbitrary neighbour.
- alternatives: fall back to the first leaf or the geometric neighbour — worse because after closing a temporary pane the user loses their working context.
- tradeoff: the stack is in-memory only (not persisted) and must be scrubbed of stale ids on every change.
- significance: zenterm's hot-CWD resolution (`focused term -> MRU term -> ...`) depends on this exact MRU ordering; `focused_node_id_stack` is a named invariant of PLT-004.
- level: V (`frontend/layout/lib/layoutModel.ts:910` comment: remove duplicates and stale entries from focus stack; `:923` comment: if no nodes are in the stack, use the top left node)

### Two-phase pending action for drag and resize
- driver: drag-hover and resize generate events at pointer rate; the user must see a preview without committing or persisting each step.
- alternatives: mutate on every event — worse because each step would rebalance, persist to wavesrv, and resize terminals mid-drag.
- tradeoff: a throttled pending-action atom (10 ms) plus a separate commit path; cancel requires explicit clear.
- significance: commit-on-release keeps persisted state and PTY resizes coarse-grained; any port must keep preview state separate from tree state.
- level: I (likely because resize stages a SetPendingAction and only `onResizeEnd` commits, `frontend/layout/lib/layoutModel.ts:1486`)

### Backend-originated actions as an idempotent queue in the persisted object
- driver: wavesrv (wsh commands, new-block RPCs) must change layout of a tab whose authoritative tree lives in the frontend.
- alternatives: backend edits the tree directly — worse because it would race with concurrent frontend edits and need the full balancing logic in Go.
- tradeoff: layout changes from the CLI are asynchronous and only applied when a frontend model for that tab is subscribed.
- significance: zenterm collapses this: the tree lives in `zenterm-srv`/core, so CLI and UI share one reducer and the queue disappears; actionid dedupe becomes unnecessary.
- level: I (likely because only the static tab subscribes, `frontend/layout/lib/layoutModelHooks.ts:28`, and dedupe uses `processedActionIds`)

### Ephemeral node outside the tree
- driver: transient panes (e.g. quick previews) should float over the layout without reflowing existing panes, and be promotable if the user keeps them.
- alternatives: insert as a normal leaf and delete later — worse because every open/close would reflow terminals and shift leaf numbering.
- tradeoff: special cases in focus, close, and layout passes (the code marks this with a TODO).
- significance: ephemeral promotion is a separate action from insert; zenterm keeps it so leaf indices stay stable while overlays come and go.
- level: V (`frontend/layout/lib/layoutModel.ts:212` doc: ephemeral node is not part of the layout tree and displays above all other nodes)

## Zenterm mapping
- `zenterm-layout::LayoutModel` (pure Rust) owns `LayoutState`, `focused_node_id_stack: Vec<NodeId>` with identical purge/pop/push rules, magnify (auto-clear at one leaf), ephemeral slot + promotion, pending action, min-size clamp, and probe-walk directional focus; geometry is computed per frame for GPUI, zero allocation on resize drag.
- Persistence moves to `zenterm-store` (0600 SQLite WAL) via `zenterm-srv`; there is no debounced WOS round trip and no pending-backend-action queue because CLI (`zt`) requests go through the same reducer over 0600 UDS + PEERCRED RPC.
- `zenterm-window-shell` renders the 1.5 px focus ring, dimmed inactive headers, Cmd+M zoom and ephemeral overlay from the model's per-pane view structs.
