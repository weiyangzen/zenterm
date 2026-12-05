# pkg/jobmanager/streammanager.go
- source_path: `pkg/jobmanager/streammanager.go`
- source_hash: `55d33ac52b6b94c6ddc2dcd51039b60bbed9344cf239bbd4495713440591b13f`
- disposition: harden_port → term:zenterm-durable-job
- depth: how

## What
Moves PTY output from the durable job to whichever client is attached, using ACK-based sliding-window flow control. A read loop pulls up to 4 KiB at a time from the PTY into a 2 MiB `CirBuf`. A sender loop peeks unacked data and sends `CommandStreamData{Id, Seq, Data64}` packets of at most 4 KiB, limited by min(cwnd=64 KiB, client rwnd) minus bytes in flight.
`RecvAck` consumes acknowledged bytes and updates rwnd. Once the buffer is drained after EOF or a read error, one terminal packet (Eof or Error at `eofPos`) is sent, and a FIN ACK ends the stream.
Connected and disconnected modes switch the ring between sync (backpressure the PTY) and async (overwrite the oldest bytes, never block the shell).
Risks: a 2 MiB lossy window while disconnected. Base64 adds 33% overhead.

## How
- Mode switch is the key durability rule. On disconnect the ring becomes async at full 2 MiB, so the shell keeps running and old output is dropped. On connect it becomes sync at the effective window, so a slow client throttles the PTY. evidence: `pkg/jobmanager/streammanager.go:186`, `pkg/jobmanager/streammanager.go:137`
- Resume by sequence: `ClientConnected(clientSeq)` consumes buffered bytes the client already has (clientSeq > head) and errors if clientSeq is beyond the stream end. It returns max(head, clientSeq) as the start, and a jump past the client's sequence means a gap. evidence: `pkg/jobmanager/streammanager.go:113`, `pkg/jobmanager/streammanager.go:140`
- Stale and reordered ACKs are ignored by (seq, rwnd) tuple comparison against the highest seen. ACKs beyond the bytes in flight are discarded. evidence: `pkg/jobmanager/streammanager.go:210`, `pkg/jobmanager/streammanager.go:226`
- Unacked state resets on disconnect (`sentNotAcked`, max acked, terminal-sent unless already acked), so everything not ACKed is resent after reconnect. evidence: `pkg/jobmanager/streammanager.go:178`
- Terminal event ordering: EOF or error records `eofPos = totalSize`. The terminal packet is sent only when the buffer is empty, so it always comes after all data. evidence: `pkg/jobmanager/streammanager.go:326`, `pkg/jobmanager/streammanager.go:374`
- A single cond var (`drainCond`) on the manager lock wakes the sender on new data, connect, ACK, rwnd change and close. The sender does its network send outside the lock. evidence: `pkg/jobmanager/streammanager.go:76`, `pkg/jobmanager/streammanager.go:355`

## Zenterm mapping
- `zenterm-durable-job::StreamPump` ports this as an async task: the sync/async ring switch, sequence-addressed resume, tuple-ordered ACKs and data-before-terminal ordering. Packets carry raw bytes in postcard frames over the russh channel, with no base64.
- The disconnected ring size can be configured (default 8 MiB), and the dropped byte count is reported so `zenterm-vt` can render an explicit "N bytes lost while disconnected" gap.
