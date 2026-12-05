# pkg/streamclient/streambroker_test.go
- source_path: `pkg/streamclient/streambroker_test.go`
- source_hash: `2e07137e1eb7247693312f173defa26ab86d415f3aa63132401ce41eeab52db8`
- disposition: harden_port → plt:zenterm-rpc
- depth: what

## What
Broker-level tests. `mockRpcInterface` implements `StreamRpcInterface` with buffered channels; `setupBrokerPair` cross-wires two brokers so broker1's outbound data/acks feed broker2's `RecvData`/`RecvAck` and vice versa, simulating two RPC endpoints.
Cases: basic read/write through `CreateStreamReader` + `CreateStreamWriter(meta)`; EOF; flow control with a 10-byte window; error propagation; cancel; multiple writes; and cleanup — after writer Close and the Fin ack, both the reader entry (broker1) and writer entry (broker2) are removed from the maps (checked by peeking at internal maps under the lock).
Route ids are dummy strings ("reader1"/"writer1"); routing correctness and source authentication are not tested, nor the unknown-stream Cancel/throttle path.

## Zenterm mapping
- Re-author the pair-of-brokers harness for `zenterm-rpc` over an in-memory duplex of length-prefixed frames; keep the cleanup assertion (no leaked stream entries after Fin/Cancel).
- Add fixtures for stream-id hijack from a different link (must be dropped) and for unknown-id flood (throttle map stays bounded).
