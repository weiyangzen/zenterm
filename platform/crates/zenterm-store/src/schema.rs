//! Native two-layer schema (v1) and connection configuration.
//!
//! Versioned with `PRAGMA user_version`. Structured fields (connections, tab
//! kinds, meta maps, id lists, job status, layout trees) are JSON `TEXT`
//! columns written via serde; every table is `STRICT`.
use crate::error::{Result, StoreError};
use rusqlite::{Connection, TransactionBehavior};
use std::time::Duration;

/// Schema version written by this build.
pub const SCHEMA_VERSION: u32 = 1;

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

/// Apply per-connection settings. `file_backed` enables (and requires) WAL.
pub(crate) fn configure(conn: &Connection, file_backed: bool) -> Result<()> {
    conn.busy_timeout(BUSY_TIMEOUT)?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA trusted_schema = OFF;
         PRAGMA synchronous = NORMAL;",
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
    }
    Ok(())
}

/// Read `PRAGMA user_version`.
pub(crate) fn user_version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

/// Bring the schema to [`SCHEMA_VERSION`]; refuses databases from a newer build.
pub(crate) fn migrate(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match user_version(&tx)? {
        0 => {
            tx.execute_batch(SCHEMA_V1)?;
            tracing::debug!(version = SCHEMA_VERSION, "created store schema");
        }
        v if v == i64::from(SCHEMA_VERSION) => {}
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
