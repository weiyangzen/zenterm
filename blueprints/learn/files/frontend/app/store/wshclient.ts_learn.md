# frontend/app/store/wshclient.ts
- source_path: `frontend/app/store/wshclient.ts`
- source_hash: `be5098ecddf6f0432ee28577cfec8ae11e06303662e204cac5ef71e2abb5d40d`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
Base RPC endpoint `WshClient` plus `RpcResponseHelper`. Outbound: `wshRpcCall` (single response) and `wshRpcStream` (async generator). Inbound: `recvRpcMessage` splits requests (dispatched to `handle_<command>` methods by reflection) from responses (delivered to the matching open RPC). Subclasses such as `TabClient` add handlers. Risk: reflective dispatch means any `handle_*` method on a subclass is invocable by whoever can route a frame to this client.

## How
- Request ids are random UUIDs; `noresponse` omits the reqid so no state is kept — evidence: `frontend/app/store/wshclient.ts:56`
- Single-shot calls take one item and pass `true` to terminate the generator (auto-cancel after first response) — evidence: `frontend/app/store/wshclient.ts:69`
- Dispatch by method name `handle_<command>`; `handle_default` throws "not supported" — evidence: `frontend/app/store/wshclient.ts:98`
- Exactly-once terminal response: handler result, thrown error, or an empty final frame in `finally`, guarded by `done` — evidence: `frontend/app/store/wshclient.ts:112`
- Streaming responses keep the open entry while `cont` is set — evidence: `frontend/app/store/wshclient.ts:35`
- Request vs response decided by presence of command or reqid — evidence: `frontend/app/store/wshclient.ts:130`
- Unknown-resid responses logged once per id through a never-cleared map — evidence: `frontend/app/store/wshclient.ts:141`

## Zenterm mapping
- zenterm-rpc replaces reflection with a closed Rust command `enum` and explicit `match` (no accidental exposure); exactly-once response is enforced by a move-only `Responder` with a `Drop` fallback error.
- The in-process UI is not an RPC client; only `zt` and remote mux peers are.
