# pkg/wshutil/wshcmdreader.go
- source_path: `pkg/wshutil/wshcmdreader.go`
- source_hash: `0cfe7d574fc199623dc29ce8ccd0ce940bb96faf5c87d6a9f16a1b18a133f630`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
`PtyBuffer` demultiplexes a pty output stream into two streams: plain terminal bytes, exposed through `Read` as an `io.Reader`, and Wave OSC RPC frames, pushed to a message channel. A background goroutine reads the source in 4 KiB chunks, runs a three-state escape scanner over the bytes, and copies the non-RPC bytes into a condition-variable-guarded buffer. When the source ends or fails, it closes the message channel. This is how wavesrv receives RPCs that a local `wsh` writes to its terminal: the RPC rides in-band in the same pty bytes the user sees.

## How
- Three-state machine: normal → esc (after ESC, matching the 8-byte `ESC ] 23198 ;` prefix byte by byte) → waveesc (collecting payload). A mismatch in the esc state flushes the partial prefix back into the terminal output untouched — evidence: `pkg/wshutil/wshcmdreader.go:15`, `pkg/wshutil/wshcmdreader.go:119`, `pkg/wshutil/wshcmdreader.go:130`
- In the waveesc state, BEL or ST ends a valid frame, and its payload (after the prefix) goes to the message channel. A bare ESC aborts the frame, and the collected bytes are passed through as ordinary output — evidence: `pkg/wshutil/wshcmdreader.go:93`, `pkg/wshutil/wshcmdreader.go:99`
- No frame-size limit: payload bytes are appended to the escape buffer until a terminator arrives. A program that prints the prefix and never terminates can grow memory without bound — evidence: `pkg/wshutil/wshcmdreader.go:106`
- Backpressure on terminal bytes: a writer waits only while the buffer is already over 256 KiB, so a single write may overshoot. Readers block on the cond var until data, EOF or error is available — evidence: `pkg/wshutil/wshcmdreader.go:21`, `pkg/wshutil/wshcmdreader.go:152`, `pkg/wshutil/wshcmdreader.go:162`
- The message channel send is blocking, so a slow RPC consumer stalls terminal output too — evidence: `pkg/wshutil/wshcmdreader.go:69`
- Any process that can write to the pty (cat of a hostile file, a remote shell) can inject frames. Authentication therefore has to happen at the RPC layer, not here — evidence: `pkg/wshutil/wshcmdreader.go:104`

## Zenterm mapping
- `zenterm-term` / `zenterm-rpc`: in-band OSC RPC from pty output is either dropped or limited to an unprivileged "hello, my route token is X" bootstrap. Local wsh talks over the `0600` UDS with PEERCRED, so pty bytes are never a command channel.
- If kept, the OSC payload accumulator has a hard cap (for example 64 KiB) and resets on overflow. Frames are dispatched over a bounded, non-blocking channel so terminal rendering never waits on RPC.
