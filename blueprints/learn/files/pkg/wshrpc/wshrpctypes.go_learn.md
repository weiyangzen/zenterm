# pkg/wshrpc/wshrpctypes.go
- source_path: `pkg/wshrpc/wshrpctypes.go`
- source_hash: `11f460565c19397e79031c42c1d798e8c32fc36e893707b2489240670d486ec2`
- disposition: harden_port → plt:zenterm-rpc
- depth: why

## What
The single source of truth for the wsh RPC surface: the `WshRpcInterface` (about 180 methods, composed with the file, remote-file and builder sub-interfaces), the per-command request/response structs, `RpcOpts` (timeout, no-response, explicit route), `RpcContext` (route id from the JWT, block id, conn, socket name), and the `RespOrErrorUnion` stream element. Every peer — wavesrv, the Electron main process, `wsh` on local and remote hosts, job managers — speaks this one interface; the router decides who handles a command by route, not by command. The surface mixes harmless reads (`GetMeta`, `BlockInfo`) with highly privileged operations: secret read/write (`GetSecrets`, `SetSecrets`), config mutation (`SetConfig`, `SetConnectionsConfig`), process exec (`JobControllerStartJob`, `RemoteStartJob`), file write/delete/move, controller input injection, and SSH connect. Many payloads carry bulk bytes as base64 strings (`Data64`) inside JSON, and several carry bearer tokens (job auth token, main-server JWT) in clear fields. Nothing in the types expresses per-command authorization or size limits.

## How
- New commands are added only by editing this interface and regenerating bindings; the comment lists the four structural rules (Command suffix, context first, typed args, at most one value plus error) — evidence: `pkg/wshrpc/wshrpctypes.go:31`
- Root-router-only verification commands are marked only by comment ("special … root router only"); enforcement lives in the router, not in the type — evidence: `pkg/wshrpc/wshrpctypes.go:40`
- Secrets are exposed as plain `map[string]string` both ways; a nil pointer value in `SetSecrets` means delete — evidence: `pkg/wshrpc/wshrpctypes.go:143`
- Exec-capable commands take caller-supplied `Cmd`, args and `Env` map with no allowlist type — evidence: `pkg/wshrpc/wshrpctypes.go:209`
- `RpcOpts.Route` lets any caller target any route id explicitly; `Timeout` is caller-chosen milliseconds — evidence: `pkg/wshrpc/wshrpctypes.go:226`
- The caller's identity is a route id that comes from the JWT; if absent a random `proc:` uuid is minted, so identity is either token-bound or anonymous — evidence: `pkg/wshrpc/wshrpctypes.go:243`
- Token swap returns environment and an init-script text to the authenticating shell, i.e. auth success delivers executable content — evidence: `pkg/wshrpc/wshrpctypes.go:254`
- Config writes decode with `UseNumber` so numeric settings keep exact JSON number form instead of float64 — evidence: `pkg/wshrpc/wshrpctypes.go:404`
- Byte streams use explicit offset/ack/receive-window fields (TCP-like flow control over RPC) — evidence: `pkg/wshrpc/wshrpctypes.go:709`
- Job start to a remote carries the main-server JWT and job auth token as clear JSON fields — evidence: `pkg/wshrpc/wshrpctypes.go:748`

## Why
### One flat interface for all peers
- driver: wavesrv, emain, local wsh, remote wsh and job managers all need to call each other; one interface + generator yields Go client stubs and TS bindings for free.
- alternatives: per-peer service definitions (control, server, remote, emain) with distinct types — worse because it multiplies codegen targets and makes cross-peer forwarding through the router need translation.
- tradeoff: zero-friction feature growth versus no structural least privilege — a trusted link can call `SetSecrets` as easily as `GetMeta`, and the remote-only methods are callable on wavesrv's namespace too (they just route elsewhere).
- significance: authorization becomes an emergent property of routing and link trust; changing it later requires touching every caller. Zenterm must split by capability up front.
- level: V (`pkg/wshrpc/wshrpctypes.go:31` "Instructions for adding a new RPC call … run `task generate`")
### Bytes as base64 inside JSON
- driver: the wire is newline/JSON packets shared with a browser frontend over WebSocket; JSON cannot carry raw bytes.
- alternatives: binary framing (length-prefixed, msgpack/postcard) — worse for them because the TS frontend and debug-by-eye workflow assume JSON.
- tradeoff: ~33% overhead and full in-memory decode of each blob; file writes and terminal input are unbounded strings whose size is limited only by whatever the transport tolerates.
- significance: frame size is the DoS knob; without a typed length cap, one `FileWrite` can allocate arbitrarily. Zenterm uses bounded length-prefixed binary frames.
- level: I (likely because the same messages are relayed verbatim to the Electron renderer over WebSocket)
### Route id from JWT as caller identity
- driver: `wsh` running inside a block must be attributed to that block (for `this`, events, cleanup) without a session database.
- alternatives: kernel-level peer credentials on a UDS — worse for them because remote wsh arrives over SSH-forwarded streams where PEERCRED says nothing useful.
- tradeoff: identity is a bearer token readable from the shell environment; anything in the shell (or any process that reads its env) can impersonate the block.
- significance: zenterm keeps local-only IPC where PEERCRED is meaningful and treats the token as a secondary binding, never sole proof.
- level: V (`pkg/wshrpc/wshrpctypes.go:236` "the routeid from the jwt")
### Secrets carried as plain strings
- driver: the secrets UI and AI/builder features need values in the renderer and in spawned processes.
- alternatives: opaque handles resolved only at the point of use (e.g. injected into child env by the server) — worse for them because it requires a policy layer they do not have.
- tradeoff: simplicity versus secret material traversing JSON frames, logs and the renderer heap.
- significance: any debug logging of RPC payloads leaks secrets; zenterm passes `SecretString` handles and never returns secret values over RPC to non-root peers.
- level: I (likely because the Electron frontend's secrets panel reads values directly via `GetSecretsCommand`)

## Zenterm mapping
- `zenterm-rpc`: split into capability-scoped command enums (`ReadCmd`, `MutateCmd`, `ExecCmd`, `SecretCmd`); dispatch checks the PEERCRED UID of the `0600` UDS peer plus the bound route before decoding the payload. Zero TCP listeners.
- Frames are length-prefixed with a hard max (e.g. 1 MiB control, chunked streams for file data); oversize length headers close the connection before allocation.
- Secrets: `zenterm-secrets` returns `secrecy::SecretString`; RPC exposes names and set/delete only, never bulk value reads; `Debug` impls redact.
- Exec commands accept argv vectors validated against config, never shell strings from arbitrary peers; tokens never appear in serialized request types destined for logs.
