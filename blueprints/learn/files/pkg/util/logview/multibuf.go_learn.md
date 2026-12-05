# pkg/util/logview/multibuf.go
- source_path: `pkg/util/logview/multibuf.go`
- source_hash: `31a5bc1ab6d0a4180a8f884bd196b7c9616e01ea89837e4d21a03b04be21c297`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
A byte-addressable cache over a file using at most two adjacent fixed-size blocks (256 KiB each as configured by logview).
`GetByte(offset)` serves from cached blocks or loads the containing block with positional reads; `NextLine`/`PrevLine` scan for
newline boundaries and report end/beginning-of-file via `io.EOF` and a package `ErrBOF` sentinel. Backing store for `logview.go`.
Not goroutine-safe.

## How
- Blocks are aligned to multiples of the block size; offset→(block index, intra-block offset) is computed arithmetically — evidence: `pkg/util/logview/multibuf.go:36`
- Rebuffering keeps the existing block only when the new block is immediately adjacent (before or after), giving a two-block sliding window for bidirectional scans — evidence: `pkg/util/logview/multibuf.go:62`
- Loads use `ReadAt` so no shared file cursor state is mutated — evidence: `pkg/util/logview/multibuf.go:49`
- The short-final-block EOF branch trims the buffer but then still returns the EOF error, so the tail block is never cached and reads within it surface EOF (latent bug; consistent with the package being unused) — evidence: `pkg/util/logview/multibuf.go:55`
- `NextLine` reports EOF when the byte after the newline is past end, so a trailing newline does not produce an empty last line — evidence: `pkg/util/logview/multibuf.go:105`
- `PrevLine` steps back over the preceding newline and scans to the prior newline or offset 0 — evidence: `pkg/util/logview/multibuf.go:116`

## Zenterm mapping
- Disappears in Rust: `memmap2` (read-only map) or `BufReader` + `Seek`, or `positioned-io`; zenterm would not hand-roll a block cache. Any port lives in `zenterm-core` with tests for tail-block and trailing-newline cases.
