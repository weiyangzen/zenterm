# pkg/service
- folder: `pkg/service`
- depth: why

## What
The frontend-facing service layer: a reflection dispatcher (`service.go`) plus six service packages, each a stateless struct whose exported methods are callable from the React app over `POST /wave/service`. A codegen step reads the same `ServiceMap` to emit typed TypeScript clients (`frontend/app/store/services.ts`).
- `blockservice/`: controller status, terminal snapshot save, orphan cleanup.
- `clientservice/`: client data, connection status, window focus MRU, ToS, telemetry flag.
- `objectservice/`: generic object get/create-block/delete-block/update-meta/update-object.
- `userinputservice/`: deliver answers to pending backend prompts.
- `windowservice/`: window CRUD, geometry, workspace switch.
- `workspaceservice/`: workspace/tab CRUD, activation, close-tab.
Services are thin: business logic is in `pkg/wcore`, persistence in `pkg/wstore`.

## How
- Name → instance registry; the HTTP handler forwards the decoded envelope to `CallService` — evidence: `pkg/service/service.go:24`, `pkg/web/web.go:125`
- Endpoint is mounted on the local web router behind an auth-key check — evidence: `pkg/web/web.go:464`, `pkg/web/web.go:416`
- Signature conventions by type: optional leading `context.Context`, optional `UIContext`, trailing `UpdatesRtnType` and `error` returns are folded into the response envelope — evidence: `pkg/service/service.go:330`, `pkg/service/service.go:289`
- `_Meta` sibling methods carry arg names for codegen — evidence: `pkg/service/service.go:438`
- Startup validation of the whole map — evidence: `cmd/server/main-server.go:472`
- Mutations follow one pattern: wrap ctx with update collection, call wcore, return updates, broadcast them asynchronously — evidence: `pkg/service/workspaceservice/workspaceservice.go:152`, `pkg/service/workspaceservice/workspaceservice.go:162`

## Why
### Reflection dispatch + generated TS clients
- driver: keep Go as the single source of truth for method signatures and object types consumed by TypeScript.
- alternatives: hand-written REST endpoints per method — worse because every method needs handler, route, and TS client code kept in sync manually.
- tradeoff: very low boilerplate, but runtime type conversion, no compile-time contract on the wire, and any exported method becomes remotely callable.
- significance: the codegen contract (`ServiceMap` + `_Meta`) couples Go and TS; renaming a method silently breaks old clients.
- level: I (likely because the same map drives both dispatch and TS generation, `pkg/tsgen/tsgen.go:541`)

### Return object updates with every mutation (`UpdatesRtnType`)
- driver: the frontend keeps a local object cache; the caller should apply its own changes immediately rather than wait for pubsub.
- alternatives: rely only on broadcast events — worse because the initiating window would render stale state until the event arrives.
- tradeoff: updates are delivered twice (inline + broadcast), so the client must apply them idempotently (version-ordered).
- significance: the inline delta is the read-your-writes guarantee; zenterm keeps it.
- level: I (likely because services both return and broadcast the same updates, `pkg/service/workspaceservice/workspaceservice.go:164`)

### Separate service layer from wsh RPC
- driver: the HTTP service path predates and serves only the trusted local frontend, while wsh RPC serves CLI and remote processes.
- alternatives: route all frontend calls through wshrpc — worse historically because it would require the RPC router on the frontend for simple CRUD.
- tradeoff: two front doors with overlapping operations and two security perimeters.
- significance: zenterm collapses to one typed RPC surface to halve the attack surface.
- level: I (likely because wcore is called from both `pkg/service` and `pkg/wshrpc/wshserver`, `pkg/wshrpc/wshserver/wshserver.go:290`)

## Zenterm mapping
- Replaced entirely: no HTTP listener, no reflection; `zenterm-srv` exposes a closed, typed command enum over `zenterm-rpc` on a `0600` UDS with PEERCRED UID check (zero TCP). The GPUI chrome calls domain crates in-process.
- Preserved: "mutation returns its produced updates + post-commit broadcast via `zenterm-wps`", caller UI context (window/workspace/tab) as an explicit request field, close-tab and claimable-workspace result shapes.
