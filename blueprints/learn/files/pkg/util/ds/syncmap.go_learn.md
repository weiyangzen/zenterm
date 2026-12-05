# pkg/util/ds/syncmap.go
- source_path: `pkg/util/ds/syncmap.go`
- source_hash: `3bd40f28facb6df8c36ecaac7280fd21b43e419c39a1a6178a00a8532199d004`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Type-safe generic wrapper around a `map[string]T` guarded by a mutex ("SyncMap"), as a typed alternative to `sync.Map`. Operations:
set, get (zero value if absent), get-with-presence, delete, insert-if-absent (`SetUnless`), conditional replace via a caller predicate
(`TestAndSet`), and get-or-create via a factory. Widely used for registries of live objects keyed by id. No side effects; risk is
callbacks running under the lock.

## How
- Every operation takes the single mutex for its whole duration; no read/write lock split — evidence: `pkg/util/ds/syncmap.go:21`
- `SetUnless` gives atomic insert-if-absent and reports whether it inserted — evidence: `pkg/util/ds/syncmap.go:45`
- `TestAndSet` runs a caller predicate over (current, exists) inside the critical section, giving compare-and-swap semantics — evidence: `pkg/util/ds/syncmap.go:59`
- `GetOrCreate` invokes the factory while holding the lock, guaranteeing exactly one creation per key but blocking all other keys during creation (factory must not re-enter the map) — evidence: `pkg/util/ds/syncmap.go:72`

## Zenterm mapping
- Disappears in Rust: `Mutex<HashMap<String,T>>` / `RwLock`, or `dashmap::DashMap` with `entry().or_insert_with()` for get-or-create and insert-if-absent; borrow rules prevent re-entrancy deadlocks at compile time in most cases.
