# pkg/wshutil/wshevent.go
- source_path: `pkg/wshutil/wshevent.go`
- source_hash: `55660340b36a3544935454069f49f90bb2715771c973e4422bf1831431ffade8`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
`EventListener` is the client-side "event inverter". It turns WPS events that arrive as `eventrecv` RPC frames into an `On(eventName, fn)` / `Unregister(id)` callback API. Every `WshRpc` owns one. `handleEventRecv` in `wshrpc.go` decodes the frame and calls `RecvEvent`. Subscription on the server side (the `eventsub` command) is separate; this type only handles local fan-out by exact event name.

## How
- Listeners are keyed by exact event name, not by scope or wildcard (scope filtering happens upstream in the broker). Each registration gets a random UUID handle — evidence: `pkg/wshutil/wshevent.go:32`, `pkg/wshutil/wshevent.go:33`
- Unregister rebuilds the slice without the id instead of mutating it in place. A snapshot taken by a concurrent `RecvEvent` therefore stays valid, which gives copy-on-write semantics — evidence: `pkg/wshutil/wshevent.go:46`
- Callbacks run outside the lock, synchronously and in order, on the dispatching goroutine. A slow callback delays the rest, and a panic propagates to the caller's recover — evidence: `pkg/wshutil/wshevent.go:62`, `pkg/wshutil/wshevent.go:64`
- Empty slices are left in the map after the last unregister, so the map only grows by distinct event names — evidence: `pkg/wshutil/wshevent.go:53`

## Zenterm mapping
- In `zenterm-wps`, subscribers receive from a bounded `tokio::broadcast` per subscription, and callbacks become async tasks, so one slow listener cannot stall delivery. Event names are a typed enum instead of free strings.
