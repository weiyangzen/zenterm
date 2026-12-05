# pkg/wshutil/wshrpcio.go
- source_path: `pkg/wshutil/wshrpcio.go`
- source_hash: `507ae82c84cfa400ac6393474edadcbb67271ba66f6a65ed7312297f044580ae`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Three small I/O adapters that connect a byte stream to the `WshRpc` channel model. `AdaptStreamToMsgCh` turns newline-delimited JSON from a reader into input frames. `AdaptOutputChToStream` writes each output frame followed by a newline. `AdaptMsgChToPty` wraps each output frame in a Wave OSC sequence for writing into a terminal. The header comment names the three transports: terminal (OSC), stream (JSON lines), websocket (JSON packets).

## How
- Framing is newline-delimited JSON. This works because the JSON encoder never emits a raw newline inside a frame. Input splitting goes through `utilfn.StreamToLines`, which silently drops lines over its 64 MiB limit instead of failing the connection — evidence: `pkg/wshutil/wshrpcio.go:19`, `pkg/wshutil/wshrpcio.go:20`
- The line callback does a blocking channel send, so a slow router backpressures the socket reader (TCP/UDS flow control) — evidence: `pkg/wshutil/wshrpcio.go:21`
- On a write error the output side drains its channel so producers blocked on it do not deadlock, then returns the error — evidence: `pkg/wshutil/wshrpcio.go:28`, `pkg/wshutil/wshrpcio.go:34`
- Frame and newline go out in two separate writes, which is not atomic. This is safe only because there is a single writer goroutine per connection — evidence: `pkg/wshutil/wshrpcio.go:33`, `pkg/wshutil/wshrpcio.go:38`
- The OSC adapter enforces the 5-character OSC number with a panic and returns encoder errors (oversize frames) to the caller — evidence: `pkg/wshutil/wshrpcio.go:47`, `pkg/wshutil/wshrpcio.go:51`

## Zenterm mapping
- `zenterm-rpc::codec` replaces newline JSON with length-prefixed frames (u32 big-endian length plus payload, `postcard` or JSON). The length is checked against a fixed cap before allocation, and an oversize frame closes the link instead of being skipped silently.
- Writes are one vectored write per frame, on the `0600` UDS transport only (zero TCP).
