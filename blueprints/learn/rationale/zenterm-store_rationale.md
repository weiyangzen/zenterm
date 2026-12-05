# zenterm-store rationale (LRN-005 transform)

## What

A single `0600` SQLite WAL database with schema v1, prepared statements only, versioned upserts and cascade deletes. It absorbs `pkg/wstore`, `pkg/filestore`, the `db/migrations-*` history and the persistence half of `pkg/wcore`.

Traceability footprint: 61 rows in `blueprints/learn/traceability_index.tsv` name this crate (42 as primary owner).
Modes: `generated_support` 2, `many_to_one` 22, `one_to_many` 36, `one_to_one` 1. Dispositions: `clean_port` 3, `harden_port` 2, `port_p0` 3, `port_p1` 1, `redesign_clean` 46, `replace_redesign` 6.
Main upstream areas (rows): `db/migrations-wstore` (22), `pkg/wcore` (7), `pkg/filestore` (5), `pkg/wstore` (5), `cmd/wsh/cmd` (3), `frontend/layout/lib` (3), `db/migrations-filestore` (2), `frontend/app/store` (2).

## How

- Behavior parity: transactional meta merge returning an ordered change set is kept, and meta patch semantics live in core — evidence: `blueprints/learn/files/pkg/wstore/wstore.go_learn.md`
- Behavior parity: the block-file ring (logical size, adjusted read offset, part-aligned max) is absorbed as tables inside the same DB — evidence: `blueprints/learn/files/pkg/filestore/blockstore.go_learn.md`
- Target idioms: 11 upstream migration pairs collapse into one forward schema v1, with no legacy DB import (DEC-06) — evidence: `blueprints/learn/files/db/migrations-wstore/000011_job.down.sql_learn.md`
- Security hardening: db, -wal and -shm files are 0600 in a 0700 dir, and values are always bound parameters — evidence: `.b3/platform_contract.md:45`
- Test parity: upstream blockstore tests become independently authored fixtures (circular wrap, truncate-then-read, delete-beats-flush) — evidence: `blueprints/learn/files/pkg/filestore/blockstore_test.go_learn.md`
- Incremental verifiability: the API is frozen and checked by `gate_plt_store.sh` before any leaf persists through it — evidence: `verify/gates/gate_plt_store.sh`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (61 rows)

## Why

### One native schema instead of replaying upstream migrations
- driver: the upstream schema accreted telemetry, history-import and AI tables over 11 migrations
- alternatives: port the migrations in order, which is worse because dropped features would leave dead tables and import paths
- tradeoff: there is no path to read an existing upstream database
- significance: the schema matches the two-layer model exactly
- level: V (`blueprints/learn/files/pkg/wstore/wstore_dboldmigration.go_learn.md` DEC-06 forbids legacy import)

### Block files inside the main DB instead of a separate filestore
- driver: upstream keeps a second SQLite file with a write-back cache and a flush loop
- alternatives: keep two databases, which is worse because two durability domains and two sets of permissions must stay consistent
- tradeoff: large terminal output shares the WAL with metadata, so a ring cap is mandatory
- significance: one permission boundary and one checkpoint
- level: I (inferred from the blockstore note's ring and part-size invariants)
