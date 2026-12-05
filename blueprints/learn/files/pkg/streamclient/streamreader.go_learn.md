# pkg/streamclient/streamreader.go
- source_path: `pkg/streamclient/streamreader.go`
- source_hash: `69283bca6896295d166c2de473119b0d1c2c79d8f23260c1cff993bb4589e943`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Receiving end of a flow-controlled byte stream carried over RPC messages. `Reader` implements `io.Reader`/`Close`, accepts `CommandStreamData` packets (base64 payload, byte-offset `Seq`, `Eof`, `Error`), reorders out-of-order packets, buffers in-order bytes, and emits `CommandStreamAckData` (cumulative seq, remaining window `RWnd`, Fin/Cancel/Error) through an `AckSender` (the broker).
`UpdateNextSeq`/`NewReaderWithSeq` support resuming a stream at a known offset (job reconnect).
Risks: the advertised window is not enforced on receipt — buffer and out-of-order list grow without bound if the writer ignores it.

## How
- Sequence numbers are byte offsets, not packet counters; a packet is in-order iff `Seq == nextSeq`, older packets are dropped as duplicates — evidence: `pkg/streamclient/streamreader.go:68`, `pkg/streamclient/streamreader.go:91`
- Future packets go into an out-of-order list (dedup by seq), which is sorted and drained after each in-order delivery; the list has no size cap — evidence: `pkg/streamclient/streamreader.go:99`, `pkg/streamclient/streamreader.go:109`
- Received bytes are appended unconditionally; the window (`readWindow - len(buffer)`, floored at 0) is only advertised, never checked against incoming size — evidence: `pkg/streamclient/streamreader.go:90`, `pkg/streamclient/streamreader.go:133`
- Ack hysteresis: after a Read, a window-update ack is sent only if the buffer drained or the window grew by at least one fifth of the max window, limiting ack chatter — evidence: `pkg/streamclient/streamreader.go:178`, `pkg/streamclient/streamreader.go:181`
- Error packets are honoured before sequence validation (they may carry no valid seq) and terminate the stream with a Fin ack — evidence: `pkg/streamclient/streamreader.go:60`
- Blocking `Read` waits on a condvar for data/EOF/error/close; `Close` sets a sticky error, wakes readers, and sends a Cancel ack so the writer stops — evidence: `pkg/streamclient/streamreader.go:153`, `pkg/streamclient/streamreader.go:211`
- Base64 decode failure is fatal for the stream and reported via a Cancel ack — evidence: `pkg/streamclient/streamreader.go:85`

## Zenterm mapping
- `zenterm-rpc` reader enforces the window it advertises: a packet that would exceed `rwnd - buffered` or whose seq lies beyond `nextSeq + rwnd` is a protocol violation that cancels the stream.
- Out-of-order storage capped (count and bytes); payload carried as raw bytes inside bounded length-prefixed frames instead of base64.
- Keep byte-offset seq and resumable start offset; keep the 1/5-window ack hysteresis as a tunable.
