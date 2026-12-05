# pkg/util/iochan/iochantypes/iochantypes.go
- source_path: `pkg/util/iochan/iochantypes/iochantypes.go`
- source_hash: `5290c1a8cc31ba7c9600f786578d22d775a1632db957be6e3abceb4c7fe2ec38`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Defines the single wire type for channel-based byte streaming: a packet carrying an optional data chunk and an optional checksum.
Kept in its own leaf package so RPC type definitions (`wshrpc`) can reference it without importing the `iochan` implementation
(which itself imports `wshrpc`), avoiding an import cycle. No logic.

## How
- Packet is a two-field struct: data bytes and checksum bytes; a non-nil checksum marks the terminal packet — evidence: `pkg/util/iochan/iochantypes/iochantypes.go:3`
- The terminal-packet convention is enforced by the consumer, which stops on the first packet carrying a checksum — evidence: `pkg/util/iochan/iochan.go:88`
- Separate package breaks the `iochan` ↔ `wshrpc` dependency cycle (iochan imports wshrpc) — evidence: `pkg/util/iochan/iochan.go:18`

## Zenterm mapping
- In Rust this becomes an `enum StreamFrame { Data(Bytes), Done { sha256: [u8; 32] } }` in `zenterm-core`'s protocol module — the enum makes the terminal frame explicit and removes the need for a cycle-breaking package.
