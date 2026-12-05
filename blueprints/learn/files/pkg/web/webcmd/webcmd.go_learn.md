# pkg/web/webcmd/webcmd.go
- source_path: `pkg/web/webcmd/webcmd.go`
- source_hash: `27bbd61120dcec0b906b25cf2266072bdbc676de5d6241b4ce35ec344fb12d85`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Defines the tagged union of commands a WebSocket client may send, discriminated by the `wscommand` field. Only one variant exists: `rpc`, carrying a `wshutil.RpcMessage` that `ws.go` re-marshals and feeds into the client's RPC proxy. Also exports TS-generation metadata so the frontend type matches.
Risks: decoding goes through a generic map → struct step; unknown variants are rejected with an error that is echoed to the client.

## How
- Closed set of command types with a single constant `rpc` — evidence: `pkg/web/webcmd/webcmd.go:16`
- Union metadata (base interface, discriminator field, variant list) drives TypeScript generation — evidence: `pkg/web/webcmd/webcmd.go:23`
- Parser requires a string discriminator, dispatches by value, rejects unknown types — evidence: `pkg/web/webcmd/webcmd.go:42`
- Variant decoded from the already-parsed JSON map via mapstructure (double decode) — evidence: `pkg/web/webcmd/webcmd.go:50`

## Zenterm mapping
- `zenterm-rpc`: replace the stringly discriminator with a Rust `enum` (serde tag or postcard variant index) decoded once from the bounded frame; unknown variants rejected without echoing payload.
- No WS envelope layer — the frame IS the RPC message.
