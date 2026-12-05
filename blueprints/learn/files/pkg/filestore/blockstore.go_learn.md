# pkg/filestore/blockstore.go
- source_path: `pkg/filestore/blockstore.go`
- source_hash: `17ca52c4288191e5eaf62672824b8e61b91fe308f94586a535dccfd95543655d`
- disposition: redesign_clean → plt:zenterm-store
- depth: why

## What
Public API of the "wave file" store: per-zone (per-block) named byte files used for terminal output (`term`, circular 2 MiB), cached terminal state, env blobs, job output, and incremental-JSON (`ijson`) documents. Exposes a global singleton `WFS` with MakeFile/DeleteFile/DeleteZone/Stat/ListFiles/WriteMeta/WriteFile/WriteAt/AppendData/AppendIJson/CompactIJson/ReadAt/ReadFile/FlushCache. It is a write-back cache: writes land in memory (64 KiB parts) and a background flusher persists dirty entries every 5 s; reads merge cache and DB. Callers: block controllers (PTY output append), wshserver RPC file ops, wcore block creation, wstore block deletion, shutdown flush. Risks: up to ~5 s of output lost on crash; flush-error eviction silently drops data after 3 failures; unbounded per-file in-memory growth until the next flush.

## How
- Write-back, not read-through: all writes only hit the cache, flushed periodically — evidence: `pkg/filestore/blockstore.go:8`
- Fixed part size (64 KiB) and 5 s flush period are the two tunables; part size is a variable so tests shrink it — evidence: `pkg/filestore/blockstore.go:38`
- Circular files must have a positive max size, cannot be ijson, and max size is rounded up to a whole number of parts so the ring is part-aligned — evidence: `pkg/filestore/blockstore.go:125`
- Logical size keeps growing for circular files; readable window is derived as [size-maxsize, size) — evidence: `pkg/filestore/blockstore.go:78`
- Reads return the possibly-adjusted start offset so a client asking for evicted bytes learns where data actually begins — evidence: `pkg/filestore/blockstore.go:369`
- Truncating writes (WriteFile) bypass the write-back delay and flush synchronously, since stale DB parts beyond the new size must be deleted — evidence: `pkg/filestore/blockstore.go:235`
- File create/delete are synchronous to the DB under the per-file lock, so a later flush cannot resurrect a deleted file — evidence: `pkg/filestore/blockstore.go:114`
- ijson appends trigger compaction by command count or incremental-bytes/size ratio thresholds — evidence: `pkg/filestore/blockstore.go:354`
- Flusher is single-flight (IsFlushing guard), snapshots dirty keys then locks each entry individually, and aborts on context timeout — evidence: `pkg/filestore/blockstore.go:397`

## Why
### Write-back cache in front of SQLite for PTY output
- driver: terminal output arrives as many small chunks per second per block; one SQLite transaction per chunk would serialize on the single connection and thrash WAL.
- alternatives: append directly to the DB per chunk — worse because transaction overhead dominates under output floods and blocks other store users on `MaxOpenConns(1)`; flat append-only files per block — worse because circular eviction and atomic metadata become hand-rolled.
- tradeoff: throughput and DB calm versus a crash window of up to one flush period of lost scrollback, plus RAM held for dirty parts.
- significance: generalizes to "hot streaming data must be batched before durable storage"; removing the cache makes output flood speed bound by SQLite commit latency.
- level: V (`pkg/filestore/blockstore.go:6` "implements a write cache ... all writes only go to the cache, and then the cache is periodically flushed")

### Fixed-size parts with modulo indexing for circular files
- driver: scrollback must be capped (2 MiB per term) while remaining randomly readable by offset for reattach/replay.
- alternatives: rewrite the whole blob on each append — worse because O(file) work per write; delete-oldest rows with ever-increasing part ids — worse because it needs extra deletes and gaps per write.
- tradeoff: part index reuse means a write only rewrites the 1-2 parts it touches, at the cost of rounding max size up to a part multiple and more complex offset math.
- significance: the (logical offset → part = offset/partsize mod maxparts) mapping is the contract that lets readers resume from an offset; changing part size changes on-disk layout of existing data.
- level: I (likely because maxsize rounding at `pkg/filestore/blockstore.go:126` exists only to make the modulo ring exact)

### Logical size + adjusted read offset instead of physical size
- driver: clients (frontend term, durable jobs) track "bytes seen so far" as a monotonically increasing counter.
- alternatives: report only the physical ring contents with offset 0 — worse because clients could not tell how much was evicted or dedupe re-reads.
- tradeoff: every reader must handle a returned offset greater than requested.
- significance: zenterm's term reattach and `zenterm-durable-job` replay depend on this monotonic-offset contract.
- level: V (`pkg/filestore/blockstore.go:369` "we return the offset because the offset may have been adjusted if the size was too big (for circular files)")

### Synchronous create/delete/truncate, asynchronous append
- driver: metadata-changing operations must never race the background flusher into resurrecting or corrupting a file.
- alternatives: route everything through the cache — worse because a delete followed by a flush of stale dirty parts would recreate rows.
- tradeoff: those ops pay a DB round trip while holding the per-file lock.
- significance: the existence check inside the flush transaction plus synchronous delete is what makes delete final.
- level: V (`pkg/filestore/blockstore_dbops.go:98` "since deletion is synchronous this stops us from writing to a deleted file")

## Zenterm mapping
- zenterm-store absorbs block files as a `block_file` + `block_file_part` table pair inside the single `0600` SQLite WAL DB, preserving: per-block namespace, circular ring with logical size and adjusted read offset, part-aligned max size, synchronous delete.
- zenterm hardens the crash window: the PTY reader thread feeds a bounded in-memory ring and a dedicated store writer batches commits (size- or time-triggered) with an explicit flush on clean shutdown; flush errors are surfaced, never silently evicted.
- ijson compaction is dropped (only used by vdom/AI features cut under DEC-03).
