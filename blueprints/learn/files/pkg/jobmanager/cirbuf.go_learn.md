# pkg/jobmanager/cirbuf.go
- source_path: `pkg/jobmanager/cirbuf.go`
- source_hash: `ad13425db8e71d3a0c9f76c1ba64af14bc3fb9453daaea5c3048b544d53073a6`
- disposition: harden_port → term:zenterm-durable-job
- depth: how

## What
A fixed-capacity byte ring buffer with two modes and an absolute stream position. In sync mode, a write blocks once the effective window is full: it returns a channel to wait on. In async mode, a write overwrites the oldest bytes.
It tracks `totalSize` (all bytes ever written) and `count` (bytes buffered), so `HeadPos = totalSize - count` is the absolute sequence of the oldest retained byte.
API: `WriteAvailable`, `PeekDataAt(offset)`, `Consume(n)` (on ACK), `SetEffectiveWindow(sync, size)`, `HeadPos`, `Size`, `TotalSize`. The `StreamManager` uses it to hold the PTY output of a durable job between the PTY reader and the network sender.
Risks: byte-by-byte copy loops (slow for MB/s floods), and a second concurrent blocked writer panics instead of queuing.

## How
- Absolute sequencing: `HeadPos` comes from the monotonic `totalSize`, so stream sequence numbers stay valid across overwrites and consumes. This lets a reconnecting client resume by byte offset. evidence: `pkg/jobmanager/cirbuf.go:146`
- Dual policy: sync mode stops at `windowSize` and hands back a one-shot wake channel. Async mode advances `readPos` past old bytes, which is lossy but never blocks. evidence: `pkg/jobmanager/cirbuf.go:78`, `pkg/jobmanager/cirbuf.go:91`
- A shrinking window in async mode truncates the oldest bytes immediately to enforce the new limit. evidence: `pkg/jobmanager/cirbuf.go:52`
- Writer wakeups happen only when they can help: on Consume, on window growth, or on a switch from sync to async. The waiter is a 1-slot channel holding a channel that gets closed. evidence: `pkg/jobmanager/cirbuf.go:60`, `pkg/jobmanager/cirbuf.go:141`, `pkg/jobmanager/cirbuf.go:182`
- Single blocked writer by design: a second blocked write panics, which is enforced by the 1-capacity waiter channel. evidence: `pkg/jobmanager/cirbuf.go:83`
- Peek at offset without consuming, so the sender can transmit unacked bytes past `sentNotAcked` while keeping them for retransmit after reconnect. evidence: `pkg/jobmanager/cirbuf.go:107`

## Zenterm mapping
- `zenterm-durable-job::SeqRing` keeps the absolute-position ring with sync (backpressure) and async (overwrite) modes, using slice `copy_from_slice` in at most two segments rather than byte loops. Blocking is a `tokio::sync::Notify`, not a panic on a second waiter.
- The same absolute-sequence idea feeds `zenterm-vt`'s scrollback gap markers: the bytes lost while disconnected are shown as an explicit gap line.
