# db/migrations-wstore/000004_history.up.sql
- source_path: `db/migrations-wstore/000004_history.up.sql`
- source_hash: `a1b71b85b547e1801892bbcc1a854788f367d8b1de7df0795cf597d94cf42919`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Creates `history_migrated`, a holding table for shell command history imported from the pre-v0.8 WaveTerm database (command string, remote name, exit code, duration, error flag). It is a one-shot compatibility bridge filled by the old-DB migration code, not a live history store.

## How
- History ID primary key, timestamps in epoch millis — evidence: `db/migrations-wstore/000004_history.up.sql:2`
- Exit code and duration are nullable because legacy rows may lack them — evidence: `db/migrations-wstore/000004_history.up.sql:7`
- Filled by a delete-then-insert replace from the legacy DB reader — evidence: `pkg/wstore/wstore_dboldmigration.go:72`

## Zenterm mapping
- Dropped: DEC-06 forbids legacy DB import; zenterm keeps no imported shell history (shell history stays in the user's shell).
