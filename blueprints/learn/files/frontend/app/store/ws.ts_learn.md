# frontend/app/store/ws.ts
- source_path: `frontend/app/store/ws.ts`
- source_hash: `3722d437085c09e3b03521c97a2c6023209d3b6290fb0c80f3c3b81046074ed0`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
Single renderer-side WebSocket transport (`WSControl`, module singleton `globalWS`) from a tab renderer to the wavesrv WS endpoint (`ws://<WAVE_SERVER_WS_ENDPOINT>/ws?stableid=<routeId>`). Entry points: `initGlobalWS`, `sendRawRpcMessage`, `sendWSCommand`, `add/removeWSReconnectHandler`. All frontend wsh RPC traffic is wrapped as `{wscommand:"rpc", message}` JSON frames and pushed through here. Side effects: 5 s ping interval, timer-driven reconnect with backoff, an outbound queue while disconnected, and reconnect hooks that re-announce routes and re-subscribe events. Dependency: `util/wsutil` (browser WebSocket vs Node `ws` with headers). Risk: this is the localhost network surface of the whole app; in the browser path this file attaches no auth (it relies on Electron request-header injection in emain/authkey.ts), so anything that reaches the port with the key drives the full RPC API, including secret reads.

## How
- Auth header only in Node/Electron-main mode: `X-AuthKey` is attached when `ElectronOverrideOpts` is supplied; renderer sockets rely on session-level injection — evidence: `frontend/app/store/ws.ts:78`
- Reconnect backoff table 0,0,2,5,10,10,30,60 s, give up after 20 attempts, 1 s floor when the last attempt was <500 ms ago — evidence: `frontend/app/store/ws.ts:109`
- Stability window: the retry counter resets only after the socket stays open 2 s (`StableConnTime`), so flapping cannot reset backoff — evidence: `frontend/app/store/ws.ts:150`
- On open, every reconnect handler runs before the queue drains, so routes/subscriptions are restored before replayed commands — evidence: `frontend/app/store/ws.ts:154`
- Queue drain is paced one message per 100 ms rather than a burst — evidence: `frontend/app/store/ws.ts:169`
- Route announce/unannounce frames are dropped (not queued) while closed, because reconnect re-announces the full route set — evidence: `frontend/app/store/ws.ts:226`
- Frame size guard: warn above 1 MB, silently drop above 5 MB (caller gets no error) — evidence: `frontend/app/store/ws.ts:212`
- Ping/pong handled inside the transport and never surfaced; callback exceptions are caught and logged — evidence: `frontend/app/store/ws.ts:182`

## Zenterm mapping
- Dropped: zenterm-desktop runs zenterm-srv in-process with the GPUI shell, so UI-to-core calls are Rust calls/channels — zero TCP, zero WebSocket, no auth key to leak.
- Out-of-process clients (`zt`) use zenterm-rpc over a `0600` UDS with `LOCAL_PEERCRED`/`SO_PEERCRED` UID check and length-prefixed frames; keep a bounded frame limit but return an explicit error instead of a silent drop.
- Keep the invariant "restore routes/subscriptions before replaying queued commands" for `zt` reconnects.
