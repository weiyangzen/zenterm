# pkg/utilds/quickreorderqueue.go
- source_path: `pkg/utilds/quickreorderqueue.go`
- source_hash: `c46cfa9d0c6bef75127f1a09ac7cc5c4df6e4cca237a614f1b7ecc04b53c70d6`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
A resequencer with a time limit. Items tagged with (sessionId, seqNum) leave on an output channel in sequence order. Items that arrive out of order are buffered for at most a timeout, then flushed anyway. Sessions (for example, one per job-manager process lifetime) are ordered by when each was first seen. The only consumer is the job manager's terminal-input queue (`pkg/jobmanager/jobmanager.go:57`, 1000 slots / 100 ms). It must deliver keystrokes to a durable job in order even when RPC delivery reorders them. Side effects: timers (`time.AfterFunc`) and channel sends; close also closes the output channel.

## How
- The header comment states the design contract: in-order items pass immediately; out-of-order items wait up to the timeout; old items flush immediately; sessions are ordered by first-seen timestamp — evidence: `pkg/utilds/quickreorderqueue.go:13`, `pkg/utilds/quickreorderqueue.go:19`
- Bypass rule: an empty session id or seq 0 skips reordering entirely — evidence: `pkg/utilds/quickreorderqueue.go:23`, `pkg/utilds/quickreorderqueue.go:132`
- New session: record its first-seen time in ms, flush anything still buffered from the previous session, and reset the expected seq to 1 — evidence: `pkg/utilds/quickreorderqueue.go:70`, `pkg/utilds/quickreorderqueue.go:72`
- The ordering key is (session first-seen time, seq). This total order is used both for comparisons and for sorting the buffer — evidence: `pkg/utilds/quickreorderqueue.go:77`, `pkg/utilds/quickreorderqueue.go:95`
- The exact next item is emitted and the expected seq advances; then the buffer is drained of any run that is now contiguous — evidence: `pkg/utilds/quickreorderqueue.go:137`, `pkg/utilds/quickreorderqueue.go:162`
- Capacity guard: new items are rejected once buffered plus queued items reach the channel capacity. This guarantees the sends done while holding the lock never block — evidence: `pkg/utilds/quickreorderqueue.go:124`
- Rolling timeout with one timer. When it fires, it flushes every item up to the last timed-out one in sorted order, skipping the gaps before them. It moves the expected seq past the flushed items and re-arms for the oldest remaining item — evidence: `pkg/utilds/quickreorderqueue.go:204`, `pkg/utilds/quickreorderqueue.go:215`, `pkg/utilds/quickreorderqueue.go:229`
- Duplicate and old seqs are not deduplicated: they compare as less than the next expected seq and pass through immediately — evidence: `pkg/utilds/quickreorderqueue.go:132`

## Zenterm mapping
- The `zenterm-durable-job` input path needs the same invariant: keystrokes delivered in order across reconnects, with a bounded wait. Implement it in `zenterm-core` as a synchronous resequencer struct driven by an async task using `tokio::time::sleep_until`, with a bounded `mpsc` output.
- Zenterm fixtures (written independently under `LRN-006`) should cover: in-order passthrough, gap fill, timeout skip, flush on session switch, capacity rejection, and duplicate passthrough.
