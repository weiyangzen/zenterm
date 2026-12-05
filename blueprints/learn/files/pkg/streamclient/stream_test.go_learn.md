# pkg/streamclient/stream_test.go
- source_path: `pkg/streamclient/stream_test.go`
- source_hash: `bbc139008cbcb596bb3559289116bd69887d1939ffa1481a297ea265a1dba83a`
- disposition: harden_port → plt:zenterm-rpc
- depth: what

## What
Direct Reader/Writer tests without a broker. A `fakeTransport` with two buffered channels (data, ack) implements both `DataSender` and `AckSender`; goroutines pump data into `Reader.RecvData` and acks into `Writer.RecvAck`.
Cases: basic read/write round trip; EOF propagation on writer Close; flow control with a 10-byte window moving 100 bytes (writer must block and resume on acks); error propagation via `CloseWithError`; reader-side Cancel stopping the writer; multiple sequential writes; and out-of-order delivery variants (shuffled packets, duplicates, gaps that later fill in, EOF arriving before missing middle packets).
Packets in the out-of-order tests are hand-built with byte-offset `Seq` values and base64 payloads.
Gap: no test sends more data than the advertised window (window-violation), floods the out-of-order list, or sends a malformed/oversized packet.

## Zenterm mapping
- Scenarios (window-limited blocking, reorder/duplicate/gap/EOF-before-gap, cancel, error) are re-authored independently as `LRN-006` fixtures for `zenterm-rpc` streams.
- Add adversarial fixtures: window overrun must cancel, out-of-order cap must trip, frame over max length must be rejected.
