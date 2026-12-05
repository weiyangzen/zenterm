# pkg/util/logview/logview.go
- source_path: `pkg/util/logview/logview.go`
- source_hash: `23eef7d4621f9e0b029cfe5495326a7fd2cc4c41be355a953d430b2af27dbe36`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Line-oriented random-access viewer over a (potentially large) log file: line pointers (byte offset, physical line number, filtered
line number), first/next/prev/last navigation, relative `Move`, and windowed reads, with an optional regex filter so navigation only
lands on matching lines. Reads go through the chunked byte cache in `multibuf.go`. No in-repo importers were found (appears unused /
experimental). Risks: O(n) scans for last line, lines truncated at ~1 KiB, nil-pointer edge cases in `Move`.

## How
- Lines are read byte-by-byte from the cache until newline/EOF, capped at a 1 KiB max line length (long lines are silently truncated) — evidence: `pkg/util/logview/logview.go:46`
- A line pointer tracks both the physical line number and the filtered (matching-only) line number, advanced separately — evidence: `pkg/util/logview/logview.go:101`
- Filtering: next/prev skip forward/backward over non-matching lines; with no regex every line matches — evidence: `pkg/util/logview/logview.go:74`
- End/beginning of file is signalled as a nil pointer with nil error rather than a sentinel error — evidence: `pkg/util/logview/logview.go:94`
- `Move` loops on next/prev but tests for EOF/BOF sentinels that those calls never return, so hitting an end yields a nil pointer and a subsequent "linePtr is nil" error (latent bug) — evidence: `pkg/util/logview/logview.go:135`
- Last-line lookup walks forward from the start every time (linear in file size) — evidence: `pkg/util/logview/logview.go:180`

## Zenterm mapping
- Not needed as a direct port; if zenterm adds a log viewer, implement in `zenterm-core` over `memmap2`/`BufReader` with a sparse line-offset index, `regex::bytes` filtering, and explicit `Option` end-of-file handling.
