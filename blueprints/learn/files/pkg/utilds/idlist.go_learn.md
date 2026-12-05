# pkg/utilds/idlist.go
- source_path: `pkg/utilds/idlist.go`
- source_hash: `6a34db65e2f2b4739d38c968ee986cbc7420586886eb1bdb697230e83b2a0f60`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
A generic registry, guarded by a mutex, that keeps insertion order. It hands out an opaque id for each registered value so the value can later be removed by that id. Upstream uses it for the on-close handler lists in the SSE web handler (`pkg/web/sse/ssehandler.go:78`). Entry points: register (random UUID id), register with a caller-supplied id (replace semantics), unregister, and a snapshot listing. There is no I/O; the only side effect is UUID generation.

## How
- Ids are random UUIDv4 strings, so handles are unguessable and never collide across registrations — evidence: `pkg/utilds/idlist.go:26`
- Register-with-id is an upsert: it removes any existing entry with that id, then appends the new one, which moves it to the end of the order — evidence: `pkg/utilds/idlist.go:35`
- Storage is a plain slice with linear-scan removal. This is fine because the lists are tiny (handler sets) — evidence: `pkg/utilds/idlist.go:47`
- Every public operation takes the single mutex. The `_nolock` suffix marks helpers for code that already holds it — evidence: `pkg/utilds/idlist.go:46`
- Listing returns a fresh copy of the values, so callers can run callbacks without holding the lock. This avoids re-entrancy deadlocks when a callback unregisters itself — evidence: `pkg/utilds/idlist.go:59`

## Zenterm mapping
- `zenterm-core` can model this as a `Mutex<Vec<(Id, T)>>` or a slab-style registry that returns a typed `HandlerId`. A monotonic `u64` id is preferable to UUID strings, since in-process handles do not need to be unguessable. Add an RAII guard that unregisters on drop.
- Keep the snapshot-then-invoke rule for subscriber callbacks in `zenterm-wps`.
