# pkg/waveobj/wtype.go
- source_path: `pkg/waveobj/wtype.go`
- source_hash: `06d8221099d8e3cf60daeb551108ee67b5cad7f0f6d9cda6c0ac86422f22a9fb`
- disposition: redesign_clean → plt:zenterm-core
- depth: why

## What
The persisted domain model. Declares the closed otype set (`client`, `window`, `workspace`, `tab`, `layout`, `block`, `mainserver`, `job`, plus non-persisted `temp`/`builder`), the update envelope `WaveObjUpdate` (`update`/`delete` + otype + oid + full object), `UIContext` (window id + active tab id sent with service calls), and the structs: `Client` (singleton, window list), `Window` (position/size/focus, points at one workspace), `Workspace` (name/icon/color, ordered tab ids, active tab), `Tab` (name, layout-state oid, block ids), `LayoutState` (opaque frontend tree + focus/magnify + leaf order + pending backend actions), `Block` (parent ORef, runtime opts, meta, sub-blocks, optional job id), `MainServer` (JWT keypair), `Job` (durable process record). `AllWaveObjTypes` is the registration list consumed by `wstore`. Pure types; the containment hierarchy is Client → Window → Workspace → Tab → {LayoutState, Block*} with Block → sub-Blocks and Block ↔ Job.

## How
- Every object carries `oid`, `version`, `meta`; containment is expressed as ordered id arrays on the parent (`windowids`, `tabids`, `blockids`, `subblockids`), not as foreign keys on the child — evidence: `pkg/waveobj/wtype.go:134`, `pkg/waveobj/wtype.go:180`, `pkg/waveobj/wtype.go:194`
- Blocks additionally carry a back-pointer `parentoref` (`tab:<id>` or `block:<id>`) so the owning tab can be found by walking up — evidence: `pkg/waveobj/wtype.go:288`, `pkg/wstore/wstore_dbops.go:380`
- Tab references its LayoutState by oid string; LayoutState stores the tree as untyped `rootnode` (schema owned by the frontend layout engine) — evidence: `pkg/waveobj/wtype.go:193`, `pkg/waveobj/wtype.go:231`
- Backend-initiated layout changes are queued as `LayoutActionData` (insert/remove/focus/magnify/ephemeral, target block + position) in `pendingbackendactions` for the frontend to apply — evidence: `pkg/waveobj/wtype.go:210`, `pkg/waveobj/wtype.go:235`, `pkg/wcore/layout.go:94`
- Update envelope always ships the whole object; delete ships no object; decoding validates presence and type of each envelope field — evidence: `pkg/waveobj/wtype.go:62`, `pkg/waveobj/wtype.go:96`
- Job separates process identity/lifecycle (`jobmanagerstatus` init/running/done, exit code XOR signal) from the block that renders it — evidence: `pkg/waveobj/wtype.go:331`, `pkg/waveobj/wtype.go:342`
- `builder` is a valid otype but never persisted, and it is absent from the registration list — evidence: `pkg/waveobj/wtype.go:34`, `pkg/waveobj/wtype.go:357`

## Why
### Window (UI placement) is separate from Workspace (content)
- driver: a workspace must survive its window closing and be re-openable in any window; window geometry is device/session state, workspace is user data.
- alternatives: one Window object owning tabs directly — worse because closing a window would destroy or orphan its tabs and "switch workspace in this window" would require moving every tab.
- tradeoff: an extra indirection and a 1:1 window↔workspace invariant that services must maintain manually (no DB constraint).
- significance: this is the seam zenterm's Layer-1 sits on: a Layer-1 workspace is content addressed independently of the native window showing it.
- level: V (`pkg/waveobj/wtype.go:146` comment: window "stores the ui-context of the window, points to a workspace containing the actual data")

### Parent-owned ordered id arrays instead of relational child tables
- driver: tab order and block order are user-visible orderings and must round-trip exactly; the store is a JSON document store (one table per otype, `oid/version/data`).
- alternatives: `tab.workspace_id` + `position` column — worse in a JSON-blob schema because every reorder would rewrite N rows and ordering would need a separate index.
- tradeoff: referential integrity is not enforced; dangling ids and orphans are possible and must be cleaned by `wcore`; reverse lookups need JSON scans (`json_each` over `tabids`).
- significance: zenterm must preserve ordered children semantics but can enforce integrity with real FKs in a native schema; whoever changes it must keep reorder as a single atomic write.
- level: I (likely because the store models each object as an opaque JSON document, see `db/migrations-wstore/000001_init.up.sql:1`, so ordering naturally lives in the parent document)

### LayoutState is its own object with an opaque tree and a backend action queue
- driver: the split tree is edited at high frequency by the frontend layout engine; the backend only needs to request changes (new block, focus, magnify), not understand the tree.
- alternatives: backend-owned typed layout tree mutated via RPC — worse for upstream because layout logic lived in TS and would be duplicated in Go.
- tradeoff: the backend cannot validate or query layout; actions are eventually applied by whichever frontend picks them up, and version bumps on Tab are avoided when only layout changes.
- significance: zenterm has no JS frontend, so `zenterm-layout` owns a typed tree in Rust and backend actions become direct calls — but the separate-object boundary (layout versioned apart from tab) and the `focused`/`magnified`/`leaforder` fields should be kept.
- level: I (likely because `rootnode` is typed `any` and actions are queued in `pendingbackendactions` for the FE, `pkg/waveobj/wtype.go:231`, `pkg/waveobj/wtype.go:235`)

### Block decoupled from the process via Job
- driver: durable sessions must outlive the block view and the app restart; a block should be able to attach to an existing process.
- alternatives: process fields directly on Block — worse because closing/re-creating a block would kill or lose the session, and orphan detection needs a record independent of UI.
- tradeoff: two objects to keep consistent (`block.jobid` ↔ `job.attachedblockid`), plus `terminateonreconnect` orphan handling.
- significance: maps to `zenterm-durable-job`; Job record must stay independent of Block lifecycle.
- level: V (`pkg/waveobj/wtype.go:294` comment: "if set, the block will render this jobid's pty output"; `pkg/waveobj/wtype.go:327` reconnect comment)

### Full-object update envelopes instead of diffs
- driver: simplicity of client caches: replace object if `version` is newer, else ignore.
- alternatives: JSON patch deltas — worse because lost/out-of-order deltas corrupt client state without a resync protocol.
- tradeoff: bandwidth grows with object size (layout trees, long id lists) on every change.
- significance: together with the monotonic server version, gives idempotent, order-tolerant replication to any number of views.
- level: I (likely because the frontend drops updates whose version is not greater than the cached one, `frontend/app/store/wos.ts:272`)

## Zenterm mapping
- `zenterm-core` preserves: closed `EntityKind` set (Window, Workspace, Tab, LayoutState, Block, Job; Client as app singleton), UUID ids, `version` per entity, `MetaMap`, `parent` back-pointer, ordered child lists, Block↔Job decoupling, full-object change events.
- Redesign (`PLT-002`): `Workspace` gains Layer-1 `root_path`/`connection`/`display_alias`/`accent`/`order`; `Tab` gains Layer-2 `kind` (`Main`/`TermTab`/`GitWorktree`) + `worktree_root`/`branch`; `LayoutState.root` becomes a typed `zenterm-layout` tree with `focused_node_id_stack` (MRU) instead of single `focusednodeid`.
- Drop `MainServer` JWT keypair (no HTTP/WS auth needed with `0600` UDS + PEERCRED), `Stickers`, `builder`/`temp`, `TosAgreed`/`HasOldHistory`/`InstallId`.
