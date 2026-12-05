# pkg/streamclient/streambroker.go
- source_path: `pkg/streamclient/streambroker.go`
- source_hash: `0d9cc9c590d28182c6f3bfa1973a1512986364e4c878713ac7b86839454e90df`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Per-RPC-client stream multiplexer. Owns maps of stream id → `Reader`/`StreamWriter` and stream id → reader/writer route ids. `CreateStreamReader(WithSeq)` mints a UUID stream id and returns `StreamMeta` (id, rwnd, reader route, writer route) that the caller passes to the remote side; `CreateStreamWriter`/`AttachStreamWriter` registers the writing end from received meta. Outbound data/acks are sent as fire-and-forget RPCs (`StreamDataCommand`/`StreamDataAckCommand` with `NoResponse`) routed to the peer route; inbound data/acks are dispatched to the matching reader/writer.
Instantiated once per `WshRpc` (`wshutil/wshrpc.go`) and used by remote file streaming and job output.
Risks: stream ids are the only capability (no check that inbound data came from the registered writer route); work queues are unbounded; the error-throttle map grows with bogus ids.

## How
- Two single-goroutine work queues (send and recv) decouple the RPC read loop from stream processing; Recv* only enqueue so the main RPC loop never blocks — evidence: `pkg/streamclient/streambroker.go:119`, `pkg/streamclient/streambroker.go:49`
- The work queue is an unbounded slice + condvar, so a peer that floods data packets grows memory without limit before flow control applies — evidence: `pkg/utilds/workqueue.go:34`, `pkg/streamclient/streambroker.go:122`
- Routing is by recorded route per stream id; acks go to the writer route, data to the reader route — evidence: `pkg/streamclient/streambroker.go:150`, `pkg/streamclient/streambroker.go:169`
- Inbound data for an unknown stream triggers a Cancel ack "stream reader not found", rate-limited to once per second per id; the throttle entry is never removed for ids that never existed — evidence: `pkg/streamclient/streambroker.go:179`, `pkg/streamclient/streambroker.go:189`, `pkg/streamclient/streambroker.go:230`
- Inbound packets are matched purely by stream id; the RPC layer forwards any `streamdata`/`streamack` message regardless of source route — evidence: `pkg/streamclient/streambroker.go:181`, `pkg/wshutil/wshrpc.go:297`
- Lifecycle: reader entries are dropped after sending a Fin/Cancel ack; writer entries after receiving one; duplicate writer registration for an id is rejected — evidence: `pkg/streamclient/streambroker.go:162`, `pkg/streamclient/streambroker.go:218`, `pkg/streamclient/streambroker.go:83`
- Map access uses short critical sections, releasing the lock before calling into reader/writer or the RPC client to avoid lock-order deadlocks — evidence: `pkg/streamclient/streambroker.go:208`, `pkg/streamclient/streambroker.go:216`

## Zenterm mapping
- `zenterm-rpc` keeps the id-keyed broker with reader/writer routes but binds each stream to the connection (peer UID + link) that created it; packets from any other link are dropped.
- Inbound queue becomes a bounded `tokio::mpsc` sized from the sum of advertised windows; overflow closes the offending link.
- Unknown-id throttle uses a bounded LRU; stream ids stay 128-bit random but are not treated as the sole authorization.
