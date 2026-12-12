//! Native two-layer schema (v1) and connection configuration.
//!
//! Versioned with `PRAGMA user_version`. Structured fields (connections, tab
//! kinds, meta maps, id lists, job status, layout trees) are JSON `TEXT`
//! columns written via serde; every table is `STRICT`.
use crate::error::{Result, StoreError};
use rusqlite::{Connection, TransactionBehavior};
use std::time::Duration;

/// Core workspace schema version written to `PRAGMA user_version` (kept at `1` so
/// additive vault tables remain downgrade-safe for v1.0–v1.4.2 binaries).
pub const SCHEMA_VERSION: u32 = 1;

/// Additive vault schema level installed alongside v1 tables (`V15` §2.1).
pub const VAULT_SCHEMA_VERSION: u32 = 2;

/// How long a writer waits on a lock held by another connection/process.
pub(crate) const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

const SCHEMA_V1: &str = "
CREATE TABLE app_window (
    slot             INTEGER PRIMARY KEY CHECK (slot = 1),
    id               TEXT    NOT NULL,
    workspace_order  TEXT    NOT NULL,
    active_workspace TEXT,
    version          INTEGER NOT NULL
) STRICT;

CREATE TABLE workspaces (
    id            TEXT    PRIMARY KEY NOT NULL,
    root_path     TEXT    NOT NULL,
    connection    TEXT    NOT NULL,
    display_alias TEXT,
    accent        TEXT    NOT NULL,
    sort_order    INTEGER NOT NULL,
    tab_order     TEXT    NOT NULL,
    active_tab    TEXT,
    attention     INTEGER NOT NULL CHECK (attention >= 0),
    meta          TEXT    NOT NULL,
    created_ms    INTEGER NOT NULL,
    version       INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX workspaces_by_root ON workspaces (connection, root_path);
CREATE INDEX workspaces_by_order ON workspaces (sort_order, created_ms, id);

CREATE TABLE tabs (
    id           TEXT    PRIMARY KEY NOT NULL,
    workspace_id TEXT    NOT NULL REFERENCES workspaces (id) ON DELETE CASCADE,
    kind         TEXT    NOT NULL,
    title        TEXT    NOT NULL,
    root_path    TEXT    NOT NULL,
    sort_order   INTEGER NOT NULL,
    meta         TEXT    NOT NULL,
    version      INTEGER NOT NULL
) STRICT;
CREATE INDEX tabs_by_workspace ON tabs (workspace_id, sort_order, id);

CREATE TABLE layouts (
    tab_id  TEXT    PRIMARY KEY NOT NULL REFERENCES tabs (id) ON DELETE CASCADE,
    tree    TEXT    NOT NULL,
    version INTEGER NOT NULL
) STRICT;

CREATE TABLE blocks (
    id         TEXT    PRIMARY KEY NOT NULL,
    tab_id     TEXT    NOT NULL REFERENCES tabs (id) ON DELETE CASCADE,
    view       TEXT    NOT NULL,
    connection TEXT    NOT NULL,
    cwd        TEXT,
    meta       TEXT    NOT NULL,
    version    INTEGER NOT NULL
) STRICT;
CREATE INDEX blocks_by_tab ON blocks (tab_id);

CREATE TABLE jobs (
    id         TEXT    PRIMARY KEY NOT NULL,
    block_id   TEXT    REFERENCES blocks (id) ON DELETE SET NULL,
    cmd        TEXT    NOT NULL,
    cwd        TEXT    NOT NULL,
    connection TEXT    NOT NULL,
    status     TEXT    NOT NULL,
    created_ms INTEGER NOT NULL,
    meta       TEXT    NOT NULL,
    version    INTEGER NOT NULL
) STRICT;
CREATE INDEX jobs_by_block ON jobs (block_id);
CREATE INDEX jobs_by_created ON jobs (created_ms, id);

PRAGMA user_version = 1;
";

/// Additive Termius-replacement Vault tables (`V15` §2.1, `DEC-11`, `DEC-16`).
/// All 7 tables use `CREATE TABLE IF NOT EXISTS ... STRICT`, carry UUIDv7 `id`,
/// `vault_id`, and CRDT `(updated_ms, rev, deleted_ms)` tombstones, and store ZERO
/// plaintext secrets (opaque `secret_ref` keys only).
const SCHEMA_VAULT_V2: &str = "
CREATE TABLE IF NOT EXISTS vaults (
    id          TEXT    PRIMARY KEY NOT NULL,
    name        TEXT    NOT NULL,
    kind        TEXT    NOT NULL CHECK (kind IN ('personal', 'team')),
    sync_path   TEXT,
    updated_ms  INTEGER NOT NULL,
    rev         INTEGER NOT NULL,
    deleted_ms  INTEGER
) STRICT;

CREATE TABLE IF NOT EXISTS host_groups (
    id            TEXT    PRIMARY KEY NOT NULL,
    vault_id      TEXT    NOT NULL,
    parent_id     TEXT,
    name          TEXT    NOT NULL,
    defaults_json TEXT    NOT NULL,
    sort_order    INTEGER NOT NULL,
    updated_ms    INTEGER NOT NULL,
    rev           INTEGER NOT NULL,
    deleted_ms    INTEGER
) STRICT;
CREATE INDEX IF NOT EXISTS host_groups_by_vault ON host_groups (vault_id, sort_order, id);

CREATE TABLE IF NOT EXISTS hosts (
    id                TEXT    PRIMARY KEY NOT NULL,
    vault_id          TEXT    NOT NULL,
    group_id          TEXT,
    label             TEXT    NOT NULL,
    protocol          TEXT    NOT NULL CHECK (protocol IN ('ssh', 'serial', 'telnet', 'mosh')),
    hostname          TEXT    NOT NULL,
    port              INTEGER NOT NULL,
    username          TEXT,
    identity_id       TEXT,
    jump_host_id      TEXT,
    proxy_json        TEXT,
    options_json      TEXT    NOT NULL,
    tags_json         TEXT    NOT NULL,
    favorite          INTEGER NOT NULL CHECK (favorite IN (0, 1)),
    last_connected_ms INTEGER,
    updated_ms        INTEGER NOT NULL,
    rev               INTEGER NOT NULL,
    deleted_ms        INTEGER
) STRICT;
CREATE INDEX IF NOT EXISTS hosts_by_vault ON hosts (vault_id, favorite, label, id);
CREATE INDEX IF NOT EXISTS hosts_by_group ON hosts (group_id);

CREATE TABLE IF NOT EXISTS identities (
    id         TEXT    PRIMARY KEY NOT NULL,
    vault_id   TEXT    NOT NULL,
    label      TEXT    NOT NULL,
    username   TEXT,
    auth_kind  TEXT    NOT NULL CHECK (auth_kind IN ('password', 'key_file', 'key_keychain', 'agent', 'cert')),
    secret_ref TEXT,
    key_path   TEXT,
    cert_path  TEXT,
    updated_ms INTEGER NOT NULL,
    rev        INTEGER NOT NULL,
    deleted_ms INTEGER
) STRICT;
CREATE INDEX IF NOT EXISTS identities_by_vault ON identities (vault_id, label, id);

CREATE TABLE IF NOT EXISTS port_forwards (
    id          TEXT    PRIMARY KEY NOT NULL,
    vault_id    TEXT    NOT NULL,
    host_id     TEXT    NOT NULL,
    label       TEXT    NOT NULL,
    kind        TEXT    NOT NULL CHECK (kind IN ('local', 'remote', 'dynamic')),
    bind_host   TEXT    NOT NULL,
    bind_port   INTEGER NOT NULL,
    target_host TEXT,
    target_port INTEGER,
    auto_start  INTEGER NOT NULL CHECK (auto_start IN (0, 1)),
    updated_ms  INTEGER NOT NULL,
    rev         INTEGER NOT NULL,
    deleted_ms  INTEGER
) STRICT;
CREATE INDEX IF NOT EXISTS port_forwards_by_host ON port_forwards (host_id, id);

CREATE TABLE IF NOT EXISTS snippets (
    id             TEXT    PRIMARY KEY NOT NULL,
    vault_id       TEXT    NOT NULL,
    folder         TEXT    NOT NULL,
    label          TEXT    NOT NULL,
    body           TEXT    NOT NULL,
    variables_json TEXT    NOT NULL,
    updated_ms     INTEGER NOT NULL,
    rev            INTEGER NOT NULL,
    deleted_ms     INTEGER
) STRICT;
CREATE INDEX IF NOT EXISTS snippets_by_vault ON snippets (vault_id, folder, label, id);

CREATE TABLE IF NOT EXISTS workspace_templates (
    id          TEXT    PRIMARY KEY NOT NULL,
    vault_id    TEXT    NOT NULL,
    label       TEXT    NOT NULL,
    layout_json TEXT    NOT NULL,
    panes_json  TEXT    NOT NULL,
    updated_ms  INTEGER NOT NULL,
    rev         INTEGER NOT NULL,
    deleted_ms  INTEGER
) STRICT;
CREATE INDEX IF NOT EXISTS workspace_templates_by_vault ON workspace_templates (vault_id, label, id);
";

/// Apply per-connection settings. `file_backed` enables (and requires) WAL.
pub(crate) fn configure(conn: &Connection, file_backed: bool) -> Result<()> {
    conn.busy_timeout(BUSY_TIMEOUT)?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA trusted_schema = OFF;
         PRAGMA synchronous = NORMAL;
         PRAGMA cache_size = -16384;
         PRAGMA temp_store = MEMORY;",
    )?;
    let fk: i64 = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
    if fk != 1 {
        return Err(StoreError::Config("foreign keys could not be enabled".into()));
    }
    if file_backed {
        let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(StoreError::Config(format!(
                "journal_mode is {mode}, expected wal"
            )));
        }
        let _ = conn.execute_batch("PRAGMA mmap_size = 67108864;");
    }
    Ok(())
}

