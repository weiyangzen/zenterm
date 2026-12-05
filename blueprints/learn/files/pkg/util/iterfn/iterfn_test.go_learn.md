# pkg/util/iterfn/iterfn_test.go
- source_path: `pkg/util/iterfn/iterfn_test.go`
- source_hash: `fe8ac903a2c1cb1ba9ae580d81dd5da72e10d05faf84aaac59d46f3637b57cb6`
- disposition: port_p1 → plt:zenterm-core
- depth: what

## What
Parallel unit tests over a three-key integer map: sorted collection of map keys equals the ascending list; unsorted collection
returns every key exactly once (order-agnostic membership + length check); sorted-map-keys helper returns the ascending list.
External test package (black-box).

## Zenterm mapping
- Not needed in zenterm: the helpers become std iterator/`BTreeMap` idioms already covered by the Rust standard library.
