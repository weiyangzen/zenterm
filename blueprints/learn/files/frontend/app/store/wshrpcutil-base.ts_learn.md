# frontend/app/store/wshrpcutil-base.ts
- source_path: `frontend/app/store/wshrpcutil-base.ts`
- source_hash: `8d5596a812c1f14c99561421c2af9a74f2db5df3d8146074074665aef2caf57d`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
Core RPC plumbing shared by tab and Electron-main contexts: holds `DefaultRouter`, turns a sent command into an async-generator response stream (`rpcResponseGenerator`), sends cancels/responses, and bootstraps the Electron-main RPC client (`initElectronWshrpc`) over the same WS transport. Defines `UpstreamWshRpcProxy`, which wraps router output into WS `rpc` frames. Side effect: exposes a `consumeGenerator` debugging helper on `globalThis` in browser contexts. Depends on `ws.ts`, `wshrouter.ts`, `wps.ts`, `util/endpoints`.

## How
- Request/response is an async generator over a queue plus a signal promise re-armed after each message — streaming without callbacks — evidence: `frontend/app/store/wshrpcutil-base.ts:32`
- Timeout is injected as a synthetic `EC-TIME` error frame into the same queue, giving one uniform error path — evidence: `frontend/app/store/wshrpcutil-base.ts:28`
- A frame with neither `cont` nor data ends the stream; passing `true` to `next()` cancels and sends a `cancel` frame — evidence: `frontend/app/store/wshrpcutil-base.ts:55`
- The open-RPC entry and timer are cleaned up in `finally`, covering error, cancel and normal completion — evidence: `frontend/app/store/wshrpcutil-base.ts:66`
- The generator is primed with one `next()` before being returned so the entry exists before any response can arrive — evidence: `frontend/app/store/wshrpcutil-base.ts:92`
- Fire-and-forget commands (no reqid) allocate no generator — evidence: `frontend/app/store/wshrpcutil-base.ts:88`
- Reconnect handlers re-announce routes and re-send event subscriptions — evidence: `frontend/app/store/wshrpcutil-base.ts:123`

## Zenterm mapping
- zenterm-rpc models streaming calls as `tokio` `Stream<Item = Result<T>>` with `Drop`-triggered cancel and per-call deadlines; "timeout is just another error item" is kept.
- Electron-main bootstrap and the global debug hook are dropped.
