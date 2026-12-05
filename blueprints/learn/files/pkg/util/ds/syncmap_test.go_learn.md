# pkg/util/ds/syncmap_test.go
- source_path: `pkg/util/ds/syncmap_test.go`
- source_hash: `ddf38bfae4817c320f790c3975daf7801355f81048b46b62ed63d15975513e73`
- disposition: port_p1 → plt:zenterm-core
- depth: what

## What
Basic single-threaded unit tests for the generic SyncMap: set-then-get round trip, missing key returns the zero value, presence flag
from the "Ex" getter distinguishes absent from zero, and delete removes the entry. No concurrency, `SetUnless`, `TestAndSet` or
`GetOrCreate` coverage, and ExpMap is untested.

## Zenterm mapping
- Mostly unnecessary once the map becomes `dashmap`/`Mutex<HashMap>`; zenterm tests its own registries (insert-if-absent, get-or-create under contention) and any TTL cache with a mocked clock.
