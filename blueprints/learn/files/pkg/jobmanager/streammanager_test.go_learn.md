# pkg/jobmanager/streammanager_test.go
- source_path: `pkg/jobmanager/streammanager_test.go`
- source_hash: `99db0ac0aa1b8f868235e740e8997b7c945c1b2c10497d22cde333c2c275b156`
- disposition: harden_port → term:zenterm-durable-job
- depth: what

## What
Unit tests for `StreamManager` that use an in-memory fake `DataSender` and fake readers. They cover:
- disconnected-mode buffering (`TestBasicDisconnectedMode`)
- connected send/ACK flow (`TestConnectedModeBasicFlow`)
- mode transitions in both directions: buffered data drains after a late connect, and disconnecting mid-stream does not crash (a smoke test only, with no resend assertion)
- window-limited flow control (`TestFlowControl`)
- absolute sequence numbering across consumes (`TestSequenceNumbering`)
- the guarantee that the EOF/terminal packet arrives after all data (`TestTerminalEventOrdering`)
Together they are the executable spec for the durable-output protocol. They are timing-based (sleeps) rather than deterministic.

## Zenterm mapping
- Port these as property tests in `zenterm-durable-job` (proptest over random interleavings of write, ack, disconnect and connect), checking the invariants: no duplicate bytes, gaps only while disconnected, terminal packet last. They become part of the TRM-005 "SSH + durable reconnect E2E" closure.
