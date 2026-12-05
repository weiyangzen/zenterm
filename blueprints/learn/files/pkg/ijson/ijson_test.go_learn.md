# pkg/ijson/ijson_test.go
- source_path: `pkg/ijson/ijson_test.go`
- source_hash: `61a206fc86b918cb9a0449c717e4a10368dcbbc9c16c1bb6d7fda71638e692ae`
- disposition: harden_port → plt:zenterm-rpc
- depth: what

## What
Unit tests for the ijson value model: `TestDeepEqual` (scalars and nested arrays/maps), `TestGetPath` (in-range index, out-of-range index returns nil without error, nested map lookup), and `TestSetPath` covering index set, sparse growth (index 10 and 5000 grow the array), type-mismatch error vs Force clobber, array-append combine, budget rejection (budget -1 on append, budget 1000 against index 5000), remove with upward pruning to nil, map key insertion, and the Inc/Min/Max combiners.
All tests operate on in-memory Go values with native `int` path elements; none exercise the newline log round trip (`CompactIJson`/`ParseIJson`), so the float64-index decode path is untested.
Fixture is a small heterogeneous array; no I/O.

## Zenterm mapping
- Behavior cases (sparse growth, budget rejection, prune-to-empty, Force clobber) are re-authored independently as `LRN-006` fixtures for the zenterm typed implementation; upstream tests are not copied.
- Add the missing round-trip (serialize → parse → replay) and hostile-input cases (huge index, deep path, budget shared across commands).
