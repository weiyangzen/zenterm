# pkg/filestore/blockstore_test.go
- source_path: `pkg/filestore/blockstore_test.go`
- source_hash: `9ee639b146ac0197fa8aea96b916a045d9c4483a17f371476e50445ded6d0cc3`
- disposition: redesign_clean → plt:zenterm-store
- depth: what

## What
Unit tests for the file store run against an in-memory SQLite with the part size shrunk to 50 bytes and the background flusher disabled, so multi-part and circular boundaries are hit with tiny inputs. Covers: create (including exist errors and option validation), delete and zone delete, meta merge/replace semantics, WriteAt and Append, WriteFile truncation, circular writes and eviction with offset adjustment, multi-part reads, part-map computation (with part size 100), explicit flush to DB then cache clear, concurrent appends from goroutines, and ijson append/compaction producing equivalent JSON. Helpers inspect cache size and dump entries.

## How
- Test DB setup flips the in-memory switch, shrinks parts to 50 bytes and stops the flusher — evidence: `pkg/filestore/blockstore_test.go:24`
- Circular eviction and returned offsets have a dedicated test — evidence: `pkg/filestore/blockstore_test.go:417`
- Concurrent appends exercise the per-file lock — evidence: `pkg/filestore/blockstore_test.go:612`

## Zenterm mapping
- Upstream tests are audit-only (not ported); `LRN-006` authors independent zenterm-store fixtures for the same behaviors: tiny part size, circular wrap with adjusted offset, truncate-then-read, delete-beats-flush, concurrent append ordering.
