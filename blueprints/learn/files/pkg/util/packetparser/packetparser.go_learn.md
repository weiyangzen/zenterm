# pkg/util/packetparser/packetparser.go
- source_path: `pkg/util/packetparser/packetparser.go`
- source_hash: `78521f8dea3403c9e376e58f7e2ef9a1a558600353242485bd436c33eef80f50`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
In-band framing that multiplexes JSON RPC packets with ordinary text on one byte stream (e.g. the stdout of a remote `wsh connserver`
over SSH, where shell noise/MOTD may also appear). A packet is a line beginning with a marker prefix (`##N`) followed by a JSON object.
`Parse` (from an `io.Reader`) and `ParseWithLinesChan` (from a pre-split line channel) route marker lines to an RPC packet channel and
all other lines to a raw channel; `WritePacket` emits a framed packet. Used by `wshutil` and the connserver command.

## How
- Recognition rule: line starts with the marker plus `{` and ends with `}` (plus newline in reader mode); the marker is stripped and only the JSON object is forwarded — evidence: `pkg/util/packetparser/packetparser.go:65`
- Non-matching lines are passed through to a raw channel instead of being dropped, so interleaved terminal output is preserved — evidence: `pkg/util/packetparser/packetparser.go:69`
- Blank (≤1 byte) lines are skipped — evidence: `pkg/util/packetparser/packetparser.go:61`
- Writer prepends a newline before the marker so the packet always starts at column 0 even if prior output lacked a trailing newline, and sends it in one write (comment states the reason) — evidence: `pkg/util/packetparser/packetparser.go:82`
- Writer validates `{...}` shape and silently ignores packets shorter than 2 bytes — evidence: `pkg/util/packetparser/packetparser.go:75`
- Both parsers close both output channels on exit (EOF/error), signalling end-of-stream to consumers — evidence: `pkg/util/packetparser/packetparser.go:50`

## Zenterm mapping
- Absorbed into `zenterm-core`'s remote-transport codec as a `tokio_util::codec::Decoder` yielding `enum Frame { Rpc(Bytes), Raw(Bytes) }` with a max line length (bounded memory).
- Zenterm hardens: raw lines are never interpreted as RPC, the marker cannot be injected from user-controlled terminal output into the local control channel, and transport is SSH/UDS only (no TCP).
