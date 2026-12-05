# pkg/util/packetparser
- folder: `pkg/util/packetparser`
- depth: how

## What
Single-file package (`packetparser.go`) implementing marker-prefixed line framing to carry JSON RPC packets alongside raw text on one
stream, with reader-based and line-channel-based parsers and a packet writer. Depends on `baseds` (RPC input type) and `utilfn`
(line output type); consumed by `wshutil` and the connserver.

## How
- Marker-prefixed JSON lines become RPC packets; everything else is raw — evidence: `pkg/util/packetparser/packetparser.go:39`
- Writer forces column-0 framing with a leading newline — evidence: `pkg/util/packetparser/packetparser.go:84`
- Channels are closed on stream end — evidence: `pkg/util/packetparser/packetparser.go:23`

## Zenterm mapping
- A bounded `tokio_util` codec in `zenterm-core`'s remote transport.
