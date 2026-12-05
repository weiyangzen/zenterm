# pkg/streamclient/streamwriter.go
- source_path: `pkg/streamclient/streamwriter.go`
- source_hash: `87a0a32752dddd53e506f3ae07bc2de922e8fb7589a67afbfb2252bba25cb25e`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Sending end of the flow-controlled stream. `Writer` implements `io.Writer` and `Close`/`CloseWithError`, chunks buffered bytes into `CommandStreamData` packets limited by the reader's advertised window minus bytes in flight, and updates its window from incoming acks (`RecvAck`). Exposes `GetAckState` (max acked seq, fin acked, canceled) and a `GetCanceledChan` for producers to stop early.
Used by remote file streaming (`RemoteFileStreamCommand`) and job output.
Risks: window size is taken verbatim from the peer's ack, so a reader can raise its own window arbitrarily; packet size is bounded only by the window (no independent max frame size).

## How
- Credit-based backpressure: send at most `readWindow - sentNotAcked`; when no credit, `Write` blocks on a condvar until an ack frees credit or the stream is closed/canceled — evidence: `pkg/streamclient/streamwriter.go:142`, `pkg/streamclient/streamwriter.go:133`
- `Write` returns only after every byte of the call has been handed to the sender, so callers get synchronous backpressure; but the whole `p` is first appended to the internal buffer — evidence: `pkg/streamclient/streamwriter.go:122`, `pkg/streamclient/streamwriter.go:125`
- Stale acks are filtered with a lexicographic (seq, rwnd) comparison so reordered acks cannot shrink credit — evidence: `pkg/streamclient/streamwriter.go:76`
- In-flight accounting: acked seq beyond the unacked base reduces `sentNotAcked`, floored at zero — evidence: `pkg/streamclient/streamwriter.go:86`
- The peer-advertised `RWnd` replaces the local window with no upper clamp, and one packet may carry the full available window — evidence: `pkg/streamclient/streamwriter.go:94`, `pkg/streamclient/streamwriter.go:149`
- Cancel ack sets a sticky error, closes the canceled channel once, and wakes blocked writers; Fin ack just records completion — evidence: `pkg/streamclient/streamwriter.go:60`, `pkg/streamclient/streamwriter.go:66`
- Close sends a terminal packet at `nextSeq` carrying either Eof or the error string; buffered-but-unsent data may be discarded if Close races a blocked Write — evidence: `pkg/streamclient/streamwriter.go:170`, `pkg/streamclient/streamwriter.go:191`

## Zenterm mapping
- `zenterm-rpc` writer clamps peer windows to a local max and splits sends into chunks no larger than the frame cap (bounded length-prefixed frames), independent of window size.
- Async `AsyncWrite` with credit semaphore replaces condvar; cancellation via `CancellationToken`.
- Error strings sent on stream close pass through the secret-redaction layer (no paths with tokens, no env values).
