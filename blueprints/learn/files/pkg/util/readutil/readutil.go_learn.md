# pkg/util/readutil/readutil.go
- source_path: `pkg/util/readutil/readutil.go`
- source_hash: `75cde7688f710580f2caf4129b275a8933242499f317b66d457fe20fb59ef451`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Bounded line reading for the AI "read file" tool. `ReadLines` reads forward with optional skip count, line cap and byte cap, reporting
why it stopped (EOF, read limit, or natural). `ReadTailLines` returns the last N lines before an optional offset from the end of a file,
scanning progressively larger tail windows (1 MiB doubling up to a byte limit) and reporting BOF / read-limit stop reasons; it uses
`ReadLastNLineOffsets` (sliding window of line-start offsets) internally. Lines keep trailing newlines. No writes.

## How
- Stop reasons are string constants returned alongside the lines so callers can tell the model whether output is complete — evidence: `pkg/util/readutil/readutil.go:14`
- Byte cap counts whole lines read (including skipped ones) and is checked after each line, so the last line may overshoot the limit — evidence: `pkg/util/readutil/readutil.go:45`
- Line-offset pass keeps only a sliding window of `maxLines+1` offsets, giving O(window) memory regardless of file size — evidence: `pkg/util/readutil/readutil.go:85`
- `keepFirst` distinguishes a window starting at file offset 0 (first line is complete) from one starting mid-file (first partial line discarded) — evidence: `pkg/util/readutil/readutil.go:72`
- Tail reading uses a section reader over a growing suffix window, doubling until enough lines are found, the limit is reached, or the whole file is covered — evidence: `pkg/util/readutil/readutil.go:193`
- Requires a positive byte limit, guarding against unbounded reads — evidence: `pkg/util/readutil/readutil.go:148`

## Zenterm mapping
- Absorbed into `zenterm-core` fs/read module with `BufRead::read_until` and `Seek` (or `rev_lines`-style backward scan); keep explicit stop-reason enum and hard byte caps for any agent/tool-facing reads.
