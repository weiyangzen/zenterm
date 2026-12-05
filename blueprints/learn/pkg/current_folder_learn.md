# pkg
- folder: `pkg`
- depth: why
- scope: 47 Go packages forming the WaveTerm backend (`wavesrv`) and the shared half of `wsh`; this note covers the package decomposition and dependency direction, not individual files.

## What
`pkg/` is a flat set of single-purpose Go packages, wired together only by `cmd/server/main-server.go` (and `cmd/wsh`). Grouped by role:
- **Object model + persistence**: `waveobj` (types, ORef, meta), `wstore` (SQLite object store, txn helpers), `filestore` (block-file store with part/circular files and a write cache), `util/dbutil`, `util/migrateutil`. Two separate SQLite files, both WAL.
- **Domain orchestration**: `wcore` (create/delete cascades for window/workspace/tab/block, layout action queueing, badges, initial data), `service/*` (reflection-dispatched HTTP "service" facade over `wcore`/`wstore` for the frontend).
- **Messaging**: `wps` (scoped pub/sub broker), `wshrpc` (typed RPC command surface + `wshserver` impl), `wshutil` (router, framing, proxy), `eventbus`, `streamclient`, `baseds`, `ijson`.
- **Runtime/controllers**: `blockcontroller`, `shellexec`, `jobcontroller`/`jobmanager`, `blocklogger`, `remote/*` + `genconn` + `wsl`/`wslconn` (connections), `userinput`.
- **Config/secrets/platform**: `wconfig`, `secretstore`, `authkey`, `wavejwt`, `wavebase` (dirs, lock, platform), `panichandler`, `web` (HTTP/WS/Unix listeners).
- **Small utilities**: `utilds`, `trimquotes`, `suggestion`, `util/*`.
- **Dropped by zenterm (DEC-03)**: `aiusechat`, `waveapp*`, `vdom`, `tsunamiutil`, `telemetry`, `wcloud`, `buildercontroller`, `faviconcache`, `tsgen`/`gogen`/`schema` codegen.

## How
- Dependency direction is leaf-to-root: `waveobj` imports only `util/utilfn`, so every other layer can depend on the object model without cycles — evidence: `pkg/waveobj/waveobj.go:123` (type registry lives in the bottom package; `RegisterType`)
- `wstore` sits directly above `waveobj` and owns its own global SQLite handle opened in WAL mode with a 5 s busy timeout — evidence: `pkg/wstore/wstore_dbsetup.go:51`
- `filestore` is a second, independent SQLite database with the same WAL/busy-timeout settings, kept apart from object rows so bulk terminal output does not contend with small object writes — evidence: `pkg/filestore/blockstore_dbsetup.go:67`
- The only upward edge from persistence is a cascade: deleting a block object in `wstore` asynchronously deletes its file zone in `filestore` — evidence: `pkg/wstore/wstore_dbops.go:293`
- `wcore` composes `wstore` transactions with `filestore` and `wps` publishing; e.g. block creation runs inside a `wstore` txn and seeds block files afterward — evidence: `pkg/wcore/block.go:42`, `pkg/wcore/block.go:93`
- Object change notifications flow `wcore` -> `wps.Broker` -> router, never `wstore` -> UI directly — evidence: `pkg/wcore/wcore.go:117`
- `service` is a reflection facade: a fixed name->instance map (`block`, `object`, `client`, `window`, `workspace`, `userinput`) validated at startup before any DB opens — evidence: `pkg/service/service.go:24`, `cmd/server/main-server.go:472`
- Startup order encodes the layering: dirs + single-instance lock (`wavebase`) -> `filestore` -> `wstore` -> `wcore.EnsureInitialData` -> `wcore.InitMainServer` -> listeners — evidence: `cmd/server/main-server.go:504`, `cmd/server/main-server.go:518`, `cmd/server/main-server.go:523`, `cmd/server/main-server.go:538`
- Local transport is mixed: TCP listeners for web and websocket plus a Unix socket for `wsh` RPC (chmod 0700) — evidence: `cmd/server/main-server.go:590`, `pkg/web/web.go:443`

