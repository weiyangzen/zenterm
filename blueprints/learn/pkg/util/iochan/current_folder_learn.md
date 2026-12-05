# pkg/util/iochan
- folder: `pkg/util/iochan`
- depth: how

## What
Reader/writer ↔ channel adapters for streaming bytes over wsh RPC streams. `iochan.go` implements producer (`ReaderChan`) and consumer
(`WriterChan`) goroutines with SHA-256 integrity trailer; `iochan_test.go` round-trips data through pipes; the `iochantypes/`
subpackage holds the packet type so RPC types can use it without a cycle.

## How
- Bounded channel gives backpressure between reader and RPC sender — evidence: `pkg/util/iochan/iochan.go:24`
- Final packet carries the digest, verified by the consumer — evidence: `pkg/util/iochan/iochan.go:43`
- Errors propagate through a cancel-cause function — evidence: `pkg/util/iochan/iochan.go:62`
- Consumer drains the channel on cancellation to unblock the producer — evidence: `pkg/util/iochan/iochan.go:66`
- Test checks that both completion callbacks run — evidence: `pkg/util/iochan/iochan_test.go:62`

## Zenterm mapping
- Replaced by tokio `mpsc` (bounded) + `select!` with cancellation and a typed checksum frame in `zenterm-core`.
