# pkg/streamclient
- folder: `pkg/streamclient`
- depth: why

## What
Flow-controlled, ordered byte streams tunnelled over the wsh RPC message layer (used for remote file reads/copies and job output).
- `streambroker.go` — per-RPC-client multiplexer: stream id ↔ reader/writer + routes, send/recv work queues.
- `streamreader.go` — receiver: reorder by byte-offset seq, buffer, advertise window via acks.
- `streamwriter.go` — sender: credit-based sending limited by the peer window, cancel/fin handling.
- `stream_test.go`, `streambroker_test.go` — direct and broker-pair tests (flow control, reorder, cancel, cleanup).

## How
- Broker is created per `WshRpc` and fed `streamdata`/`streamack` messages from the RPC loop — evidence: `pkg/wshutil/wshrpc.go:236`, `pkg/wshutil/wshrpc.go:309`
- Recv paths only enqueue to keep the RPC loop non-blocking — evidence: `pkg/streamclient/streambroker.go:119`
- Byte-offset seq with out-of-order buffer on the reader — evidence: `pkg/streamclient/streamreader.go:68`
- Writer blocks on credit `readWindow - sentNotAcked` — evidence: `pkg/streamclient/streamwriter.go:143`
- Receiver does not enforce its advertised window; work queues unbounded — evidence: `pkg/streamclient/streamreader.go:90`, `pkg/utilds/workqueue.go:34`

## Why
### Streams layered on RPC messages rather than separate sockets
- driver: peers are reachable only through the router (possibly multi-hop over SSH), so a stream must be routable like any RPC.
- alternatives: open a dedicated socket/SSH channel per stream — needs extra listeners and auth per channel; RPC response-streaming (`RespOrErrorUnion` channels) — no backpressure across hops.
- tradeoff: base64 inflation (~33%) and JSON overhead per chunk; authorization reduced to knowing the stream id.
- significance: routability without listeners matches zenterm's zero-TCP rule, but zenterm must bind streams to the creating link.
- level: I (likely because the router already solves multi-hop addressing)

### Receiver-advertised window (TCP-like credit)
- driver: the old response-channel streaming could overrun slow consumers; a window lets the reader throttle the writer end-to-end.
- alternatives: per-packet acks (stop-and-wait) — too slow over SSH latency; no flow control — unbounded memory.
- tradeoff: correctness depends on a well-behaved writer; the window is advisory on receipt.
- significance: zenterm keeps credit flow control but enforces it on both sides.
- level: V (`pkg/streamclient/streambroker.go:119` comment on non-blocking Recv to avoid stalling RPC processing)

### Broker separate from reader/writer
- driver: reader/writer are pure state machines testable with a fake transport, while the broker owns routing and lifecycle.
- alternatives: reader/writer calling RPC directly — couples them to wshutil and blocks tests.
- tradeoff: three maps per broker must stay consistent across cleanup paths.
- significance: same split in zenterm (`Stream` state machine vs `StreamMux`), enabling property tests of the state machines.
- level: I (likely because tests in `stream_test.go` exercise reader/writer with only `fakeTransport`)

## Zenterm mapping
- `zenterm-rpc` streams: raw bytes in bounded length-prefixed frames, window enforced at receiver (overrun = cancel), clamped at sender, bounded queues, stream bound to creating link/peer UID over `0600` UDS + `PEERCRED`.
