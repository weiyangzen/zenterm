# pkg/wshrpc
- folder: `pkg/wshrpc`
- depth: why

## What
Contract package for the wsh RPC system. Root files define the protocol: `wshrpctypes.go` (the flat `WshRpcInterface` plus request/response structs, `RpcOpts`, `RpcContext`), `wshrpctypes_file.go` (URI and remote file ops), `wshrpctypes_builder.go` (app builder ops), `wshrpctypes_const.go` (limits, shape names, special command names), and `wshrpcmeta.go` (reflection registry turning the interface into a command→shape map; tested by `wshrpcmeta_test.go`). Subpackages hold the three roles: `wshclient` (generated typed caller stubs + bare in-process client), `wshserver` (wavesrv's handler implementation + id resolvers), and `wshremote` (the handler run by `wsh` on each connection, covered by another chunk). Transport, routing and link trust are not here — they live in `pkg/wshutil`. Security-wise this folder defines *what* can be asked (secrets, config, exec, file write, input injection) but contains no notion of *who* may ask it.

## How
- The interface is the single schema; adding a command means editing it and regenerating clients and TS bindings — evidence: `pkg/wshrpc/wshrpctypes.go:31`
- Shapes and names are derived by reflection once and shared by dispatcher and generator — evidence: `pkg/wshrpc/wshrpcmeta.go:111`
- Dispatcher in wshutil consumes this map, so this package has no dependency on transport — evidence: `pkg/wshutil/wshadapter.go:16`
- Control-route commands are distinguished only by naming/comment, with enforcement in the router — evidence: `pkg/wshrpc/wshrpctypes_const.go:38`
- File limits are declared centrally but enforced (if at all) by implementers — evidence: `pkg/wshrpc/wshrpctypes_const.go:9`
- Remote and local file handling share one remote-impl type: wavesrv instantiates the wshremote server in-process for the `local` connection — evidence: `cmd/server/main-server.go:391`

## Why
### Contract package separate from client, server and transport
- driver: many binaries (wavesrv, wsh, job manager) need the types without pulling in server dependencies; codegen needs a dependency-light root.
- alternatives: define types next to the server implementation — worse because `wsh` would transitively link wavesrv's store, AI and SSH code.
- tradeoff: a clean dependency direction (`wshclient`/`wshserver`/`wshremote` → `wshrpc`; `wshutil` → `wshrpc`) at the cost of a very large shared type file importing many domain packages (`waveobj`, `wconfig`, `wps`, AI types).
- significance: the root still imports domain packages, so the "contract" is not truly leaf; zenterm must keep its protocol crate free of domain logic or it inherits this coupling.
- level: I (likely because `cmd/wsh` imports `wshclient` and `wshrpc` but must stay small enough to ship to remote hosts)
### Roles split by peer, not by capability
- driver: the same command set is served by different processes (wavesrv for most, wsh-remote for `Remote*`, emain for UI-only commands); splitting by implementing peer maps directly onto router routes.
- alternatives: split by capability tier (read / mutate / exec / secret) with separate interfaces and route-level allowlists — worse for them because one link would then need multiple endpoints.
- tradeoff: simple routing versus no least privilege — any trusted link reaches every command of every peer by setting `Route`.
- significance: this is the core gap zenterm closes; capability tiers must be the primary decomposition.
- level: V (`pkg/wshrpc/wshrpctypes_const.go:35` "special commands handled in the router … other commands go through the clients")
### Generated clients instead of hand-written ones
- driver: ~180 commands across Go and TypeScript; hand-maintenance would drift.
- alternatives: dynamic invocation by string name everywhere — worse because it loses type checking at call sites.
- tradeoff: build-step dependency (`task generate`) and a large checked-in generated file versus guaranteed parity.
- significance: protocol changes are atomic across peers; zenterm gets the same with a Rust macro and shared crate types, no checked-in output.
- level: V (`pkg/wshrpc/wshclient/wshclient.go:4` "Generated Code. DO NOT EDIT.")

## Zenterm mapping
- `zenterm-rpc` = protocol crate (command enums, framed codec, limits) with no domain deps; handlers live in `zenterm-srv` and service crates.
- Decompose commands by capability tier; the dispatcher checks PEERCRED UID on the `0600` UDS and the authenticated route against the tier before decoding the body. Zero TCP.
- Length-prefixed frames with enforced max; file data only via flow-controlled chunked streams.
- Drop builder, AI, telemetry and Electron-only commands entirely (DEC-03).
