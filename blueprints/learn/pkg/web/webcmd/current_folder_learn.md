# pkg/web/webcmd
- folder: `pkg/web/webcmd`
- depth: why

## What
Single file `webcmd.go`: the discriminated union of WebSocket client→server commands (`wscommand` field), currently only `rpc` wrapping an RPC message, plus the type-union metadata consumed by TypeScript code generation.

## How
- Closed variant list declared once and reused for parsing and codegen — evidence: `pkg/web/webcmd/webcmd.go:23`
- Unknown discriminator rejected — evidence: `pkg/web/webcmd/webcmd.go:55`

## Why
### Wire types in their own package
- driver: the code generator (`tsgen`) must reflect over these types without importing the HTTP/WS server and its heavy dependencies.
- alternatives: define the union in `web` — codegen would pull in the whole server.
- tradeoff: an extra package for one struct.
- significance: zenterm keeps wire enums in a dependency-light protocol module so both daemon and `wsh` link it.
- level: I (likely because of the `tsgenmeta` dependency at `pkg/web/webcmd/webcmd.go:10`)

### Envelope with a single variant
- driver: leaves room for future non-RPC WS commands while the only live one is `rpc`.
- alternatives: send raw RPC messages on the socket — simpler but no extension point.
- tradeoff: an extra JSON layer and a double decode per message.
- significance: zenterm frames carry the RPC enum directly; extensibility comes from enum variants, not wrappers.
- level: I (likely because earlier WS command types were removed, leaving one; inferred from `pkg/web/webcmd/webcmd.go:16`)

## Zenterm mapping
- Dropped; `plt:zenterm-rpc` protocol enum replaces it, decoded once from a bounded frame.
