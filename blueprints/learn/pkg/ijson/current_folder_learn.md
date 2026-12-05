# pkg/ijson
- folder: `pkg/ijson`
- depth: why

## What
Incremental JSON: a newline-delimited log of path commands (set/del/append) over a generic JSON value, with an allocation budget, and compaction into a single root set.
- `ijson.go` — paths, get/set/remove, combiners, budget, command validation, apply, compact, parse.
- `ijson_test.go` — in-memory unit tests for equality, get, set, budget, remove, combiners.
Used by filestore ijson block files and the append-ijson RPC.

## How
- Commands are appended as JSON lines and replayed/compacted later — evidence: `pkg/ijson/ijson.go:628`, `pkg/filestore/blockstore.go:302`
- Allocation budget gates map inserts and array growth; 0 means unlimited — evidence: `pkg/ijson/ijson.go:218`, `pkg/ijson/ijson.go:242`
- Command validated (type + path element types) before append — evidence: `pkg/ijson/ijson.go:580`, `pkg/filestore/blockstore.go:324`

## Why
### Append-only command log instead of rewriting the document
- driver: widget state documents are updated frequently with small changes; appending a line is O(change) and crash-tolerant.
- alternatives: rewrite full JSON on each change — O(document) writes; JSON Patch (RFC 6902) — more ops and string pointer paths.
- tradeoff: reads must replay; periodic compaction needed; log grows until compacted.
- significance: zenterm's store can use the same append+compact idea but with typed commands inside SQLite rows.
- level: I (likely because filestore already provides cheap appends on block files)

### Budget-based allocation limiting
- driver: paths with large array indices can allocate huge sparse arrays from a single small command.
- alternatives: hard max index / max depth constants — simpler and always on.
- tradeoff: budget is optional and per-command, so it does not bound a whole file.
- significance: hostile-input bounds must be mandatory and cumulative in zenterm.
- level: V (`pkg/ijson/ijson.go:218` "Budget 0 is unlimited (to set a 0 value, use -1)")

## Zenterm mapping
- If adopted: `zenterm-rpc` typed command enum, `Index(u32)` paths, mandatory cumulative budget, max depth and max line length enforced by the bounded frame layer.
