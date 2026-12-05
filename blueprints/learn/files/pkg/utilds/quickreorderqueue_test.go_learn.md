# pkg/utilds/quickreorderqueue_test.go
- source_path: `pkg/utilds/quickreorderqueue_test.go`
- source_hash: `565efea40c61dcefe6dd57caf209064e737882592f3a3303b8b767054ab0ab9a`
- disposition: port_p1 → plt:zenterm-core
- depth: what

## What
Go unit tests for the quick reorder queue: 17 cases, each driven through a small helper that collects N items from the output channel before a deadline. What they cover:
- in-order passthrough
- single and multiple out-of-order arrivals put back in order
- two and three sessions, both with clear separation and with out-of-order arrivals
- simple, rolling and plain timeouts that flush past a gap
- a late arrival after a timeout flush
- sessions that overlap within a small window, where a late item from the older session is emitted after the newer session's first item has already gone out
- duplicate sequence numbers passed through rather than dropped
- explicit SetNextSeqNum
- empty-buffer behavior
- close with and without buffered items
- a complex reordering scenario across several sessions

The tests depend on timing (sleeps of hundreds of ms), so they document behavior; they are not deterministic fixtures.

## Zenterm mapping
- Audit only: upstream tests are never copied, per the route decision. `LRN-006` writes independent fixtures for the `zenterm-core` resequencer using a mock clock (`tokio::time::pause`), which makes the timeout cases deterministic.