## Why
### Flat package-per-concern layout with a strict bottom object model
- driver: many consumers (store, RPC types, pub/sub, controllers, codegen for the TS frontend) all need the same `WaveObj` types; Go forbids import cycles, so the type package must have no internal deps.
- alternatives: one large `server` package — worse because Go compiles/links it as a unit and codegen (`tsgen`) would need to reflect over unrelated internals; layered `domain/infra` modules — worse because WaveTerm's types double as wire DTOs, so the split would be artificial.
- tradeoff: clean acyclic graph, but cross-cutting orchestration ends up concentrated in a few "god" packages (`wcore`, `wshserver` imports ~35 packages).
- significance: zenterm keeps the same direction (`zenterm-core` types at the bottom, `zenterm-store` above, orchestration above that); if the object model ever imports the store or RPC, the crate graph cycles and the `platform -> leaf` boundary breaks.
- level: I (likely because `waveobj` imports only `util/utilfn` while `wstore`, `wps`, `wshrpc` all import `waveobj`; see `pkg/wps/wps.go:12`)

### Two SQLite databases (objects vs. block files)
- driver: terminal output is append-heavy and large; object rows are small and read-modify-write with versions. Mixing them would make object transactions wait behind file-part flushes.
- alternatives: a single DB with a blob table — worse because WAL checkpointing and busy timeouts would couple UI-object latency to output volume; plain files on disk — worse because circular-buffer metadata and atomic part writes would need a custom journal.
- tradeoff: two migration chains (`db/migrations-wstore`, `db/migrations-filestore`) and a cross-DB delete cascade that is not transactional (zone deletion is fire-and-forget after the object txn).
- significance: the separation of "durable small state" from "bulk streaming state" is the invariant to keep; zenterm may use one SQLite file with separate tables or a separate scrollback store, but must not put output writes inside layout/workspace transactions.
- level: I (likely because both `MakeDB` functions open distinct files with identical WAL settings, `pkg/wstore/wstore_dbsetup.go:51`, `pkg/filestore/blockstore_dbsetup.go:67`)

### Orchestration (`wcore`) separated from storage (`wstore`) and from transport (`service`, `wshserver`)
- driver: the same mutation (create tab, delete block, focus workspace) is triggered from the frontend HTTP service, from `wsh` RPC, and from Electron; one implementation must own cascades and event publishing.
- alternatives: put cascades in `wstore` — worse because the store would need to import `wps`, `filestore`, `wconfig`, creating upward deps; put them in each transport handler — worse because behavior would diverge between `service` and `wshserver`.
- tradeoff: two transport facades over one core means duplicated method surfaces (`service/*` vs `wshrpc` commands) and reflection-based dispatch that is only checked at startup.
- significance: zenterm collapses the two facades into one typed `zenterm-rpc` surface over `0600` UDS + `PEERCRED`, but keeps a single orchestration layer (`zenterm-srv` / workspace model) as the sole owner of cascades.
- level: I (likely because `service/objectservice` and `service/workspaceservice` import `wcore` while `wcore` never imports `service`; `pkg/service/service.go:24`)

### Startup order as an implicit layering contract
- driver: later layers assume earlier ones are initialized globals (`globalDB`, `WFS`, `wps.Broker` client), so `main` initializes bottom-up and aborts on any failure.
- alternatives: dependency-injected constructors — more explicit, but a large refactor for a Go codebase built around package globals.
- tradeoff: simple wiring, but hidden temporal coupling; tests must call init functions manually.
- significance: zenterm should make this explicit (store handle passed into the orchestration layer) rather than relying on global init order.
- level: I (likely because `cmd/server/main-server.go:518` through `cmd/server/main-server.go:551` returns on the first init error in strict sequence)

## Zenterm mapping
- `zenterm-core` absorbs `waveobj` invariants (OID, `otype:oid` ORef, version, meta key namespaces); `zenterm-store` absorbs `wstore` + `filestore` behavior in one clean-room `0600` SQLite WAL schema modeling Layer-1 Workspace and Layer-2 Tab/GitWorktree natively, with no `db/migrations-*` replay or `wstore_dboldmigration` (DEC-06).
- `wcore` cascades move to `zenterm-srv` and `chrome:zenterm-workspace-model`; `service/*` HTTP reflection dispatch is dropped in favor of typed `zenterm-rpc` over `0600` UDS + `PEERCRED` with zero TCP listeners (replaces `web.MakeTCPListener`).
- `wps`/`wshrpc`/`wshutil` -> `zenterm-wps`/`zenterm-rpc`; `wconfig`/`secretstore` -> `zenterm-config`/`zenterm-secrets` (OS Keychain); `remote`/`wslconn` -> `zenterm-conn` (strict `known_hosts`); `blockcontroller`/`shellexec`/`jobmanager` -> `term` leaf crates.
- Dropped packages (AI, tsunami/vdom, telemetry, cloud, codegen) have no target; their absence removes the `wshserver` import fan-out that made the upstream core hard to audit.
