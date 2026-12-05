# pkg/util/logview
- folder: `pkg/util/logview`
- depth: how

## What
Random-access, regex-filterable log file navigation. `logview.go` provides line pointers and next/prev/move/window operations;
`multibuf.go` provides the two-block positional-read byte cache with newline scanning. No importers found in the tree (unused/experimental).

## How
- Two-adjacent-block sliding cache over positional reads — evidence: `pkg/util/logview/multibuf.go:62`
- Navigation skips lines not matching an optional regex — evidence: `pkg/util/logview/logview.go:100`
- Line reads are capped at 1 KiB — evidence: `pkg/util/logview/logview.go:14`
- End-of-file conventions differ between layers (sentinel errors below, nil pointers above) — evidence: `pkg/util/logview/logview.go:93`

## Zenterm mapping
- Not ported directly; a future zenterm log viewer would use `memmap2` + line index in `zenterm-core`.
