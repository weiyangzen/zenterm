# frontend/app/store/services.ts
- source_path: `frontend/app/store/services.ts`
- source_hash: `78ab5c3ff929990bd3517908a7cf81a99373d11b30afde6f230ef509a590f057`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
Generated (by `cmd/generate/main-generatets.go`) client stubs for wavesrv "services" — the older HTTP-POST RPC style, separate from wsh RPC. Classes `BlockService`, `ClientService`, `ObjectService`, `UserInputService`, `WindowService`, `WorkspaceService` each forward `(service, method, args)` to `WOS.callBackendService` or to an injected `WaveEnv`. Covers object CRUD (create/delete block, update object/meta), tab/workspace lifecycle, window ops, user-input responses, telemetry/TOS. Responses may carry object updates that are folded into the WOS cache.

## How
- Generated from Go service definitions; positional args are passed as `Array.from(arguments)` so the wire format is a JSON array — evidence: `frontend/app/store/services.ts:27`
- Environment injection: if a `WaveEnv` is present (preview/mock), calls route there instead of the network — evidence: `frontend/app/store/services.ts:10`
- Doc comments mark which calls return object updates, which callers rely on for optimistic cache refresh — evidence: `frontend/app/store/services.ts:49`
- Singletons per service are exported for default (non-env) use — evidence: `frontend/app/store/services.ts:39`
- User-input responses (SSH passwords, host-key confirmations) travel back over this channel — evidence: `frontend/app/store/services.ts:122`

## Zenterm mapping
- Two parallel RPC systems (HTTP services + WS wsh) collapse into one: in-process Rust service traits in zenterm-srv for the desktop, zenterm-rpc over UDS for `zt`.
- User-input replies carrying secrets are passed in-process as `secrecy::SecretString` and never serialized to a socket or log.
