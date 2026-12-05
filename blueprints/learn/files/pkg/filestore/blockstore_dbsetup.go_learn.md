# pkg/filestore/blockstore_dbsetup.go
- source_path: `pkg/filestore/blockstore_dbsetup.go`
- source_hash: `918d19d845b353b149a41682b656fda37a96bc360cd5ba906b13d779fc945af1`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Opens and migrates `filestore.db` under the Wave data dir's `db/` folder, and starts the background flusher. Provides the `WithTx`/`WithTxRtn` wrappers over the txwrap helper. A test-only switch forces an in-memory database. Separate DB file from the object store (`waveterm.db`).

## How
- DB file lives at data dir + `db` + `filestore.db`; the directory is created 0700 but the DB file mode is left to SQLite/umask — evidence: `pkg/filestore/blockstore_dbsetup.go:54`
- Opened in WAL mode with a 5 s busy timeout — evidence: `pkg/filestore/blockstore_dbsetup.go:67`
- Single open connection serializes all filestore transactions — evidence: `pkg/filestore/blockstore_dbsetup.go:72`
- Schema migration runs before the flusher starts — evidence: `pkg/filestore/blockstore_dbsetup.go:41`
- Flusher goroutine is skipped when the stop flag is set (tests) — evidence: `pkg/filestore/blockstore_dbsetup.go:45`
- Data directory permission is 0700 — evidence: `pkg/wavebase/wavebase.go:197`

## Zenterm mapping
- zenterm-store preserves WAL + busy timeout + single writer, but uses one DB file, creates it with mode `0600` explicitly (and verifies it, including `-wal`/`-shm`), and bootstraps schema without a migration chain (DEC-06).
