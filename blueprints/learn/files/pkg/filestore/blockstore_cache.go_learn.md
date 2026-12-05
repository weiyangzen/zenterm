# pkg/filestore/blockstore_cache.go
- source_path: `pkg/filestore/blockstore_cache.go`
- source_hash: `fbc21107cdc60b36988bf61bb05f58f4c9156bf45ae55f1704f107ab27c7be12`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
In-memory cache machinery for the file store. Defines `FileStore` (global mutex + map keyed by (zone, name) + IsFlushing), `CacheEntry` (per-file mutex, pin count, dirty `File` metadata copy, dirty data parts map, flush error count) and `DataCacheEntry` (one part with fixed capacity). Implements pin/unpin lifecycle, the `withLock` helper every API call goes through, the part-wise `writeAt` (with circular truncation), `readAt` (merging cache parts over DB parts, zero-filling holes), lazy loading of metadata/parts, and `flushToDB`. A non-nil `File` means the entry is dirty; a clean entry with zero pins is evicted immediately.

## How
- Two-level locking: global map lock only for lookup/pin, then a per-file lock for the operation, so different files proceed in parallel — evidence: `pkg/filestore/blockstore_cache.go:128`
- Pin count is guarded by the store lock (not the entry lock) and an entry is removed only when unpinned and clean — evidence: `pkg/filestore/blockstore_cache.go:82`
- Dirtiness is encoded as non-nil File/DataEntries rather than a flag — evidence: `pkg/filestore/blockstore_cache.go:31`
- Circular writes drop bytes that fall before the ring start and keep only the last maxsize bytes of an oversized write — evidence: `pkg/filestore/blockstore_cache.go:163`
- Partial-part writes first load the existing part from DB (caller loads "incomplete parts") so a cached part is always a full image — evidence: `pkg/filestore/blockstore.go:254`
- Reads zero-fill missing parts instead of failing (sparse holes) — evidence: `pkg/filestore/blockstore_cache.go:248`
- Flush clears the entry on success; after more than 3 failures it clears anyway and returns an error (data loss over unbounded retry) — evidence: `pkg/filestore/blockstore_cache.go:341`
- Context cancellation during flush is treated as transient and does not count as a flush error — evidence: `pkg/filestore/blockstore_cache.go:334`

## Zenterm mapping
- zenterm-store keeps per-file locking and "cached part is a full image" semantics, but replaces pin-count eviction with Rust ownership (an `Arc<Mutex<FileEntry>>` per open file) and bounded memory per file.
- The 3-strike silent clear is not preserved: zenterm reports persistent write failure to the UI and keeps data in the bounded ring.