/// Read `PRAGMA user_version`.
pub(crate) fn user_version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

/// Bring the schema to [`SCHEMA_VERSION`] + additive [`VAULT_SCHEMA_VERSION`];
/// refuses databases from a newer core schema build.
pub(crate) fn migrate(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match user_version(&tx)? {
        0 => {
            tx.execute_batch(SCHEMA_V1)?;
            tx.execute_batch(SCHEMA_VAULT_V2)?;
            tracing::debug!(
                version = SCHEMA_VERSION,
                vault_version = VAULT_SCHEMA_VERSION,
                "created store + vault schema"
            );
        }
        v if v == i64::from(SCHEMA_VERSION) => {
            tx.execute_batch(SCHEMA_VAULT_V2)?;
        }
        found => {
            return Err(StoreError::SchemaVersion {
                found,
                supported: SCHEMA_VERSION,
            });
        }
    }
    tx.commit()?;
    Ok(())
}

/// Count how many of the 7 additive vault tables exist.
pub(crate) fn vault_table_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name IN \
         ('vaults','host_groups','hosts','identities','port_forwards','snippets','workspace_templates')",
        [],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_is_idempotent_and_versioned() {
        let mut c = Connection::open_in_memory().unwrap();
        configure(&c, false).unwrap();
        migrate(&mut c).unwrap();
        migrate(&mut c).unwrap();
        assert_eq!(user_version(&c).unwrap(), 1);
        let n: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name IN \
                 ('app_window','workspaces','tabs','layouts','blocks','jobs')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 6);
    }

    #[test]
    fn refuses_newer_schema() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA user_version = 7;").unwrap();
        assert!(matches!(
            migrate(&mut c),
            Err(StoreError::SchemaVersion {
                found: 7,
                supported: 1
            })
        ));
    }
}
