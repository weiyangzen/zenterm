# pkg/service/objectservice/objectservice.go
- source_path: `pkg/service/objectservice/objectservice.go`
- source_hash: `9276ced58af5148996f675d9c1c29282d41cd4dc03f4f6f8d61e613849d57aba`
- disposition: redesign_clean → plt:zenterm-srv
- depth: how

## What
Generic object CRUD exposed to the frontend: `GetObject` / `GetObjects` by ORef string, `CreateBlock` (in the caller's active tab from `UIContext`), `DeleteBlock` (recursive cascade), `UpdateObjectMeta` (merge meta into any object), `UpdateObject` (overwrite a whole object, optionally returning updates; publishes `workspace:update` when a named workspace is saved).
This is the main write path of the frontend object store (WOS). Risks: `UpdateObject` accepts a complete client-supplied object for any otype, so the UI can overwrite server-maintained fields (child id lists, layout ids) wholesale; there is no version compare.

## How
- ORef strings are parsed locally as exactly two colon-separated fields `otype:oid` — evidence: `pkg/service/objectservice/objectservice.go:25`
- Block creation requires an active tab in the caller's UI context; the block lands in that tab — evidence: `pkg/service/objectservice/objectservice.go:83`, `pkg/service/objectservice/objectservice.go:90`
- UI-initiated block delete always uses the recursive cascade (empty tab closes, possibly the window) — evidence: `pkg/service/objectservice/objectservice.go:108`
- Meta updates are merges through the store helper (not overwrites) — evidence: `pkg/service/objectservice/objectservice.go:129`
- Whole-object update requires the object to already exist (no upsert), then writes it; the store bumps `version` but does not compare it — evidence: `pkg/service/objectservice/objectservice.go:150`, `pkg/service/objectservice/objectservice.go:157`, `pkg/wstore/wstore_dbops.go:312`
- Workspace rename side effect: saving a named workspace triggers a workspace-list refresh event — evidence: `pkg/service/objectservice/objectservice.go:161`
- Every mutating call runs with an updates-collecting context and returns the delta — evidence: `pkg/service/objectservice/objectservice.go:88`, `pkg/service/objectservice/objectservice.go:133`

## Zenterm mapping
- `zenterm-store` keeps ORef (`otype:oid`), meta-merge semantics, existence-checked updates, and "return produced updates"; it hardens whole-object writes into field-scoped typed commands (no client can rewrite `tab_ids`/`block_ids`) with optional expected-version compare.
- Served by `zenterm-srv` over typed `zenterm-rpc` (`0600` UDS + PEERCRED), replacing HTTP reflection dispatch.
