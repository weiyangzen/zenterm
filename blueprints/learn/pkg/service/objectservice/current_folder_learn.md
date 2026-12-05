# pkg/service/objectservice
- folder: `pkg/service/objectservice`
- depth: why

## What
Single file `objectservice.go` (registered as `object`): the generic object API behind the frontend object store — get one/many by ORef, create block in the active tab, recursive delete block, merge meta, whole-object update.

## How
- ORef strings parsed as `otype:oid` — evidence: `pkg/service/objectservice/objectservice.go:25`
- Block creation targets the caller's active tab from `UIContext` — evidence: `pkg/service/objectservice/objectservice.go:90`
- Whole-object update is existence-checked, then written with a version bump but no compare — evidence: `pkg/service/objectservice/objectservice.go:150`, `pkg/wstore/wstore_dbops.go:312`

## Why
### Generic otype-agnostic CRUD instead of per-type endpoints
- driver: the frontend object store (WOS) caches any object by ORef and writes it back uniformly.
- alternatives: typed per-object endpoints — worse in boilerplate; better in safety.
- tradeoff: tiny API surface, but the UI can overwrite server-owned fields (child id lists) wholesale.
- significance: zenterm must replace whole-object writes with field-scoped typed commands so the cascade invariants cannot be bypassed.
- level: I (likely because `UpdateObject` accepts any WaveObj and writes it after only an existence check, `pkg/service/objectservice/objectservice.go:157`)

### Meta merge as the extension point
- driver: views add their own settings without schema changes.
- alternatives: typed columns per setting — worse for velocity.
- tradeoff: loosely typed meta keys need central constants and validation.
- significance: block meta keys (`view`, `controller`, `file`, `connection`, `cwd`, etc.) are a contract zenterm preserves in `MetaMap`.
- level: I (likely because meta updates go through a merge helper, not object replacement, `pkg/service/objectservice/objectservice.go:129`)

## Zenterm mapping
- `zenterm-core` keeps ORef and `MetaMap` merge semantics; `zenterm-store` offers typed mutations with optional expected-version check; served via `zenterm-srv` over `0600` UDS + PEERCRED.
