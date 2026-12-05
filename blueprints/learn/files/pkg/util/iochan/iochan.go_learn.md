# pkg/util/iochan/iochan.go
- source_path: `pkg/util/iochan/iochan.go`
- source_hash: `d9b48ecc9cddad3c21b8f2f0852e749a7b7e2f22a88c86de0d38a1cadf724b28`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Bridges `io.Reader`/`io.Writer` to Go channels of RPC response-or-error packets so byte streams (file copy/transfer over wsh RPC)
can flow across a streaming RPC. `ReaderChan` spawns a goroutine that reads fixed-size chunks into a buffered channel and finishes
with a SHA-256 checksum packet; `WriterChan` spawns a goroutine that consumes packets, writes data, and verifies the trailing checksum,
reporting failures through a cancel-cause function. Both invoke a completion callback. Depends on `wshrpc`, `wshutil`, `utilfn`.

## How
- Producer uses a bounded channel (capacity 32) for backpressure; each chunk gets a fresh buffer so sent slices are never reused — evidence: `pkg/util/iochan/iochan.go:24`
- End-to-end integrity: reader hashes all data and emits the digest as a final data-less packet on EOF; writer hashes what it received and cancels with a mismatch error if digests differ — evidence: `pkg/util/iochan/iochan.go:90`
- Read errors other than EOF are converted to an error packet, ending the stream — evidence: `pkg/util/iochan/iochan.go:46`
- Writer propagates upstream errors and local write failures via `CancelCauseFunc`, giving the caller a typed cause — evidence: `pkg/util/iochan/iochan.go:80`
- On context cancellation the writer drains the channel so the producer goroutine can exit instead of blocking — evidence: `pkg/util/iochan/iochan.go:66`
- Cancellation in the reader is only checked between reads; a blocked `Read` or channel send is not preempted — evidence: `pkg/util/iochan/iochan.go:33`

## Zenterm mapping
- Disappears into tokio idioms in `zenterm-core`: `tokio::sync::mpsc` bounded channel (backpressure) + `tokio::select!` on a `CancellationToken` for both read and send, with `sha2` streaming hash and a final checksum frame.
- Zenterm keeps the integrity trailer but carries it over its 0600 UDS/SSH transport only (no TCP); errors are typed enums rather than stringly causes.
