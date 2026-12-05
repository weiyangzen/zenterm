# pkg/util/iterfn/iterfn.go
- source_path: `pkg/util/iterfn/iterfn.go`
- source_hash: `999d0a73a936c6ddfe9d9bc131ae04a145fd8eb31c9830480475cb76dea9db8c`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Three tiny generic helpers over Go 1.23 range-over-func iterators: collect a sequence into a slice, collect and sort an ordered
sequence, and return a map's keys sorted. Used where deterministic ordering of map keys is needed (stable output, tests, config dumps).
No side effects.

## How
- Collectors start from a non-nil empty slice so empty input yields `[]` rather than nil (JSON-friendly) — evidence: `pkg/util/iterfn/iterfn.go:11`
- Sorting uses the standard ordered-type sort, constrained to `cmp.Ordered` — evidence: `pkg/util/iterfn/iterfn.go:15`
- Sorted map keys compose the stdlib key iterator with the sorted collector, giving deterministic iteration over Go's randomized maps — evidence: `pkg/util/iterfn/iterfn.go:28`

## Zenterm mapping
- Disappears in Rust: `iter.collect::<Vec<_>>()`, `sort()`/`sorted()` (itertools), or simply `BTreeMap` for inherently ordered keys in `zenterm-core`.
