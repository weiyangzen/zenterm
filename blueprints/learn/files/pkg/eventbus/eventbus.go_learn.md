# pkg/eventbus/eventbus.go
- source_path: `pkg/eventbus/eventbus.go`
- source_hash: `754b139f5bdcbfc2aef490bdcac547d16569d41ce2436df6cfd9b7a2ef9f9dab`
- disposition: harden_port → plt:zenterm-wps
- depth: how

## What
Tiny backend→Electron-main side channel plus a WebSocket connection registry. `SendEventToElectron` JSON-encodes a `WSEventType` (electron:closewindow, electron:updateactivetab, rpc) and writes it to stderr as a line prefixed `WAVESRV-EVENT:`, which emain parses from the child-process stream. `RegisterWSChannel`/`UnregisterWSChannel` record each WebSocket's output channel and route id in a global map keyed by connection id.
Callers: wcore window/workspace code (close window, active-tab updates), web/ws.go (registration around each socket lifetime).
Risks: stderr is shared with ordinary logs, so any log line starting with the prefix is interpreted as a control event; the registry map is written but never read in this checkout (dead state).

## How
- Out-of-band control is line-framed on stderr with a magic prefix, preceded by a newline to resync after partial log lines — evidence: `pkg/eventbus/eventbus.go:57`, `emain/emain-wavesrv.ts:126`
- Marshal failures are logged and the event dropped; there is no ack or retry — evidence: `pkg/eventbus/eventbus.go:50`
- The WebSocket registry is a mutex-guarded global map (`connId` → channel + route id), registered and deferred-unregistered for each socket — evidence: `pkg/eventbus/eventbus.go:31`, `pkg/web/ws.go:274`
- Nothing in the tree reads `wsMap` for delivery; real pubsub fan-out to sockets goes through wps → router → per-socket route, so this registry is vestigial — evidence: `pkg/eventbus/eventbus.go:32`, `pkg/wps/wps.go:237`
- Event types are a three-value string set; payload is `any` — evidence: `pkg/eventbus/eventbus.go:14`

## Zenterm mapping
- Zenterm has no Electron parent, so the stderr side channel is dropped; window/tab control events become typed variants on the in-process `zenterm-wps` bus consumed by the GPUI chrome.
- No WebSocket registry (zero TCP, no HTTP/WS listener); per-view delivery queues live in `zenterm-wps` with bounded capacity.
- Lesson kept: never multiplex control messages into a log stream; logs and control use separate channels.
