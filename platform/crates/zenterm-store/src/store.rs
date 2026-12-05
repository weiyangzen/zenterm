//! [`Store`]: connection ownership, opening, transactions, window singleton, maintenance.
use crate::codec::{json_col, to_json, version_col, version_param};
use crate::error::{Result, StoreError};
use crate::{schema, secure_fs};
use parking_lot::Mutex;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use zenterm_core::{Window, WorkspaceId};

/// The zenterm object store: one SQLite connection behind a mutex.
///
/// `Store` is `Send + Sync`; share it via `Arc<Store>`. Every write runs in an
/// `IMMEDIATE` transaction and bumps the stored record `version`.
pub struct Store {
    conn: Mutex<Connection>,
    path: Option<PathBuf>,
    /// Symlink-free path actually opened (`realpath(parent)/file_name`).
    resolved: Option<PathBuf>,
    sidecars_secured: AtomicBool,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl Store {
    /// Open (or create) the database at `path`.
    ///
    /// Missing parent directories are created `0700`; the database file is
    /// created/tightened to `0600` before SQLite touches it, and `-wal`/`-shm`
    /// are kept at `0600`. Symlinks at any of these paths are refused; a
    /// symlinked *parent* directory is resolved first and the file is opened with
    /// `SQLITE_OPEN_NOFOLLOW`, so a link swapped in after the checks fails closed. The
    /// connection runs in WAL mode with foreign keys on and a busy timeout,
    /// and the schema is migrated to v1.
    pub fn open(path: &Path) -> Result<Store> {
        let resolved = secure_fs::prepare_db_path(path)?;
        // No SQLITE_OPEN_CREATE: the file was created above with an explicit mode.
        // No SQLITE_OPEN_URI: the path is never interpreted as a URI.
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let mut conn = Connection::open_with_flags(&resolved, flags)?;
        schema::configure(&conn, true)?;
        schema::migrate(&mut conn)?;
        let store = Store {
            conn: Mutex::new(conn),
            path: Some(path.to_path_buf()),
            resolved: Some(resolved),
            sidecars_secured: AtomicBool::new(false),
        };
        store.secure_sidecars()?;
        Ok(store)
    }

    /// Open a private in-memory database (tests, ephemeral sessions).
    pub fn open_in_memory() -> Result<Store> {
        let mut conn = Connection::open_in_memory()?;
        schema::configure(&conn, false)?;
        schema::migrate(&mut conn)?;
        Ok(Store {
            conn: Mutex::new(conn),
            path: None,
            resolved: None,
            sidecars_secured: AtomicBool::new(true),
        })
    }

    /// Database file path (`None` for in-memory stores).
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Schema version (`PRAGMA user_version`), currently `1`.
    pub fn schema_version(&self) -> Result<u32> {
        let v = self.read(schema::user_version)?;
        u32::try_from(v).map_err(|_| StoreError::SchemaVersion {
            found: v,
            supported: schema::SCHEMA_VERSION,
        })
    }

    /// Fold the WAL back into the main database (`PRAGMA wal_checkpoint(TRUNCATE)`).
    pub fn checkpoint(&self) -> Result<()> {
        let busy: i64 =
            self.read(|c| Ok(c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?))?;
        if busy != 0 {
            tracing::debug!("wal checkpoint could not complete: database busy");
        }
        Ok(())
    }

    /// The singleton window; a default one is created and persisted if absent.
    pub fn get_window(&self) -> Result<Window> {
        if let Some(w) = self.read(load_window)? {
            return Ok(w);
        }
        self.write(|tx| {
            if let Some(w) = load_window(tx)? {
                return Ok(w);
            }
            let mut w = Window::new();
            w.version = store_window(tx, &w)?;
            Ok(w)
        })
    }

    /// Replace the singleton window (bumps its stored version).
    pub fn put_window(&self, w: &Window) -> Result<()> {
        self.write(|tx| store_window(tx, w).map(drop))
    }

    /// Run `f` with the connection locked (reads).
    pub(crate) fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let conn = self.conn.lock();
        f(&conn)
    }

    /// Run `f` inside an `IMMEDIATE` transaction; commits on `Ok`, rolls back on `Err`.
    pub(crate) fn write<T>(&self, f: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let out = {
            let mut conn = self.conn.lock();
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let out = f(&tx)?;
            tx.commit()?;
            out
        };
        if !self.sidecars_secured.load(Ordering::Acquire)
            && let Err(e) = self.secure_sidecars()
        {
            // The write is committed; report the permission problem without failing it.
            tracing::warn!(error = %e, "could not secure database sidecar files");
        }
        Ok(out)
    }

    fn secure_sidecars(&self) -> Result<()> {
        if let Some(p) = &self.resolved
            && secure_fs::secure_sidecars(p)?
        {
            self.sidecars_secured.store(true, Ordering::Release);
        }
        Ok(())
    }
}

fn load_window(c: &Connection) -> Result<Option<Window>> {
    let mut st = c.prepare_cached(
        "SELECT id, workspace_order, active_workspace, version FROM app_window WHERE slot = 1",
    )?;
    Ok(st
        .query_row([], |r| {
            Ok(Window {
                id: r.get(0)?,
                workspace_order: json_col(r, 1)?,
                active_workspace: r.get::<_, Option<String>>(2)?.map(WorkspaceId::new),
                version: version_col(r, 3)?,
            })
        })
        .optional()?)
}

/// Upsert the window row; returns the new stored version.
pub(crate) fn store_window(c: &Connection, w: &Window) -> Result<u64> {
    let mut st = c.prepare_cached(
        "INSERT INTO app_window (slot, id, workspace_order, active_workspace, version)
         VALUES (1, ?1, ?2, ?3, ?4 + 1)
         ON CONFLICT (slot) DO UPDATE SET
             id = excluded.id,
             workspace_order = excluded.workspace_order,
             active_workspace = excluded.active_workspace,
             version = max(app_window.version + 1, excluded.version)
         RETURNING version",
    )?;
    let v = st.query_row(
        params![
            w.id,
            to_json("window.workspace_order", &w.workspace_order)?,
            w.active_workspace.as_ref().map(WorkspaceId::as_str),
            version_param(w.version),
        ],
        |r| version_col(r, 0),
    )?;
    Ok(v)
}

/// Remove a deleted workspace from the window's order / active slot.
pub(crate) fn forget_workspace_in_window(c: &Connection, id: &WorkspaceId) -> Result<()> {
    if let Some(mut w) = load_window(c)? {
        let before = w.workspace_order.len();
        w.workspace_order.retain(|x| x != id);
        let was_active = w.active_workspace.as_ref() == Some(id);
        if was_active {
            w.active_workspace = None;
        }
        if was_active || w.workspace_order.len() != before {
            store_window(c, &w)?;
        }
    }
    Ok(())
}
