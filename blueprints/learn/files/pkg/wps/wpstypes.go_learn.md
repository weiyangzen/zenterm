# pkg/wps/wpstypes.go
- source_path: `pkg/wps/wpstypes.go`
- source_hash: `379a641871c526056c9c181df10d52a272469fbcb189198e5394444ebea701c4`
- disposition: harden_port → plt:zenterm-wps
- depth: how

## What
Wire types and the event-name registry for the pubsub broker: `WaveEvent` (event, scopes, sender, persist, data), `SubscriptionRequest` (event, scopes, allscopes), the `Event_*` constants (blockclose, connchange, sysinfo, waveobj:update, blockfile, config, route:up/down, badge, ...), the `AllEvents` list, and `WSFileEventData` with file-op constants (create/delete/append/truncate/invalidate) used to stream block-file changes as base64.
No logic beyond `HasScope`. Consumers: wps broker, wshserver event commands, tsgen (TypeScript codegen), blockcontroller/filestore publishers.
Risks: `Data` is untyped (`any`), so payload shape is only a convention documented in comments; `Persist` is caller-settable on the wire.

## How
- Event names are flat string constants each annotated with a `// type:` comment naming the payload type; adding an event requires three manual edits (constant, `AllEvents`, tsgen map) — evidence: `pkg/wps/wpstypes.go:10`, `pkg/wps/wpstypes.go:17`
- `AllEvents` is the closed registry, but the broker does not consult it, so unknown event names are accepted at runtime — evidence: `pkg/wps/wpstypes.go:38`, `pkg/wps/wps.go:77`
- `WaveEvent.Persist` travels over JSON with `omitempty`; any publisher can request history retention — evidence: `pkg/wps/wpstypes.go:63`
- Subscription is either `AllScopes` or a scope list; empty scopes with `AllScopes=false` subscribes to nothing — evidence: `pkg/wps/wpstypes.go:71`, `pkg/wps/wps.go:92`
- Scope membership test is a linear string search (scopes lists are small) — evidence: `pkg/wps/wpstypes.go:67`
- Block file deltas are carried inline as base64 (`Data64`) with an op tag, so append streams go through the event bus rather than a separate stream channel — evidence: `pkg/wps/wpstypes.go:85`

## Zenterm mapping
- `zenterm-wps` turns event names into a Rust enum with a typed payload per variant (serde-tagged), making the "type comment" convention compile-checked and rejecting unknown events at decode.
- `persist` becomes a server-side per-event policy, not a wire field.
- Block file deltas move to the bounded stream channel in `zenterm-rpc` (length-prefixed frames) instead of base64-in-event.
