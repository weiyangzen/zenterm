# pkg/wstore
- folder: `pkg/wstore`
- depth: why

## What
The persistence layer for wave objects. Files: `wstore.go` (type registration, client-id cache, `UpdateObjectMeta`/`UpdateTabName`), `wstore_dbsetup.go` (open `waveterm.db` in WAL with one connection, run `migrations-wstore`, `WithTx` wrappers tied to the update collector), `wstore_dbops.go` (generic CRUD on `db_<otype>(oid, version, data json)`, version bumping, relationship lookups via JSON functions, async filestore zone delete), `wstore_rtinfo.go` (in-memory runtime info by ORef), `wstore_dboldmigration.go` (dead legacy history import from `~/.waveterm`). Consumed by `pkg/wcore`, `pkg/service/*`, `pkg/wshrpc/wshserver`, block controllers.

## How
- One table per otype storing the whole object as JSON plus a version column — evidence: `pkg/wstore/wstore_dbops.go:22`, `db/migrations-wstore/000001_init.up.sql:1`
- Single SQLite connection in WAL mode with busy timeout serializes all writes — evidence: `pkg/wstore/wstore_dbsetup.go:51`, `pkg/wstore/wstore_dbsetup.go:55`
- Transactions and update-event frames commit or roll back together — evidence: `pkg/wstore/wstore_dbsetup.go:59`
- Server assigns monotonic per-object versions on every write — evidence: `pkg/wstore/wstore_dbops.go:312`, `pkg/wstore/wstore_dbops.go:356`
- Relationships are resolved by scanning JSON (`json_each` over `tabids`, `json_extract` of `parentoref`) — evidence: `pkg/wstore/wstore_dbops.go:403`, `pkg/wstore/wstore_dbops.go:372`
- Volatile runtime info lives beside, not in, the DB — evidence: `pkg/wstore/wstore_rtinfo.go:15`

## Why
### Document-per-object schema (JSON blob + version) rather than relational tables
- driver: object structs evolve every release; storing JSON lets new fields ship without SQL migrations, and generic CRUD works for every otype.
- alternatives: normalized tables per field/relationship — worse for upstream velocity since each struct change needs a migration and per-type DAO code.
- tradeoff: no FK integrity, relationship queries scan JSON, and data migrations must rewrite JSON in SQL (see `000006_workspace`, `000010_merge_pinned_tabs`).
- significance: zenterm reverses this (`PLT-002`): a small fixed entity set with native Layer-1/Layer-2 columns and FKs, because workspace/tab/worktree queries are hot and integrity matters more than schema-free evolution.
- level: I (likely because `DBUpdate`/`DBInsert` serialize the entire object via `ToJson` into `data`, `pkg/wstore/wstore_dbops.go:306`, and later schema changes are JSON rewrites, `db/migrations-wstore/000006_workspace.up.sql:2`)

### One connection, nested transactions via context
- driver: SQLite allows one writer; a single pooled connection eliminates `SQLITE_BUSY` between goroutines and lets nested helpers join the outer tx.
- alternatives: connection pool with retries — worse because nested helpers would open separate transactions and deadlock or see inconsistent state.
- tradeoff: any long transaction blocks all store access, and work needing a different DB connection must leave the tx (hence the goroutine for filestore delete).
- significance: zenterm keeps a single writer but makes transaction scope explicit (`Store::transact(|tx| ...)`), allowing WAL readers in parallel.
- level: V (`pkg/wstore/wstore_dbops.go:289` comment: "we spawn a go routine here because we don't want to reuse the DB connection since DBDelete is called in a transaction")

### Versioned migrations embedded and run at startup, plus legacy import
- driver: users upgrade in place and must keep layouts/workspaces across versions, including users of the pre-0.8 app.
- alternatives: drop-and-recreate on schema change — unacceptable for user data upstream.
- tradeoff: 11 accumulated migrations and a legacy-import path that is now dead code but still shipped.
- significance: per `DEC-06`, zenterm is a new product with no `waveterm.db` users, so it starts at its own schema v1 and owns migrations only from there.
- level: I (likely because `InitWStore` always runs the embedded migration set, `pkg/wstore/wstore_dbsetup.go:36`, and the old-history import targets `~/.waveterm/waveterm.db`, `pkg/wstore/wstore_dboldmigration.go:17`)

## Zenterm mapping
- `zenterm-store` preserves: transactional writes producing a deduped change set, server-owned monotonic versions, meta patch merge, batch reads, in-memory runtime info, short-id resolution.
- Redesigns: native schema (`window`, `workspace` L1, `tab` L2 with kind/worktree_root/branch, `layout_state`, `block`, `job`) with FKs + `position` ordering; DB file created `0600` (upstream relies on umask, only the dir is `0700`), WAL, prepared statements only, optional version CAS.
- Drops: `wstore_dboldmigration.go`, all 11 upstream migrations, `history_migrated`, activity/telemetry tables, MainServer JWT row.
