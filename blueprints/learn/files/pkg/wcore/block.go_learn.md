# pkg/wcore/block.go
- source_path: `pkg/wcore/block.go`
- source_hash: `3be1b8c01b45148d881d9cdcf918fc8256e569a89dfa00a6fd47c84f00c403b4`
- disposition: redesign_clean → plt:zenterm-store+chrome:zenterm-workspace-model
- depth: how

## What
Block creation/deletion against the object graph. `CreateBlock`/`CreateBlockWithTelemetry` insert a Block under a Tab (parent ORef `tab:<id>`), append it to `Tab.BlockIds`, and optionally seed blockfiles from `BlockDef.Files`; `CreateSubBlock` does the same under a parent Block (`SubBlockIds`). `DeleteBlock` recursively deletes sub-blocks, detaches from the parent, drops runtime info, optionally cascades upward (empty tab → delete tab → maybe close window), and publishes `blockclose`.
Dependencies: `wstore` (transactions), `filestore` (blockfile zone), `wps`, telemetry. Note that block creation does not touch layout: callers queue a layout insert separately. Risks: filestore writes happen outside the DB transaction; telemetry runs in goroutines.

## How
- Validation before any write: a BlockDef must exist and carry a non-empty `view` meta key — evidence: `pkg/wcore/block.go:81`
- Object insert + parent list append happen in one `WithTxRtn` transaction so the parent's child list and the child row never diverge — evidence: `pkg/wcore/block.go:134`, `pkg/wcore/block.go:147`
- Compensating cleanup: a deferred handler deletes the block row and its filestore zone if any later step (file seeding) fails — evidence: `pkg/wcore/block.go:68`, `pkg/wcore/block.go:73`
- Blocks form a tree via `ParentORef` (tab or block); deletion is post-order (sub-blocks first) and the leaf delete refuses a block that still has children — evidence: `pkg/wcore/block.go:165`, `pkg/wcore/block.go:207`
- Leaf delete returns the parent's remaining child count, which drives the optional upward cascade (`recursive` and parent is a tab with zero blocks → delete the tab, recursively) and an active-tab update to Electron — evidence: `pkg/wcore/block.go:180`, `pkg/wcore/block.go:191`
- Runtime info (in-memory per-ORef state) is cleared together with the row so ephemeral state does not leak across reused ids — evidence: `pkg/wcore/block.go:233`
- Close is announced as a `blockclose` event scoped to the block ORef after the DB change, so controllers (PTY etc.) tear down reactively — evidence: `pkg/wcore/block.go:193`, `pkg/wcore/block.go:240`

## Zenterm mapping
- `zenterm-store` preserves: transactional insert + parent-list append, `view` required in block meta, post-order delete with "refuse if children remain", runtime-state cleanup on delete, and `BlockClosed` emitted via `zenterm-wps` after commit.
- Zenterm moves blockfile cleanup into the same commit path (or a durable tombstone) rather than best-effort deferred deletion; the upward cascade (last block closes Layer-2 tab, last tab closes workspace only when unsaved) is owned by `zenterm-workspace-model` policy, not store code.
- Telemetry hooks are dropped (`DEC-03`).
