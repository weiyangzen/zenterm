# pkg/util/utilfn/streamtolines.go
- source_path: `pkg/util/utilfn/streamtolines.go`
- source_hash: `2b751194a44b82be5936cfb5fe367d544a16509faff91188d8897695ecde46fd`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Splits a byte stream into newline-delimited lines without trailing newlines: a callback-driven reader loop (`StreamToLines`), a
goroutine+channel variant producing line-or-error records (`StreamToLinesChan`), a channel read with timeout, and an `io.Writer`
adapter (`LineWriter`) with explicit `Flush`. Primary consumer is RPC-over-stdio framing (packet parser) and subprocess output capture.

## How
- Max line length is 64 MiB, sized for the largest legacy RPC/file-transfer packet (comment states this) — evidence: `pkg/util/utilfn/streamtolines.go:25`
- Over-long lines are discarded entirely: a "in long line" flag drops data until the next newline, then resumes normally — evidence: `pkg/util/utilfn/streamtolines.go:43`
- Reader loop processes the bytes returned before checking the error, so data delivered with EOF is not lost — but a final unterminated line is never emitted — evidence: `pkg/util/utilfn/streamtolines.go:66`
- Channel variant is unbuffered (consumer pace drives the reader) and reports non-EOF errors as a final record before closing — evidence: `pkg/util/utilfn/streamtolines.go:85`
- Timed read races the channel against a timer and returns a deadline-exceeded error — evidence: `pkg/util/utilfn/streamtolines.go:34`
- `LineWriter.Flush` emits a pending partial line unless it was an over-long one — evidence: `pkg/util/utilfn/streamtolines.go:115`

## Zenterm mapping
- Disappears into `tokio_util::codec::LinesCodec::new_with_max_length` (or `AsyncBufReadExt::lines` with a cap) in `zenterm-core`; zenterm picks a far smaller cap for its own protocol since it has no legacy 32 MiB packets, and uses `tokio::time::timeout` for timed reads.
