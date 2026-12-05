# pkg/wstore/wstore_dboldmigration.go
- source_path: `pkg/wstore/wstore_dboldmigration.go`
- source_hash: `28baf30f3afd76acf346c09e0807446b765817ef512d6c7dce490d01dc4267b0`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Legacy import of command history from the pre-v0.8 Wave database (`~/.waveterm/waveterm.db`). Opens the old DB read-only, joins its `history` and `remote` tables (excluding meta-commands), replaces the contents of the new `history_migrated` table, and flags `Client.HasOldHistory`. In this snapshot `TryMigrateOldHistory` has no caller anywhere in `cmd/` or `pkg/`, so the code is effectively dead. Side effects (if invoked): reads a file in the user's home, rewrites a table, bumps the client object.

## How
- Old DB opened `mode=ro` with a busy timeout so the import can never mutate legacy data — evidence: `pkg/wstore/wstore_dboldmigration.go:25`
- Import is replace-all (delete then insert) inside one transaction, making it idempotent on re-run — evidence: `pkg/wstore/wstore_dboldmigration.go:72`, `pkg/wstore/wstore_dboldmigration.go:74`
- Insert errors inside the loop are not checked per row (txwrap records the first error) — evidence: `pkg/wstore/wstore_dboldmigration.go:77`
- Completion is recorded as a flag on the singleton client object, which the UI uses to offer old history — evidence: `pkg/wstore/wstore_dboldmigration.go:102`
- Entry point is unreferenced in the tree (only its own definition matches) — evidence: `pkg/wstore/wstore_dboldmigration.go:83`

## Zenterm mapping
- Dropped entirely per `DEC-06`: zenterm never reads `~/.waveterm` or `waveterm.db`; no `history_migrated` table, no `has_old_history` flag.
- Lesson kept: any future importer must open foreign DBs read-only and be idempotent.
