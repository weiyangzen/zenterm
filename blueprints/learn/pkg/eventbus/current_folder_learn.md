# pkg/eventbus
- folder: `pkg/eventbus`
- depth: why

## What
Single-file package (`eventbus.go`) for backend → Electron-main control messages and a WebSocket connection registry. Control events (close window, update active tab) are JSON lines prefixed `WAVESRV-EVENT:` on the server's stderr, read by emain. The registry maps WebSocket connection id → output channel + route id.

## How
- Control channel is stderr line framing with a magic prefix — evidence: `pkg/eventbus/eventbus.go:57`, `emain/emain-wavesrv.ts:126`
- Registry is written per socket lifetime but never read for delivery — evidence: `pkg/web/ws.go:274`, `pkg/eventbus/eventbus.go:32`
- Callers are window/workspace lifecycle code in wcore — evidence: `pkg/wcore/window.go:163`, `pkg/wcore/workspace.go:370`

## Why
### Stderr side channel to the parent process
- driver: Electron main spawns wavesrv and already reads its stdio; window-level actions must reach main, which is not an RPC route.
- alternatives: make emain an RPC peer over the WebSocket — heavier, and main would need the auth key and a socket client.
- tradeoff: control is mixed with logs; any log line with the prefix is treated as a command; no ack.
- significance: separating logs from control is a hard rule for zenterm; mixing them is an injection surface.
- level: I (likely because stdout/stderr was the simplest pre-existing pipe between parent and child)

### Package separate from wps
- driver: these events target the host process, not subscribed routes, so they bypass the scoped broker.
- alternatives: publish a wps event that emain subscribes to — would require emain to be a route.
- tradeoff: two event systems with different semantics coexist.
- significance: zenterm has one process (GPUI + daemon) so a single `zenterm-wps` bus suffices.
- level: I (likely because emain was never given an RPC identity)

## Zenterm mapping
- Dropped: no Electron parent, no WebSocket; window/tab control becomes typed `zenterm-wps` events in-process.
- Rule carried forward: logs and control messages never share a stream.
