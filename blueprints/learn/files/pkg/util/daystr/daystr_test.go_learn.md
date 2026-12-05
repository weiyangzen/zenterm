# pkg/util/daystr/daystr_test.go
- source_path: `pkg/util/daystr/daystr_test.go`
- source_hash: `bbbf4ff13b22ffba1b8d515476265868d756af49d15ceecef7ca6e83f125c1f6`
- disposition: port_p1 → plt:zenterm-core
- depth: what

## What
Unit tests for the daystr helpers: current-day and relative-day formatting are compared with values computed from the wall clock, and a
table-driven test covers the custom format language — named anchors (`today`, `yesterday`, `bom`, `bow`), an explicit date, and chained
deltas including week and month arithmetic (e.g. a date plus one month minus one day yields month end). Tests depend on real `time.Now()`,
so they can flake around midnight.

## Zenterm mapping
- Port the table cases into `zenterm-core` unit tests using an injected fixed clock (no midnight flakiness), and add month-overflow and invalid-input cases.
