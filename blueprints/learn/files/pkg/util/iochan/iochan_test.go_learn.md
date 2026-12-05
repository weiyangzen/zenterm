# pkg/util/iochan/iochan_test.go
- source_path: `pkg/util/iochan/iochan_test.go`
- source_hash: `190e4931f8c975a16c348f2be1d0df6fc81cf8e8062b641dd84dc6289bfec231`
- disposition: port_p1 → plt:zenterm-core
- depth: what

## What
One end-to-end test wiring a source in-memory pipe → reader-channel → writer-channel → destination pipe, asserting the payload
arrives intact and that both completion callbacks fire. It relies on a short sleep to let callbacks run (timing-sensitive) and does
not exercise checksum mismatch, read errors, or context cancellation.

## Zenterm mapping
- Replace with deterministic `#[tokio::test]` cases over `tokio::io::duplex`: round-trip, corrupted-checksum rejection, and cancellation while the consumer is stalled (no leaked task).
