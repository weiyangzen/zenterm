# pkg/waveobj
- folder: `pkg/waveobj`
- depth: why

## What
The dependency-light type package for WaveTerm's object model, imported by store, services, RPC, block controllers and codegen. Files: `waveobj.go` (ORef `otype:oid`, reserved keys, reflection registry, JSON (de)serialization), `wtype.go` (otype set and structs Client/Window/Workspace/Tab/LayoutState/Block/MainServer/Job, `WaveObjUpdate` envelope, `UIContext`), `metamap.go` (`MetaMapType` lenient getters, `[conn]` overrides, delete sentinel), `wtypemeta.go` (`MetaTSType` key catalogue, meta decl schema, `MergeMeta` patch rules), `metaconsts.go` (generated `MetaKey_*` constants), `ctxupdate.go` (context-scoped, tx-aware update collector), `objrtinfo.go` (non-persisted `ObjRTInfo`). Contains no SQL and no I/O.

## How
- Every persisted type obeys one structural contract (OID string, Version int, Meta map) checked at registration — evidence: `pkg/waveobj/waveobj.go:135`, `pkg/waveobj/waveobj.go:146`, `pkg/waveobj/waveobj.go:157`
- References between objects are typed strings `otype:<uuid>` validated against a closed set — evidence: `pkg/waveobj/waveobj.go:80`, `pkg/waveobj/wtype.go:37`
- Meta is an open map with namespaced keys (`cmd:*`, `term:*`, `display:*`...) and patch semantics defined in one function — evidence: `pkg/waveobj/wtypemeta.go:184`
- Key constants are generated from the typed catalogue to keep Go, TS and docs in sync — evidence: `pkg/waveobj/metaconsts.go:4`, `cmd/generatego/main-generatego.go:60`
- Change propagation is modeled as data (`WaveObjUpdate`) collected per request, independent of transport — evidence: `pkg/waveobj/wtype.go:50`, `pkg/waveobj/ctxupdate.go:32`
- Volatile runtime state is kept in a separate struct from persisted meta — evidence: `pkg/waveobj/objrtinfo.go:6`

## Why
### A types-only package below the store
- driver: types, ORefs and meta rules are needed by RPC codegen (`tsgen`, `generatego`), `wsh`, and controllers that must not link the SQLite store.
- alternatives: define types inside `wstore` — worse because `wsh` and codegen would drag in SQL drivers and the global DB.
- tradeoff: registration (needed for decoding) must be triggered from elsewhere (`wstore` init), an import side effect.
- significance: the dependency direction is `waveobj ← wstore ← wcore ← service`; zenterm mirrors it as `zenterm-core` (no I/O, `forbid(unsafe)`) ← `zenterm-store` ← `zenterm-srv`, so `zenterm-sh` and leaves can depend on core types without SQLite.
- level: I (likely because `wstore` is the one that calls `RegisterType`, `pkg/wstore/wstore.go:15`, while `waveobj` imports only util packages, `pkg/waveobj/waveobj.go:16`)

### Open meta map plus typed catalogue rather than fixed struct fields
- driver: blocks of many view kinds need per-view settings, and users/CLI can set arbitrary keys (`wsh setmeta`) without schema migrations.
- alternatives: a typed column per setting — worse because every new terminal/editor option would need a DB migration and RPC change.
- tradeoff: values are untyped JSON with lenient readers, so typos and wrong types fail silently; the catalogue (`MetaTSType`) is advisory.
- significance: zenterm keeps the open map for forward compatibility but validates the known subset on write; meta key spellings are part of the fixture contract.
- level: I (likely because getters fall back to defaults on type mismatch, `pkg/waveobj/metamap.go:12`, and the typed struct exists "for typescript typing", `pkg/waveobj/wtypemeta.go:12`)

### Updates collected per request instead of emitted at write time
- driver: a service call touches several objects inside nested transactions; subscribers must see only committed, deduplicated final states.
- alternatives: publish inside `DBUpdate` — worse because rolled-back writes would leak and one call could flood N intermediate events per object.
- tradeoff: callers must remember to wrap the context and forward the result; forgetting means silent missing UI updates.
- significance: the "publish after commit, once per object" invariant must carry into `zenterm-store` change sets.
- level: I (likely because frames are merged on commit and dropped on rollback, `pkg/waveobj/ctxupdate.go:106`, `pkg/waveobj/ctxupdate.go:124`)

## Zenterm mapping
- `zenterm-core` absorbs the whole folder as native Rust: `EntityRef`/`EntityKind`, `Entity` trait (id/version/meta), `MetaMap` + `merge`, meta key consts, `Change`/`ChangeSet`, `RuntimeInfo`.
- Redesigned entities: Layer-1 `Workspace` (root_path, connection, display_alias, accent, order) and Layer-2 `Tab` (kind Main/TermTab/GitWorktree, worktree_root, branch); typed `LayoutState` tree with focus MRU stack.
- Dropped: reflection registry, TS codegen, MainServer/JWT, tsunami/builder/waveai/vdom meta and rtinfo fields.
