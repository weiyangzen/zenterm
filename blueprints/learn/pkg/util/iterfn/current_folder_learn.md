# pkg/util/iterfn
- folder: `pkg/util/iterfn`
- depth: how

## What
Tiny generic iterator helpers package: `iterfn.go` (collect, collect-and-sort, sorted map keys over `iter.Seq`) and
`iterfn_test.go` (black-box tests). Leaf package depending only on the Go standard library.

## How
- Collectors return a non-nil slice even for empty input — evidence: `pkg/util/iterfn/iterfn.go:20`
- Deterministic key order is obtained by collecting then sorting — evidence: `pkg/util/iterfn/iterfn.go:27`
- Tests run in parallel and check ascending order — evidence: `pkg/util/iterfn/iterfn_test.go:12`

## Zenterm mapping
- Disappears into Rust `Iterator::collect`, `sort`, and `BTreeMap`; nothing ported as a module.
