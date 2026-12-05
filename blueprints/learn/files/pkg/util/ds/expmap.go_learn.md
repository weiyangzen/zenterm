# pkg/util/ds/expmap.go
- source_path: `pkg/util/ds/expmap.go`
- source_hash: `ea18fe4283e9815775cd399bfafbb80fae2f2ff07fb97314ed3809307fc86dcf`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Generic string-keyed map whose entries carry an absolute expiry time ("ExpMap"). API: construct, `Set(key, value, exp)`, `Get(key)`.
Expired entries are purged lazily on reads using a min-heap of (key, expiry) ordered by time (third-party `gods` binary heap).
Single mutex guards both structures. Used for short-lived caches/tokens. No background goroutine; memory for expired-but-unread
entries is held until the next `Get`.

## How
- Map stores value+expiry; a separate time-ordered min-heap indexes expiries for cheap "oldest first" scans — evidence: `pkg/util/ds/expmap.go:17`
- Re-setting a key with a new expiry pushes another heap entry without removing the old one; duplicates are tolerated by design (comment states it) — evidence: `pkg/util/ds/expmap.go:56`
- Expiry sweep pops heap heads while their time is not after now, and deletes the map entry only if the map's *current* expiry has also passed — this check neutralizes stale duplicate heap entries — evidence: `pkg/util/ds/expmap.go:75`
- Sweep runs under the lock at the start of every `Get`, so reads are amortized O(k log n) for k expired entries and never return expired values — evidence: `pkg/util/ds/expmap.go:84`
- All ops serialize on one mutex; no RW split — evidence: `pkg/util/ds/expmap.go:51`

## Zenterm mapping
- Disappears into a crate/idiom: `Mutex<HashMap<K,(V,Instant)>>` plus `BinaryHeap<Reverse<(Instant,K)>>`, or a TTL cache crate (e.g. `moka`) in `zenterm-core`; use monotonic `Instant`, not wall clock.
- Zenterm should bound size (heap duplicates can grow under repeated re-sets) and sweep on writes too.
